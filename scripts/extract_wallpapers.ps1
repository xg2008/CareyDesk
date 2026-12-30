$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.IO.Compression.FileSystem
$zip = [IO.Compression.ZipFile]::OpenRead($env:CAREY_ZIP)
try {
    if ($zip.Entries.Count -ne 39) { throw 'Incomplete wallpaper pack' }
    $total = 0L
    $buffer = New-Object byte[] 65536
    foreach ($entry in $zip.Entries) {
        $name = $entry.FullName
        if ($name -cnotmatch '\A(?:(?:blackgold|whitegold|shadow)_(?:32x9|21x9|16x9|16x10|4x3|9x16)\.(?:png|mp4)|wallpaper-landmarks\.json|wallpapers-manifest\.json|WALLPAPER_SHA256SUMS\.txt)\z') {
            throw 'Unexpected wallpaper filename'
        }
        $total += $entry.Length
        $limit = if ($name -match '\.(txt|json)$') { 64KB } else { 64MB }
        if ($entry.Length -lt 1 -or $entry.Length -gt $limit -or $total -gt 512MB) { throw 'Invalid wallpaper size' }
        $inputStream = $entry.Open()
        try {
            $outputStream = [IO.File]::Open([IO.Path]::Combine($env:CAREY_STAGE,$name), 'CreateNew', 'Write')
            try {
                while (($count = $inputStream.Read($buffer,0,$buffer.Length)) -gt 0) {
                    if ($outputStream.Length + $count -gt $entry.Length) { throw 'Oversized entry' }
                    $outputStream.Write($buffer,0,$count)
                }
                if ($outputStream.Length -ne $entry.Length) { throw 'Short entry' }
            } finally { $outputStream.Dispose() }
        } finally { $inputStream.Dispose() }
    }
} finally { $zip.Dispose() }
