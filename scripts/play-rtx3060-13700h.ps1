# RTX 3060 Laptop 6 GB + Intel i7-13700H (6P+8E / 20 logical) + 32 GB DDR4.
# .\scripts\play-rtx3060-13700h.ps1 -Exe 'D:\Games\MyDump\game_scarlett_master.exe'
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Exe,
    [ValidateSet('release','diag')][string]$Build = 'release',
    [ValidateSet('quality','balanced','performance','dlaa','off')][string]$Dlss = 'quality',
    [ValidateSet('balanced','performance','fps')][string]$Preset = 'balanced',
    # The picture the title renders: 1440 = scene and output 2560x1440;
    # 1080to1440 = the scene renders at 1920x1080 and the title upscales it to
    # its 1440p output. This laptop's panel is 1920x1080, so the 1080p scene
    # is the direct-fps pick (1.78x fewer pixels to shade); the upscale pass
    # and the window's downscale are cheap beside it.
    [ValidateSet('1440','1080to1440','4k')][string]$Res = '1080to1440',
    [switch]$Preload,
    # Extra VICTORY_* switches for this run, as the base launcher takes them
    # (`-More @{VICTORY_D3D12_DEBUG='1'}`). They override the profile's own.
    [hashtable]$More = @{},
    # Turn the title's ray-tracing paths on (the BVH builder, the resolve and
    # the ray activation, with the arenas capped at 2 GiB for this card). Off
    # by default: the ambient stand-in renders in their place.
    [switch]$RT
)
$launcher = Join-Path $PSScriptRoot 'play-foxhound.ps1'
if (-not (Test-Path -LiteralPath $launcher)) { throw "Missing launcher: $launcher" }
if (-not (Test-Path -LiteralPath $Exe -PathType Leaf)) { throw "Game executable not found: $Exe" }

# This profile is tuned for the laptop RTX 3060. Refuse to launch under a different
# adapter instead of silently applying its memory and worker assumptions elsewhere.
try {
    $videoAdapters = @(Get-CimInstance -ClassName Win32_VideoController -ErrorAction Stop)
} catch {
    throw "Could not inspect installed video adapters: $($_.Exception.Message)"
}
$adapterNames = @($videoAdapters | ForEach-Object { $_.Name } | Where-Object { $_ })
if (-not ($adapterNames | Where-Object { $_ -match 'RTX\s*3060\s*Laptop\s*GPU' })) {
    $found = if ($adapterNames.Count) { $adapterNames -join ', ' } else { 'none reported' }
    throw "This profile requires an NVIDIA GeForce RTX 3060 Laptop GPU; detected: $found"
}

