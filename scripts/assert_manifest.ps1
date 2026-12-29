# Read the actual RT_MANIFEST (#1) without loading executable code.
if (-not ('CareyDeskManifest' -as [type])) {
    Add-Type -TypeDefinition @"
using System;
using System.Runtime.InteropServices;
public static class CareyDeskManifest {
    [DllImport("kernel32", CharSet=CharSet.Unicode)] static extern IntPtr LoadLibraryEx(string file, IntPtr reserved, uint flags);
    [DllImport("kernel32")] static extern IntPtr FindResourceW(IntPtr module, IntPtr name, IntPtr type);
    [DllImport("kernel32")] static extern IntPtr LoadResource(IntPtr module, IntPtr resource);
    [DllImport("kernel32")] static extern IntPtr LockResource(IntPtr data);
    [DllImport("kernel32")] static extern int SizeofResource(IntPtr module, IntPtr resource);
    [DllImport("kernel32")] static extern bool FreeLibrary(IntPtr module);
    public static byte[] Read(string file) {
        IntPtr module = LoadLibraryEx(file, IntPtr.Zero, 0x22);
        if (module == IntPtr.Zero) throw new Exception("Cannot open PE: " + file);
        try {
            IntPtr id = FindResourceW(module, (IntPtr)1, (IntPtr)24);
            if (id == IntPtr.Zero) throw new Exception("No application manifest: " + file);
            byte[] bytes = new byte[SizeofResource(module, id)];
            IntPtr data = LockResource(LoadResource(module, id));
            if (data == IntPtr.Zero || bytes.Length == 0) throw new Exception("Invalid manifest: " + file);
            Marshal.Copy(data, bytes, 0, bytes.Length);
            return bytes;
        } finally { FreeLibrary(module); }
    }
}
"@
}
function Assert-CareyDeskManifest([string]$File) {
    $doc = New-Object System.Xml.XmlDocument
    $stream = [IO.MemoryStream]::new([CareyDeskManifest]::Read((Get-Item -LiteralPath $File).FullName))
    try { $doc.Load($stream) } finally { $stream.Dispose() }
    $levels = $doc.SelectNodes("//*[local-name()='requestedExecutionLevel']")
    if ($levels.Count -ne 1 -or $levels[0].level -cne 'asInvoker' -or $levels[0].uiAccess -cne 'false') {
        throw "Expected asInvoker with uiAccess=false: $File"
    }
    Write-Host "[OK] asInvoker: $File"
}
