$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.IO.Compression.FileSystem
$zip = [IO.Compression.ZipFile]::OpenRead($env:CAREY_ZIP)
try {
    $total = 0L
    foreach ($e in $zip.Entries) {
        $name = $e.FullName.Replace('\','/') -replace '^(\./)?(tools/)?',''
        if (!$name) { continue }
        if ($name -notmatch '^[a-z0-9_][a-z0-9_. -]*[a-z0-9_]$') { throw 'Invalid filename' }
        $total += $e.Length
        if ($total -gt 512MB) { throw 'Bundle too large' }
        [IO.Compression.ZipFileExtensions]::ExtractToFile($e,[IO.Path]::Combine($env:CAREY_STAGE,$name),$false)
    }
} finally { $zip.Dispose() }
