# No real client, credentials or GitHub writes. Invoked from Release.bat -Check.
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

function Assert-Test([bool]$Condition, [string]$Label) {
    if (!$Condition) { throw "Test failed: $Label" }
    Write-Host "OK  $Label" -ForegroundColor DarkGreen
}

function Test-Publication([string]$Output, [string]$Version, [string[]]$Files) {
    # Keep the network boundary closed. Exercise the same release checks against
    # a GitHub-shaped draft, including corruption between upload and publish.
    $script:publishCalls = 0
    $script:assetList = @(foreach ($file in $Files) {
        $item = Get-Item -LiteralPath $file
        @{ name=$item.Name; size=$item.Length; digest=('sha256:' + (Get-FileHash -LiteralPath $file).Hash.ToLowerInvariant()); state='uploaded' }
    })
    $script:testVersion = $Version
    $script:testCommit = '1' * 40
    function Invoke-Checked([string]$Tool,[string[]]$Arguments) {
        if ($Tool -cne 'gh') { throw 'Unexpected test command' }
        $request = $Arguments -join ' '
        if ($request.StartsWith('release create ')) {
            if (($Arguments -notcontains '--draft') -or ($Arguments -notcontains '--prerelease') -or
                @($Arguments | Where-Object { $Files -contains $_ }).Count -ne 3) { throw 'Missing assets or draft' }
            return
        }
        if ($request.StartsWith('release view ')) { return '1234' }
        if ($request.Contains('git/matching-refs')) { return }
        if ($request.Contains('git/ref/tags/')) { return $script:testCommit }
        if (!$request.Contains('/releases/1234')) { throw "Unexpected API request: $request" }
        $publish = $request.Contains('draft=false')
        if ($publish) { ++$script:publishCalls }
        return (@{ tag_name="v$script:testVersion"; target_commitish=$script:testCommit; draft=(!$publish)
            html_url='Offline verification only'; assets=$script:assetList } | ConvertTo-Json -Depth 6 -Compress)
    }
    Publish-VerifiedRelease $Version $script:testCommit $Output 6>$null
    Assert-Test ($script:publishCalls -eq 1) 'verified draft is publishable'
    $script:assetList[0].digest = 'sha256:invalid'
    $rejected = $false
    try { Publish-VerifiedRelease $Version $script:testCommit $Output } catch { $rejected = $true }
    Assert-Test ($rejected -and $script:publishCalls -eq 1) 'invalid checksum prevents publication'
}

Write-Host 'RAyugram / offline release checks'
$stage = Join-Path $Root ('target\ship-' + [guid]::NewGuid().ToString('N'))
try {
    New-Item -Path $stage -ItemType Directory | Out-Null
    $test = Join-Path $stage 'exercise'
    New-Item -Path $test -ItemType Directory | Out-Null
    $version = Get-ProjectVersion $Root
    Assert-Test ((Get-NextVersion '0.1.0' @('v0.1.1','v0.1.5','v0.1.2')) -eq '0.1.6') 'next available version'
    Assert-Test ((Test-VersionString '0.1.0') -and !(Test-VersionString '1.3.7.zip') -and !(Test-VersionString '3.4.65535')) 'version validation'
    Assert-Test (!(Test-ApiId '2040') -and !(Test-ApiId '0') -and !(Test-ApiId '1;dir')) 'application ID validation'
    Copy-TrackedTree $stage
    $next = Get-NextVersion $version @("v$version")
    Set-PackageVersion $stage $next
    Set-DownloadLinks $stage $next
    $metadata = Invoke-Checked cargo @('metadata','--manifest-path',"$stage\Cargo.toml",'--locked','--no-deps','--offline','--format-version','1') | ConvertFrom-Json
    Assert-Test (($metadata.packages[0].version -eq $next) -and
        [IO.File]::ReadAllText("$stage\Cargo.lock").Contains("version = ""$next""") -and
        [IO.File]::ReadAllText("$stage\README.en.md").Contains("RAyugram-Setup-$next-x64.exe") -and
        [IO.File]::ReadAllText("$stage\README.md").Contains("RAyugram-Setup-$next-x64.exe") -and
        !(Test-Path -LiteralPath "$stage\.env")) 'source snapshot, Cargo metadata and both READMEs'

    $probe = Join-Path $test 'probe.rs'
    $probeExe = Join-Path $test 'probe.exe'
    $code = [IO.File]::ReadAllText("$stage\src\config.rs")
    $method = [regex]::Match($code, '(?s)pub fn apply_embedded\(&mut self\).*?(?=    pub fn apply_environment)').Value
    if (!$method) { throw 'Credential loader was not found.' }
    [IO.File]::WriteAllText($probe, @"
#[derive(Default)]
struct Settings { api_id: Option<i32>, api_hash: String, embedded_credentials: bool }
impl Settings { $method }
fn main() {
    let mut settings = Settings::default();
    settings.apply_embedded();
    assert!(settings.embedded_credentials);
    assert_eq!(settings.api_id, Some(12345));
    assert_eq!(settings.api_hash.len(), 32);
}
"@, $Utf8)
    $secret = ConvertTo-SecureString ('a1' * 16) -AsPlainText -Force
    try {
        Invoke-WithBuildInput '12345' $secret {
            $script:inputPath = $env:RAYUGRAM_RELEASE_INPUT
            Invoke-Checked rustc @('--edition=2024','--cfg','rayugram_release_input',$probe,'-o',$probeExe)
        }
        Invoke-Checked $probeExe @()
        Assert-Test (!(Test-Path -LiteralPath $script:inputPath)) 'transient compiler input removed'
        $caught = $false
        try {
            Invoke-WithBuildInput '12345' $secret {
                $script:inputPath = $env:RAYUGRAM_RELEASE_INPUT
                throw 'Expected failure'
            }
        } catch { $caught = $true }
        Assert-Test ($caught -and !(Test-Path -LiteralPath $script:inputPath)) 'cleanup after build failure'
    } finally { $secret.Dispose() }

    $package = Join-Path $test "RAyugram-$version-x64.package"
    $setup = Join-Path $test "RAyugram-Setup-$version-x64.exe"
    $checks = Join-Path $test 'SetupTests.exe'
    # Deliberately non-executable fixture in place of the user application.
    New-ClientPackage -Client "$stage\LICENSE" -Package $package
    New-Setup -Version $version -Package $package -Destination $setup
    New-Setup -Version $version -Package $package -Destination $checks -Tests
    Invoke-Checked $checks @($package)
    Assert-Test ((Get-Item -LiteralPath $setup).VersionInfo.ProductVersion -eq $version) 'setup PE version'
    $wrong = $false
    try { Assert-ClientFile $setup $version } catch { $wrong = $true }
    Assert-Test $wrong 'installer rejected as client'
    Write-AssetManifest $test $setup $package $version
    Test-Publication $test $version @($setup,$package,(Join-Path $test 'SHA256SUMS.txt'))
    Write-Host 'Checks passed. No Telegram sign-in, app publication or real client build.' -ForegroundColor Green
} finally {
    if (Test-Path -LiteralPath $stage) { Remove-BuildSnapshot $stage }
}
