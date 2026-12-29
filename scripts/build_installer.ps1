param(
    [switch]$NoDesktopCopy,
    [string]$ToolsDir
)

$ErrorActionPreference = "Stop"
$RootDir = Split-Path -Parent $PSScriptRoot

$RustDir = if (Test-Path (Join-Path $RootDir 'Cargo.toml')) { $RootDir } else { Join-Path $RootDir 'upstream-smooth' }
$manifest = Get-Content -LiteralPath (Join-Path $RustDir 'Cargo.toml') -Raw
if ($manifest -notmatch '(?m)^display-version\s*=\s*"([0-9.]+)"') { throw 'Missing display-version' }
$Version = $Matches[1]
$installer = Get-Content -LiteralPath (Join-Path $PSScriptRoot 'Installer.cs') -Raw -Encoding UTF8
if (!$installer.Contains('AppVersion = "' + $Version + '"')) { throw 'Installer version mismatch' }
$SetupName = "CareyDesk_v$($Version)_Setup.exe"
$TargetDir = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $RustDir 'target' }
$NativeExe = Join-Path $TargetDir 'release\CareyDesk.exe'
if ((Get-Item -LiteralPath $NativeExe).VersionInfo.ProductVersion -ne $Version) { throw 'Build CareyDesk --release first (version mismatch)' }
# Both the installer and the updater consume the same flat set of companions.
if (!$ToolsDir) {
    $ToolsDir = @(
        (Join-Path $TargetDir 'release\tools'),
        (Join-Path $RustDir 'companion\target\release'),
        (Join-Path $env:LOCALAPPDATA 'CareyDesk\tools-target\release')
    ) | Where-Object { Test-Path -LiteralPath (Join-Path $_ 'CareyPhoto.exe') } | Select-Object -First 1
}
if (!$ToolsDir) { throw 'Build companion --release first or pass -ToolsDir.' }
$ToolFiles = foreach ($name in 'CareyFiles','CareyPhoto','CareyTaskMgr','CareyDisk','CareyClean') {
    (Get-Item -LiteralPath (Join-Path $ToolsDir "$name.exe")).FullName
}
foreach ($notice in 'LICENSE-APACHE','LICENSE-MIT','THIRD_PARTY_NOTICES.md') {
    $ToolFiles += Join-Path $RustDir "companion\$notice"
}
$ReleaseDir = Join-Path $RootDir 'release'
New-Item -ItemType Directory -Path $ReleaseDir -Force | Out-Null
$iconFile = Join-Path $RootDir 'assets\careydesk.ico'
$zipPath = Join-Path $ReleaseDir ("payload-" + [Guid]::NewGuid().ToString('N') + ".zip")
Add-Type -AssemblyName System.IO.Compression
Add-Type -AssemblyName System.IO.Compression.FileSystem
$zip = [System.IO.Compression.ZipFile]::Open($zipPath, [System.IO.Compression.ZipArchiveMode]::Create)
try {
    $files = @($NativeExe, (Join-Path $RustDir 'LICENSE'), (Join-Path $RootDir 'README.md'))
    foreach ($asset in @('careydesk.ico','careydock_crown.ico','workbench_w.ico','mediadock_m.ico')) {
        $files += Join-Path $RootDir "assets\$asset"
    }
    foreach ($file in $files) {
        [void][System.IO.Compression.ZipFileExtensions]::CreateEntryFromFile($zip, $file, [IO.Path]::GetFileName($file))
    }
    foreach ($file in $ToolFiles) {
        [void][System.IO.Compression.ZipFileExtensions]::CreateEntryFromFile($zip, $file, "tools/" + [IO.Path]::GetFileName($file))
    }
} finally {
    $zip.Dispose()
}

$fwDir = Join-Path $env:SystemRoot "Microsoft.NET\Framework64\v4.0.30319"
if (-not (Test-Path (Join-Path $fwDir "csc.exe"))) {
    $fwDir = Join-Path $env:SystemRoot "Microsoft.NET\Framework\v4.0.30319"
}
$csc = Join-Path $fwDir "csc.exe"
$wpfDir = Join-Path $fwDir "WPF"
$outExe = Join-Path $ReleaseDir $SetupName
if (Test-Path $outExe) { Remove-Item $outExe -Force }

$cscArgs = @(
    "/nologo",
    "/codepage:65001",
    "/optimize+",
    "/target:winexe",
    "/out:$outExe",
    "/resource:$zipPath,CareyDeskPayload.zip",
    "/r:System.dll",
    "/r:System.Core.dll",
    "/r:System.IO.Compression.dll",
    "/r:System.IO.Compression.FileSystem.dll",
    "/r:System.Windows.Forms.dll",
    "/r:Microsoft.CSharp.dll",
    "/r:System.Xaml.dll",
    "/r:$wpfDir\PresentationFramework.dll",
    "/r:$wpfDir\PresentationCore.dll",
    "/r:$wpfDir\WindowsBase.dll",
    (Join-Path $RootDir "scripts\Installer.cs")
)
if (Test-Path $iconFile) {
    $cscArgs = @("/win32icon:$iconFile") + $cscArgs
}

& $csc @cscArgs
if ($LASTEXITCODE -ne 0) {
    throw "csc.exe failed with exit code $LASTEXITCODE"
}

$sizeMB = [Math]::Round((Get-Item $outExe).Length / 1MB, 2)
Write-Host "[OK] Built pure native v$Version installer: $outExe ($sizeMB MB)" -ForegroundColor Green

Remove-Item -LiteralPath $zipPath -Force

if (-not $NoDesktopCopy) {
    $desktopCopy = Join-Path ([Environment]::GetFolderPath("DesktopDirectory")) $SetupName
    Copy-Item $outExe $desktopCopy -Force
    Write-Host "[OK] Copied installer to Desktop: $desktopCopy" -ForegroundColor Green
}
