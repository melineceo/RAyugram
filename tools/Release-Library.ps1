# Helpers for Release.bat. No uploads or builds happen when this file is loaded.
$Repo = 'melineceo/RAyugram'
$Root = Split-Path -Parent $PSScriptRoot
$Utf8 = [Text.UTF8Encoding]::new($false)
$ReleaseDir = Join-Path $Root 'target\releases'
. "$Root\installer\Build.ps1"

function Invoke-Checked {
    param([string]$Tool, [string[]]$Arguments)
    & $Tool @Arguments
    if ($LASTEXITCODE -ne 0) { throw "$Tool завершился с кодом $LASTEXITCODE." }
}

function Get-ProjectVersion([string]$Directory) {
    $manifest = [IO.File]::ReadAllText((Join-Path $Directory 'Cargo.toml'))
    $match = [regex]::Match($manifest,'(?m)^version = "(\d+\.\d+\.\d+)"\r?$')
    if (!$match.Success) { throw 'Не найдена версия в Cargo.toml.' }
    return $match.Groups[1].Value
}

function Test-VersionString([string]$Value) {
    if ($Value -cnotmatch '^(0|[1-9]\d{0,4})\.(0|[1-9]\d{0,4})\.(0|[1-9]\d{0,4})$') { return $false }
    return ($Value.Split('.') | ForEach-Object { [int]$_ } | Measure-Object -Maximum).Maximum -le 65534
}

function Get-NextVersion([string]$Current, [string[]]$Tags) {
    $next = [version]$Current
    foreach ($tag in $Tags) {
        if ($tag -match '^v(\d+\.\d+\.\d+)$') {
            $used = [version]$Matches[1]
            if ($used -ge $next) { $next = [version]::new($used.Major, $used.Minor, $used.Build + 1) }
        }
    }
    return $next.ToString()
}

function Set-PackageVersion([string]$Directory, [string]$Version) {
    if (!(Test-VersionString $Version)) { throw 'Используйте версию в формате 0.1.0.' }
    $old = Get-ProjectVersion $Directory
    if ($old -eq $Version) { return }
    $pattern = [regex]::Escape($old)
    $toml = Join-Path $Directory 'Cargo.toml'
    $lock = Join-Path $Directory 'Cargo.lock'
    $manifest = [IO.File]::ReadAllText($toml)
    $packages = [IO.File]::ReadAllText($lock)
    $namePattern = "(?m)^version = ""$pattern""(?=\r?$)"
    $lockPattern = "(?m)^name = ""rayugram""\r?\nversion = ""$pattern""(?=\r?$)"
    if ([regex]::Matches($manifest, $namePattern).Count -ne 1 -or
        [regex]::Matches($packages, $lockPattern).Count -ne 1) { throw 'Проверьте версии в Cargo.toml и Cargo.lock.' }
    $updated = [regex]::Replace($manifest, $namePattern, "version = ""$Version""")
    $pinned = [regex]::Replace($packages, $lockPattern, [Text.RegularExpressions.MatchEvaluator]{
        param($match)
        $match.Value.Replace($old, $Version)
    })
    [IO.File]::WriteAllText($toml, $updated, $Utf8)
    [IO.File]::WriteAllText($lock, $pinned, $Utf8)
}

function Assert-ReleaseTree([string]$ExpectedCommit) {
    $branch = Invoke-Checked git @('branch','--show-current')
    $head = Invoke-Checked git @('rev-parse','HEAD')
    $changes = @(Invoke-Checked git @('status','--porcelain','--untracked-files=no','--ignore-submodules=none'))
    if ($branch -cne 'main' -or $head -cne $ExpectedCommit -or $changes.Count) {
        throw 'Для релиза нужен чистый main. Сохраните нужные правки отдельным коммитом. Батник не добавляет личные файлы.'
    }
    $sourceFiles = @(Invoke-Checked git @('ls-files','--others','--exclude-standard','--','src','tests','crates','vendor','installer','tools'))
    if ($sourceFiles.Count -gt 0) { throw 'Часть исходников ещё не добавлена в Git. Проверьте git status.' }
    $ayu = Join-Path $Root '.upstream\AyuGramDesktop'
    foreach ($item in @(@{ RepoPath=$Root; Path='.upstream/AyuGramDesktop' }, @{ RepoPath=$ayu; Path='Telegram/lib_ui' })) {
        $pinned = Invoke-Checked git @('-C',$item.RepoPath,'rev-parse',('HEAD:' + $item.Path))
        $path = Join-Path $item.RepoPath $item.Path
        $actual = Invoke-Checked git @('-C',$path,'rev-parse','HEAD')
        if ($actual -cne $pinned) { throw 'Обновите подмодули по инструкции docs/BUILD.md.' }
    }
}

