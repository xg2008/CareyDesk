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
$SetupName = "CareyDesk_v$($Version)_Setup.exe"
$TargetDir = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $RustDir 'target' }
$NativeExe = Join-Path $TargetDir 'release\CareyDesk.exe'
if ((Get-Item -LiteralPath $NativeExe).VersionInfo.ProductVersion -ne $Version) { throw 'Build CareyDesk --release first (version mismatch)' }
# Both the installer and the updater consume the same flat set of companions.
if (!$ToolsDir) {
    $ToolsDir = @(
        (Join-Path $RustDir 'companion\target\release'),
        (Join-Path $env:LOCALAPPDATA 'CareyDesk\tools-target\release'),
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

    # Compile the native setup against this exact payload. A regular workspace
    # build contains no payload and cannot be used to install anything.
    $savedZip = $env:CAREY_SETUP_ZIP
    $savedWall = $env:CAREY_WALL_SHA
    $wall = Join-Path $ReleaseDir 'CareyDesk-wallpapers.zip'
    $hasWall = Test-Path -LiteralPath $wall -PathType Leaf
    try {
        $env:CAREY_WALL_SHA = if ($hasWall) { (Get-FileHash -LiteralPath $wall).Hash.ToLowerInvariant() } else { $null }
        $env:CAREY_SETUP_ZIP = $zipPath
        & cargo build --manifest-path (Join-Path $RustDir 'Cargo.toml') -p careydesk-setup --release --locked --offline --target-dir $TargetDir
        if ($LASTEXITCODE -ne 0) { throw 'Rust setup build failed' }
    } finally { $env:CAREY_SETUP_ZIP = $savedZip; $env:CAREY_WALL_SHA = $savedWall }
    $outExe = Join-Path $work $SetupName
    Copy-Item -LiteralPath (Join-Path $TargetDir 'release\careydesk-setup.exe') -Destination $outExe
    # Keep stdout redirected for GUI-subsystem executables on Windows PowerShell.
    $identity = & $appCopy --version | Out-String
    if ($LASTEXITCODE -ne 0 -or $identity.Trim() -cne "CareyDesk $PackageVersion") { throw 'Incorrect --version output' }
    $embedded = @(& $outExe --verify-payload | ForEach-Object { $_.Trim() })
    if ($LASTEXITCODE -ne 0 -or $embedded.Count -ne ($files.Count + $ToolFiles.Count)) { throw 'Incomplete setup payload' }
    foreach ($file in $files + $ToolFiles) {
        $prefix = if ($ToolFiles -contains $file) { 'tools/' } else { '' }
        $entry = (Get-FileHash -LiteralPath $file).Hash + '  ' + $prefix + [IO.Path]::GetFileName($file)
        if ($embedded -notcontains $entry) { throw "Setup payload mismatch: $entry" }
    }

    Assert-CareyDeskManifest $outExe
    if ((Get-Item $outExe).VersionInfo.FileVersion -ne "$PackageVersion.0") { throw 'Setup version mismatch' }
    $assets = @($outExe, $appCopy, $bundle)
    $checksums = Join-Path $work 'SHA256SUMS.txt'
    if ($hasWall) { $assets += $wall }
    $assets | ForEach-Object {
        (Get-FileHash -LiteralPath $_ -Algorithm SHA256).Hash + '  ' + [IO.Path]::GetFileName($_)
    } | Set-Content -LiteralPath $checksums -Encoding Ascii
    foreach ($file in @($outExe, $appCopy, $bundle, $checksums)) {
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
