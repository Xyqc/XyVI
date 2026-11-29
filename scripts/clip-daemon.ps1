while ($true) {
    $game = Get-Process victory -ErrorAction SilentlyContinue | Where-Object { $_.MainWindowHandle -ne 0 }
    if ($game) {
        $dir = 'C:\Users\Admin\Desktop\VIctory-NVIDIA-sync\target\clips'
        $all = Get-ChildItem "$dir\run*.mp4" -ErrorAction SilentlyContinue
        if ($all.Count -gt 6) { $all | Sort-Object LastWriteTime | Select-Object -First ($all.Count - 6) | Remove-Item -Force -ErrorAction SilentlyContinue }
        $out = Join-Path $dir ("run" + (Get-Date -Format 'HHmmss') + ".mp4")
        & C:\ffmpeg\bin\ffmpeg.exe -hide_banner -loglevel error -f gdigrab -framerate 2 -i desktop -t 240 -c:v libx264 -preset ultrafast -crf 30 -pix_fmt yuv420p -y $out 2>$null
        Start-Sleep -Seconds 20
    } else {
        Start-Sleep -Seconds 15
    }
}