# Windows x64. Compile against the .NET Framework already present on Windows.
$SetupRoot = $PSScriptRoot
$ProjectRoot = Split-Path -Parent $PSScriptRoot

function Get-RoslynCompiler {
    $list = @(dotnet --list-sdks)
    if ($LASTEXITCODE -ne 0) { throw 'Install the .NET 8 SDK or later.' }
    foreach ($line in ($list | Sort-Object { [int]($_.Split('.')[0]) } -Descending)) {
        if ($line -match '^([0-9]+\.[^ ]+) \[(.*)\]$' -and [int]$Matches[1].Split('.')[0] -ge 8) {
            $file = Join-Path $Matches[2] ($Matches[1] + '\Roslyn\bincore\csc.dll')
            if (Test-Path -LiteralPath $file -PathType Leaf) { return $file }
        }
    }
    throw 'Install the .NET 8 SDK or later.'
}

function New-Setup {
    param(
        [Parameter(Mandatory)][ValidatePattern('^\d+\.\d+\.\d+$')][string]$Version,
        [Parameter(Mandatory)][string]$Package,
        [Parameter(Mandatory)][string]$Destination,
        [switch]$Tests
    )
    $versionObject = [version]$Version
    if ($versionObject.Major -gt 65534 -or $versionObject.Minor -gt 65534 -or $versionObject.Build -gt 65534) {
        throw 'Version components must be 0..65534.'
    }
    $name = "RAyugram-$Version-x64.package"
    $bundle = Get-Item -LiteralPath $Package
    if ($bundle.Name -cne $name -or $bundle.Length -le 0) { throw "Expected $name" }
    $digest = (Get-FileHash -LiteralPath $Package -Algorithm SHA256).Hash
    $url = "https://github.com/melineceo/RAyugram/releases/download/v$Version/$name"
    $metadata = Join-Path $bundle.DirectoryName ("Build-" + [guid]::NewGuid().ToString("N") + ".cs")
    $compiler = Get-RoslynCompiler
    $fx = Join-Path $env:WINDIR 'Microsoft.NET\Framework64\v4.0.30319'
    $icon = Join-Path $ProjectRoot 'assets\brand\cosmos\07-veil-andromeda.ico'
    $logo = Join-Path $ProjectRoot 'assets\brand\cosmos\07-veil-andromeda-256.png'
    $flags = @('-noconfig', '-nostdlib+', '-nologo', '-platform:x64', '-langversion:10', '-codepage:65001',
        '-deterministic+', '-optimize+', '-debug-', '-warnaserror+', "-out:$Destination", "-win32icon:$icon",
        "-win32manifest:$SetupRoot\setup.manifest", "-resource:$logo,logo.png",
        "-resource:$SetupRoot\Window.xaml,Window.xaml", "-resource:$SetupRoot\Brand.xaml,Brand.xaml")
    foreach ($assembly in @('mscorlib','System','System.Core','System.Net.Http','System.Drawing','System.Xml',
        'System.Xaml','System.Windows.Forms','System.IO.Compression','Microsoft.CSharp','System.Security',
        'WPF\WindowsBase','WPF\PresentationCore','WPF\PresentationFramework')) {
        $flags += "-r:$fx\$assembly.dll"
    }
    $flags += @("$SetupRoot\Window.cs", "$SetupRoot\Deployment.cs", "$SetupRoot\Transfer.cs", $metadata)
    if ($Tests) {
        $flags += @('-target:exe', '-main:RAyugram.Setup.Tests', "$SetupRoot\tests\Tests.cs")
    } else {
        $flags += @('-target:winexe', '-main:RAyugram.Setup.Program')
    }
    try {
        [IO.File]::WriteAllText($metadata, @"
namespace RAyugram.Setup {
    internal static class Build {
        public const string Version = "$Version";
        public const string Url = "$url";
        public const string Digest = "$digest";
        public const long Bytes = $($bundle.Length)L;
    }
}
"@)
        & dotnet exec $compiler @flags
        if ($LASTEXITCODE -ne 0) { throw "Setup compilation failed ($LASTEXITCODE)." }
    } finally {
        if (Test-Path -LiteralPath $metadata) { Remove-Item -LiteralPath $metadata }
    }
}

function New-ClientPackage {
    param([Parameter(Mandatory)][string]$Client, [Parameter(Mandatory)][string]$Package)
    Add-Type -AssemblyName System.IO.Compression
    $dll = Join-Path $ProjectRoot 'vendor\ntgcalls-sys\windows-x86_64\ntgcalls.dll'
    if ((Get-FileHash -LiteralPath $dll -Algorithm SHA256).Hash -ne 'B5396757E047616D008EF385DCC39CD09B276F745FC2E7610E470EF9660567EA') {
        throw 'Unexpected NTgCalls DLL. Check the vendored runtime and update its notice before packaging.'
    }
    $entries = [ordered]@{
        'rayugram.exe' = $Client
        'ntgcalls.dll' = $dll
        'LICENSE' = "$ProjectRoot\LICENSE"
        'ntgcalls/LICENSE' = "$ProjectRoot\vendor\ntgcalls-sys\LICENSE"
        'ntgcalls/THIRD_PARTY_NOTICES.md' = "$ProjectRoot\vendor\ntgcalls-sys\THIRD_PARTY_NOTICES.md"
        'ntgcalls/README.md' = "$ProjectRoot\vendor\ntgcalls-sys\README.md"
        'article-math-notices.txt' = "$ProjectRoot\assets\article-math-notices.txt"
        'fonts/LICENSE-APACHE' = "$ProjectRoot\assets\fonts\LICENSE-APACHE"
        'NOTICES.md' = "$ProjectRoot\docs\NOTICES.md"
    }
    $outFile = [IO.File]::Open($Package, [IO.FileMode]::CreateNew)
    try {
        $archive = [IO.Compression.ZipArchive]::new($outFile,[IO.Compression.ZipArchiveMode]::Create,$true)
        try {
            foreach ($name in $entries.Keys) {
                $item = $archive.CreateEntry($name, [IO.Compression.CompressionLevel]::Optimal)
                $item.LastWriteTime = [DateTimeOffset]::new(2000,1,1,0,0,0,[TimeSpan]::Zero)
                $stream = $item.Open()
                try {
                    $file = [IO.File]::OpenRead($entries[$name])
                    try { $file.CopyTo($stream) } finally { $file.Dispose() }
                } finally { $stream.Dispose() }
            }
        } finally { $archive.Dispose() }
    } finally { $outFile.Dispose() }
}
