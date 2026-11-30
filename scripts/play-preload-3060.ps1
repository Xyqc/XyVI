# The full-book shader preload for the RTX 3060 laptop / i7-13700H:
# every shader and the loading pipelines made ahead (victory preload), then
# the game, with the measured-good settings. Run from a visible window: the
# preload's Esc UI needs one, and killing it mid-run loses unbanked work.
# ~1 h the first time; later starts re-make only what changed (38-46 s).
& "$PSScriptRoot\play-rtx3060-13700h.ps1" -Exe 'D:\GTA6\game_scarlett_master.exe' -Build release -Dlss off -Preset fps -Preload -More @{
    VICTORY_THIN_THREADS = '16'
    VICTORY_UNDER_THREADS = '8'
    VICTORY_LAND_THREADS = '6'
    VICTORY_LDS_LAST_RESORT = '1'
    VICTORY_CARD_BUFFERS_MIN_MB = '1'
}
