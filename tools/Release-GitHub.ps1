function Set-DownloadLinks([string]$Directory, [string]$Version) {
    $url = "https://github.com/$Repo/releases/download/v$Version/RAyugram-Setup-$Version-x64.exe"
    $sums = "https://github.com/$Repo/releases/download/v$Version/SHA256SUMS.txt"
    foreach ($lang in @('README.md','README.en.md')) {
        $path = Join-Path $Directory $lang
        $text = [IO.File]::ReadAllText($path)
        $pattern = '(?s)<!-- download:start -->.*?<!-- download:end -->'
        if ([regex]::Matches($text,$pattern).Count -ne 1) { throw "Проверьте разметку $lang." }
        $body = if ($lang -eq 'README.md') {
            "**[Скачать установщик $Version для Windows x64]($url)** · [SHA-256]($sums)" + [char]10 + [char]10 +
            'Выберите папку, ярлык, значок в трее и автозапуск. Мастер скачает приложение и недостающие компоненты. Потребуется интернет. Портативной версии пока нет. [Сборка из исходников](./docs/BUILD.md).'
        } else {
            "**[Download the Windows x64 installer for $Version]($url)** · [SHA-256]($sums)" + [char]10 + [char]10 +
            'Choose a folder, desktop shortcut, tray and startup settings. Setup downloads the client and any missing components. An internet connection is required. There is no portable edition yet. [Build from source](./docs/BUILD.md#english).'
        }
        $section = '<!-- download:start -->' + [char]10 + $body + [char]10 + '<!-- download:end -->'
        [IO.File]::WriteAllText($path,[regex]::Replace($text,$pattern,$section),$Utf8)
    }
}

function Push-ReleaseCommit([string]$Commit) {
    Invoke-Checked git @('-c','credential.helper=','-c','credential.helper=!gh auth git-credential',
        '-c','pack.threads=1','push','origin',($Commit + ':refs/heads/main'))
}

function Publish-VerifiedRelease([string]$Version,[string]$Commit,[string]$Destination) {
    $tag = 'v' + $Version
    $setup = Join-Path $Destination "RAyugram-Setup-$Version-x64.exe"
    $package = Join-Path $Destination "RAyugram-$Version-x64.package"
    $checksums = Join-Path $Destination 'SHA256SUMS.txt'
    $files = @($setup,$package,$checksums)
    $notes = Join-Path $Destination 'release-notes.md'
    $params = @('release','create',$tag,'--repo',$Repo,'--target',$Commit,'--draft','--prerelease',
        '--title',"RAyugram Desktop $Version · Windows x64",'--notes-file',$notes) + $files
    Invoke-Checked gh $params | Out-Host
    $id = Invoke-Checked gh @('release','view',$tag,'--repo',$Repo,'--json','databaseId','--jq','.databaseId')
    if ($id -notmatch '^[1-9][0-9]+$') { throw 'Проверьте созданный черновик в Releases.' }
    $endpoint = "repos/$Repo/releases/$id"
    $draft = Invoke-Checked gh @('api',$endpoint) | ConvertFrom-Json
    if (!$draft.draft -or $draft.tag_name -cne $tag -or $draft.target_commitish -cne $Commit) {
        throw 'Номер или коммит черновика изменился. Публикация остановлена.'
    }
    Assert-RemoteAssets $draft.assets $files
    $refs = @(Invoke-Checked gh @('api',"repos/$Repo/git/matching-refs/tags/$tag",'--jq','.[].ref'))
    if ($refs -contains "refs/tags/$tag") { throw 'Такой тег уже существует. Публикация остановлена.' }
    $result = Invoke-Checked gh @('api','--method','PATCH',$endpoint,'-F','draft=false','-F','prerelease=true') | ConvertFrom-Json
    if ($result.draft -or $result.tag_name -cne $tag) { throw 'Проверьте статус релиза в GitHub.' }
    $ref = Invoke-Checked gh @('api',"repos/$Repo/git/ref/tags/$tag",'--jq','.object.sha')
    if ($ref -cne $Commit) { throw 'Проверьте коммит опубликованного тега.' }
    Assert-RemoteAssets $result.assets $files
    Write-Host ("Опубликовано: " + $result.html_url) -ForegroundColor Green
}
