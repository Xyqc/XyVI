Add-Type -AssemblyName System.Drawing
Add-Type -TypeDefinition 'using System; using System.Runtime.InteropServices; public class WA { [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr hWnd, out RECT rect); [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr hWnd); [StructLayout(LayoutKind.Sequential)] public struct RECT { public int Left, Top, Right, Bottom; } }'
while ($true) {
    $game = Get-Process victory -ErrorAction SilentlyContinue | Where-Object { $_.MainWindowHandle -ne 0 } | Select-Object -First 1
    if ($game) {
        try {
            [WA]::SetForegroundWindow($game.MainWindowHandle) | Out-Null
            Start-Sleep -Milliseconds 400
            $r = New-Object WA+RECT
            [WA]::GetWindowRect($game.MainWindowHandle, [ref]$r) | Out-Null
            if (($r.Right - $r.Left) -gt 100) {
                $bmp = New-Object System.Drawing.Bitmap(($r.Right - $r.Left), ($r.Bottom - $r.Top))
                $g = [System.Drawing.Graphics]::FromImage($bmp)
                $g.CopyFromScreen($r.Left, $r.Top, 0, 0, $bmp.Size)
                $dir = 'C:\Users\Admin\Desktop\VIctory-NVIDIA-sync\target\shots'
                $all = Get-ChildItem "$dir\*.png" -ErrorAction SilentlyContinue
                if ($all.Count -gt 12) { $all | Sort-Object LastWriteTime | Select-Object -First ($all.Count - 12) | Remove-Item -Force -ErrorAction SilentlyContinue }
                $bmp.Save((Join-Path $dir ((Get-Date -Format 'HHmmss') + '.png')), [System.Drawing.Imaging.ImageFormat]::Png)
                $g.Dispose(); $bmp.Dispose()
            }
        } catch {}
        Start-Sleep -Seconds 120
    } else {
        Start-Sleep -Seconds 15
    }
}