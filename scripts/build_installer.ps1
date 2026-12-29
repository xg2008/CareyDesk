param(
    [switch]$NoDesktopCopy,
    [string]$ToolsDir
)

$ErrorActionPreference = "Stop"
$RootDir = Split-Path -Parent $PSScriptRoot
. (Join-Path $PSScriptRoot 'assert_manifest.ps1')

$RustDir = if (Test-Path (Join-Path $RootDir 'Cargo.toml')) { $RootDir } else { Join-Path $RootDir 'upstream-smooth' }
$manifest = Get-Content -LiteralPath (Join-Path $RustDir 'Cargo.toml') -Raw
if ($manifest -notmatch '(?m)^display-version\s*=\s*"([0-9.]+)"') { throw 'Missing display-version' }
$Version = $Matches[1]
if ($manifest -notmatch '(?m)^version\s*=\s*"([0-9.]+)"') { throw 'Missing workspace version' }
$PackageVersion = $Matches[1]
$installer = Get-Content -LiteralPath (Join-Path $PSScriptRoot 'Installer.cs') -Raw -Encoding UTF8
if (!$installer.Contains('AppVersion = "' + $Version + '"')) { throw 'Installer version mismatch' }
if (!$installer.Contains('AssemblyFileVersion("' + $PackageVersion + '.0")')) { throw 'Installer file version mismatch' }
$SetupName = "CareyDesk_v$($Version)_Setup.exe"
$TargetDir = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $RustDir 'target' }
$NativeExe = Join-Path $TargetDir 'release\CareyDesk.exe'
if ((Get-Item -LiteralPath $NativeExe).VersionInfo.ProductVersion -ne $Version) { throw 'Build CareyDesk --release first (version mismatch)' }
# Both the installer and the updater consume the same flat set of companions.
if (!$ToolsDir) {
    $ToolsDir = @(
        (Join-Path $env:LOCALAPPDATA 'CareyDesk\tools-target\release'),
        (Join-Path $RustDir 'companion\target\release'),
        (Join-Path $TargetDir 'release\tools')
    ) | Where-Object { Test-Path -LiteralPath (Join-Path $_ 'CareyPhoto.exe') } | Select-Object -First 1
}
if (!$ToolsDir) { throw 'Build companion --release first or pass -ToolsDir.' }
$ToolFiles = foreach ($name in 'CareyFiles','CareyPhoto','CareyTaskMgr','CareyDisk','CareyClean') {
    (Get-Item -LiteralPath (Join-Path $ToolsDir "$name.exe")).FullName
}
foreach ($exe in @($NativeExe) + $ToolFiles) { Assert-CareyDeskManifest $exe }
foreach ($notice in 'LICENSE-APACHE','LICENSE-MIT','THIRD_PARTY_NOTICES.md') {
    $ToolFiles += Join-Path $RustDir "companion\$notice"
}
$ReleaseDir = Join-Path $RootDir 'release'
New-Item -ItemType Directory -Path $ReleaseDir -Force | Out-Null
$iconFile = Join-Path $RootDir 'assets\careydesk.ico'
Add-Type -AssemblyName System.IO.Compression
Add-Type -AssemblyName System.IO.Compression.FileSystem
function New-CareyDeskArchive([string]$Path, [string[]]$Files, [string]$Prefix) {
    $zip = [IO.Compression.ZipFile]::Open($Path, [IO.Compression.ZipArchiveMode]::Create)
    try {
        foreach ($file in $Files) {
            [void][IO.Compression.ZipFileExtensions]::CreateEntryFromFile($zip, $file, [IO.Path]::GetFileName($file))
        }
        foreach ($file in $ToolFiles) {
            [void][IO.Compression.ZipFileExtensions]::CreateEntryFromFile($zip, $file, $Prefix + [IO.Path]::GetFileName($file))
        }
    } finally { $zip.Dispose() }
}

