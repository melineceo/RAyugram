[CmdletBinding(DefaultParameterSetName='Publish')]
param(
    [Parameter(ParameterSetName='Check')][switch]$Check,
    [Parameter(ParameterSetName='Local')][switch]$Local,
    [Parameter(ParameterSetName='Publish')][Parameter(ParameterSetName='Local')][string]$Version
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\Release-Library.ps1"
. "$PSScriptRoot\Release-GitHub.ps1"
Set-Location -LiteralPath $Root
$env:DOTNET_CLI_TELEMETRY_OPTOUT = '1'
$env:DOTNET_NOLOGO = '1'
$env:CARGO_BUILD_JOBS = '1'
$env:CARGO_PROFILE_RELEASE_LTO = 'off'
$env:CARGO_PROFILE_RELEASE_CODEGEN_UNITS = '64'
$env:CARGO_PROFILE_RELEASE_OPT_LEVEL = '2'
$env:CARGO_PROFILE_RELEASE_INCREMENTAL = 'false'
$Error.Clear()

function Start-Release {
    if (![Environment]::Is64BitProcess) { throw 'Запустите 64-разрядную консоль Windows.' }
    foreach ($exe in @('git','dotnet','rustc','cargo')) { Get-Command $exe -ErrorAction Stop | Out-Null }
    Get-RoslynCompiler | Out-Null
    $current = Get-ProjectVersion $Root
    $commit = Invoke-Checked git @('rev-parse','HEAD')
    if ($Check) {
        & "$PSScriptRoot\Test-Release.ps1"
        return
    }
    Assert-ReleaseTree $commit
    $tags = @()
    if (!$Local) {
        Write-Host "GitHub  /  $Repo" -ForegroundColor Cyan
        Get-Command gh -ErrorAction Stop | Out-Null
        $remote = Invoke-Checked git @('remote','get-url','--push','origin')
        if ($remote -notin @("https://github.com/$Repo.git","https://github.com/$Repo")) {
            throw 'Проверьте адрес origin. В другой репозиторий этот батник ничего не отправляет.'
        }
        $access = Invoke-Checked gh @('api',"repos/$Repo",'--jq','.permissions.push')
        if ($access -cne 'true') { throw 'Нужен доступ к записи в репозиторий. Проверьте gh auth status.' }
        Invoke-Checked git @('-c','credential.helper=','-c','credential.helper=!gh auth git-credential','fetch','--no-tags','origin','main')
        Invoke-Checked git @('merge-base','--is-ancestor','FETCH_HEAD',$commit)
        $tags = @(Invoke-Checked gh @('api',"repos/$Repo/releases?per_page=100",'--paginate','--jq','.[].tag_name'))
        $tags += @(Invoke-Checked gh @('api',"repos/$Repo/tags?per_page=100",'--paginate','--jq','.[].name'))
    }
    $next = Get-NextVersion $current $tags
    $chosen = $Version
    if (!$chosen) {
        $chosen = (Read-Host "Версия релиза [Enter = $next]").Trim()
        if (!$chosen) { $chosen = $next }
    }
    if (!(Test-VersionString $chosen) -or [version]$chosen -lt [version]$next) {
        throw "Укажите свободную версию в формате X.Y.Z от $next."
    }
    $tag = "v$chosen"
    if ($Local) {
        Write-Host "Локальная сборка $tag. Публикации не будет." -ForegroundColor Cyan
    } else {
        Write-Host "После проверок $tag станет публичным предварительным релизом в $Repo." -ForegroundColor Yellow
        Write-Host 'Прервать до сборки можно клавишами Ctrl+C.'
    }
    Write-Host 'Используйте собственное приложение с my.telegram.org/apps. Реквизиты можно извлечь из готового EXE.' -ForegroundColor Yellow
    $id = (Read-Host 'APP ID (Telegram API ID)').Trim()
    if (!(Test-ApiId $id)) { throw 'Введите API ID своего приложения.' }
    $secret = Read-Host 'API HASH (ввод скрыт)' -AsSecureString
    $source = Join-Path $Root ('target\ship-' + [guid]::NewGuid().ToString('N'))
    $cache = Join-Path $Root 'target\cargo-dist'
    $job = [guid]::NewGuid().ToString('N').Substring(0,8)
    $out = Join-Path $ReleaseDir "$tag\$job"
    try {
        Write-Host '[1/5] Подготовка чистой копии исходников'
        New-Item -Path $source -ItemType Directory | Out-Null
        Copy-TrackedTree $source
        Set-PackageVersion $source $chosen
        Set-DownloadLinks $source $chosen
        $manifest = Join-Path $source 'Cargo.toml'
        Write-Host '[2/5] Сборка Windows x64 в один поток'
        Push-Location -LiteralPath $source
        try {
            Invoke-WithBuildInput $id $secret {
                Invoke-Checked cargo @('build','--locked','--release','--manifest-path',$manifest,'--target','x86_64-pc-windows-msvc',
                    '--target-dir',$cache,'--bin','rayugram','-j','1','--config','profile.release.package.rayugram.codegen-units=128')
            }
        } finally { Pop-Location }
        $secret.Dispose()
        $secret = $null
        $client = Join-Path $cache 'x86_64-pc-windows-msvc\release\rayugram.exe'
        Assert-ClientFile $client $chosen
        Write-Host '[3/5] Подготовка установщика и пакета'
        Assert-ReleaseTree $commit
        New-Item -ItemType Directory -Path $out | Out-Null
        $package = Join-Path $out "RAyugram-$chosen-x64.package"
        $setup = Join-Path $out "RAyugram-Setup-$chosen-x64.exe"
        New-ClientPackage -Client $client -Package $package
        New-Setup -Version $chosen -Package $package -Destination $setup
        Write-AssetManifest $out $setup $package $chosen
        Write-Host '[4/5] Проверка установщика в изолированном каталоге'
        $testExe = Join-Path $source 'SetupTests.exe'
        New-Setup -Version $chosen -Package $package -Destination $testExe -Tests
        Invoke-Checked $testExe @($package)
        Write-Host "Файлы сборки: $out"
        if ($Local) {
            Write-Host '[5/5] Готово. Ссылки установщика заработают после публикации соответствующего пакета.' -ForegroundColor Green
            return
        }
        Write-Host '[5/5] Отправка исходников, проверка черновика и публикация'
        Assert-ReleaseTree $commit
        if ($chosen -ne $current) {
            Set-PackageVersion $Root $chosen
            Invoke-Checked git @('commit','--only','-m',"Prepare RAyugram Desktop $tag",'--','Cargo.toml','Cargo.lock')
            $commit = Invoke-Checked git @('rev-parse','HEAD')
        }
        Push-ReleaseCommit $commit
        Publish-VerifiedRelease $chosen $commit $out
        Assert-ReleaseTree $commit
        Set-DownloadLinks $Root $chosen
        Invoke-Checked git @('commit','--only','-m',"Link Windows setup for $tag",'--','README.md','README.en.md')
        Push-ReleaseCommit (Invoke-Checked git @('rev-parse','HEAD'))
    } finally {
        if ($null -ne $secret) { $secret.Dispose() }
        if (Test-Path -LiteralPath $source) { Remove-BuildSnapshot $source }
    }
}

try {
    Start-Release
} catch {
    Write-Host ("Ошибка: " + $_.Exception.Message) -ForegroundColor Red
    Write-Host ("Строка: " + $_.InvocationInfo.ScriptLineNumber)
    exit 1
}