function Copy-TrackedTree([string]$Directory) {
    foreach ($name in @('','.upstream/AyuGramDesktop','.upstream/AyuGramDesktop/Telegram/lib_ui')) {
        $from = $Root
        $to = $Directory
        if ($name) {
            $from = Join-Path $Root $name
            $to = Join-Path $Directory $name
        }
        $prefix = $to.Replace('\','/') + '/'
        Invoke-Checked git @('-C',$from,'checkout-index','--all',"--prefix=$prefix")
    }
    if ((Test-Path -LiteralPath "$Directory\.env") -or !(Test-Path -LiteralPath "$Directory\.upstream\AyuGramDesktop\Telegram\lib_ui\ui\colors.palette")) {
        throw 'Проверка чистого каталога сборки не пройдена.'
    }
}

function Remove-BuildSnapshot([string]$Directory) {
    $target = (Resolve-Path -LiteralPath (Join-Path $Root 'target')).Path
    $item = Get-Item -LiteralPath $Directory -Force
    if ($item.Parent.FullName -ne $target -or $item.Name -cnotmatch '^ship-[a-f0-9]{32}$' -or
        !$item.PSIsContainer -or ($item.Attributes -band [IO.FileAttributes]::ReparsePoint) -or
        ((Get-Item -LiteralPath $target).Attributes -band [IO.FileAttributes]::ReparsePoint)) {
        throw 'Unexpected build directory, skipping cleanup.'
    }
    Remove-Item -LiteralPath $item.FullName -Recurse -Force
}

function Test-ApiId([string]$Id) {
    $value = 0
    return $Id -cmatch '^[1-9][0-9]{0,9}$' -and [int]::TryParse($Id,[ref]$value) -and $value -notin 2040,17349
}

function Invoke-WithBuildInput([string]$Id, [securestring]$Secret, [scriptblock]$Build) {
    if (!(Test-ApiId $Id)) { throw 'Нужен собственный API ID приложения, зарегистрированного на my.telegram.org.' }
    $bstr = [IntPtr]::Zero
    $file = $null
    $data = $null
    $keyFile = Join-Path ([IO.Path]::GetTempPath()) ('RAyugram-' + [guid]::NewGuid().ToString('N') + '.tmp')
    $backup = @{}
    foreach ($name in @('RAYUGRAM_RELEASE_INPUT','RAYUGRAM_API_ID','RAYUGRAM_API_HASH')) {
        $backup[$name] = [Environment]::GetEnvironmentVariable($name,'Process')
        [Environment]::SetEnvironmentVariable($name,$null,'Process')
    }
    try {
        if ($Secret.Length -ne 32) { throw 'API hash должен содержать 32 шестнадцатеричных символа.' }
        $data = [byte[]]::new($Id.Length + 1 + 32)
        [Text.Encoding]::ASCII.GetBytes($Id + [char]10).CopyTo($data,0)
        $bstr = [Runtime.InteropServices.Marshal]::SecureStringToBSTR($Secret)
        for ($i=0; $i -lt 32; ++$i) {
            $value = [Runtime.InteropServices.Marshal]::ReadInt16($bstr, 2 * $i)
            if (!(($value -ge 48 -and $value -le 57) -or ($value -ge 65 -and $value -le 70) -or ($value -ge 97 -and $value -le 102))) {
                throw 'API hash должен содержать только цифры и буквы A–F.'
            }
            $data[$Id.Length + 1 + $i] = [byte]$value
        }
        $file = [IO.FileStream]::new($keyFile,[IO.FileMode]::CreateNew,[IO.FileAccess]::ReadWrite,
            [IO.FileShare]::Read -bor [IO.FileShare]::Delete,4096,[IO.FileOptions]::DeleteOnClose)
        $file.Write($data,0,$data.Length)
        $file.Flush()
        $env:RAYUGRAM_RELEASE_INPUT = $keyFile
        & $Build
    } finally {
        if ($file) { $file.Dispose() }
        if ($bstr -ne [IntPtr]::Zero) { [Runtime.InteropServices.Marshal]::ZeroFreeBSTR($bstr) }
        if ($null -ne $data) { [Array]::Clear($data,0,$data.Length) }
        foreach ($name in $backup.Keys) { [Environment]::SetEnvironmentVariable($name,$backup[$name],'Process') }
    }
}

function Assert-ClientFile([string]$Client, [string]$Version) {
    $stream = [IO.File]::OpenRead($Client)
    $reader = [IO.BinaryReader]::new($stream)
    try {
        if ($reader.ReadUInt16() -ne 0x5A4D) { throw 'Missing MZ header.' }
        $stream.Position = 0x3c
        $stream.Position = $reader.ReadUInt32()
        if ($reader.ReadUInt32() -ne 0x4550 -or $reader.ReadUInt16() -ne 0x8664) { throw 'Expected an x64 Windows executable.' }
    } finally { $reader.Dispose() }
    $meta = [Diagnostics.FileVersionInfo]::GetVersionInfo($Client)
    if ($meta.ProductName -ne 'RAyugram Desktop' -or $meta.ProductVersion -ne $Version -or
        $meta.OriginalFilename -ne 'rayugram.exe') { throw 'Имя или версия клиента не совпадают с релизом.' }
}

function Write-AssetManifest([string]$Destination, [string]$Setup, [string]$Package, [string]$Version) {
    $setupItem = Get-Item -LiteralPath $Setup
    $setupHash = (Get-FileHash -LiteralPath $Setup -Algorithm SHA256).Hash.ToLowerInvariant()
    $packageHash = (Get-FileHash -LiteralPath $Package -Algorithm SHA256).Hash.ToLowerInvariant()
    $list = "$setupHash  $($setupItem.Name)" + [char]10 + "$packageHash  $([IO.Path]::GetFileName($Package))" + [char]10
    [IO.File]::WriteAllText((Join-Path $Destination 'SHA256SUMS.txt'),$list,$Utf8)
    $url = "https://github.com/$Repo/releases/download/v$Version"
    $template = [IO.File]::ReadAllText((Join-Path $Root 'tools\release-notes.md'))
    $notes = $template.Replace('{{VERSION}}',$Version).Replace('{{SETUP_NAME}}',$setupItem.Name)
    $notes = $notes.Replace('{{SETUP_URL}}',"$url/$($setupItem.Name)").Replace('{{SETUP_SHA256}}',$setupHash)
    $notes = $notes.Replace('{{CHECKSUM_URL}}',"$url/SHA256SUMS.txt")
    if ($notes.Contains('{{')) { throw 'Unresolved release template.' }
    [IO.File]::WriteAllText((Join-Path $Destination 'release-notes.md'),$notes,$Utf8)
}

function Assert-RemoteAssets($Remote, [string[]]$Files) {
    if (@($Remote).Count -ne 3 -or $Files.Count -ne 3) { throw 'Ожидалось три файла релиза.' }
    foreach ($file in $Files) {
        $local = Get-Item -LiteralPath $file
        $match = @($Remote | Where-Object { $_.name -ceq $local.Name })
        $digest = 'sha256:' + (Get-FileHash -LiteralPath $file -Algorithm SHA256).Hash.ToLowerInvariant()
        if ($match.Count -ne 1 -or $match[0].state -ne 'uploaded' -or $match[0].size -ne $local.Length -or $match[0].digest -cne $digest) {
            throw "Не совпала проверка файла на GitHub: $($local.Name)"
        }
    }
}
