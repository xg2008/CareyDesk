# Run a copy of the packaged shell beside the actual tools, never the installed app.
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$release = Join-Path $root 'release'
$previews = Join-Path $release 'previews'
$work = Join-Path $root ('target\previews-' + [Guid]::NewGuid().ToString('N'))
$oldHome, $oldTest, $oldZip, $oldStage = $env:SMOOTH_HOME, $env:SMOOTH_TEST, $env:CAREY_ZIP, $env:CAREY_STAGE
$views = @(
    'bar','home','topbar','top-menu','island','island-media','notch','player-full','player-vinyl',
    'desktop-widgets','widget-cpu','widget-memory','widget-disk','fences','search-pinyin-doc','convert-ring',
    'settings-general','settings-look','settings-bar','settings-topbar','settings-player','settings-widgets',
    'settings-groups','settings-home','settings-search','settings-alerts','settings-keys','settings-ai',
    'settings-feeds','settings-tools','settings-privacy','about','confirm-uninstall'
)
Add-Type -AssemblyName System.Drawing
try {
    $env:SMOOTH_HOME = Join-Path $work 'profile'
    $env:SMOOTH_TEST = '1'
    $env:CAREY_ZIP = Join-Path $release 'CareyDesk-tools.zip'
    $env:CAREY_STAGE = Join-Path $work 'tools'
    foreach ($dir in $env:SMOOTH_HOME, $env:CAREY_STAGE, $previews) { [void][IO.Directory]::CreateDirectory($dir) }
    & (Join-Path $PSScriptRoot 'extract_tools.ps1')
    $app = Join-Path $work 'CareyDesk.exe'
    Copy-Item -LiteralPath (Join-Path $release 'CareyDesk.exe') -Destination $app
    foreach ($name in $views) {
        $file = Join-Path $work "$name.png"
        & $app --render $name $file zh | Out-Null
        if ($LASTEXITCODE -ne 0) { throw "Render failed: $name" }
        $image = [Drawing.Bitmap]::new($file)
        try {
            $w, $h = $image.Width, $image.Height
            if ($w -lt 140 -or $h -lt 40 -or $w -gt 4096 -or $h -gt 8192) { throw "Unexpected dimensions: $name" }
            # A plain gradient has few sharp edges. Look for contrasting content.
            $edges = 0
            for ($y = 2; $y -lt $h; $y += 5) {
                for ($x = 3; $x -lt $w; $x += 5) {
                    if ([Math]::Abs($image.GetPixel($x,$y).GetBrightness() - $image.GetPixel(($x-3),$y).GetBrightness()) -gt 0.18) { $edges++ }
                }
            }
            if ($edges -lt 5) { throw "Empty view: $name" }
            Write-Output "$name $w x $h ($edges)"
        } finally { $image.Dispose() }
    }
    foreach ($name in $views) { Copy-Item -LiteralPath (Join-Path $work "$name.png") -Destination $previews -Force }
} finally {
    $env:SMOOTH_HOME, $env:SMOOTH_TEST, $env:CAREY_ZIP, $env:CAREY_STAGE = $oldHome, $oldTest, $oldZip, $oldStage
    if ((Test-Path -LiteralPath $work) -and (Split-Path -Parent (Resolve-Path -LiteralPath $work).Path) -eq (Join-Path $root 'target')) {
        Remove-Item -LiteralPath $work -Force -Recurse
    }
}
