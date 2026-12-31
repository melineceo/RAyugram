# Downloads the unicode emoji sprite sheets that AyuGram Desktop bundles as
# `:/gui/emoji/emoji_N.webp` (Telegram/Resources/qrc/emoji_N.qrc) so that
# `src/ui/emoji/sprites.rs` can embed exactly the artwork upstream draws.
#
# The sprites are laid out by `codegen_emoji` in the order of
# Telegram/lib_ui/emoji.txt, so the revision must stay in sync with the
# `.upstream/AyuGramDesktop` checkout that `src/ui/emoji/table.rs` reads.
param(
    [string]$Revision = "0f2a31bb420de98f331990432265b131b8d836b5"
)

$ErrorActionPreference = "Stop"

$root = Split-Path -Parent $PSScriptRoot
$out = Join-Path $root "assets\emoji"
$base = "https://raw.githubusercontent.com/AyuGram/AyuGramDesktop/$Revision/Telegram/Resources/emoji"

New-Item -ItemType Directory -Force -Path $out | Out-Null

foreach ($index in 1..8) {
    $name = "emoji_$index.webp"
    $target = Join-Path $out $name
    Write-Host "Fetching $name"
    Invoke-WebRequest -Uri "$base/$name" -OutFile $target -UseBasicParsing
    Write-Host ("  {0:N0} bytes" -f (Get-Item $target).Length)
}