$profile = @{
    # Keep hardware ray tracing and frame generation completely off on this 6 GB profile.
    VICTORY_BVH_BUILDER = '0'; VICTORY_RT_RESOLVE = '0'; VICTORY_ACTIVATE_RAYS = '0'
    VICTORY_FRAMEGEN = '0'; VICTORY_FRAMEGEN_X = '0'; VICTORY_FSR_FRAMEGEN = '0'
    # NVIDIA Wave32 translation, pipeline wait-once, and PR #499's 20-logical-CPU tier.
    VICTORY_THREAD_TICKET = '1'; VICTORY_PIPELINE_WAIT_ONCE = '1'
    VICTORY_PLACED_ORDER = '1'; VICTORY_THIN_THREADS = '12'; VICTORY_UNDER_THREADS = '8'; VICTORY_LAND_THREADS = '6'
    # The world's textures plus render targets ask more than the 6 GB card has
    # (measured 2026-11-29: 5,059 MB of textures + 1,721 MB of render targets
    # against 5,226 of budget; 18,200 textures waited and NPCs showed black):
    # let go of idle host copies the title's own slots hold, so the texture
    # queue admits them again. Slots go null first; a draw remakes the copy
    # from title memory. A half GiB a pass, so the recovery is quicker.
    VICTORY_SLOT_EVICT = '1'; VICTORY_SLOT_EVICT_MB = '512'
    # With the title's own lighting gone (RT off, and three of its wave64
    # lighting computes still refused), dark interiors render by the ambient
    # stand-in alone, whose dark-room floor of 0.05 left the prison scenes
    # near-black. Raise the floor and the ambient level until real lighting
    # computes translate; the F1 menu keeps the items for live A/B.
    VICTORY_AMBIENT_LEAST = '0.25'; VICTORY_AMBIENT = '1.0'
    # Blocks of 16 MiB for the textures (VICTORY_TEXTURE_BLOCK_MB; cool_fox
    # #166's measured recipe for NVIDIA cards of 10 GB or less: RTX 5060
    # 8 GB prologue, the cell's frame 93/101 ms instead of 111/280, blocks
    # 2.3 GB with 0.3 GB free instead of a third of them free in pieces).
    # A block goes back to the card only when it is empty, and smaller ones
    # empty out more often on a card over its budget.
    VICTORY_TEXTURE_BLOCK_MB = '16'
    # The particle atlases (1-8 MB) are admitted past the room line like the
    # tiny textures are: the gray stand-in (0x80 in the alpha too) shows
    # through the particles' blend as translucent white squares while their
    # atlas waits - the user's car-cutscene squares. The 256 MB small-texture
    # cap (VICTORY_SMALL_TEXTURE_CAP_MB) bounds the total.
    VICTORY_SMALL_TEXTURE_KB = '1024'
}
# The ray-tracing paths the profile normally leaves off (-RT: VICTORY_RT=1).
# The builder's arenas would ask up to VICTORY_MEMORY_CARD_MB of the card
# (default 4096); on this 6 GB card with textures already past the budget,
# cap them at 2 GiB so the structures and the textures can share it.
if ($RT) {
    # VICTORY_RT=1 is what the play command's gate reads (play.rs zeroes the
    # three otherwise, even from -More or an old F1 save).
    # First run of the builder measured 2026-11-29 16:04: ~6 minutes in, after
    # ~40 builder programs translated and dispatched, the title crashed writing
    # to null (a partly-working builder's stores reached title memory â€” the
    # known "garbage bounds" hazard). Stage the enablement: the builder runs
    # but VICTORY_BVH_QUARANTINE=1 keeps what its stages store in the host's
    # copies, never copied back into title memory; the programs that walk the
    # structures read the host's copies anyway. The screen probes' ray
    # activation stays off until a quarantined run holds.
    $profile.VICTORY_RT = '1'
    $profile.VICTORY_BVH_BUILDER = '1'
    $profile.VICTORY_BVH_QUARANTINE = '1'
    # Upstream fix 1788f11: the builder's compacted sizes reach the title's
    # copies, so the title's read-backs see real sizes. Measured 2026-11-29:
    # without this, the title's builder-driver thread crashed writing to null
    # (title image +0x23cf683) about six minutes in, with and without the
    # quarantine - it was computing on sizes that never reached it.
    $profile.VICTORY_BVH_SIZE_COPY = '1'
    $profile.VICTORY_RT_RESOLVE = '1'
    $profile.VICTORY_ACTIVATE_RAYS = '0'
    $profile.VICTORY_MEMORY_CARD_MB = '2048'
}
if ($Preset -eq 'performance') {
    # More aggressive relay/card-side work; may increase visual artefacts on some scenes.
    $profile.VICTORY_RELAY = '2'
    $profile.VICTORY_CARD_STEPS = '2'
    $profile.VICTORY_TEXTURE_NO_WAIT = '1'
    $profile.VICTORY_TEXTURE_ROOM_PERCENT = '86'
} elseif ($Preset -eq 'fps') {
    # CPU-bound relief measured on this laptop (2026-11-29 cutscene/prison run:
    # preparing 140 ms of a 200 ms frame, GPU only 33-41 ms, the card idle 49 ms):
    # texture refreshes no longer hold the submitting thread (they still run on the
    # other threads; a texture can show a frame stale), and more threads translate
    # list calls (the 12/8/6 tier was a proposal, never A/B'd here). Relay and card
    # steps stay at the balanced values that avoid the known stage-2 skinned-mesh
    # issue.
    $profile.VICTORY_RELAY = '1'
    $profile.VICTORY_CARD_STEPS = '0'
    $profile.VICTORY_TEXTURE_NO_WAIT = '1'
    $profile.VICTORY_TEXTURE_CATCHUP = '1'
    $profile.VICTORY_TEXTURE_ROOM_PERCENT = '82'
    $profile.VICTORY_THIN_THREADS = '16'
    $profile.VICTORY_UNDER_THREADS = '8'
    $profile.VICTORY_LAND_THREADS = '6'
} else {
    # Balanced: wait for complete texture refreshes, avoid the known stage-2
    # skinned-mesh issue, and drain large texture backlogs sooner. Catch-up is
    # activated only for 1,024+ queued slots; residency pressure still bounds bytes.
    $profile.VICTORY_RELAY = '1'
    $profile.VICTORY_CARD_STEPS = '0'
    $profile.VICTORY_TEXTURE_NO_WAIT = '0'
    $profile.VICTORY_TEXTURE_CATCHUP = '1'
    $profile.VICTORY_TEXTURE_ROOM_PERCENT = '82'
}
$launch = @{
    Exe = $Exe; Build = $Build; SeriesS = $true; Dlss = $Dlss; Res = $Res
    NoFrameGenReady = $true; More = $profile
}# The run's own switches on top of the profile's (a snapshot of the keys:
# enumerating a literal's Keys live can throw "collection was modified").
# ($More into $profile: the profile's table was renamed $more -> $profile
# because PowerShell variables are case-insensitive and $more was the same
# variable as this $More parameter - it wiped -More before the merge.)
foreach ($k in @($More.Keys)) { $profile[$k] = [string]$More[$k] }
if ($Preload) { $launch.Preload = $true }
& $launcher @launch
exit $LASTEXITCODE