function Test-CareyDeskBundle([string]$Archive, [string]$Stage) {
    $oldZip, $oldStage = $env:CAREY_ZIP, $env:CAREY_STAGE
    try {
        [void][IO.Directory]::CreateDirectory($Stage)
        $env:CAREY_ZIP, $env:CAREY_STAGE = $Archive, $Stage
        # Exact extractor embedded by update.rs. Use Windows PowerShell just like the updater.
        $extract = Get-Content -LiteralPath (Join-Path $PSScriptRoot 'extract_tools.ps1') -Raw
        & "$env:SystemRoot\System32\WindowsPowerShell\v1.0\powershell.exe" -NoProfile -NonInteractive -Command $extract
        if ($LASTEXITCODE -ne 0) { throw 'Updater extraction failed' }
        if ([IO.Directory]::GetFileSystemEntries($Stage).Length -ne $ToolFiles.Count) { throw 'Unexpected tools bundle contents' }
        foreach ($file in $ToolFiles) {
            $dest = Join-Path $Stage ([IO.Path]::GetFileName($file))
            if ((Get-FileHash -LiteralPath $dest).Hash -ne (Get-FileHash -LiteralPath $file).Hash) {
                throw "Updater file mismatch: $dest"
            }
        }
    } finally { $env:CAREY_ZIP, $env:CAREY_STAGE = $oldZip, $oldStage }
}

$work = Join-Path $ReleaseDir ('.build-' + [Guid]::NewGuid().ToString('N'))
[void][IO.Directory]::CreateDirectory($work)
try {
    $zipPath = Join-Path $work 'payload.zip'
    $bundle = Join-Path $work 'CareyDesk-tools.zip'
    $appCopy = Join-Path $work 'CareyDesk.exe'
    Copy-Item -LiteralPath $NativeExe -Destination $appCopy
    $files = @($appCopy, (Join-Path $RustDir 'LICENSE'), (Join-Path $RootDir 'README.md'))
    foreach ($asset in @('careydesk.ico','careydock_crown.ico','workbench_w.ico','mediadock_m.ico')) {
        $files += Join-Path $RootDir "assets\$asset"
    }
    New-CareyDeskArchive $zipPath $files 'tools/'
    New-CareyDeskArchive $bundle @() ''
    if ((Get-Item $bundle).Length -gt 64MB -or (Get-Item $appCopy).Length -gt 64MB) { throw 'Updater size limit exceeded' }
    Test-CareyDeskBundle $bundle (Join-Path $work 'tools.new')

    $fwDir = Join-Path $env:SystemRoot "Microsoft.NET\Framework64\v4.0.30319"
    if (-not (Test-Path (Join-Path $fwDir "csc.exe"))) {
        $fwDir = Join-Path $env:SystemRoot "Microsoft.NET\Framework\v4.0.30319"
    }
    $csc = Join-Path $fwDir "csc.exe"
    $wpfDir = Join-Path $fwDir "WPF"
    $outExe = Join-Path $work $SetupName

    $cscArgs = @(
        "/nologo",
        "/codepage:65001",
        "/optimize+",
        "/target:winexe",
        "/platform:x64",
        "/win32manifest:$RustDir\crates\shell\res\smooth.manifest",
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

    Assert-CareyDeskManifest $outExe
    if ((Get-Item $outExe).VersionInfo.FileVersion -ne "$PackageVersion.0") { throw 'Setup version mismatch' }
    $assets = @($outExe, $appCopy, $bundle)
    $checksums = Join-Path $work 'SHA256SUMS.txt'
    $assets | ForEach-Object {
        (Get-FileHash -LiteralPath $_ -Algorithm SHA256).Hash + '  ' + [IO.Path]::GetFileName($_)
    } | Set-Content -LiteralPath $checksums -Encoding Ascii
    foreach ($file in $assets + $checksums) {
        $dest = Join-Path $ReleaseDir ([IO.Path]::GetFileName($file))
        Copy-Item -LiteralPath $file -Destination $dest -Force
        if ((Get-FileHash -LiteralPath $dest).Hash -ne (Get-FileHash -LiteralPath $file).Hash) { throw "Copy failed: $dest" }
        Write-Host "[OK] $dest ($((Get-Item -LiteralPath $dest).Length) bytes)"
    }
} finally {
    if ((Split-Path -Parent (Resolve-Path -LiteralPath $work).Path) -eq $ReleaseDir) {
        Remove-Item -LiteralPath $work -Force -Recurse
    }
}

if (-not $NoDesktopCopy) {
    $desktopCopy = Join-Path ([Environment]::GetFolderPath("DesktopDirectory")) $SetupName
    Copy-Item -LiteralPath (Join-Path $ReleaseDir $SetupName) -Destination $desktopCopy -Force
    Write-Host "[OK] Copied installer to Desktop: $desktopCopy" -ForegroundColor Green
}
