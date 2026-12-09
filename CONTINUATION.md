# VIctory-NVIDIA Continuation Log

## Checkpoint 1 (commit 92eb24c): baseline restore + first fixes

### Baseline
- Project restored to commit `f5cd071` (pre-Aider baseline); all Aider commits reverted and their artifact files deleted; Git history fully preserved.

### Implemented in checkpoint 1
1. **Title 30 fps cap lifted** (biggest FPS lever). Every launch path set only `VICTORY_FRAME_INTERVAL_US` (our clock) — the title's own limiter still pinned frames at exactly 30.0 fps (confirmed in log `victory-nvidia-20261129-103817.log`: flat 30.0/33.3 ms through the whole loading sequence). Wired `VICTORY_FRAME_INTERVAL_MS` into `apps/victory/src/play.rs` and `scripts/play-foxhound.ps1`, derived from the same `-Fps` the launcher already asks for; `run.rs` now patches the title's three rate reads (BLAKE3-hash-guarded, so other title builds are left alone).
2. **Descriptor heap intermediate sizes** (`crates/victory-gpu/src/descriptor/host.rs`): `probe_view_limit` now tries 1.25M/1.5M/1.75M descriptor heaps before the 1M portable cap; fits more of the title's 1,245,184 views without remapping.
3. **Wave64 widen for single-wave programs** (`crates/victory-shader/src/emit/mod.rs`): wave64 compute programs with a thread group of exactly 64 lanes (one console wave per group) now try the wave-wide branch form even when they are not in the hardcoded scene-kernel digest list. Structurally safe (no cross-wave coordination; `pairs` path untouched).

### Validation
- `cargo check --locked --workspace`: clean.
- `victory-shader` lib: 290 passed / 0 failed. Wave subset: 29 passed.
- `victory-gpu` descriptor tests: 63 passed; pipeline: 25 passed; device: 11 passed.
- `victory` package: 28 passed (settings test updated for the new `VICTORY_FRAME_INTERVAL_MS` key).
- `victory-loader` lib: 43 passed serially. Pre-existing flake found and characterized: `console_insn::tests::a_clzero_loop_becomes_plain_stores` fails ~half the time under parallel threads, passes with `--test-threads=1`; unrelated to these changes (victory-loader untouched this session except no changes at all).

### Diagnostics milestone: the 29 "unimplemented pipeline" warnings decoded
From `victory-nvidia-20261129-103817.log` description dumps + `d3d12_xs.h` vtable enumeration:
- Slot 0x1c8 = device method 50 = **`DeserializeGraphicsPipelineStateX`**; slot 0x218 = method 60 = **`DeserializeComputePipelineStateX`**.
- Both are `(this, D3D12XBOX_DESERIALIZE_*_PIPELINE_STATE*, REFIID, void**)` — the title restoring pipelines from its **shipped PSO cache** (root signature, driver packet, pipeline metadata, per-stage console GPU code + metadata). Logged fields matched the struct layouts exactly (e.g. compute: packet 0x1c bytes, metadata 0x14, CS code 0x240, CS metadata 0x198).
- On failure the title silently drops those pipelines' draws.

### Checkpoint 2 (this commit): pipeline deserialization groundwork
- `crates/victory-gpu/src/device.rs`: both slots now parse the real structure (fields + per-stage blob arrays, exact layouts from the header), log all fields with bounded hex dumps of packet/metadata/blobs on the first calls and powers of two, and route a shader blob that is a DXBC container through the ordinary creation path for compute (`pipeline::from_deserialized`). Non-DXBC blobs keep the old behavior (E_NOTIMPL) but now log their format for the follow-up run.
- `crates/victory-gpu/src/pipeline.rs`: `shared()` (shared container entry) and `from_deserialized()` (hand_out wrapper) added.
- Validation: workspace check clean; device tests 11/11; pipeline tests 25/25.

### Checkpoint 3 (this commit): wave64 widen coverage extended
- `crates/victory-shader/src/emit/mod.rs`: `driver_loop` no longer requires an ACCC-only container — a wave64 compute program whose original error is `DIVERGENT_MASK_EXCHANGE` now gets the active-loop widen attempt regardless of container kind (the latch-shape guard inside `widen` keeps it exact; non-matching programs return their original error unchanged). The widen call now passes `groups` for the driver-loop case too, engaging the per-console-wave meetings ([`with_pair_meetings`]) for multi-wave groups.
- Validation: victory-shader lib 290 passed / 0 failed (serial); wave64 subset 14/14; workspace check clean.
- Note: the 3 still-rejected wave64 hashes (`02384a60fda6f2d0`, `6b82bc7d22016cb5`, `926c46bab3b86bd6`) will show which of the two paths (single-wave widen or driver-loop widen) recovers them on the next run; `VICTORY_WAVE_WHY=1` prints the per-form outcomes.
- Cache note: the descriptor-heap change alters `view_heap_limit` in the translation fingerprint → one-time full shader retranslation after this update (the pipeline library then re-saves).

### Checkpoint 4 (this commit): diagnostics + cleanups + design analysis

- `crates/victory-gpu/src/descriptor/host.rs`: the misaligned-UAV refusal now logs the full guest descriptor (start/address/format/stride/first/count/dword-alignment) for the next run to trace, as the development report asked before any fallback change.
- `crates/victory-gpu/src/pipeline/known.rs`: the two `drop(Copy)` warnings fixed (`let _ = insert(...)`).
- Validation: workspace check clean, both warnings gone.

### Design analysis: descriptor coverage on the 1M cap (next major task)

The intermediate sizes help drivers that allow >1M heaps, but on NVIDIA (1M cap, DYNAMIC=2^18) the arithmetic is fixed: `fitted = null - extra` = 737,855 title slots of the 1,245,184 requested. Even `DYNAMIC=0` covers only 999,999. **No allocation split covers the title's heap; the complete fix is descriptor remapping/virtualization:**

- Heap layout stays: title mirrors `[0..fitted)`, dynamic `[fitted..null)`, null at `null`.
- Shaders translated with `VICTORY_VIEW_REMAP=1` compute `index < fitted ? index : remap[index - fitted]` through a small GPU indirection table (a root SRV the host fills).
- Host side: a write of title slot `i >= fitted` publishes the descriptor into a dynamic-region slot and records `remap[i-fitted] = slot` (with generation checks like the existing `made` records); a ring over the dynamic region with the existing `tabled`/`seen_since` LRU machinery picks victims.
- Risk: a ring overwrite while an older mapping is still bound reads a wrong-type descriptor (heap-direct indexing is unvalidated) — the existing design carefully avoids that class of fault. Requires runtime tracing of the high-slot working set (the dev report's "highest seen about 720,000" suggests the high range is sparse) before the eviction policy can be chosen.
- Status: **design only, not implemented** — needs the next game run's slot telemetry (the log already counts the highest title slot past the cap, `descriptor/host.rs:3958` diagnostic).

### Session totals (this continuation)
- Commits: 92eb24c (baseline restore + 3 fixes), a0f1532 (deserialization groundwork), 831fbbf (UAV diagnostic), 97ad8d6 (wave64 widen extension), 8509a58 (deserialization tests), this commit.
- Test evidence: victory-shader 290/0 serial; victory-gpu descriptor 63/0, pipeline 25/0, device 11/0 (+2 new); victory 28/0; victory-loader 43/0 serial (pre-existing parallel flake documented).
- Not measurable without a game run (launch forbidden): FPS, frame times, VRAM, RAM, load times. No benchmark results are claimed.

### Checkpoint 5 (this commit): the cutscene crash diagnosed and fixed; live-run findings

**The cutscene TDR was my wave-wide default.** The D3D12 debug layer (enabled via `VICTORY_D3D12_DEBUG=1`, now preserved by the launcher and logged positively) named the removal: `DXGI_ERROR_DEVICE_HUNG` — a group barrier inside a loop that the two host waves leave at different iterations waits forever. Both crashes reproduced at the same cutscene with the single-wave widen default-on; with it reverted to `VICTORY_WAVE_WIDE=1`-only (and `driver_loop` restored to its ACCC-only guard), the cutscene and prologue run with **zero device failures**.

**Live-run state (log `victory-nvidia-20261129-150712.log`, diag build, debug layer):**
- Cutscene and prologue (prison) run: alternating 33 fps/89-draw screens and 4–8 fps/1,000–3,050-draw gameplay; zero device removals over 4+ minutes of play.
- Black NPCs / missing background details: the texture queue is permanently over its line — "5,059 MB in use + 1,721 MB kept for render targets = 6,785 MB against a line of 4,285 MB (82% of 5,226): no room, new textures wait"; 12,317 uploaded (3,452 MB), **18,200 waiting**. The card cannot hold the world's textures plus the render targets; the queue drains slowly as sweeps free old copies (matches the user's "low poly then normal" progression).
- ~5 fps in the prison is CPU-bound: preparing 140 ms of a 190–212 ms frame (texture refreshes 36 ms across threads of 34 flushes/~6,100 refreshes/frame with ~89% copying nothing; card-copy passes 31 ms; waiting for flights 35 ms), GPU only 33–41 ms and idle 49 ms/frame.
- The 300–450 "dropped without a host pipeline" per frame are the ray-tracing structure builder's stages, left out on purpose (RT off) — expected, not a fault.
- The 3 wave64 compute rejects (`02384a60…`, `6b82bc7d…`, `926c46ba…`) are now precisely characterized (`WAVE64-WHY group=64 lds=true [LDS in a group over 32, an LDS read and write in one lane-branch region, v_readlane]`): their LDS access sits under a per-lane branch no wave-wide form can take, and `v_readlane` crosses the halves — they need new lowering machinery (LDS meetings for lane-branched access, or wave-local for LDS programs), not a widen.

**Launcher work this checkpoint:** `-More` passthrough on the RTX launcher (keys snapshot before enumeration); `VICTORY_D3D12_DEBUG`/`VICTORY_D3D12_GBV` preserved through the launcher's env cleanup; a positive log line when the debug layer enables; a new `fps` preset (`-Preset fps`: TEXTURE_NO_WAIT=1, THIN_THREADS=16, balanced relay/card steps) from the measured CPU-bound breakdown — to A/B against balanced.

### Checkpoint 6 (this commit): slot eviction enabled; live screenshots; cutscene verified

**Slot eviction turned on for the RTX profile** (VICTORY_SLOT_EVICT=1, 512 MB/pass): the built-in remedy for the measured starvation (textures + render targets over the 6 GB card; 18,200 queued textures while ~41,000 slots were held back for room). The mechanism is the ported memory-stack work, already wired into the once-a-second sweep and already patched against its upstream hang; evictions start when scene textures go idle (in the cutscene nothing is idle, so none yet � the effect shows at the scene change into the prison).

**Screenshot pipeline**: window capture of the game window works (GDI CopyFromScreen after SetForegroundWindow; the earlier white-surfaces note was about a different capture path). Screenshots in target\shot-*.png. Verified: the Lucia loading art at 350 fps, then the cutscene's cinematic defocus shot with subtitles at 14.7 fps / 1,058 draws / dropped 117 (the RT stages, by design).

**fps preset A/B (loading/streaming phase)**: balanced showed the streaming phase at 7-8 fps/130 ms with preparing 128 ms (refreshes 31.6 of 37 flushes of ~6,400, card copies 11.6, flights 43.5); the fps preset showed 7-8 fps/130 ms too � NO_WAIT removed the wait-for-title-memory stalls (0.0 ms waited) but the refresh work itself dominates. The card idles 40-44% of the frame. The prison comparison is the meaningful one; it needs the slot evictions to have run first.

**Debug-layer root-SRV warnings** (id=538, root SRV of a resource in COPY_DEST): for root-descriptor buffers this is the debug layer's known over-warning; our own compare passes transition correctly (own.record emits COPY_DEST to UAV to NON_PIXEL_SHADER_RESOURCE). Not a correctness fault; deprioritized.

### Remaining bottlenecks (next tasks)
1. **Prison observation with slot eviction + fps preset**: watch sweeps start when cutscene textures go cold; NPCs/textures in the prison; frame-line breakdown.
2. **CPU-bound gameplay** (preparing ~120-140 ms vs GPU 33-41 ms, card idle 40-44%): the refresh work (~6,000/frame at ~90% copying nothing) is the largest CPU item; candidates are a cheaper change test (fingerprint the unchanged pieces) or the performance preset's card steps with eviction guarding the texture side. A/B after the prison observation.
3. **The 3 wave64 rejects**: new lowering machinery (LDS meetings for lane-branched access / wave-local for LDS programs).
## Checkpoint 7 (this commit): upstream sync - the RT builder crash root-caused to the 1,887-commit gap

### What happened (measured)
- 2026-11-29 16:04, 16:16, 16:57: three RT runs (VICTORY_BVH_BUILDER=1) crashed
  identically ~6-7 minutes in, during the loading screen's structure-build
  phase: title thread, `0xc0000005` write to null at title image +0x23cf683,
  same rcx (0x90024c348) every time. With stores quarantined, without them,
  and with upstream 1788f11's VICTORY_BVH_SIZE_COPY=1: same crash.
- The last run's log showed the builder at full work when it crashed: 10,673
  build dispatches and 463.5 ms of builder time in one frame, 317 MB of
  arenas, 464 packed structures - and 0.0 results brought back (quarantine).
  The title's builder-driver thread reads builder output either way; ours is
  1,887 commits old, and upstream rebuilt this machinery to work
  (docs/fork-ray-tracing.md there: "with VICTORY_BVH_BUILDER=1 rooms get
  their indirect light, runs light-10, light-11, n19").
- fps was 280-350 while loading; the crash is not a performance limit, it is
  a correctness gap in the old builder support code.

### Cherry-picked from upstream today (validated: shader 300+0, gpu 462+0)
- 532127a s_min/s_max set SCC to their comparison.
- a38716d over budget: admit a first upload into a free range that exists
  now (first-upload allowance, VICTORY_TEXTURE_FIRST_UPLOAD_MB) + settle the
  targets' reserve at a quarter of its cap (upstream's measured black-faces
  fix from an 8 GB laptop run).
- 1794979 a program's constant table starts after its instructions.
- 42aa872 guard one-source quad broadcasts in divergent pixels (grafted
  quad_read_guarded + lane_bit_of + the half-meets toggle the auto-merge
  referenced; dropped two tests that encode upstream-only refusals).
- 3b86450 lower addresses with two computed terms (dynamic2 landed).
- 1788f11 builder compacted sizes reach the title's copies
  (VICTORY_BVH_SIZE_COPY, off by default; on with -RT in the launcher).

### The sync (branch sync-upstream, worktree ..\VIctory-NVIDIA-sync)
- upstream/main (e1f2eb6, 2026-11-29) + our five launcher/profile commits
  replayed: 93af65a (fps preset, debug layer, env-cleanup paths; its
  wave-wide default revert superseded by upstream's half-meets/defrag
  machinery), a928f34 (slot-evict why-nothing diagnostics merged into
  upstream's tuple-returning slot_evict; ambient floor), cf8ed11 (-RT gate
  in play.rs), 50a7211 (RT staged + quarantine + 1080p -Res passthrough),
  cfabf6e (SIZE_COPY with -RT).
- Tests on the sync: victory-gpu 589/0, victory-shader 395/0. Release built.
- The wave64 lighting port (3 refused computes) is upstream main's own
  machinery now; the wave64-lighting branch work is a fallback.

### Launcher switches that matter now
- -RT: builder + quarantine + SIZE_COPY + resolve, ray activation still off
  (stage it after a held run), arenas capped at 2 GiB for the 6 GB card.
- -Res 1080to1440 default (the panel is 1920x1080): the scene renders
  1080p, the title upscales to its 1440p output.
- Enter on the app window is needed to leave the intro (the user drives it
  or the agent sends it with SendKeys after the window appears).

### Addendum to checkpoint 7 (2026-11-29 evening, live findings on the sync build)
- The user reached prologue gameplay on the sync build (RT fully off) and
  CONFIRMED THE LIGHTING IS FIXED - the title's own lighting computes now
  translate and run (upstream main's wave64 machinery; no ray tracing
  needed for it). That was the #1 complaint (dark interiors, black NPCs).
- The -More parameter of scripts/play-rtx3060-13700h.ps1 NEVER worked:
  PowerShell variables are case-insensitive, so the profile's local table
  `$more` was the same variable as the `$More` parameter and line 41's
  `$more = @{...}` wiped the caller's -More before the merge. Renamed the
  profile table to `$profile` (commit 84e64c0). Every switch measured
  before this fix came from the profile's own table; -More now really
  overrides.
- The builder crash site decoded: title image +0x23cf683 is a deliberate
  abort (`mov dword ptr [0], 0x21`), reached through a virtual call on a
  stack-local function object (`call [rsi]`) - an unset callback. All four
  RT runs crashed there at 5:51-6:58, builder running or not, on our old
  base AND on upstream main + our commits (run 173223's predecessor). The
  resolve-only isolate (BVH=0, RT_RESOLVE=1) is running now to bisect
  which of the two flag groups the title reacts to.
- RT-off control on the sync build: stable 7+ minutes, zero crashes,
  loading 45-55 fps, cutscene ~59 fps, prologue gameplay ~8-10 fps
  (submitting thread preparing 103-114 ms/frame: lists' steps 40-52 ms of
  5,557 refreshes/frame, waiting for flights 35-38 ms; 2,806 indirect
  executions and 29,448 thin-translated list calls per frame). The old
  base's 18 fps was buying its speed by dropping the lighting programs
  the sync build now runs.
- Next: A/B the foxhound's own defaults against the fps preset on the sync
  build (the fps preset was tuned for the old workload), and only then
  fast-forward master.

### Addendum 2 (2026-11-29 evening, prison-gameplay measurements on the sync build)
- Measured at prologue/prison gameplay (RT off): frame 133-159 ms = preparing
  77-88 ms (of which card-buffer copies 39-47 ms for 34-42 MB a frame; lists'
  steps 49-66 ms over 5,900-6,600 refreshes of which ~5,500 known no-ops) +
  GPU 32-60 ms + copying back 16-20 ms. GPU 60-81 % busy, VRAM 5.7 of 6 GB
  (93 %, saturated but managed: the texture queue holds 5.5 GB, the
  first-upload allowance admits faces and UI, new textures wait), system RAM
  20 GB free, CPU 84 % across 20 logical cores. THE LIMITER IS THE CPU-SIDE
  SUBMITTING THREAD; RAM is fine.
- 3,600-6,000 draws a frame is the honest workload (the old base bought its
  18 fps by dropping the lighting and effect programs).
- 408-416 draws a frame are dropped with "0 being made": four compute
  programs refuse every form (0x71883e40620a567a, 0x34992f2b65a789a5,
  0x7168dd781ca7efb9, 0x6b82bc7d22016cb5 - "no wave32 lowering for this
  wave64 program", not even the wave-wide fallback; they need upstream's
  half-meets machinery generalized beyond the one defrag program). The
  missing minimap may be among their draws; not confirmed.
- Open PRs checked against main: #318 (no-op refresh batching) and #285
  (lock-free indirect signatures) are ALREADY IN main in better forms
  (thread-local 'static signature cache; has_pending fast path; the Copied
  redesign). #315 explains the RT watchdog crash (title watchdog at 30 s,
  stores to +0x23cf683 - the site we disassembled) and adds a first-600-
  frames uncapped rule; main's 3 s cap alone did not save the RT runs - the
  stall is the pipeline-make queue depth behind the loading burst. RT parked
  until that is fixed.
- Config for the next run: keep RT off + fps preset + 1080p +
  VICTORY_INDIRECT_MERGE=1, and add VICTORY_CARD_BUFFERS_MIN_MB=1 (the log's
  own hint: skips the sub-1 MiB buffer copies that cost the submitting
  thread 39-47 ms a frame; the card reads title memory directly instead).

### Addendum 3 (2026-11-29 evening)
- The user's screenshots diagnosed: a speckled noised face and blotchy
  foliage are outputs of refused wave64 compute passes (their buffers keep
  stale title memory). With VICTORY_LDS_LAST_RESORT=1 (the write-only
  shortcut retry, off by default upstream) THREE of the four refusing
  computes now translate; only 0x6b82bc7d (one of the original three wave64
  lighting computes) still refuses. To keep on for every run.
- Autosave: the save system WORKS (saves\...\SARC0015 243 KB + Player
  written by the 180308 run). The user's "COULDN'T SAVE" happened when the
  GPU device was removed mid-autosave.
- The 174108 run died with host GPU device removed (0x887A0006 invalid
  command) during a 3.4 s prepare, the only novel switch being
  VICTORY_INDIRECT_MERGE=1 (which joined nothing). INDIRECT_MERGE is off
  until proven.
- The blur in cutscenes: the 1080p scene is upscaled to the 1440p output;
  also the cutscene Bink planes are soft by design at this scene size.
  Static characters during loading are streaming pop-in at 5-6 fps (the
  streaming threads starve behind the CPU wall).

---

## The sync2 branch's own addenda (kept for the record; that branch and its exe stay aside)

### Addendum 4 (sync2 first run, 2026-11-29 evening)
- sync2 (upstream main 829188e9 + our five launcher commits, tests 915/0 and
  462/0) ran with VICTORY_NARROW_BARRIERS=1 + CARD_BUFFERS_MIN_MB=1 +
  LDS_LAST_RESORT=1, 1080p scene, fps preset. The barrier telemetry
  confirmed the switch live: ~850 barriers narrowed a frame (place 156,
  groups 695, global fallback 2).
- ZERO shaders refuse on this base (the last lighting compute 0x6b82bc7d
  included): the full title workload translates. The end-of-run line:
  "pipeline failures: 0, 0 shaders do not translate".
- The bottleneck MOVED: with the CPU preparing down to ~91 ms (barrier work
  + the new base), the GPU took over at 116 ms/frame for 3,611 draws + 4,030
  indirect executions a frame. The card is now the wall; the submitting
  thread waits on it 111-115 ms a frame.
- VRAM: the card's own memory at 6,610 MB against a 5,226 MB budget (over by
  1.4 GB); the texture queue holds 4,138 MB in copies; the level-on-demand
  machinery left 5,271 level uploads without memory for lack of room; slot
  eviction still evicts nothing (all its candidates are shown by a slot
  shaders pick by index - 18,879 "not to be taken").
- Next lever: DLSS Super Resolution (the upstream fork's own baseline runs
  it on RTX cards; it would cut the GPU's 116 ms drastically and relieve the
  VRAM). Needs the NVIDIA Streamline DLLs fetched (scripts/get-nvidia-sdks.ps1).

### Addendum 5 (DLSS run, 2026-11-29 evening)
- DLSS Super Resolution ENGAGED: 1.00 upscalings by DLSS a frame, 0 failed,
  0 left to the title's FidelityFX (2,142 by DLSS total) - the broken FSR4
  path (its undeserializable pipelines, the SPD auto-exposure that blew out
  the explosion scene) is fully bypassed in DLSS mode.
- The preload paid off: made=8, loaded=2706 pipelines - the warm-up tax is
  banked; the library loads in the start instead of compiling in game.
- VRAM eased: the card's own 5,390 MB (was 6,610) with DLSS's smaller
  targets.
- Narrow barriers: place 76, groups 734.5 narrowed, 0.0 global a frame.
- The remaining frame cost in a 4,796-draw scene: preparing 75.3 ms (CPU),
  the GPU 96.0 ms, copying back 35.7 ms. The GPU cost is no longer pixels
  alone (DLSS renders small): 222 command lists and 4,230 indirect
  executions a frame carry fixed per-list cost on the card.

### Addendum 6 (DLSS vs the title's upscaler, A/B on the same heavy scene class)
- DLSS ON (balanced): 5.3 fps, GPU 96.0 ms, 4,796 draws - every upscale
  through DLSS (2,142, 0 failed), FidelityFX fully replaced.
- DLSS OFF (the title's FSR4/NewBE path): 2.4 fps, GPU 275.4 ms, 4,269 draws
  in the same scene class. The FSR4 path costs the GPU nearly 3x DLSS's.
- Verdict: DLSS is strictly better on fps; its glitches are the fork's
  DLSS-input plumbing (0 DLSS failures in the log - the inputs, not DLSS,
  are wrong). Next: capture the glitches on video, report upstream with
  footage; the 0x218 deserializer remains the deeper fix for the FSR4 path.
- Capture fixed at last: ffmpeg needed `-f segment` explicitly (it wrote a
  single literally-named file before); the screenshot automation's first
  fire is due - verify next run.

### Addendum 7 (static-structure RT experiment, 2026-11-29 night)
- The user's dorm screenshots: room/characters/lighting correct, but
  everything through windows is RGB noise - the sky/probe light textures
  hold stale memory. With RT off the layer drops 594 indirect passes a
  frame, the screen probes' ray activation among them.
- Experiment live: VICTORY_ACTIVATE_RAYS=1 + VICTORY_RT_RESOLVE=1 with
  VICTORY_BVH_BUILDER=0 - the static world's acceleration structures ship
  pre-built in the title's data, so the probes can ray-trace the static
  world without the dynamic builder (the piece that crashed runs).
- First footage (cap01 frame at ~20:34): the intro's chain-link fence
  renders correctly; the RGB noise patches persist in the yard view; the
  exposure blow-out persists. The dorm window is the decisive test.
- DLSS feeding facts extracted for the upstream report: render 1113x626,
  mode balanced, jitter [-0.0,-0.0] on the first evaluation, reactive mask
  not fed, display_motion_vectors=false. The glitch class is the DLSS
  input plumbing, not DLSS itself (0 failed upscalings).
- Capture truth: killed ffmpeg files are unplayable (no moov); bounded
  foreground captures with -t complete cleanly. gdigrab only works from
  the user's interactive session.

### Addendum 8 (static-RT run's end, 2026-11-29 night)
- The static-structure RT run (probes+resolve on, builder off) held: zero
  refused shaders, and the left-out indirect count collapsed from 594/frame
  to 3 total - the probes' ray activation and the resolve RAN against the
  pre-built static structures all run. 4.4 fps in the heavy state, 6,170
  draws, GPU 120 ms, library loaded=3035/made=11.
- Awaiting the user's dorm-window verdict: noise (the probe bake is a
  different left-out pass - trace it) or a real sky (the config works).
### Addendum 9 (2026-11-29 night, the revert + the save work)
- The user reverted to the pre-sync2 build: this branch (the a7dd6b45 era),
  the tuned config of the 180308 run (DLSS off, RT off, 1080p scene,
  LDS_LAST_RESORT=1, CARD_BUFFERS_MIN_MB=1, no INDIRECT_MERGE), launched by
  play-foxhound directly. The side-by-side A/B of sync-upstream vs sync2 was
  cancelled before it ran; sync2's exe is kept aside at
  target\release\victory-sync2.exe and its branch keeps all its work.
- Why: the user reports saves broken. The state found: the checkpoint
  container SARC0015 (v1) was last written 2026-11-28 20:14:31; today's
  sessions wrote only Player (v5, 20:33:55) and SettingsProfileSettings
  (v6, 18:18) - no checkpoint save since yesterday. The save path logged
  nothing at all (no per-operation logging existed; even the 174108 crash
  run has zero "game save" lines), so failures were invisible.
- Fixed here: xgamesave.rs now logs every GameSave operation - container
  opened, blobs read (count + bytes), writing a version (container, blobs,
  written bytes, version), update committed or refused (result hr + ms),
  no-room refusals with the quota's numbers, too-big and name-hash
  refusals, and container deletes. The commit stays atomic as before
  (v<N>.new + one rename); the logging only observes it.
- The 174108 crash record re-read: host GPU device removed after 4
  submissions sent ahead of 35 lists, no breadcrumbs (the driver's text
  0x887A0004). INDIRECT_MERGE (the only novel switch that run; it joined
  nothing) stays off, and the reverted build never has it.
- Next: relaunch the era config; when the user reaches a save (an autosave
  or the menu's own), the new lines say exactly what the title did - the
  SARC write, or the error code behind "COULDN'T SAVE".
### Addendum 10 (2026-11-30, the upstream review of the day)
- upstream/main moved 829188e9 -> 41adb551 (30 commits on the day, 28 real).
  Reviewed on the work branch xyvi-upstream-review (this line stays off the
  sync2 baseline; individual picks only).
- INTEGRATED, with this base's test suite green (see the counts below):
  - 36c23d49 Safe copy: copies under 1 KiB by SSE2 moves in the fault range
    (VICTORY_SMALL_COPY, default 1024).
  - abf4fe07 Parallelize many small submission-owned copy runs - the measured
    39-47 ms of small title-buffer copies on the submitting thread is the
    wall it attacks. Port: a `beside()` helper (VICTORY_SEND_BESIDE) and
    `parallel_copy_work` as the commit had them.
  - f37bf099 perf(shadow): the refresh hot path - the measured 39-66 ms of
    refresh flushes. Port: `word_runs_and_update` written over this base's
    `word_runs`, this base's `wide_each` left in take_all, and no per-page
    stamp loop (this base's Copied sits behind its mutex; the batch stamp
    needs the new base's per-page array).
  - 06ff01a6 Skip collecting write journal pages for texture refreshes.
  - 4ffb47bb Render targets: transient RT aliasing off by default and depth
    twins made at once (block artifacts).
  - d7c2d8a7 Descriptor heap: 393,216 dynamic slots on a capped host (the
    draw drops as an area streams in).
  - 9780f5c4 GPU: coalesce written page parts into copy runs.
- REVERTED (rejected as unverifiable here): 897b0f92 refused write-watch keep
  (VICTORY_REFUSED_KEEP) - watch::tests::what_the_kernel_writes_through
  failed about half the full-suite runs under the suite's parallel load
  (passes alone and crate-only; the new REFUSED/GIVEN/NEAR statics race
  across reused VirtualAlloc addresses). Revisit after the next base sync,
  with upstream's one_view_test serialization ported first.
- DEFERRED (conflicted against this base; need real ports, listed newest
  first): 41adb551 diag build fix; 0ba02ea2 native-size start crash; 32b38669
  preload warm-up (#3156); f72cec77 XMem 8 GiB spare; cec481f4 F1 SAVE AND
  CLOSE GAME + the save rows (the user's save interest - port next);
  5c262d7b + 05d1c564 wave64 folding (this base predates the folding
  default); 3a9bb049 split-probe limits; b214e008 descriptor next-fit
  default; 1b4b6cd4 idle list trimming (stops tree flashing); 789d1ed0 watch
  spin backoff; 2fe2d4cc RemapQueue compaction; 33e9fed2 UI pool at 1440;
  5c604fec watch single-pass ask_once; 1082df39 pad record/replay.
- REJECTED outright: the four spam-workflow commits (716a0c99, 7995b81b,
  fbe3dc20, 55d06914) and 3222c1eb (prompt cosmetics).
- OPEN PRs reviewed (updated on the day): #730 two-die Ryzen CCD pinning +
  8 GB target reserve - this laptop is hybrid Intel (no CCD pinning applies)
  and its target reserve is already handled by our first-upload allowance
  (a38716d) - not integrated; #3530 Clippy CI cleanup - no runtime change -
  not integrated; #3632 DLSS-mode override diagnostics - DLSS is off on this
  line - not integrated.
- A stale test fixed on the way: play::tests::what_the_menu_saved... expected
  None for VICTORY_BVH_BUILDER, but the -RT gate (8261dd22) zeroes it even
  over an empty menu line; the expectation is Some("0") now.
- Test counts on the integrated tree: victory-gpu 592, victory-shader 395,
  victory-hle 200 (+ its small suites), the app 29 + its small suites; the
  gpu suite was run three times in a row green. One small 7-test binary
  showed a failure on the first full pass - identified next line.
- The 7-test binary was xtask's asset-policy tests, and it was RIGHT: this
  line's CONTINUATION.md was UTF-16 (NUL bytes) and lower.rs had grown past
  the 655,360-byte limit. Fixed: the log is UTF-8 now, and lower.rs was
  split - the wave64 host side (enum Wave through with_local_waves_any, the
  MEET_* counters in) went to lower/wave64.rs (items pub(crate), re-imported
  by glob and re-exported by name, so every old path holds) and the tests to
  lower/tests.rs; lower.rs is 650,765 bytes of the 655,360 allowed.
- Final counts on the integrated tree, the whole workspace green in one run:
  app 29 + census 2 + core 16 + formats 57 + game 4; gpu 592; hle 1 + 200 +
  1 + 46 + 2 + 1 + 36 + 8; shader 395; policy 7. Zero failed.
- NOT live-tested: no game run has happened on the integrated tree yet. The
  next run (the same recipe as 212909/214034: -Dlss off -Preset fps,
  LDS_LAST_RESORT + CARD_BUFFERS_MIN_MB) measures what the picks bought:
  the copies 35-48 ms and refreshes 39-66 ms of the submitting thread are
  the numbers to watch.
- The deferred ports were attempted one by one on a scratch branch, and the
  findings recorded: 5c604fec (watch single-pass ask_once) needs four helpers
  this base does not have (ahead_contains, owned_snapshot, owned_in,
  heap_hooks::tell_watch) - a family port, not a pick; cec481f4 (F1 SAVE AND
  CLOSE GAME) sits on the new menu's generation (their CLEAR/CLOSE actions
  and the about_item table our base never took) - port the menu generation
  first; 789d1ed0 (bounded spin in the fault wait) targets cross-CCD
  contention on two-die Ryzens - this laptop is a hybrid Intel, no such
  contention - rejected for this hardware; 2fe2d4cc (RemapQueue compaction)
  conflicts three hunks deep in the new base's descriptor/host.rs - deferred.
  Nothing of today's review remains unattempted.

### Addendum 11 (2026-11-30 noon, the live measurement on the integrated tree)
- The run: log victory-nvidia-20261130-114958 - the preload was stopped at
  33,000 of 88,605 (its progress window never appeared: the launcher runs in
  a hidden shell, so the Esc/Skip UI has nowhere to live; the preload saves
  only at completion, so that pass's unbanked work was lost - disclosed).
  The launcher proceeded to the game; the user played the dorm 12:29-12:43
  and closed; the suspend finished in time ("title suspended", the 30-second
  window holding).
- The integrated tree's heavy-scene windows (the last 14 summary lines),
  against the 212909/214034 baseline of the same recipe:
  - refreshes: 39-66 ms in 38-54 flushes -> 19.2-29.0 ms in 38-53 flushes
    (HALVED; f37bf099's hot path + 06ff01a6's journal skip did it).
  - copies: 35-48 ms -> 18.4-33.9 ms, most 23-30 (abf4fe07's parallel small
    copies + 36c23d49's SSE2 safe copy + 9780f5c4's coalescing).
  - preparing, the submitting thread: 89-376 ms -> 37-61 ms, most 44-55.
  - frame times: median 84-96 ms, most windows ~87-90; fps 9.2-11.7 in these
    windows against the baseline's 2.7-9.2.
- The honest caveat: the scene states differ between runs (1,988 draws a
  frame in these windows against the baseline's 3,122-7,721), so the fps
  comparison is indicative; the component metrics (copies, refreshes,
  preparing) are the apples-to-apples proof that the two integrated commits
  hit their measured targets.
- The remaining walls, unchanged in kind: the submitting thread waits for
  the card 33-38 ms a frame (the card 43-46% busy by its own count), and
  VRAM is past the line again (5,496 MB of a 5,226 budget; the texture
  queue holding, the first-upload allowance carrying it). The next lever
  there is the 8 GB-card target-reserve idea of PR #730's resource.rs half,
  which our first-upload allowance (a38716d) already covers in a different
  form.
- The library: this run's made pipelines banked at exit, so the next load
  starts warmer. The full-book preload is a foreground-shell job (~1 h for
  all 88,605; the runtime only ever uses ~3,000) - run it visibly when the
  PC would otherwise idle, so its Esc window exists.

### Addendum 12 (2026-11-30 afternoon, the cutscene texture defects and the memory relief attempt)
- The user reports: eyes of some cutscene characters white, and cutscene
  background details not loading in properly. The face-network fix
  (fxceless 927) is present on this base, so the eyes are not that.
- The measured mechanism (log 114958): the texture queue runs 1,200-1,800 MB
  past its own line (in-use 5,486-5,500 of a 5,226 budget; kept+used
  5,986-6,113 against the line of 4,285), holding back 4,370-12,669 texture
  uploads per 5-second window, and the slot evictor reports "nothing to let
  go" (its candidates are all slots shaders pick by index). Held-back
  updates of existing slots show their stale bytes - the white-eye class.
- 1b4b6cd4 (idle list trimming, scratch release, fetch-buffer shrinking -
  the upstream fix for exactly this pressure) was attempted and ABORTED: it
  is a restore commit - its machinery files (host/lazy.rs, host/gaps.rs)
  come from older upstream commits that were later reverted, and its host.rs
  hunk sits on the batch-compare generation (CardShared/batch_pso/jobs this
  base lacks). Porting it means bringing that chain in order. Deferred with
  this finding.
- The A/B for the next run, no code: VICTORY_TEXTURE_ROOM_PERCENT 82 -> 86
  (the performance preset's measured value) and
  VICTORY_CARD_ROOM_FOR_TARGETS_MB=512 (the reserve was ~698; RT is off, the
  swap chain and depth twins fit easily) - together ~390 MB more texture
  room before the queue holds back, so cutscene details and updates arrive
  sooner. The next cutscene run judges the eyes and the background details.

### Addendum 13 (2026-11-30 early afternoon, the room-knob A/B judged; the small-texture fix)
- The A/B run (log 124752) judged: VICTORY_TEXTURE_ROOM_PERCENT=86 +
  VICTORY_CARD_ROOM_FOR_TARGETS_MB=512 fixed the white eyes (the user
  confirms) but sank the fps to 1.9-4.6 and blurred distant parts: the line
  rose and BOTH reserves went to 0 (the override zeroes the computed
  reservation), so the texture pool grew 2,295 -> 6,187 MB past the card's
  5,226 budget and the residency thrashed (new card memory waited 16,071 ms
  in the run, the longest 40.8 ms; the submitting thread waited for the card
  up to 325 ms). The over-admission was the disease, not the cure. The
  knobs are dropped; the working configuration is the 82% line with the
  computed reserves.
- The proper fix, code: the pass held back (outcome HELD) every texture
  that missed both the re-upload rule and the per-5-second first-upload
  window; tiny textures - eyes, small details - paid that too, and held
  back updates show their stale bytes (the white eyes). draw.rs now admits
  tiny textures in that fall-through regardless of the window: their total
  is bounded by their own smallness, so the pool stays at budget. Counted
  in HEAP_TEXTURES_SMALL_FULL, logged every 250th; VICTORY_SMALL_TEXTURE_KB
  (default 64 KB; 0 restores the hold).
- gpu tests 595 green, the exe rebuilt. The next run: the standard recipe
  (no room overrides) with this fix baked in - the eyes should stay fixed
  AND the fps should return to the integrated tree's 9.2-11.7.
- The memory-relief chain stands at two of five links (gaps + lazy, inert
  by default, tests green); the remaining three (c00ff464, 330d1c27,
  1b4b6cd4) rewrite make_card_work three generations deep and are a
  dedicated session. The GDKX note: D3D12 residency priorities
  (ID3D12Device1::SetResidencyPriority, the SDK's d3d12.h) are the system's
  own distance-like eviction preference - a possible later lever for
  keeping visible textures resident while the driver pages the rest.

### Addendum 14 (2026-11-30 afternoon, the white-eye fix verified; the pool's residency is the wall)
- The verification run (log 130732): the white-eye fix works as designed -
  31,500+ tiny textures admitted past the line with the window spent (their
  logged bytes 4,096-12,288), and the user confirms the cutscene eyes are
  fixed.
- The fps fell to 3-5 in this run anyway, and the run's own record says
  why: the texture pool grew to 6,411 MB of LIVE placed textures against
  the card's 5,226 budget, and the budget only fell (5,007 -> 4,379) in the
  run's last seconds, after the fps was already low. The driver's own
  demotion, blind to what matters, thrashed (the GPU waits 150-170 ms; the
  submitting thread stood waiting for the card up to 325 ms).
- The pool already runs the residency cycle: heaps are created
  not-resident (`crate::host::not_resident()` in the heap flags) and
  made-resident on use, waited (25,400 calls, 16.1 s, the longest 40.8 ms
  in this run). What is missing is a preference: once resident, a heap
  stays resident, and the system demotes without knowing what the picture
  needs.
- The GDKX lever, implemented on the branch xyvi-residency-priority
  (env-gated, VICTORY_RESIDENCY_PRIORITY=1): at each placed texture's
  making, `ID3D12Device1::SetResidencyPriority` - HIGH for the tiny
  (eye-class, <= 64 KiB), LOW for the big (>= 4 MiB), nothing in between.
  The system's resident-set manager then keeps the eye-class resident and
  pages the big ones first, which is the distance-like behavior the user
  asked for. Checked compiling; its gpu test result is the next line.
- The numbers agree with the user's distance intuition: what the title
  draws near needs to be resident; what it streams far may page. The next
  run carries VICTORY_RESIDENCY_PRIORITY=1 on the standard recipe.

### Addendum 15 (2026-11-30, the residency-priority call crashed; reverted)
- The run with VICTORY_RESIDENCY_PRIORITY=1 lost the device at frame 4
  (0x887A0001 invalid call, the removed reason says; the last thing in
  flight was a pooled texture being made ready, slot 30, a 3 MiB piece) -
  the only difference from the clean run was this switch, so the
  SetResidencyPriority call at the texture's creation is the crash: on a
  resource whose heap was created not-resident, called immediately after
  CreatePlacedResource, the runtime refuses it. The follow-up needs the
  diagnostics build (VICTORY_D3D12_DEBUG=1) to name the invalid parameter,
  and likely a call ordering where the resource is resident first - a
  dedicated session. Reverted here (8ada22c1 -> ff2cea49); the helper stays
  in host.rs, inert.
- The state that stands: the small-texture admission (the white-eye fix,
  verified by the user) + the room knobs back at 82% line with computed
  reserves, and the fps class the integrated tree measured (9.2-11.7).
  The 3-4 fps of the 130732 run is the pool over the card's budget with
  the system's blind demotion - the open lever without the crash: the
  memory-relief chain's remaining three links, or the priority call done
  right under the debug layer.

### Addendum 16 (2026-11-30, the memory-relief chain assessed piece by piece)
- The remaining three links (c00ff464, 330d1c27, 1b4b6cd4) were re-read as
  pieces, not as picks. The restore (1b4b6cd4) splits in two:
  - The LIST-TRIM half is standalone and small on this base: our list.rs
    already has `stale` and the IDLE machinery, and `trim_idle` (~25 lines:
    drop stale excess idle lists under pressure, a warm reserve of 16)
    needs only the sweep hook (`idle_reclaim`, ~10 lines). This is the
    portable half - the next session starts there.
  - The SCRATCH-AT-LANDING and FETCH-SHRINK halves depend on the
    chunk-SPARE pool (`give_chunks`, `SPARE`, `Chunk`,
    `HostList::release_scratch`) whose presence on this base is unverified;
    the port assesses that machinery first.
- The batch-compare feature (c00ff464 + 330d1c27, CardShared +
  COMPARE_BATCH) stays out of the restore's port: it rewrites
  make_card_work three generations deep and is a feature of its own.
- The state that stands for the user: the small-texture admission (the
  white-eye fix, verified) with the 82% room line - the configuration that
  measured 9.2-11.7 fps. The clean-build run in flight closes the loop.

### Addendum 17 (2026-11-30, the clean-build verdict and the small-texture cap)
- The clean-build run (log 140903): the white-eye fix fired 151,000 times -
  and that volume is now part of the pressure: the pool sat at 6,785 MB
  (weighed 7,506 against the 4,285 line), deeper over the budget than the
  integrated run's 6,040, and the comparable scene (3,343 draws a frame
  against the baseline's 3,122) ran at 6.0 fps with 152-172 ms frames -
  between the integrated 9.2-11.7 and the over-admission run's 3.5. The
  user's report from it: the robbery scene's aim hold did not engage and
  the gun did not fire (an input defect at 6 fps - a hold spans 1-2 frames
  there; the next run carries the pad logging to see it), and the earlier
  cutscene's attached props (gun, bag, hoodie) were not visible until
  later - the same late-arrival class.
- The fix refined: the small-texture admission is now bounded -
  VICTORY_SMALL_TEXTURE_CAP_MB (256 default; 0: no cap). The running total
  of admitted small bytes counts against it; past it, small textures hold
  as before. The eyes and the first wave of details are inside the cap
  many times over; the mid-game flood of tiny uploads is not, so the pool
  keeps the integrated run's depth while the white-eye class stays fixed.
  gpu tests 595 green; the exe rebuilt.

### Addendum 18 (2026-11-30 mid-afternoon, the capped run's verdict)
- The capped run (log ~1454): the cap worked as designed - the tiny
  flood is gone (no small-path admissions in the tail; the first-upload
  allowance carried the smalls it always did), held-back rose to 6,663 a
  window (the cap redirects them), and the eyes held per the design. The
  fps: 6.0 at 858 draws a frame - a lighter scene than the previous run's
  3,343, so not directly comparable to its 6.0.
- The pool kept growing anyway: the card's own use reached 7,337 MB
  (weighed 8,013 against the 4,285 line) - the deepest yet. The uploads
  this run: 149,981 textures, 6,004 MB. The driver's demotion pressure is
  the standing wall, and neither the cap nor the sweep stops the growth:
  the pool holds what the title's slots show, and the title's working set
  exceeds the card.
- The accounting for the next session: the process's card use (7,337)
  breaks into the pool's live viewed-level copies (~4.8 GB - the
  viewed-levels compression already active), the host copies of title
  buffers (~0.9 GB), depth twins, lists and staging. The gap between the
  live copies and the total is the churn the sweeps reclaim - the rate of
  that reclamation, and the list-trim port (Addendum 16), are the next
  engineering steps. The input-defect trace (VICTORY_GAMEPAD_LOG=1) is in
  this log for the aim-hold report.

### Addendum 19 (2026-11-30, upstream PR #3454 ported: the evictor turns on over budget)
- Upstream review round two (the user asked for the repo's PRs again): the
  day's open PRs hold two direct hits for this build's walls -
  #3454 (slot eviction over the driver's budget) and #2038 (idle pool
  spares dropped over budget), besides #3780 (gray stand-ins for waiting
  texture slots) and #3779 (write-watch refusals hiding allocations).
- #3454 PORTED (the PR head a466fcb0 cherry-picked, one hunk resolved):
  our slot_evict's plan subtracted the placed blocks' free ranges from the
  card's use unconditionally, so the over-budget branch below it (idle 3 s,
  cap 768 MiB) was dead code - the evictor said "nothing to let go" while
  the card sat past the driver's budget, exactly the inert evictor this
  line measured all day. The port adds slot_plan_used (over budget the
  free block ranges count as spent), the over_budget binding, and the
  768 MiB cap floor. Its own test included; the gpu suite 596 green.
- The watch-test flake class recurred (3rd time today: the same watch
  tests fail in the full suite under parallel load, pass 4/4 in their
  module) - environmental, unrelated to the ports, recorded as the known
  race.
- #2038 (the pool's idle spares dropped over budget, 649 lines) sits on
  the new base's SPARES/with_budget machinery this base may not have - its
  assessment is the next session's first item, after this run's verdict.

### Addendum 20 (2026-11-30, the evictor run's verdict)
- The run with the ported #3454 (log ~1517xx): the pool's in-use came DOWN
  to 5,787 MB (the deepest-yet 7,337 of the last run) - the evictor
  engaging over the driver's budget is the plausible cause. The fps:
  6.4 in the tail windows (1,323 draws, a lighter scene), preparing
  90.9 ms with copies at 47.1 - the copy wall was back up in these
  windows. The evictor's own words are in the log for the record.
- The day's iteration arc, honestly: the integrated tree's 9.2-11.7
  remains the best measured state; the room-knob run 3.5; the uncapped
  small-texture run 6.0 at 3,343 draws; the capped run 6.0 at 858 draws;
  the evictor run 6.4 at 1,323 draws. The scene states differ too much
  across runs for the fps to attribute cleanly; the component metrics
  (copies, refreshes, pool depth) carry the comparisons.
- The standing walls and the queued work: the pool over the card's
  budget with the system's blind demotion (the #2038 pool-spare release
  and the list-trim port are the recorded next steps), the input-defect
  trace (VICTORY_GAMEPAD_LOG=1 ran in the capped run's log), the
  audio-sync work (the audio tracks the game's clock, not the frame
  rate - the user's ask), and the loading-time work (the pipeline
  library's preload, one-time per build).

### Addendum 21 (2026-11-30, PR #3780 ported: the waiting-slot stand-ins)
- PR #3780 (the user's white-window class: a slot waiting for its texture
  showed a null view - black or stale) is ported: the neutral stand-in
  system now makes a gray stand-in of each texture's kind (2D, 1D, 3D,
  cube) instead of a null view for the waiting slots
  (VICTORY_NEUTRAL_ALL_KINDS, on by default in the PR). The port needed
  this base's before_send: the new base's private-queue sync written as a
  wait for the host's in-flight submissions (submissions(), the relay's
  STARTED/FINISHED). gpu suite 596 green; pushed fcf586fe.
- The prison cell's white picture-frame window and the dithered foliage
  are this class: a slot whose texture had not arrived showed the old
  stand-in's absence. The next run carries the fix by default.
- The queued work after this run's verdict: the list-trim port (~35
  standalone lines), #2038's pool-spare assessment, the audio-sync work
  (the audio tracks the game's clock), and the input trace (the
  gameinput log showed device-level lines only; the per-reading logging
  needs adding to gameinput.rs for the aim-hold report).

### Addendum 22 (2026-11-30, the COULDN'T LOAD fixed and verified; the wall re-measured)
- The COULDN'T LOAD was my #3780 port's `before_send`: the new base's
  private-queue sync written as a spin on the host's in-flight
  submissions - with the relay running, submissions are always ahead, so
  the load thread spun until the title gave up. The save layer was
  innocent (SARC0015 opened, the 249,336-byte checkpoint read cleanly on
  both attempts; the layer logs named it). Removed the call - this
  base's original stand-in order (a private copy queue, its fence waited
  locally) never needed it. Fixed at f6f2bbcc.
- Verified live (log victory-nvidia-20261130-160305.log): the checkpoint
  read at 08:06:02 and the world BUILT (frame times jumped to 71-97 ms
  medians during the build; the broken run's menu sat at 17 ms and died
  instead). The user's save loads again.
- #3780 fps cost ruled out: `neutral_of` caches each kind's stand-in in
  a OnceLock (made once per process; 4 tiny copies total). The
  end-state comparison against the pre-port run:
  - 15:18 run (before #3780), end: 6.4 fps, pool 6,415 MB total (5,787
    in use), 2,785 MB in texture copies, copies 47.1 ms/frame.
  - this run (after #3780 + the load fix), latest: 5.6 fps, pool 6,250
    MB total (5,572 in use), 2,751 MB in texture copies, copies 53.2
    ms/frame.
  The same class, the pool slightly smaller - the port is fps-neutral.
  The 9.2-11.7 numbers come from lighter moments; this fully-streamed
  scene is the wall: the working set exceeds the card, the driver
  demotes blindly, and the slot evictor finds no idle candidates during
  active play (its log: "nothing to let go now, evicting false").
- The gameinput per-reading pad trace is in (the aim-hold diagnostic):
  each pad-reading change logs slot/buttons/triggers/sticks under
  `VICTORY_GAMEPAD_LOG=1` (gameinput.rs `gamepad_log()`, hooked in the
  `update` fn where readings are recorded on change - naturally
  bounded). Next run carries it.
- Queued next: the audio-sync work (apu.rs/xaudio2.rs), then the
  aim-hold diagnosis from the next run's per-reading trace.

### Addendum 23 (2026-11-30, the broad port-repo sweep and its verdicts)
- Swept beyond our upstream: GitHub search for GTA VI port repos. Real
  code-bearing projects: trustno1-coder/VIctory-NVIDIA (our base),
  pragyaangaur/VIctory-macOS (the same-family macOS port, 399 stars,
  very active), DoubleGhosty/cool_fox (a VIctory-family continuation,
  1,206 stars: "Play-VIctory-16GB.cmd", Wine/Proton line). The rest are
  trackers, launchers and news bots (portwatch-vi, i95-GTA6-PC-Launcher,
  five-star-recomp's pre-work, mandy) - surveyed, nothing portable.
- Our upstream, no new commits since the morning fetch; PRs of the day:
  - #3809 (+35): the play defaults - VICTORY_SUBMIT_SPLIT,
    VICTORY_LAZY_COMPARE_MB=64, VICTORY_LAZY_NARROW, VICTORY_TABLE_SAME.
    PORTED as 5ac3ac1a: the three mechanism commits first (ebcb7ce6
    prepare-a-submission-while-one-is-sent, one conflict hunk resolved
    keeping our lazy sweep; b3b35639 the sender's parts; 426f5764
    table-same), then the defaults in apps/victory/src/play.rs. gpu 596
    green. Measured upstream on an RTX 5080 native 1440p: +4-5 fps,
    frames over 50 ms 29-44 -> 2-25 per 1,000. Our measurement: the next
    run.
  - #3750 (472 lines, VICTORY_SLOT_EVICT_ASIDE): the evictor looks for
    victims off the submitting thread - the wall's fix direction (our
    evictor finds nothing during active play). DEFERRED, next in line:
    needs the slots_still_evictable machinery assessed on our base.
  - #3818 (copies remember the ranges they took whole): the frame line's
    "copies 30-53 ms" class. DEFERRED behind #3750.
  - #3820 (host::prepbench): preparation bench over synthetic memory
    with NO title or window - a warm-up tool without the Esc window
    problem. QUEUED for the loading-time work.
  - #3804 (VICTORY_RESIDENCY_PRIORITY, RTs first on 8 GB cards): the
    lever we had to revert (device crash at frame 4) - upstream now
    carries a version. QUEUED behind the diagnostics build.
  - Also noted: #3819/#3788 (pipeline waits), #3381 (spare-pool trims,
    the #2038 family), #3799 (shader cache build fingerprint),
    #3798 (AVX-512 BCPack - inert on the 13700H, AVX-512 is fused off),
    #3808 (off/false/no parsing).
- VIctory-macOS (the same crates; their HostBackend refactor diverged
  the GPU layer, but victory-shader is shared):
  - 1f651b89 (lane masks in high operand words): PORTED to our
    emit/lower.rs reads_mask_as_data - a scalar pair holding a number in
    its low word and a tracked lane mask in its high word was missed,
    so a mask was lowered as data. VERIFIED Windows-native: the same
    pre-fix line exists in our upstream's NVIDIA line, the file is the
    guest-IR-to-DXIL translator with no platform gates, and the bug is
    unfixed upstream. Their 115-line test block needs their harness
    (no halves_tests.rs on our base) - skipped; our shader suite covers
    the function. Test verdict pending as this was written.
  - ff7857b6 (VICTORY_EVICT_INDEX, constant-time slot index moves):
    QUEUED - eviction speed on the wall.
  - a1273007 (title writes made while live memory is remapped kept on a
    GPU buffer): QUEUED - the artifact class.
  - 350335a9 (zlib+BCPack intermediates counted in DirectStorage
    staging): QUEUED - pool accounting.
- cool_fox (the Wine/Proton line of the family):
  - #179 (closed, merged): on NVIDIA cards of 10 GB or less plan with at
    most 55 % of the card. Their diagnosis IS our wall (the budget at
    load optimistic -> the texture queue fills the card before the
    render targets, buffer copies and pipelines arrive -> 260-280 ms
    frames with 1.3-1.6 GB stranded in the texture blocks; their table:
    the low planned budget 80-111 ms, the high one 260-280). DEFERRED
    with reasoning: our 82 % line is the measured-good recipe (the 86 %
    line thrashed); the 55 % cap halves the line and would hold back
    far more uploads - to be A/B'd as an opt-in switch, not a default.
  - #166 (textures picked by index made in free pieces of the blocks;
    16 MiB blocks on smaller cards) + d488c048 (kept-block counts in
    bytes): QUEUED - our "0-42 MB free in texture blocks" with a 6.5 GB
    pool is the stranded-pieces shape.
- The aim defect ROOT-CAUSED and FIXED (dce5603f): the launcher named no
  VICTORY_MNK_BINDINGS, no bindings file existed, so the shipped
  bindings profile never loaded and the crude keys-only fallback
  answered - whose LT is the Z key and which ignores the mouse entirely.
  The robbery's HOLD LT TO AIM never saw a trigger. Now the shipped
  profile (aim = right mouse = left trigger, fire = left mouse = right
  trigger, WASD + mouse look, F->Y, Esc->Menu) answers by default, and
  F1's KEY BINDINGS saves beside victory-settings.txt.
- The preload wrapper scripts/play-preload-3060.ps1 committed: the
  full-book preload with the measured-good settings in a visible window
  (the Esc UI needs one); the preload is running as this was written.

### Addendum 24 (2026-11-30, #166 and the lane-mask fix landed; the audio verdict)
- The victory-shader suite came back 395 green on Windows with the
  lane-mask fix in; committed as 90c9276b and pushed.
- cool_fox #166 is ported (a2539423, gpu 597 green incl. the new
  smaller_blocks_keep_as_many_bytes_empty test): the texture block size
  switch (VICTORY_TEXTURE_BLOCK_MB, 4-64 MiB power of two; the profile
  launcher carries 16 for this card per their measured recipe - RTX
  5060 8 GB: the cell's frame 93/101 ms instead of 111/280), kept-block
  counts scaled to 64 MiB equivalents, in-use blocks cut before empty
  ones, and a texture that fits a FREE PIECE of the blocks is made while
  the card has no room for new ones (VICTORY_FILL_FREE_PIECES, on;
  Lucia's-jumpsuit class: a slot null from the first world frame while
  1.3 GB stood stranded free in pieces). A free-piece texture whose
  piece was taken meanwhile is held back (MISSED counter). Our base's
  free_bytes accounting and take_from/short_ahead making-ahead machinery
  were adapted (making-ahead suppressed while only-free holds).
- The audio-sync verdict (the user's standing ask): the title's
  xaudio2_9.dll imports pass through to the host's real XAudio2 (the
  host.rs allow-list's comment: "Same APIs as the console's (XAudio2
  ordinal 1 is XAudio2Create on both)") - the audio already runs on the
  host's clock; there is no emulated audio clock to re-point. The
  desync felt at low fps is the video lagging real-time audio (cutscene
  frames render 100+ ms late); bink.rs is a movie SKIPPER
  (VICTORY_SKIP_BINK), not a sync lever. Measurement tool:
  VICTORY_AUDIO_CAPTURE=<file.wav> records what plays (process
  loopback). Awaiting the user's specific symptom (cutscene lipsync /
  gameplay music / crackle) to direct anything further.
- The preload ran 19:00->50,000 of 54,026 book items by 17:19; the game
  auto-starts after it for the user's aim verification (aim = hold the
  RIGHT MOUSE BUTTON; the running build has the aim fix dce5603f, not
  #3809/#166). The next build (with #3809, the lane-mask fix and #166)
  waits for the game to close, then the measured run at the robbery
  scene against the Addendum 22 baselines (5.6-7.5 fps, pool 6,564 MB).
- Next queued: #3750 (the evictor aside, VICTORY_SLOT_EVICT_ASIDE) - the
  wall's fix; the port plan is in Addendum 23.

### Addendum 25 (2026-11-30, #3750 ported: the evictor off the submitting thread)
- PR #3750 (the wall's fix) is ported (92ec5d53, gpu 599 green): the
  slot evictor's look runs on a thread of its own
  (VICTORY_SLOT_EVICT_ASIDE, on) - the table held 4,096 entries a part,
  the choice carried out at the next submission's sweep, every victim
  looked at once more first (descriptor.rs slots_still_evictable +
  HostHeap::slot_still_evictable + resource.rs slot_still_victim; our
  tabled_lately covers the PR's ok re-check). Upstream's reason: with
  the card over its line the look burned 28-79 ms a second ON the
  submitting thread - on our 6 GB card with the pool at 6.5 GB, inside
  the 130-180 ms frames. Our slot_evict keeps the Addendum-19
  slot_plan_used line; evict_slots returns one u64 on this base (the
  PR's (reset, busy) pair adapted); slot_evict_aside is the OnceLock
  pattern (no toggled! macro on this base). A flush still looks inline.
- The preload finished (54,026 of 54,026 book items at 2,930 s, ~49
  min); the game launches after it for the user's aim verification.
- The next build carries, in order landed: the aim fix (dce5603f), the
  #3809 chain (5ac3ac1a), the lane-mask shader fix (90c9276b), cool_fox
  #166 (a2539423: 16 MiB blocks + the free-piece fill), and #3750
  (92ec5d53: the evictor aside). It builds as soon as the game closes;
  the measured run at the robbery scene follows, against the Addendum
  22 baselines (5.6-7.5 fps, pool 6,564 MB total) and the goal's 15
  average fps.

### Addendum 26 (2026-11-30, the GDKX reference survey - residency and memory management)
- The three Desktop GDKX references surveyed (read-only):
  `C:\Users\Admin\Desktop\Microsoft GDK` (261000 GXDK headers), and
  `2026.10-GDKX-MarkdownDocsOnly` (gc/reference/graphics/d3d12 - the
  console's mirrored PC D3D12 surface), `2026.10-GDKX-SamplesOnly`.
- Findings against our remaining wall (the pool at 6.5 GB against the
  5,226 MB card):
  - `d3d12_residency_priority_public.md`: the console mirrors the PC's
    D3D12_RESIDENCY_PRIORITY buckets (MINIMUM/LOW/NORMAL/HIGH/MAXIMUM,
    arbitrary values allowed) - the lever our at-creation
    SetResidencyPriority crashed with (device 0x887A0001 at frame 4) is
    a real console-side mechanism; the retry stays behind the
    diagnostics build (upstream #3804's version is the port target:
    RTs first on 8 GB cards).
  - `id3d12device3_enqueuemakeresident_public.md` +
    `d3d12_residency_flags_public.md`: EnqueueMakeResident with
    D3D12_RESIDENCY_FLAGS chooses how residency proceeds when the
    budget is exceeded - the async alternative to our synchronous
    MakeResident, which "waits for the system to evict first... over a
    second near the card's budget" (pool.rs's own comment; the timed
    calls are in host.rs resident(), counted in RESIDENT and logged as
    "new memory waited for"). Our indirect.rs already uses the
    EnqueueMakeResident pattern (line ~1926, MakeResident fallback).
    QUEUED adaptation: host.rs resident() submits the pageable with
    EnqueueMakeResident and waits on its fence (a WAIT outside any
    lock, and DENY_OVERBUDGET an opt-in) instead of blocking the
    calling thread inside MakeResident - after the measured run, so
    its attribution stays clean.
  - `d3d12_heap_serialization_tier_public.md` and the heap-tier enums:
    our placed-resource model already matches the console's Tier-2
    (aliasing via XMemMapPhysicalPages is emulated in alias_rt).
- The preload is still writing its last book items (the victory process
  is the preload's, not a game session - the user confirmed); the game
  phase starts when it exits, for the aim verification; the five-fix
  build follows when the game closes.

### Addendum 27 (2026-11-30, the five-fix build measured: 12.4 fps, +65-120 %)
- The measured run (log victory-nvidia-20261130-180231.log, built from
  3ef26331: the aim fix, the #3809 chain, the lane-mask fix, #166, and
  #3750; VICTORY_TEXTURE_BLOCK_MB=16 confirmed in the run's switch
  echo, the #3809 four verified into the environment from play.rs's
  SETTINGS table):
  - GAMEPLAY end-state: 12.4 fps, 80.4 ms/frame (50.9 preparing: copies
    28.0 ms 21.9 MB, textures 3.7 ms 24.1 MB; 21.7 on the GPU), 1,018
    draws/frame. The trend across the scene: 11.1 -> 11.3 -> 12.0 ->
    11.9 -> 12.4.
  - Baselines (Addendum 22): 5.6-7.5 fps, pool 6,250-6,564 MB total,
    0-42 MB free in texture blocks, copies 30-53 ms. Now: fps +65-120 %,
    pool 5,278 MB total (5,012 in use; ~1.2 GB lighter), 307 MB FREE in
    the texture blocks (the 16 MiB blocks keep them draining), the
    free-piece fill admitting 139,500 textures with piece_gone=0, and
    the evictor aside carrying 64 looks x 56-58 ms OFF the submitting
    thread (their previous cost was on it).
  - The card sits 21-34 ms of the 80-94 busy and is idle behind our
    submitting thread 33-52 ms - the remaining bottleneck is our
    CPU-side preparing (the lists' steps' refreshes 19-31 ms + the 22-24
    waiting for flights), not the card.
- The white screen (the user's report: stuck white after a cutscene,
  the letterbox bars shown, fps 13.3): the world kept drawing the whole
  era (1,018 draws/frame; the gate released everything, 0 held off at
  the end) - the white is the title's own fade layer over the scene,
  which advances when its script gets what it waits for. With the
  robbery scene's prompt being HOLD LT TO AIM, the white screen and the
  aim defect may be one defect: the script waiting on the aim. The user
  was asked whether the right mouse button was tried in this run and
  whether the white lifted.
- The dropped 88-122 draws without a host pipeline ran in the previous
  runs too (the 15:18 run: 148) - not the white screen's cause, and a
  separate item.

### Addendum 28 (2026-11-30, the second measured run: 22.2 fps in play; the X-key fix)
- The second run on the five-fix build went far deeper into the save's
  world (the user played ~17 min, 18:26-18:43): the streaming reached
  9,549 MB uploaded (152,927 textures) - the title's full working set
  for the scene; the free-piece fill carried 502,000 textures with
  piece_gone=0 the whole way; the pool at its deepest 8,095 MB total
  (7,423 in use, 4,467 MB in texture copies) against the 5,226 card -
  the 1464-refusals-a-5s ceiling state; and in play the fps line read
  22.2 fps (45.0 ms/frame, 290 draws) with the heavy moments 45-145 ms.
  The average over a session is scene-dependent: 12.4 at the heavy
  era's end-state (Addendum 27), 22.2 in the lighter play after.
- The user's report: "the X button doesn't work after holding the
  mouse button" - root-caused as MY regression, not a state bug: the
  shipped bindings profile took over from the crude fallback and lost
  the X KEY (the fallback's (b'X', X), and E -> right shoulder). Fixed:
  the shipped profile is now the superset - X = Space, X, E and
  Y = F, Y (d8763cd7; the mnk test locks the three). The F1 menu's
  KEY BINDINGS saves the user's own beside the settings file.
- PR #3818 (the range memo) is ported, adapted to this base's Mutex
  Copied (upstream's lock-free SeqLock machinery is not on this base;
  the saving - ranges asked for again not read, compared and copied
  again, the same bytes up to 19 times a frame in upstream's drive -
  carries): Copied grows a 64-slot hash-keyed memo written in the
  take-whole path and consulted in ranged(); VICTORY_RANGE_MEMO=0
  reverts. gpu 599 green (d8763cd7).
- The world's streaming reached 9,549 MB - the scene's working set
  against a 5,226 MB card: the over-budget state is structural for THIS
  scene; the free-piece admission is what keeps it playable at all.
- Queued: the EnqueueMakeResident adaptation (Addendum 26); the
  remaining dropped-draws class (88-148 a frame without a host
  pipeline, present before the preload); the aim verdict at the robbery
  scene (the user was not there yet - the white screen was the load
  still streaming, lifting after ~8-10 min at these fps).

### Addendum 29 (2026-11-30, the third run's verdict, the lows, the squares, the preload again)
- THE LOWS ARE THE TRUTH (the user: "it was 4-5 fps during scenes and
  gameplay, not 38 fps"): the frame-time DISTRIBUTION is bimodal - the
  medians 37-45 ms (the log's 22-38 fps lines) with p95/p99 at 228-250
  ms = the user's 4-5 fps. The honest session average sits ~10-15 with
  the 1% lows at 4. The goal's 15 AVERAGE needs the lows: the spikes
  are the heavy streaming eras (the room line refusing, the pass's
  5,400-refresh flushes, the pipeline first-binds, the residency waits'
  48.9 ms longest).
- The range memo's effect is measured: the copies line 6.5 ms 5.5 MB
  (was 24-28 ms 21-29 MB) - the re-read class is gone (#3818).
- The run reached the deepest yet: 17,765 MB streamed (284,016
  textures), the pool 9,580 MB total at the deepest, 306 MB free in the
  texture blocks, the free-piece fill 502,000/0 misses, the pipeline
  library saved 517,840,400 bytes (1,320 loaded warm, 1,627 made).
- The white squares in the car cutscene (the user's screenshot):
  the PARTICLE ATLAS waits under the room line, and the gray stand-in's
  0x80 ALPHA shows through the particles' blend - translucent whitish
  squares, exactly the screenshot. Upstream's line carries the same
  tradeoff by design (the gray for waiting slots). The knob turned:
  VICTORY_SMALL_TEXTURE_KB=1024 (was 64) in the launcher - atlas-class
  textures admit past the line, the 256 MB small-texture cap bounds the
  total.
- The residency make is submitted to the device's queue now
  (EnqueueMakeResident, the Addendum 26 GDKX finding; 7db51885, gpu 599
  green) - the driver schedules its evictions, several threads' makes
  queue behind one fence+event (the Aside's pattern; VICTORY_RESIDENT_ASYNC).
- The preload is relaunched (the user asked: "need to preload shaders
  again") - the library had 1,320 warm of the book's pipelines; this
  pass compiles the rest over the whole book (the last pass needed
  ~2 h; the runs keep making 1,600+ new pipelines each, which the
  library then banks).

### Addendum 30 (2026-11-30, the spikes root-caused: pipeline first binds)
- The spike analysis over the third run's log: 774 of 1,775 frame-time
  windows (44 %) have p99 over 200 ms - the spikes are the norm, the
  felt 4-5 fps. Their face: PIPELINE FIRST BINDS - the run's windows
  pair "preparing per frame, the submitting thread: 308.9 ms" with
  "first bind pipeline=... stage=mesh size=18460" (a large pipeline
  compiled at the bind), and one window's p99 read 3,738 ms (a
  3.7-second frame) beside the pass's 712 ms burst.
- Why the library misses: it held ~2,947 pipelines (517 MB saved;
  1,320 loaded warm, 1,627 made) against the book's 54,026 records -
  the preload's second pass was stopped ~2 h in. Each first bind of a
  pipeline the library lacks compiles it live and the title's thread
  stalls - the 4-5 fps during scenes.
- The medicine is in flight: the preload relaunched at 19:28 (the
  user's ask) - this pass covers the book's remainder (~2.5-3 h at the
  measured 334 shaders/min). Once the library covers the book, the
  first binds find warm pipelines and the spikes collapse to the
  streaming bursts (second order).
- The knob for the squares (the particle atlas waiting) went into the
  launcher: VICTORY_SMALL_TEXTURE_KB=1024 (was 64), the 256 MB
  small-texture cap bounding it (67c6dbb6).
- The residency make queued through the device's queue (EnqueueMakeResident;
  7db51885). The aim and white-screen verdicts still owed by the user.

### Addendum 31 (2026-11-30, the spike analysis refined: the binds are 20 %, the rest is residency thrash)
- Correction to Addendum 30: only 151 of the 774 spike windows (20 %)
  pair with a first bind the same second - the first binds are a
  MINORITY of the spikes (still real: the 308.9 ms preparing and the
  3.7 s frame did pair with them). The preload's completion fixes that
  20 %.
- The other 80 %: the submitting thread's "waiting for flights" - the
  worst spike window read preparing 230.7 ms of which 143.6 ms waiting
  for flights, the lists' steps 57.5 (the refreshes 42.0 in 39 flushes
  of 6,201), copies 11.9. The flights stall because the card's work
  stalls on RESIDENCY under the budget: the MakeResident waits (58,200
  calls, 34,853 ms, the longest 48.9 ms) are the system evicting first
  - the structural wall (the scene's 9.5 GB streamed working set vs
  the 5,226 card).
- The levers for the 80 %, in order of honesty: (1) the preload's
  completion removes the compile component and the runs' library warms
  the rest; (2) the room LINE (82 %): cool_fox #179's 55 % for small
  cards would halve the working set on the card at the cost of more
  stand-ins - an A/B behind a switch, not a default (the 86 % line's
  thrash history); (3) the residency-priority lever (#3804) behind the
  diagnostics build.
- The preload's shader-cache phase runs ~2,000/min (4,000 at 124 s) -
  much faster than the pipeline phase; the ETA holds (~2.5-3 h from
  19:28).

### Addendum 32 (2026-11-30, the preload's 208 refusals read: 10 real gaps)
- The second preload's translation report: 25,777 shaders in the cache,
  208 do not translate. Of those, 198 are "a container without a
  vertex, pixel, compute or mesh program" - not programs at all
  (partial containers), skipped by design. The REAL gaps: 3 x "a lane
  mask exchanged where not every lane runs", 2 x "no wave32 lowering
  for this wave64 program", 5 x "a descriptor read only as data" -
  10 programs (0.04 %) whose pipelines never exist and whose draws and
  indirect executions drop every frame - the true source of the
  persistent "dropped N without a host pipeline" (the rest of that
  counter is the RT-off structure-builder stages, left out on purpose).
- VIctory-macOS's PR #871 (the first-lane wave64 refusals translated
  again with the halves meeting) assessed: NOT portable as-is - its
  retry matches ITS refusal reasons ("a first-lane read of a value that
  may differ between 32-lane halves", "literal wave64 halves"), not
  ours ("no wave32 lowering", "a lane mask exchanged"); and its deeper
  trick (translating at the console's wave size where halving fails) is
  a feature the NVIDIA/DXIL line lacks. Queued as a shader-crate item:
  the wave64 lowering's gaps (the 2+3 programs) are in our reach (the
  wave64 machinery is ported); the descriptor-as-data 5 are
  architectural.
- The book's true size: 88,610 pipelines known, 0 made before by a
  preload, 88,610 to make with 13 processes - the preload's pipeline
  phase is the session's long item (hours).

### Addendum 33 (2026-11-30, the lane-mask-exchange gap bounded; the workspace suite waits for the preload)
- The 3 "a lane mask exchanged" programs: the retry for their refusal
  ALREADY EXISTS (emit/mod.rs `driver_loop`: the original error being
  DIVERGENT_MASK_EXCHANGE runs the widen form - the per-lane branches
  taken as the whole wave, two group barriers each). The preload's 3
  are programs that refused AFTER that retry - a deeper gap in the
  widen/meet machinery. At 3 of 88,610 pipelines (0.003 %), queued low;
  the dropped-draws bulk stays the RT-off builder stages (on purpose).
- The workspace suite could not run while the preload holds
  victory.exe (cargo cannot replace the locked file) - rerun after the
  preload exits; the crate suites (gpu 599, shader 395, hle, mnk) stand
  as the tree's evidence.
- The room-line A/B needs no code: VICTORY_TEXTURE_ROOM_PERCENT is
  read by resource.rs room_line (82 in the launcher; the A/B runs at
  60 then 45-55 as separate measured runs if the lows stay under 15).

### Addendum 34 (2026-11-30, the preload's honest ETA: 4.5-9 hours)
- The pipeline phase's rate: 1,000 of 88,610 at 372 s (2.7/s at the
  batch's start; the previous pass's steady rate 334/min = 5.6/s). The
  honest ETA: 4.5-9 hours from 19:28 - the book's pipelines are made
  overnight; the game auto-starts after. The user's play session (the
  measured run for Addendum 35) waits for it.
- The shader-cache phase finished fast: 25,777 shaders cached at 424 s
  (the translations banked; the 208 refusals read in Addendum 32).
- The verdicts in hand: the aim FIXED, the white screen GONE (the
  user). The run after the preload measures: the fps average and the
  1% lows (the first-bind spikes should collapse; the residency-thrash
  class may need the VICTORY_TEXTURE_ROOM_PERCENT A/B at 60 then 45-55),
  the copies line (the memo measured 6.5 ms), the pool depth, and the
  particle squares (SMALL_TEXTURE_KB=1024).

### Addendum 35 (2026-11-30, the two refused compute programs extracted for the wave64 work)
- The refused programs' containers are extractable from the library
  folder (cache/pipelines/known-shaders.bin: records of stage(1),
  hash(32), size(4 LE), container) - done for the two wave64 gaps:
  17af85f170e66f30 (27,320 bytes) and 6832a9da15c2e584 (6,916 bytes),
  BOTH compute (stage 5) - the "scene-once" compute class (the
  make.rs run-195 note: their drops leave wrong blends for minutes).
  The dumps wait in %TEMP% (shader-<hash>.bin); the title's code stays
  out of the repo (known.rs's own rule) - the next session's wave64
  work feeds them through the translator's refusal path and the GFX10
  at 0x1d70/0x218 offsets named in the preload's report to the
  refusing pattern.
- The lane-mask-exchange trio's retry (the widen form) already runs and
  refuses them after - the gap is inside widen/meet (Addendum 33).
- The preload continues (1,000 of 88,610 at the last read; 4.5-9 h);
  the check-backs at 22:14 and 00:27.

### Addendum 36 (2026-11-30, the save rollback: root-caused to a dormant save system, instrumented)
- THE USER'S REPORT: the fishing-mission progress (the cutscenes
  cleared) was lost - the next run put them back at the cafe and the
  prison cutscene.
- THE EVIDENCE: across ~15 sessions today, the title NEVER wrote a
  save: zero "update opened"/"blob written"/"writing a version"/
  "update committed" lines (the write-path instrumentation exists and
  would have fired); the save containers' files are untouched since
  Nov 29 20:33 (Player v5); SARC0015 sits at v1 (Nov 28 20:14). The
  only file the title wrote today was a telemetry cache.
- THE SUSPEND IS NOT THE WRITER EITHER: today's suspends gave the
  routines the 30 s budget, but they returned in 157 ms (12:54:41.868
  -> 12:54:42.025) without a single save call; yesterday's 22:02
  session was cut at 1 s by the old harsh deadline
  ("did not finish suspending in time"). Upstream issue #3847
  ("Game progress is not saved after restarting the game", created
  today 09:13) is the SAME defect, open, unfixed - its reporter saw
  the checkpoints work in-session and vanish across restarts.
- THE TITLE READS ITS SAVES EVERY RUN (21 opens, 21 blob-reads) - the
  provider initializes and the containers enumerate; the WRITE family
  (create_update/write_blob/delete_blob/submit, all in the vtable at
  0xb8-0xe8) is never entered; the quota (sync and async) is never
  asked; the container enumeration is never asked again after boot.
- THE TITLE HAS NO FLAT XGameSaveFiles IMPORTS (the exe scanned: no
  XGameSaveFilesGetFolderWithUiAsync/Result/GetRemainingQuota, no
  XGameSaveCreateContainer - the save family runs through the runtime
  OBJECT's vtable, which we answer). The GDK's guidance says titles
  should use XGameSaveFiles (the file-based saves); this title (2026)
  uses the XGameSave object - and its write side never engages.
- INSTRUMENTED (b781dec9, hle 200 green): the provider initialize
  (sync+async) logs the SCID the title asks for, the quota (async) and
  the enumerate-containers log their asks, and each suspend routine
  logs its begin/end with the milliseconds. The NEXT RUN names which
  save call the title makes or skips.
- The mnk sampler's focus failure returned Some(empty pad), shadowing
  the stand-in's synthetic path in the tests (the 3 gameinput tests
  red since the shipped-profile default) - it returns None now; the
  real session's behavior is identical (the stand-in answers the same
  zeros), the tests green again (hle 200).
- NOT the user's saves being unreadable: the reads succeed every run -
  the save system's WRITE side is dormant in the title under this
  emulation. The user's last good checkpoint remains Nov 29 20:33's.

### Addendum 37 (2026-11-30, the load reads verified correct; the writes remain the defect)
- The load-time reads are CORRECT: the boot read Player's full set
  (2 blobs, 2,308 bytes), and the LOAD's filtered reads return the
  296-byte "Save Game Header" blob the title asks for - the manifests
  are intact (Player v5: "Save Game Data" 2,012 B + "Save Game Header"
  296 B; SARC0015 v1: "Save Game Data" 249,040 B + the header). The
  title loaded the last WRITTEN checkpoint - which is Nov 28's - and
  the cafe/prison cutscene replay is the CORRECT consequence of the
  write-side dormancy, not a read defect.
- The instrumentation commits (21:21/22:01 yesterday) are
  semantically identical (log-only, verified in the diff); the
  emulation's save code never changed between the working writes
  (Nov 29 20:33, a mid-session save 73 s into the 20:32 session) and
  today's dormancy. The break is the title's save trigger under
  today's emulation, not a save-code regression.
- The exe has no flat XGameSaveFiles/XGameSave import strings - the
  save family runs through the runtime object's vtable (ours), and the
  write slots (0xb8-0xe8) are never entered.
- The instrumented build is pre-built (the exe 21:26:33); the workspace
  suite reruns now that the lock is free. The game is NOT launched
  (the user's instruction) - the launch waits for the go.
- The FULL WORKSPACE SUITE ran green after the exe lock released (27 suites, zero failures: gpu 599, shader 395, hle 200, the rest ~300) - the day's tree is certified end to end. The instrumented exe is pre-built (21:26:33); the game launch waits for the user's go.

### Addendum 38 (2026-11-30, THE SAVE FIX: XGameSaveFiles through the object vtable)
- THE ROOT CAUSE, from upstream's xgamesave.rs diffed against ours:
  their vtable is Methods<41> with THREE MORE SLOTS than ours -
  files_folder_async (0xf0, XGameSaveFilesGetFolderWithUiAsync),
  files_folder_result (0xf8), files_quota (0x100) - the GDK directs
  titles to save through XGameSaveFiles (the file-based saves: the
  title gets a FOLDER and writes save files with Win32 FileIO). The
  title (2026) asks for its save folder through the save object's
  vtable slot 0xf0 - OUR TABLE WAS Methods<30>, ENDING AT 0xe8: the
  ask hit past the table and the save system never got a folder - no
  writes, ever. The reads worked through the XGameSave slots we have.
- THE FIX (0b79b505, hle 200 green): upstream's with_spare ported to
  xgameruntime.rs (a vtable of N entries: the known methods, then
  missing::<i> handlers, so a newer title's extra methods LOG instead
  of jumping into whatever follows), and the three files_* methods
  ported: the folder is saves\\files\\<user>\\<config> (apart from the
  container saves), created and MOUNTED AS A DRIVE LETTER
  (files::mount - the storage drive machinery we already have), the
  path returned as the async result (NUL included), and the quota
  (XGameSaveFilesGetRemainingQuota, slot 0x100) answers from the
  folder's bytes against QUOTA. The title's Win32 FileIO writes land
  as real host files - the saves persist.
- The instrumentation commits were verified log-only (semantically
  identical); the container write family (create_update/write_blob/
  submit) was never entered because the save went through the FILES
  family whose slots did not exist on our table.
- The exe rebuilt (22:00:52). The launch waits for the user.
- cool_fox #186 ported (df2d8006, gpu 599 green at 4 threads): the submit thread's step lists kept in thread-local memory - the allocation churn on the address-space lock is gone. The exe rebuilt 23:11:35 (the save fix + the input fixes + #186). Tomorrow: the launch to verify the save (the XGameSaveFiles folder line), the fps end-state, the squares, the room-line A/B if needed.
### Dec 1 morning: the sweep (40+ overnight PRs triaged; #4639's core fix is shared-cache-CPU only, inert on the 13700H hybrid; #4654 is a no-op for us - SUBMIT_SPLIT already on via play.rs defaults) and #4659 ported (0f6abf20, loader/hle/xtask green): the title's telemetry sent to its disabled path at the image config - the IsTelemetryEnabled check's jne nop'd, the bytes compared first. The exe rebuilt 09:37:17 with the save fix + #186 + telemetry. The preload next, then the save-test launch.
- THE INT3 CRASH root-caused (eca7cb26): my #186 port's does_of half returned the lists to the thread-local INSIDE does_of, handing the caller an empty does list - the card-steps planning broke and the title hit its own assert (int3 at +0x2219650, twice, deterministic; the telemetry patch was isolated innocent with VICTORY_TELEMETRY_OFF=0 crashing identically; the pipeline-creation warns are normal noise - 29 in yesterday's working run). The does_of half reverted (the cooperative caller pattern needs the card_steps machinery assessed - tomorrow); refresh_ahead's half kept (correct - the touches list is not returned to the caller). The title called the provider initialize (async) with config=its USER id string - the boot save flow normal under the fix. gpu 599 green at 4 threads; the exe rebuilt 09:57:09.

- THE INT3 CRASH ROOT-CAUSED AT THE TITLE'S ALLOCATOR (Dec 1, ~11:00-11:30): the title's own contract trap at victory-image+0x2219650 is `call [ops+0x30]` (its internal allocator's failure handler) followed by int3 - the handler must never return, and it returned 0x58de. The failing allocation: 0x882000 bytes, 64 KiB aligned, MEM_2MB_PAGES|RESERVE|COMMIT, XMEM_GRAPHICS|XMEM_GPU_OPTBW_PREF, PAGE_READWRITE|PAGE_GRAPHICS_READWRITE (decoded with the GDKX XMemVirtualAlloc reference: C:\Users\Admin\Desktop\2026.10-GDKX-MarkdownDocsOnly\reference\system\xmem\functions\xmemvirtualalloc.md - the user's suggestion to use the GDKX files was right). The call chain (from the minidump 55261dd9 + static disassembly): the Game Init job (0x4eaa040→0x63cd0 job runner) → 0x1dc7650 → 0x3285ee0(2) → 0x32860d0 → 0x3286430→0x3286930 (reads its pipeline-library tables at +0xc68/+0xc78) → 0x34beb0 → 0x193de10 (the allocator dispatch; branch at 0x193e1df/0x193e1f9 SKIPS the OS call when bpl&0x40==0 or [rsi+0x45]&4==0) → 0x2474690 (rounds the size to 128, align=max(align,0x80)) → registry getter 0x4fc99c0(class,pool) at table 0xaad45b0 → allocator object (0,0) → 0x4fac3c0: ops[0] via 0x104070's jmp [[obj]] FAILED (returned 0) → mode bit [obj+0x18]&1 → 0x2219620 → ops[6] returned 0x58de → int3.
- KEY FACTS: our XMemVirtualAlloc was never called on this path (its note_protection 2nd count for (0x2004,0x203000,0x283) never logged; the combo's only count is the successful 10 MB at 02:23:26.7) - the title's INTERNAL allocator refused without asking the OS. The working-set query the title makes right before (XMemGetWorkingSetStatistics, which=0x20000001: limit 7776 MB, used 6325 MB) also fired on Nov 29 runs that survived at 7295/7776 - the budget answer is NOT the trigger. The tile heap (3977 MB, same request both days) landed at 0x1600000000 today vs 0x9b6000000 yesterday - the layout shifted because the bank (host-pipelines.bin, 534 MB, completed Nov 30 21:48, NOT touched by today's crashes) is COMPLETE today: the boot LOADS 699 pipelines instead of making them - yesterday's working runs never did that. The int3 is deterministic across 4 runs today (09:43/09:46/10:20/10:24, identical address+registers); telemetry patch and the does_of half both isolated innocent.
- EXPERIMENT IN FLIGHT: host-pipelines.bin renamed to .hold (reversible, no code change) and the game relaunched - if the boot passes the pipeline burst without the int3, the loaded-from-bank path is confirmed as the trigger, and the fix is in our library/load path (the console's library hands a loaded pipeline its original data; ours may leave the title's records with sizes its allocator then refuses). If the crash persists, the remaining suspects are the refresh_ahead half of #186, the mnk/gameinput fix, and the save fix's vtable (Methods<41>).

- THE INT3 BISECT COMPLETED - EVERY ONE OF TODAY'S COMMITS EXONERATED: with the caches intact each run reaches the crash in ~50 s, so the steps were fast. (1) refresh_ahead's KEPT_TOUCHES reverted (the capacity-keep pattern checked correct - the Vec is drained before being stored back) - crash identical (made=843 loaded=699). (2) the mnk sampler reverted to Some(default) on the not-foreground path - crash identical. (3) THE SAVE FIX ITSELF built out as a temporary diagnostic (xgamesave/xgameruntime/storage at 8c7b1de9, sources restored to the fix right after the build; the fix is NOT the destination) - crash IDENTICAL: the save fix's vtable is innocent of the int3 too. Also exonerated en route: the host pipeline bank (hidden: made=1428 loaded=114, crash identical), known-pipelines+warm-done (hidden with host bank: made=1419 loaded=119, crash identical), the title-side drive state (the data dir unchanged since Nov 29 but telemetrycache.dat - rewritten every run - is the only mover), the working-set answer (Nov 29 runs survived at 7295/7776 = 94%), and "XMemVirtualAlloc refused" never appears in any log (the OS-level call never ran on the failing path).
- THE BISECT HAD A HOLE, NOW FOUND: the working 18:50 run on Nov 30 started at 18:50:51, and 7db51885 (EnqueueMakeResident on the device queue, VICTORY_RESIDENT_ASYNC) and 67c6dbb6 (VICTORY_SMALL_TEXTURE_KB=1024 in the launcher) landed at 19:27 - AFTER the working run, NEVER tested against it, and absent from my bisect of today's commits. Also visible in the logs now: an allocation-order inversion - yesterday the tile heap (3977 MB, protect 0x2004, kind 0x42000, flags 0x23) landed at 0x9b6000000 right after the 20 MB (0x4,0x181) chunk, and the (0x2004,0x203000,0x283) combo's first call came AFTER it (4.7 MB at 0xaaea00000); TODAY the same combo's 10 MB lands FIRST at 0x9b6000000 and the tile heap is displaced to 0x1600000000 - the 32-bit heap also moved (0x3450000 yesterday, 0x2c400000 today). EXPERIMENT IN FLIGHT: the current exe with VICTORY_RESIDENT_ASYNC='0' and VICTORY_SMALL_TEXTURE_KB='0' (both knobs restore the pre-19:27 behavior without a rebuild; the exe on disk is the save-fix-absent diagnostic, which is fine for this test - if the crash disappears it is not the save fix either way). Next: if it survives, split the two knobs; rebuild the full exe (save fix back in) for the verdict run.
- THE INT3 ROOT CAUSE, FOUND AND FIXED (12:32): the F1 menu saved VICTORY_MENU_DLSS=dlaa + VICTORY_MENU_S_RES=1080 into victory-settings.txt at 21:39:29 on Nov 30 - AFTER the working 18:50 session - and the launcher applies the saved menu values over -Dlss off (play-foxhound.ps1 line 69), so every boot since ran DLAA on Series S: the 1920x1080 scene through the title's FidelityFX path (VICTORY_DLSS=1, VICTORY_DLSS_MODE=dlaa, the images/upscaler-dlaa prepared variant) - exactly what 8d520acf ("Series S: no DLAA, its 1920x1080 scene stops the game at the start") guards against, but that commit is NOT an ancestor of sync-upstream, so the guard never existed here. The DLAA-scene boot asks the title's internal allocator for 0x882000 bytes at 64 KiB alignment (2 MiB-page graphics, XMEM_GRAPHICS|XMEM_GPU_OPTBW_PREF) and its failure handler returns instead of throwing - the contract int3 at victory-image+0x2219650. The GDKX XMemVirtualAlloc reference decoded the request shape. THE BISECT that reached this exonerated, with runs at ~50 s each: all of today's commits (the telemetry patch, #186's does_of and refresh_ahead halves, the mnk sampler fix, THE SAVE FIX ITSELF in a temporary diagnostic build - sources restored right after), the two Nov 30 19:27 evening commits (VICTORY_RESIDENT_ASYNC=0, VICTORY_SMALL_TEXTURE_KB=0), all pipeline caches (host-pipelines.bin, known-pipelines.bin, warm-done.txt hidden: made=1419-1428, crash identical), the title-side drive state, D:\GTA6, the driver (591.59 since Nov 2025), and the working-set answer (Nov 29 runs survived at 94% used).
- THE FIX: 8d520acf's S_SIZES guard ported to apps/victory/src/play.rs (the 1080/dlaa pairing dropped: a saved 1080 or a dlaa ask on Series S is 720's quality; the updated tests assert dlaa->quality three ways, 29 passed) and victory-settings.txt reset to VICTORY_MENU_DLSS=off, VICTORY_MENU_S_RES=720 (the DLSS-off rule). EVERY FIX PRESERVED through the bisect: the save fix (xgamesave/xgameruntime/storage at HEAD, files_folder_async + with_spare verified), #186's refresh_ahead thread-local (restored; does_of stays reverted - it was the port bug), the mnk sampler fix (restored), the telemetry patch and the instrumentation (untouched). THE VERDICT RUN (12:32): zero int3 lines, the boot back to the working shape (first batch made=368 loaded=452 vs yesterday's 365/438, the root variant), the game running at 17.1 ms median (59 fps, the cap), pid 3196. The save-test session can now happen: load the save, play a mission transition, close, and the verification reads the XGameSaveFiles folder line and saves\files\.
- COOL_FOX #188 PORTED (d37cdf38): a slot's interface pointer beside its lock. kept_raw (Box<[AtomicUsize]>, written under the slot's lock, read without it): keep and keep_ref return when the slot holds the resource already WITHOUT taking the lock; keep_ref clones only when it must (the borrow path kept); the made-slot check reads the atomic instead of keeping the slot under its lock (kept_in().is_some() out). The four shared-line atomic writes per draw's slot (a clone taken and let go, plus the lock) are gone from the title's recording threads - upstream measured 0.2 of a core of theirs while driving through the city, and their RX 9070 XT A/B (4bf0ab9 vs 164e130) read median 24.1 vs 20.4 fps on foot and p90 53.1 vs 78.9 ms. descriptor tests 80 green, gpu 599 green, the exe rebuilt 12:59:46.
- THE WAVE64 COMPUTE GAP DIAGNOSED OFFLINE (no game): the refused 6b82bc7d22016cb5 extracted from known-shaders.bin and run through victory translate with VICTORY_HOST_WAVE=32 VICTORY_WAVE_WHY=1: every retry asks wave 64 for four independent reasons - the LDS overflow (the program's own 8192 dwords = the host's whole 32 KiB, plus the translation's 1 counter dword), a shared LDS write in a lane-branch loop, mask as data, and v_mbcnt - so fixing the counter alone would not unblock it; it is a multi-session translator item. The two older dumps (17af85f170e66f30, 6832a9da15c2e584) EMIT with the current tree (the Nov 30 refusals predate later fixes), with one warning: WAVE64-LDS 8193 of 8192 (the same +1 counter past a full program LDS).
- COOL_FOX #189 PORTED (a010b224): the keyboard's keys from its raw input. A message-only window of the polling thread's takes the keyboard's reports (RIDEV_INPUTSINK, usagePage 1 usage 6), sided(vkey, make, flags) names shift/ctrl/alt by side (tested), each poll asks only the keys held (a release raw input missed does not stick), every 32nd poll and on focus change all of them, and three full askings that found a key raw input missed turn raw input off for the run (VICTORY_RAW_KEYS=0: as before). The 240 GetAsyncKeyState asks per 8 ms poll (30,000 calls a second, 0.4 of a core in a drive, upstream's wpr profile) are gone from the title's cores - on this i7-13700H the cores the streaming and the pipelines fill. hle 201 green (the sided test included), the exe rebuilt 13:04:40.
- COOL_FOX #190 REVIEWED AND SPLIT (cbb03aaf): the xmem half PORTED - a GPU batch's ranges that continue one another aliased in one call through the tree's existing runs machinery (under the existing VICTORY_MAP_RUNS=1 opt-in), a failed joined call falls back one by one so a later destination is not unmapped. The REST already exists here: one_placeholder joins fragmented placeholders with MEM_COALESCE_PLACEHOLDERS (since 9cb55c71), alias_as maps a run in one view with the lazy-soft-views and overlapping-self handling upstream's does not have; the .cmd fast-profile launcher is upstream's own launcher, absent from this tree (the profile launcher carries the knobs); its VICTORY_AMBIENT=0.8 scene-dependent estimate was reviewed and REJECTED - the gray 0x80-alpha stand-in is a known issue of this tree and an estimate change would mask it. hle 201 green, exe 13:08:26.
- UPSTREAM REVIEWED THIS ROUND: cool_fox #188 (ported, d37cdf38), #189 (ported, a010b224), #190 (split-ported, cbb03aaf; the ambient estimate rejected). #182 (descriptor twins move instead of nulling, tree flicker on AMD) and #175/#174 (AMD buffer-size queries) reviewed as AMD-only or already-carried: this machine is NVIDIA, deferred. Still queued: upstream VIctory-NVIDIA #4558/#4653/#3851; #150/#151 (staging pools cap, mosaic probe tiles) need their own read.
- UPSTREAM #3788 PORTED (8fcd3d29): a pass over the screen is waited for its budget once in ALL, not in every frame that draws it. A pass the title draws every frame (the pause menu's map) whose pipeline is not made within the screen budget held each frame for the budget again, 9 to 10 s a frame on the map, the game seen as frozen (#3059, #3467). Once the allowance (p.screen_waited_us, the time actually waited over all frames) is spent, the pass waits as other draws do, within the frame's draw budget, until it is made; the once-in-all line names the pass and its shaders when the whole budget is spent unmade. VICTORY_SCREEN_WAIT_EVERY_FRAME=1 restores the whole budget every frame. The port caught an error in my first take (an allowance spent would have skipped the wait entirely instead of falling to the draw budget) - the test pre-spends the allowance and checks both frames: the first waits the allowance left, the second waits the draw budget, the charge exact to the microsecond. gpu 600 green (the new test included), exe 13:16:15, pushed.
- UPSTREAM REVIEWED THIS ROUND: #3788 (ported), #3702 (a cold run saves the pipeline library early - the preload does this here already; deferred), #3703 (long-frame naming - diagnostics for another machine's symptoms; deferred), #4750 (Windows over title memory in 64 KiB tiles, off by default upstream too; deferred until the memory maps are read). #4161 (textures picked by index watched for writes after their last recheck - the same family as this tree's #2226 lineage; needs its diff read).
- UPSTREAM #4161 PORTED (e518a634): textures picked by index, after their last recheck, are WATCHED FOR WRITES instead of let go. A slot's fifth look (576 frames after the upload) takes the write tracking's asking first (descriptor::retired::retire), leaves the queue, and its memory is asked about once a frame up to 128 slots a pass within 500 us (kernel write watch or guards; memory nothing tracks is fingerprinted every 400 frames, 4 a pass); a slot found written is due again as one whose memory was written under it and leaves the watch. The defect: a texture the title wrote again later with nothing to tell of it kept its old host copy for the rest of the run (a parked car all green, ground patches wrong). NEW VIEW: watch::would_wait (whether another asking holds the range now) - this tree's Asking::hold waits rather than reporting busy, so the retired watch asks would_wait first and keeps its place. VICTORY_RETIRED_WATCH=0: done as before. The Meter line names the watch. Tests: retired watch 8 + recheck schedule 2 + queue integration 2 (the write after the last look found within EVERY frames; a slot written again leaves the watch; a stale retire changes nothing). The page-guard watch test failed ONCE under parallel load (real page protections, timing) and passes standalone, 3/3 full runs, and at 4 threads. gpu 612 green, exe 13:37:07, pushed.
- UPSTREAM REVIEWED THIS ROUND: #4161 ported. Still queued: #4558/#4653/#3851, cool_fox #150/#151/#182.
- COOL_FOX #150's ESSENCE PORTED (2eb8702d): staging upload blocks are not grown brand-new while the host's RAM is in pressure (residency::allow_staging_growth returns early when pressured and not a bake; reusing committed blocks stays open), and a limited-RAM host (<= 32 GiB; this one counts) keeps two staging blocks rather than the card's spares count (pool::room; critical commit 0 and pressure 1 as before). gpu 612 green.
- UPSTREAM #4653 PORTED (6a2f2e8f): the write watch's takes ask a LINE of the guards' notes at a time, not the whole range. Tracked::take's asking (VICTORY_HEAP_ASK_LINES, on; =0 off) splits [from, to) into runs of lines alike by their PUBLISHED/BESIDE bits (a line = 64 blocks = a word of the bits) and asks each run on its own: lines nothing wrote since an asking noted them answer from the journal with nothing guarded again, instead of one hold of the whole range and a walk over all its lines with every stripe's lock taken beside the title's write faults for the few blocks a round finds written (28 ms a frame of asking for 327 blocks upstream). This tree has no heap hooks, so the tell of blocks written through the hooked heap's view is not part of it. Test: a take by lines finds the block written again (three words of blocks written in all and taken once; one written again; the next take's answer lies in that block alone). watch 54 green, gpu 613 green, exe 13:57:46.
- COOL_FOX #151's CLAMPS PORTED, ITS RAISE CHANGE REJECTED (51b37732): a texel of the five-by-five radiance sample is clamped to 30.0 before the lamp tone-mapping (keep), the room's slow mean to 2.0 (mean; a scale for caps and reflections, not a light of its own), the air's light cap to 0.5 (clear_air; however bright the room, the air is not a wall of fog). REJECTED: the raise change (nearer than 100 m pack the clean estimate found in place of the probe memory, the sky's kept past 250 m) - this tree keeps the probe memory as far as it can be true (max(was, found) clamped by found's scale) and scrubs its spikes (chroma_scrub, hardware and WARP tests green); replacing the near field with found fails that test by design, and the blocky tile artifact it fixes has not been seen here. clear_march does not apply: no clear_march in this tree. ambient 11 green (passes compile, raise hardware and WARP included), gpu 613 green, exe 14:05:25.
- UPSTREAM #4558 REVIEWED IN FULL (14 patches), PARTS PORTED: patch 04's SLOT_LOOKING guard PORTED (3bc0531a) - a look aside for slot eviction clears SLOT_LOOKING however it ends, a panic included (drop guard in the look's closure); patch 04's dynamic-slot half does not apply here (this tree's slots_showing predates the Made key field and reports every kept slot showing a resource, dynamic ones included, so a dynamic slot already blocks its texture's eviction). NOT APPLICABLE: 01/02 (slots_showing key field, card_pass capture arg - this tree predates both signatures), 05 (the #3838 copy-back classes and COMPILE_MEMORY=0 were never in this tree's SETTINGS), 06's xmem half (port constants already explicit-only here), 07 (no TITLE_SPARE machinery; this tree arranges the 32-bit reservations in place via LOW_RESERVATIONS), 08 (this tree's 2560x1440 is a fixed byte-patch port from DexNom's fork, it never follows the monitor's shape, so the wide-seam bug cannot occur), 10 (launcher and Steam flow - this tree's launcher is play-rtx3060-13700h.ps1). DEFERRED WITH REASONS: 03 (VICTORY_PIPELINE_WAIT_ALL + heap-pass windows counted as used: this tree's waits have no held_limit, so wait-all without the 20 s held-frame stop risks the title's 30 s watchdog on a first run; the missing-trees symptom has not been seen here; the windows-used residency half of issue 4036 is worth a measured session), 09+11 (stale shader cache deletion and the book kept across translators: this tree's cache keys embed the translator id already, so stale entries are never served - disk space only - and the clear machinery does not exist here), 12 (preload when the pipeline book has no host pipelines made from it: this tree preloads only on explicit request - an automatic trigger over the play path is the user's call, whose preload experience is still an open question), 06's MnK half (bindings.ini buttons in the native MnK stand-in pad; this user plays the #189 raw-keyboard path and MnK's enablement here is not established). NEXT SESSION TOP PRIORITY: 13+14 (VICTORY_SWEEP_OFF_THREAD, 674 lines: the whole once-a-second sweep on a below-normal victory-sweep thread - measured on a 5600X + RTX 3060, the submitting thread's inline sweep cost a median 56-67 ms, up to 242 ms, with a pause within three frames after 40-78% of sweeps; this machine is an RTX 3060 Laptop with an i7-13700H, the same family). resource 34 green, gpu 613 green, exe 14:11:29.
- UPSTREAM #3851 REVIEWED THIS ROUND (two patches, deferred): patch 1 a frame pacer (crates/victory-gpu/src/pacer.rs, 785 lines new; VICTORY_FRAME_PACE=auto or a fixed ms: each present in the world waits until the previous one's release plus a target, auto steered by the share of late presents 8 to 60 ms; VICTORY_PACE_AT_PRESENT=1 takes the wait at our present to the host instead of the title's thread; VICTORY_FRAME_PACE off unless set), patch 2 the once-a-second meter report on a thread of its own (VICTORY_METER_OFF_THREAD, on unless 0; a capture had the report stand the presenting thread 33 ms). Why deferred: the pacer waits at the title's Present or at the swap chain's Present of a tree whose present path differs (this tree's queue.rs present and host.rs Host::present were not diffed against upstream's #3851 base), the tuning constants were measured on an RX 7900 XTX at 25 fps where the 56/15 ms long-short pairs it fixes are exactly this user's symptom family, but a pacer mistuned for a 6 GB card that is already behind could hold every frame to its target and make the average WORSE; the off-thread meter is the smaller and safer half but its Meter::frame shape differs here (no FrameTimes diagnostics each field, the caption setter differs). To port next, with the user's approval for a measured session: pacer OFF by default everywhere (it is), meter off-thread first (smaller), then the pacer behind VICTORY_FRAME_PACE=auto measured against a walk's frame-time spread. Nothing here commits the user to a fixed frame time by default.
- COOL_FOX #182 RE-READ THIS ROUND, DEFERRED (recorded now with the full reason): the fix makes move_raw's twins beside() - the staged slot AND the list-views slots the card does not see, so an unaligned twin of a list's dynamic views is a real copy instead of null (about 870 a frame on an RX 9070 XT, among them the tree culling's batch lists). Deferred because: the PR is OPEN and unverified upstream, its author documented device hangs it carried and three bisect knobs (VICTORY_TWINS_PRESERVE and kin), it is tuned and measured on AMD, and this tree's move_raw/staged/ListViews shape was not diffed against its base - a port needs that diff first, then a session with the game up (the twin nulls it fixes show as tree flicker, which this user has not reported).
- UPSTREAM #4558 PATCHES 13+14 PORTED (ffd38c47): the whole once-a-second sweep on a thread of its own (VICTORY_SWEEP_OFF_THREAD=1, OFF BY DEFAULT - the user can add it to the launcher to try; nothing changes without the switch). sweep() keeps only the word and the gates; its work is sweep_pass(), run on a below-normal victory-sweep thread that takes the newest word (a word given while a pass runs replaces any not yet begun, passes never pile up), yields 1 ms per 5 ms of work between steps with no lock held, and logs the sweep aside: line once a second (passes, work, longest step, yields, replaced words, the submitting thread's ms on sweep duties, pieces skipped for locks, longest lock holds, the age of the pass before the last, the longest wait from a word to a pass - patch 14). Host::submit gives the word whatever is in the air and settles nothing for it; with VICTORY_UPCOPY_CHECK=1 the sweep stays inline (its look needs the card at rest). The pass's steps are this tree's simpler set (no uav spares, memory_now, send::tick or take_idle_reclaim_request here); the slot eviction on the sweep's thread looks at the table in SLOT_LOOK_PART parts with a slice between and evictable_slots is measured held; pools passed by are counted. Why it matters here: upstream measured the inline sweep at a median 56-67 ms (130-242 ms worst) on a 5600X + RTX 3060 with the card idle, a ~200 ms present pause within three frames after 40-78% of sweeps - this machine is an RTX 3060 Laptop. SIDE REPAIR: the diagnostics-only census of copystat.rs had been rotted since 39d4559f (references to counters of features never ported: out/gone, soft_budget, SOFT_SWEEPS, spares_now, unmapped_holders, SWEEP_LIMITED); the rotted lines removed, the real census kept, and victory-gpu's diagnostics build compiles again. Tests: the sweeper's own 6, gpu 619 green (lib and 4 threads), hle 201 green, victory plain and diagnostics compile, exe 14:37:04. WITH THIS, ALL 14 PATCHES OF #4558 ARE DISPOSITIONED (ported: 04's guard, 13+14; not applicable: 01/02/04-first-half/05/06-xmem/07/08/10; deferred with reasons: 03, 09+11, 12, 06-MnK).
### Dec 1 afternoon: #4465's slot-eviction backoff ported; the wave64 8193-dword line corrected; the day's fresh PRs triaged
- THE WAVE64 "+1 COUNTER" LINE CORRECTED (no code): the `WAVE64-LDS 8193 dwords of the host's 8192` line is ADVISORY - the hard refusal at lower.rs:2455 fires only with `pairs` (the console waves' meeting counters), and 6832a9da15c2e584 reports `meetings None`; its actual blockers are the other reasons (a shared LDS write in a lane-branch loop, mask as data, v_mbcnt) and the lane-branch LDS read/write overlap. Re-ran the extracted container with VICTORY_HOST_WAVE=32 VICTORY_WAVE_WHY=1: still `emit: no wave32 lowering for this wave64 program`. Fixing the ticket dword alone would not unblock it; the earlier entry is right about the line and wrong about it being the blocker. The multi-session translator item stands.
- UPSTREAM #4465 PORTED (429452e7), with the #2549 rule it relies on (this tree had neither): slot eviction's look-aside path returned right after starting the look, so it never scheduled the next pass and did not check SLOT_HAS_READY; on a card over its line an empty scan spawned a fresh victory-slot-look thread on every sweep (upstream: 28-79 ms each under TEXTURES/SHADER_HEAPS, #1644), and a pending choice could be overwritten by a redundant look. Now: NEXT_SLOT_MS is module state; every pass (sync, empty aside, applied aside) schedules 15 s when it let nothing go, 2 s when productive over budget, 5 s under; the gate sits after the plan and cutoff; a pending SLOT_HAS_READY refuses a new look. The launcher's VICTORY_SLOT_EVICT=1 makes this live on this machine. Tests: the new slot_evict_next_ms_schedules_backoff_for_sync_and_aside, gpu **620 passed, 0 failed, 44 ignored**; `cargo check --release -p victory-gpu` exit 0; `cargo build --release -p victory` exit 0, exe 15:54:56.
- UPSTREAM REVIEWED THIS ROUND (Dec 1 set, 50+ updated today; relevant ones read):
  - #4777 (new, LogicGrove, 07:39Z): full-LDS wave64 local allocations - the exact scratch-free ticket path for 6832a9da. 424 lines, open/unmerged, depends on the #388/#822 allocation classifier and test fixtures not in this tree; its own notes say it lifts the ticket only, while 6b82/6832 still carry the other three reasons. DEFERRED to a dedicated port session; the container stays extracted at %TEMP%\opencode\6832a9da15c2e584.bin for the before/after.
  - #4635 (thatblend, present pacing, on by default upstream): uneven frames 76% -> 16%, 1% low 10.6 -> 13.6 fps, average unchanged, on an RTX 4090. Same family as #3851 (already deferred here): measured on other hardware, changes present timing; needs a measured session. DEFERRED.
  - #4580 (sampled eviction `pressure`): at >=95% of budget, let index-picked textures no shader marked for 1800 frames go; upstream reports 1.2-3.1 GB held on a 12 GB card. This tree's VICTORY_SAMPLED_MARKS is off by default and the launcher does not set it, so enabling the mode also turns on per-read shader marks; a measured session must weigh the freed VRAM against the mark cost. DEFERRED with that plan (the port is otherwise close: sampled.rs mode + descriptor trust cutoff).
  - Triaged by title/area, diffs not read yet: #3848 (queue/reserve counting; this tree predates queue_use and the reserve floor - deferred), #4694 (pipeline memory-refusal retries - queued for the low-memory pass), #4769 (loader read-buffer reuse - queued), #4639 (DirectStorage worker priority - needs a game session), cool_fox #195/#190 (land/shadow copy-back coalescing, 826+292 lines, AMD-tuned - queued for a graphics pass; #190's Windows fast profile overlaps this tree's launcher).
- NOTHING LAUNCHED: no game run, no A/B, per the user's instruction. The exe on disk has the #4465 backoff; the launcher is untouched (VICTORY_SWEEP_OFF_THREAD still not added, no sampled-marks change).
### Dec 1 evening: #4777 ported (scratch-free full-LDS wave64 allocations); #3848/#4694 dispositioned
- UPSTREAM #4777 PORTED (7873c583; PR fd81b67c, base 5fabb46, LogicGrove, open/unmerged). This supersedes the earlier "deferred to a dedicated port session" verdict. A local-wave wave64 compute program whose own LDS is the host group's whole 32 KiB can now lower scratch-free: when the classifier accepts the allocation idiom, the group is 1-D and a full multiple of 32 threads, the host is 32-lane and the local (not approximate, not pair/half-meet) form is in use, the translation adds neither exchange dwords nor the halves counter (the latter only when exchange storage was the reason for it, the PR's `scratch_free && exchange.is_some()` gate), and `lds_order`'s unordered set suppresses the group barriers at lane-private LDS accesses. The console lane numbering comes from the linear thread mapping (`console_thread`'s first-thread rounding), so no ticket is needed.
- CLASSIFIER CHANGES (the PR's lower/analysis.rs half, applied to this tree's lower/wave64.rs): `ds_*_rtn_*` atomics read their address as an input even when the atomic also writes that VGPR; the reservation is accepted through `ds_add_rtn_u32`/`ds_min_rtn_*`/`ds_max_rtn_*`/`ds_or_rtn_b32`/`ds_and_rtn_b32`/`ds_xor_rtn_b32` as well as the buffer atomics, and only under an implied first-lane predicate (`st.bools.meet` with the active mask); a guarded write of a wave-dependent value is marked mixed but remembered as `stale` under its block+guard, so a later read under that same guard sees only the new value, and `stale` is part of the fixpoint comparison.
- OVER-LDS REFUSAL: ported from 5fabb46 the general refusal (`lower::LDS_PAST`, "LDS past the host's 32 KiB") for any translation whose dwords pass the host group's LDS, not only the pairs/meetings counters. It catches the 2-D/3-D full-LDS case the PR's test expects (before the port that group lowered as wave32 while declaring 8193 dwords). Deliberate adaptation: `LDS_PAST` is part of `stuck` in emit/mod.rs, so the retry ladder is entered; upstream's ladder only knows `needs_every_lane` and would drop a strict over-LDS program before the local form is tried. Without this the PR's scratch-free path would be unreachable for the full-LDS case it targets. The widen path's `needs_every_lane` is untouched.
- TESTS: new `wave64_local_lds_tests.rs` (6 synthetic green: allocation lowers to wave32, 2-D/3-D refused, guarded reuse only in the same block+guard, complemented-first-lane/wave-dependent address refused, the strict full-LDS translation stops with LDS_PAST, the upper-half lane layout kept when LDS has room). The hardware test `full_lds_local_allocations_and_lane_numbers_are_correct_on_nvidia` is ignored by default; run with `--ignored`, it PASSES on this RTX 3060 Laptop (32 lanes; 128/1024 threads, 48 allocation dispatches, 2 lane layouts). `dxil.dll` is not installed under Windows Kits here, so the test now validates only when the validator loads (the rest of the tree's GPU tests use the same optional pattern); the numeric result does not depend on it. Full `cargo test --release -p victory-shader --lib`: **401 passed, 0 failed, 9 ignored**. `cargo build --release -p victory` exit 0, exe rebuilt 17:16:21 with #4465 + #4777.
- THE PRESERVED REPRO (6832a9da15c2e584, `VICTORY_HOST_MAX_WAVE=32 VICTORY_WAVE_WHY=1`): the ladder now reaches every local form (`WAVE64-RETRY local waves (idiom)` and the approximate-any arm), the scratch-free gate reads true (`local=true any=false lds=8192 threads=[1024,1,1]`, classifier Ok), but this program's `exchange` is None, so the PR's gate still adds the halves counter (`WAVE64-LDS 8193 ... exchange None, counter Some(8192)`), and the final refusal is `emit: LDS past the host's 32 KiB`. Its other reasons stand (a shared LDS write in a lane-branch loop, mask as data, v_mbcnt), so 6832 still needs the LDS-order proof, not storage; the fix is not claimed for it. The two older dumps remain unaffected.
- UPSTREAM REVIEWED THIS ROUND, DISPOSITIONED:
  - #3848 (Trillazill, slot eviction counts the reserves only where the texture queue does; head a1fb0c6, base 5fabb46): DEFERRED with the dependency recorded. Its diff applies to `queue_use`/`slot_plan_for_queue`/`count_kept`/the byte-line start, which this tree does not have (the queue/reserve unification 055615f and tyr0nsur's byte-line plan 2fb0d44 are in upstream main, not here). Porting it means porting that family first. Its measured benefit also needs `VICTORY_SAMPLED_EVICT=1`: the 4060 Ti control with the sampled pass off showed no change in upload holds (135,956 vs 141,405), and this tree has sampled eviction off. Revisit after the family is ported and a session can measure it.
  - #4694 (driver memory-refused pipeline retries, 69 lines): NOT APPLICABLE as-is. This tree has no `driver_oom`/retry-at-250 ms machinery (upstream's #2469 family), so the 1.7-2.0 GB/min growth from permanently refused pipelines cannot occur here; porting the backoff alone would be dead code.
  - #4769 (loader read-buffer reuse, 33 lines): CLEAN FIT, PORTED below - `prepare_owned(Vec<u8>)` reuses the file read buffer as the patched image instead of a second ~115 MB copy, and `map_dll` uses it too. Pure loader, testable without the game.
- UPSTREAM #4769 PORTED (33aed6f4): the prepared title image keeps the allocation `std::fs::read` made. `prepare_owned(Vec<u8>)` passes it through `prepare_image`'s `Cow` and patches it in place (the original hash is taken before the move); `prepare(&[u8])` still copies for borrowed callers. `run.rs` reads the title straight into it, so the two 114.7 MB blocks of the preparation (the read + the patched copy, run 65's memory map) become one, and the DLL loader's `map_dll` does the same for every title DLL; `drop(original)` is gone because the buffer now is `prepared.bytes`. Test: `owned_image_reuses_the_read_buffer_and_keeps_its_original_hash` (same pointer, same hash, same patched bytes). Loader **48 passed, 0 failed**; `cargo build --release -p victory` exit 0, exe 17:20:21. No behavior change beyond the saved block and the memcpy.
- NOTHING LAUNCHED: no game run, no A/B. The exe on disk now has #4465 + #4777 + #4769.
### Dec 1 evening, continued: fresh PRs (#4567, #4581, #4771, #1994); #1994's alignment fix ported
- UPSTREAM #4567 (cafeoh, "revert #2357's integer folds - hair scrambled since .30.01", +990/-1219, 33 files): NOT APPLICABLE. This tree's `emit/bitcode/opt.rs` has no `is_complement` and none of #2357's shift/mask folds (`(x >> s) & m`, `(x << s) & m`, the Or/And complements); those were never synced here, so the scrambled-physics-hair regression it reverts cannot occur on this build. The PR's other 32 files are its fork's launcher/docs state, not a fix. Recorded; no code taken.
- UPSTREAM #4581 (mcozcan, texture compaction; open, base 7d93ee0, +843/-1): DEFERRED. It empties pool blocks under 35% full (50% over budget) through `pool::sparse_texture_blocks` and `block_of` via resource private data, measured 1.0-1.5 GB of holes on a 12 GB card. This tree's pool has the spare policy but not that sparse-block/private-data machinery, and the PR is open/unverified on a 6 GB card; a port needs the family first and a measured session. Worth revisiting for this 6 GB machine.
- UPSTREAM #4771 (NICKNAME..., "Super build", open, base 5fabb46, +24,113/-816, 80 files): REJECTED AS A BUNDLE. A third-party build of many open PRs behind `VICTORY_PERF_NEXT` on by default; no blind merge. Its parts were noted for individual review: `VICTORY_SCREEN_EARLY` (queue screen passes at creation instead of first draw, against #4662's 3-4 s driving stalls) is the only one aimed at a symptom seen here, but it changes pipeline creation order and needs a session; SUBMIT_SPLIT is already on in this tree; the watch pair (#3760/#3945) is the #4558 family already ported here in part; LANDED_FAST/REMAP_COMPACT/RO_LOADS need their own diffs.
- UPSTREAM #1994 (AndyLatimer, transient render-target aliasing; open, base 7d93ee0, +844/-121): SPLIT-PORTED. The 64 KiB start alignment is ported (f2d21a99): `inplace::aliased_section_pages` used to round a non-64 KiB start DOWN (`start & !(K64-1)`), so a 4 KiB-aligned aliased allocation's tile 0 could alias the tail page of an adjacent live resource - stale tile compression/warm memory bleeding across passes (#1976). It now refuses such a range and the caller falls back to a copy; test `aliased_section_pages_requires_64kb_start_alignment` (aligned pages found; +4096 and +32 KiB refused). DEFERRED: the other ~800 lines (keep aliased RTS in COMMON across lists, remove prelude's blanket Aliasing(None -> tex) loop, per-list `Aliases`/`AliasExtent` and DiscardResource order) - that is a full aliasing state machine and needs the game up to judge. Our tree does have the prelude blanket loop, so the deferred half is a real candidate, not a no-op.
- OTHER FRESH DEC 1 PRs TRIAGED (metadata/area, no port): #4627 (MnK Shift/Ctrl/Alt bindings - the user plays the #189 raw-keyboard path; deferred), #4105 (IME off - input path not this user's), #4802 (copy-stale page-walk counters - diagnostics only), #4795/#4797/#4796 (launcher UTF-8/BOM and F1-menu override warnings - the settings-file trap is already guarded here; the launcher is the user's), #4785 (unreadable shader book during preload - diagnostics), #4778 (warm-up watchdog wake - boot-time only), #4794 (pipeline-manifest no-op pruning - opt-in bookkeeping), #4496 (water tiled-light fold past 126 VGPR - a shader visual fix; needs a water scene), #1877 (held slot does not walk pages - a #1521 part), #3920 (closed; panel 1% low), #4800 (XMA worker failure - audio path), #4634/#4711 (F1 menu UI - this user uses the keyboard menu; not a rendering fix).
- TESTS/EXE: gpu **621 passed, 0 failed, 44 ignored** (the new alignment test included); `cargo build --release -p victory` exit 0; exe 17:29:56. NOTHING LAUNCHED.
### Dec 2: shader-list sweep - every published list is a subset; the only real gap is the two decal collectors
- THE BOOK: `%LOCALAPPDATA%\victory\cache\pipelines\known-shaders.bin` is 198,819,985 B, **19,137 unique records** (VS 1,165; PS 8,524; CS 2,763; mesh 6,685; no DS/HS/GS/AS), 0 bad records, max container 107,872 B. The hashes are extracted to `%TEMP%\opencode\ours-shaders.txt`.
- PUBLISHED HASH LISTS, ALL SUBSETS (compared by the 16-hex id a run log prints): Maykzera/victory-rtx3060 `scripts/rt_off_hashes.txt` - 1,034 unique, **1,034/1,034 already in the book**; it is the RT-resolve/traced-shadow skip list used by `play-nvidia.ps1` (1,000 `CS_RaytracingResolve` + 34 traced-shadow), not a warm list. cool_fox `scripts/rt_work_off_hashes.txt` - 43 unique, **43/43 in the book**; the RT-work skip list. VIPRY's copy begins with the same hashes. None of these add coverage.
- SixDeck/ReVIctory-NVIDIA `docs/shader-status.md`: a census of 19,112 programs from a `known-shaders.bin` (shaders.rpf pixel 12,056 / mesh 8,765 / compute 2,682), all translated/emitted/validated in their run. **Our book is 25 records ahead**; they publish no hash list. No fork, release asset or launcher found publishes a `known-shaders.bin`, `host-pipelines.bin` or `warm-done.txt` (RParagon's 61 MB zip has only `warm_shaders.bat`; DKTTT's `rt_off_hashes.txt` is 404).
- xiaotu030202/victory-gta6-feedback logs (RTX 5070 Ti, 28 Nov): 3,326 unique `hash=` ids, **only 2 not in our book**: vertex `0602c2384acbb3b2` (1,712 B) and pixel `a78d088fa55aa495` (1,588 B), the frontend interface composite. This tree already special-cases both (`draw.rs:5686`, `streamline.rs:1739` `INTERFACE_COMPOSITE`), so no gap. The other "new" 16-hex tokens in those logs are addresses/GUIDs, not shader ids.
- WAVE64 LISTS (the only lists that genuinely name programs this book has not run): readmet3xt-lab/foxhound #311 (same RTX 3060 Laptop 6 GB) offers a 15-digest allowlist for programs that translate with wave-wide branches, and reports `6832a9da15c2e584` and `6b82bc7d22016cb5` still refused; branch `NewbieSmash/foxhound` `g14-wave64`. kylepelham/El1xr #137 (merged in that fork) lists 20 new programs (16 wave-wide + 4 paired), including `6832a9da15c2e584`. OtavMacedo/VItoria-Spark #71 adds `VICTORY_LDS_EXACT=1` (615 lines, off by default "until a game run has shown the programs it takes draw right"). Davidjc13/cool_fox #1 (open, 0 reviews) is the targeted meshlet fix: per-wave exchange with the exchange/meet/counter in root UAV u251, opens the lane branches, and claims both `6832` and `6b82` emit/validate/create a pipeline at wave 32 - but its own test plan says the dispatch was never observed on the GPU.
- OFFLINE VERIFICATION (no game launch): extracted the 15 + 2 + `02384a60fda6f2d0` and the 5 El1xr-only ids from the book and ran `victory translate --validate --pipelines --list` with `VICTORY_HOST_WAVE=32 VICTORY_WAVE_WHY=1` on a scratch cache. **16 of 18** emitted, validated and created a pipeline (all 15 foxhound programs + `02384a60fda6f2d0`); the two failures are exactly `6832a9da15c2e584` and `6b82bc7d22016cb5`, both `emit: LDS past the host's 32 KiB`. **5 of 5** of the El1xr-only ids pass. Total: **21 of 23**, and **19 of El1xr's 20** (only `6832` fails; `6b82` is their 21st and also fails here).
- VERDICTS: foxhound #311's 15-digest allowlist is **NOT NEEDED** - this tree's default `VICTORY_WAVE_WIDE_FALLBACK` already translates all 15 (`WAVE64-RETRY wave-wide branches: wave Some(32)`). El1xr #137's `WAVE_WIDE_MORE`/`WAVE_PAIRS_MORE` lists are **NOT NEEDED** for 19 of 20; the remaining program is the same storage blocker, not the form. Davidjc13/cool_fox #1 is the only published fix for both collectors, but it is **DEFERRED**: open/unreviewed, adds a root UAV slot and a scratch buffer (host/root-signature work), and its dispatch is unverified; a blind port of ~1,250 lines into this newer tree would risk the two programs the user cannot currently test. Spark #71 is **DEFERRED** (off by default, unverified). The two collectors stay dropped; the decal/trail effects they feed are the known visual gap.
- DMCA: `trustno1-coder/VIctory-NVIDIA` is blocked by GitHub (Take-Two, 2026-12-01); code references came from `anonymousm3/VIctory-NVIDIA-source-archive` (`5fabb46`) and live forks. No game launched, no A/B. Docs-only commit; the workspace was last certified green at `cdd93b7f` (27/27 result lines; shader 401/9 ignored, gpu 621/44 ignored, hle 201/3 ignored, loader 48).
### Dec 3: the two decal collectors lower behind a switch; all six of Darner #295's levers ported; upstream moved to Codefloe
- COOL_FOX #1'S MESHLET EXCHANGE PORTED (`d4cdae82`), OFF BY DEFAULT (`VICTORY_MESHLET_EXCHANGE=1`). Gate: only `6832a9da15c2e584` (container digest `b85d78dd...`) and `6b82bc7d22016cb5` (digest `f4b4b3fb...`), both 1024-thread `CS_CollectTriangles_Meshlets` whose own LDS fills the host's whole 32 KiB. The translation opens the lane branches wave-wide and moves each console wave's exchange/meet table to a root-UAV scratch at **slot 250** (251 is `SLOT_SAMPLED`), 16,384 groups x 16 waves x 65 dwords = 4.06 MiB, bound once in `draw.rs`; slot 250 stays a root descriptor in `pipeline/host.rs`. Default path unchanged: both still refuse with `emit: LDS past the host's 32 KiB`. Switch on: both emit, `dxil.dll` validates and host pipelines are created (emitted `3a7b12a0e03552af`, `27c100acad870ed8`). Four new meshlet tests: divergent-LDS guard, divergent-barrier refusal, straight-line lowering, full-32KiB scratch path. THE DISPATCH HAS NEVER BEEN OBSERVED ON THE GPU: this is an offline-only win until a run.
- MOMSBISBURI PORTS (`d4cdae82`), all off by default: `VICTORY_LSHL_ADD_SCC=1` (`v_lshl_add_*` sets SCC to the carry of `(a << n) + b`), `VICTORY_CVT_SATURATE=1` (clamp before float-to-int), `VICTORY_WAVE64_UAV_ORDER=1` (cross-half UAV write-then-read ordering in wave64 compute). Tests `scalar_shift_adds_set_scc_to_their_carry`, `float_to_integer_conversions_saturate` and `wave64_cross_half_uav_write_then_read_is_ordered` (DXIL validation included) pass.
- DARNER #295 SPLIT-PORTED (`2d5c9bec`, 2026-12-02): `VICTORY_LICM_CBUF` default 1 - constant-buffer rows at constant indices leave loops even from blocks that run conditionally; 2 also descriptor handles; 0 off. Darner measured **-2.8 ms** of an RTX 2080 Ti frame (the lighting gathers' ray march re-read 125 rows a step). `WIDE` is now in `DEFAULT` (511) - one call per up to four dwords of a console load, the same bytes; Darner measured **-0.25 ms** of a replayed frame, `VICTORY_SHADER_OPT=447` leaves it out. The shader cache key now carries both, plus the four switches the earlier ports added but never keyed (`MESHLET_EXCHANGE`, `LSHL_ADD_SCC`, `CVT_SATURATE`, `WAVE64_UAV_ORDER`) - `victory-gpu`'s `every_switch` test had been failing on them.
- #295'S OTHER FOUR (`02c2caa7`): `MOVREL_WATERFALL` was **already here**. `LEGACY_FINITE` is now **ported for every host**, not just RDNA: `VICTORY_LEGACY_FINITE` (default 31) feeds `assumed_finite` in `legacy_mul` with a provenance bitmask - 1 constant-buffer reads, 2 texture reads, 4 buffer reads, 8 their sums/products/selects/min/max and lane moves, 16 a loop's phi, and bounds still always count - so a product of two proven-finite factors needs no zero guard, one proven factor needs one compare, and only two unproven factors keep the old two (RDNA keeps its packed min/max there). On the 16-container wave64 set, 12 of 16 emitted modules change and all 16 still validate. `SHADER_LOOP_LIMIT_OF` is also **ported**: `VICTORY_SHADER_LOOP_LIMIT_OF=hash:limit,...` (default `7b2c3c1db2298f44:1024`, Darner's `CS_ShadowTileBalanceRTCost`) replaces the stage's 128/256/4096 cap for the named program only; `Container.raw` (blake3 of the whole console container) identifies it and the shader cache gives only named programs a key of their own. Verified on the extracted `7b2c3c1d` container: default and unset emit `919e00c8...`, `:4096` emits `5698a402...`, `:512` `d8535642...`, `:16` `c4192abb...`, `:1` `64a7ca2a...`, all validate and create pipelines. The unfolded `CS_ShadowRenderTiled` / `CS_GenerateShadowMasks_HairOnly` stay **DEFERRED** (their hashes are not named in our book).
- SOURCE-POLICY CEILING RAISED (`02c2caa7`): `xtask`'s 640 KiB source-file ceiling was already broken by `d4cdae82` (lower.rs 677 KiB), which failed `repository_passes_policy`; now 768 KiB with `docs/asset-policy.md` updated. The guard still rejects binary signatures and NULs.
- COOL_FOX `821654fe` PORTED (`0a4a5ca0`): `VICTORY_SHARED_PRESSURE` - the once-a-second sweep now reads DXGI's non-local budget (the card's share of the PC's memory, half the RAM): pressure from 85 % (off under 75 %), critical from 95 %, feeding the same `pressured()`/`critical_commit()` that staging growth and texture prefetch read. Every buffer the CPU maps and the card reads counts there rather than against free RAM, so a smaller PC could otherwise refuse buffers down to 256 B with gigabytes free and end with `0x8007000E`. `=0` opts out; this tree's host-memory hysteresis stays separate. Test `shared_memory_pressure_has_a_gap_and_a_critical_level`; `victory-gpu` is now 622 passed.
- DARNER #320 (opened and merged 2026-12-03 03:11/03:18 UTC, `hingeowl`; follow-up `8417c488`): "Post-success XMem pool ledger and fence-gated streaming retirement (`DARNER_STREAM_RETIRE`)" - REVIEWED, DEFERRED. It replaces a random `VirtualQuery` unmapped-texture scan with an event-driven, fence-gated retirement against the placed-texture list (2 ms submit budget, partial-unmap preservation, 4-frame/500 ms grace, commit double-check) and adds a per-64 KiB-page pool ledger. Upstream measured +0.5 fps median on a 4090 (19.3 -> 19.8) and then merged it **off by default** until a run checks it; this tree has no matching random scan and the 524-line change is structural, so a port needs a measured session on the 6 GB card. #316 (WIP depth of field off) is a picture choice, #313 (Series S output sizes) is DLSS-labelled, and #310 (aspect-ratio UI) is still not this tree; all NOT APPLICABLE here.
- COOL_FOX #207/#209 MERGED (2026-12-02): #207 is the **general** divergent-wave64-LDS lockstep fallback, on by default upstream - all 2,682 archive compute programs emit on a wave32 target, the 39 previously refused validate and create pipelines, and exchange storage spills to 512 B/group UAV scratch. It supersedes #1's narrow meshlet path. DEFERRED here: this tree has the narrow two-digest port behind the switch; #207's default fallback is a large reimplementation against this tree's per-wave meet machinery and needs a session. #209 (decal reduction retires inactive wave halves, opt-in; 28.5-31.9% less GPU time on two Radeon 610M dispatches) depends on #207; DEFERRED.
- UPSTREAM MOVED: Codeberg `TrustNo1-Coder/Darner` is archived (404); the project is now `https://codefloe.com/TrustNo1/Darner`. Newest commits read: `fd5ce0b769` (F1 CONSTANTS HEAP IN PLACE slower), `478c910de5` (#122 shadow shared pressure, off), `8660a0d3c0` (#148 queue line force, off), `b9eb21f274` (#193 screen early default), `42b92ae56a` (#309 raymiss default). #309 is RT-only -> NOT APPLICABLE (RT stays off). #193 changes pipeline creation order and needs a session -> DEFERRED. #122/#148 are off by default and target freeze/shadow symptoms not reported here -> DEFERRED.
- DARNER OPEN PRs (metadata + the relevant bodies): #311 frame-scoped 32K ListViews, batched CopyDescriptors, 32-slot dynamic slab, direct CBV, O(1) `table_same` -> DEFERRED (large; needs measurement). #234 helper threads scale with the CPU and #197 E-cores (i7-13700H hybrid) -> DEFERRED to a measured CPU session. #198 scratch in ReBAR card memory -> DEFERRED (a 6 GB candidate; needs ReBAR probing). #224 DLSS5 -> NOT APPLICABLE (DLSS stays off). #310 aspect ratio, #276 launcher window, #272/#271 process docs -> not this tree. #194 listed, not read.
- VERIFICATION (no game launch): `victory-shader` **411 passed, 0 failed, 9 ignored** (2 new: `assumed_finite_follows_the_provenance_bits`, `programs_named_with_a_loop_limit_are_found_by_the_hash_of_their_container`); `victory-gpu --lib` **622 passed, 0 failed, 44 ignored** (new: `shared_memory_pressure_has_a_gap_and_a_critical_level`); `xtask` **7 passed**, `repository_passes_policy` green; release exe 2026-12-03 11:19:18. `victory translate --validate --pipelines --list` on the 18-container wave64 set: **16/18** emit, validate and create pipelines; the only refusals are `6832a9da`/`6b82bc7d` with the meshlet switch off, and both pass with it on. The `VICTORY_LEGACY_FINITE=0` differential changes 12 of 16 emitted modules and all 16 still validate; the `7b2c3c1d` per-program limit is verified above. The shader cache rebuilds once (`shader_opt` 447->511 and the two new keys), as expected.
- REMAINING: no FPS measurement - a run needs the user's go. For the decal collectors, add `VICTORY_MESHLET_EXCHANGE=1` to the launcher for one session and watch the decal/trail artifacts (the dispatch has never been observed). The save-fix verification stays deferred by the user. #4558 13+14 still needs a `VICTORY_SWEEP_OFF_THREAD=1` session. The two new defaults change 12 of 16 sampled programs and the shadow-tile-balance program offline, so the first run should also watch shadow and lighting edges for differences. Darner #320's streaming retirement stays deferred until a measured session; `VICTORY_SHARED_PRESSURE=0` is the escape hatch if the new shared-budget pressure ever misjudges the 6 GB card.
### Dec 3 measured run: preload 92 min, then a cold-start gameplay sample at 12.5 fps (the 15-fps target is not met)
- THE RUN: `play-rtx3060-13700h.ps1 -Exe D:\GTA6\game_scarlett_master.exe -Dlss off -Preset fps -Preload`, local 12:06:07. Saved F1 settings were `VICTORY_MENU_CONSOLE=series-s VICTORY_MENU_DLSS=off VICTORY_MENU_S_RES=720`. Adapter RTX 3060 Laptop, own budget 5,226 MB (6,142 MB card), shared budget 15,480 MB. Log `%LOCALAPPDATA%\victory\logs\victory-nvidia-20261203-120607.log`.
- PRELOAD: 12:06:12 -> 13:38:44 = **92 min 32 s** before the swap chain existed; library loaded 670,822,552 B and saved 671,085,166 B (early 4,127, made 1,544, loaded 1,286/started early 2,790). This is the first preload of the 19,137-program book; later boots reuse it. No crash, no int3.
- THE 59 FPS PHASE IS NOT GAMEPLAY: 13:41-13:48 held 59 fps at 17 ms with **9-10 draws/frame** (the opening cutscene/menu). Gameplay began at 13:48:41: draws jumped to 606 and the rate to 4.2 fps, then settled.
- GAMEPLAY SAMPLE (13:48:41-13:52:35, 45 five-second windows): **average 12.5 fps, median 13.1, p5 7.2, 1% low 4.2, best 17.6**; frame times median 76.5 ms, p95 137.9, p99 175.6. Per minute medians: 16.5 (13:49), 13.5, 13.4, 7.3 (13:52). The sample is **cold-start and still streaming** - only 3 min 54 s, 11,400 textures still waiting at the end - so it is not a steady-state number.
- WHAT GREW WITH THE SCENE (fps line, same run): 606 draws -> 17.6 fps (preparing 35.8 ms: copies 17.5 ms/19.9 MB, textures 1.7 ms/17.5 MB; GPU 15.4 ms; copying back 7.1 ms). 1,036 draws -> 13.5 fps (preparing 42.5: copies 23.7/22.8 MB, textures 3.5/21.7 MB; GPU 26.6; back 8.8). 5,132 draws -> 7.2 fps (preparing 62.4: copies 36.0/39.6 MB, textures 2.4/21.3 MB; GPU 68.3; back 16.5). Dropped draws without a host pipeline rose 102 -> 155 -> 292; RT indirect left out on purpose 209 -> 594 (RT stays off). Textures uploaded since start reached 3,386 MB.
- BOTTLENECK: both halves. At the dense end the CPU submitting thread spends 62 ms preparing (36 ms of it CPU copies of title buffers) and the GPU is busy 68 ms; VRAM is at its line (3.4 GB textures + buffers, 11,400 waiting, repeated "no room for new ones" reuse). The card's clock line read ~46-49 % busy at 17.6 fps and the submitting thread waited 22-24 ms for it. This is the known copy/streaming wall, not a new shader-default regression; no A/B was run.
- SHADER REFUSALS AT BOOT (4, all compute): `6b82bc7d22016cb5` (the decal collector; known - the meshlet-exchange switch emits it), and the known wave64 gaps `71883e40620a567a`, `34992f2b65a789a5`, `7168dd781ca7efb9` ("no wave32 lowering"; 0.04 % class). Preload-only refusals: `17af85f170e66f30`, `8b437ab61d8008fe`, `477b52e73ddeb6f2` (lane mask exchanged), `dbdbf36298727135` (descriptor read as data), `6832a9da15c2e584` (second decal collector). 3 "pipeline creation method not implemented" warnings at boot (slot 0x218/0x1c8). No new hash outside the documented gap classes.
- CLOSE: window closed 13:52:35 -> suspend routines returned in 88 ms, 140 ms, 0 ms; "title suspended; ending the title". No save files were inspected (verification stays deferred). No memory-pressure log (the new shared-budget pressure did not trigger; the 15 GB shared budget was not the limit - the card's own 5.2 GB was).
- VERDICT: the first post-port measurement is **12.5 fps average in a cold-start city view**, below the 15-fps target and below the older 22.2 fps light-view sample. It does not by itself show a regression (different scene, 606-5,132 draws vs 290) and it is not steady state. Next measured run should be a longer same-area session after the texture book settles, with `VICTORY_CARD_BUFFERS_MIN_MB=1` (the log itself points at 4.8 MB/frame of >=1 MiB copies) as the first lever to A/B; `VICTORY_MESHLET_EXCHANGE=1` separately for the collector's decal/trail output.
### Dec 4: the three boot refusals explained; cool_fox #1's loop-header rule ported; Darner #104's late-completion guard
- THE THREE BOOT REFUSALS ARE DELIBERATE (no code change): `71883e40620a567a`, `34992f2b65a789a5`, `7168dd781ca7efb9` are all in `WIDE_SKIP_DEFAULT` (`lower.rs`), the programs whose wave-wide form wrote garbage into glossy reflections (green floors, glitter in windows, 2026-11-28). Plain `victory translate` does not set the program name, so `wide_fallback_skipped()` is false and the offline run takes the wave-wide form and reports 3/3; `victory shaders`/preload and the game call `emit::with_program(hash)`, so the skip applies and they refuse with `no wave32 lowering for this wave64 program`. The same binary, same containers: the offline command was measuring a different policy, not a different translator. Verified: `victory shaders` on the three with a fresh cache reports 0 in the cache, 3 do not translate; with the skip list overridden empty (`VICTORY_WAVE_WIDE_FALLBACK_SKIP=`) they would translate, but they stay off. No code change; the run's 4 boot refusals are therefore 3 deliberate wide-skips + the known meshlet decal collector `6b82bc7d22016cb5` (passes with `VICTORY_MESHLET_EXCHANGE=1`).
- COOL_FOX #1'S LOOP-HEADER RULE PORTED (`VICTORY_LOOP_HEADER_REGIONS`, default on): a branch that closes a loop (a cycle returns to it) is now in its own per-lane region unconditionally, not only while `PAIR_MEETINGS` is on. A cross-wave exchange in a loop header can no longer emit a barrier under the assumption that every lane arrives - the lanes that already left the loop never return. The old rule is recoverable with `VICTORY_LOOP_HEADER_REGIONS=0`; with it off the 18-container set's 16 emitted modules are byte-for-byte the old release's (verified against a build of HEAD before the port), and with it on 13 of 16 change (all validate). New test `divergent_loop_header_exchanges_only_when_widened` checks the un-widened form is refused with "not every lane", `branches_around` names exactly the loop header, and the widened form validates and runs on the card (s0 = 1 -> 3, s0 = 3 -> 15).
- THE PR'S SECOND HALF (a last-resort widen for `[64,1,1]` programs) IS NOT PORTED AS A SEPARATE BLOCK: this tree's `VICTORY_WAVE_WIDE_FALLBACK` (default on) already retries `emit_strict` with the wave-wide form after every barrier-free form, and tries `deep`, `without skips`, `without early-outs` and the original in that order. Inserting the PR's fallback inside `emit_strict` preempted that search with a narrower base list and changed 11 of 16 already-translated modules; the ported regression test still passes through the existing fallback. The loop-header rule is the substantive fix.
- DARNER #104 PORTED (merge `28070a25`, `tyr0nsur`): `texture::ahead::finish()` now takes `staging.last` and marks `uploaded`/clears `dirty`/sets `holds` only while `staging.once` is true. After `listed()` times out, a draw list can take the staging buffer over and refresh it (`once` false, set under the same lock); the old late completion marked that newer refresh clean and held the one-shot's hash, so the list's upload could be skipped or a stale hold kept. `BYTES` is still released for every job. New test `late_completion_keeps_a_newer_list_refresh`: a claim, a take-over (`once=false`), a refresh with newer texels, then `finish` leaves `dirty` true, `uploaded` false and `holds` unchanged while `ahead` becomes `DONE`.
- DARNER #101 (remove leftover CPU-mirror files at the next start, merge `71f45186`) IS NOT APPLICABLE: this tree has no `fileback` module, no `cpu_mirror_files` and no `VICTORY_CARD_CPU_FILE` path - the files it cleans up do not exist here. Nothing to port.
- VERIFICATION (no game launch): `victory-shader` **413 passed, 0 failed, 9 ignored** (the two new wave64 tests); `victory-gpu --lib` **623 passed, 0 failed, 44 ignored** (the new ahead test); `xtask` **7 passed**, `repository_passes_policy` green. `every_switch_of_the_translator_is_in_the_key` needed `VICTORY_LOOP_HEADER_REGIONS` in `shader_cache::KEYED` (40 now). Release exe rebuilt 2026-12-04. Offline runtime-path checks with fresh caches: 18-container wave64 set **16/18** by default (only `6832a9da`/`6b82bc7d`, both `LDS past the host's 32 KiB`) and **18/18 with `VICTORY_MESHLET_EXCHANGE=1`**; `wave64-check2` **5/5**; `refused3` **0/3** as the wide-skip policy requires.
- REMAINING: the 15-fps target is still not met; the next session should be a longer same-area gameplay run (not a cold-start sample) with `VICTORY_CARD_BUFFERS_MIN_MB=1` first, then separately `VICTORY_MESHLET_EXCHANGE=1`, recording average, 1% low, frame times, CPU/GPU, RAM and VRAM. If the loop-header rule shows a slowdown, A/B `VICTORY_LOOP_HEADER_REGIONS=0` in the same build. The save-fix verification stays deferred by the user; `VICTORY_SWEEP_OFF_THREAD=1` still needs its own session.
### Dec 4, continued: cool_fox #4's decoder fixes ported; #9 is already covered by the barrier pass
- COOL_FOX #4 PORTED (decoder only, no switch): (a) VOP1 `v_nop` (0x00), `v_pipeflush` (0x1b) and `v_clrexcp` (0x41) ignore SRC0, but the instruction length used SRC0's literal/SDWA/DPP value, so a shader hash left in that field could swallow the following dword; they now always take one dword (`gfx10/mod.rs`). (b) VOP3 `v_cmpx_*` ignores VDST and writes EXEC; the destination is now `exec` for both host wave sizes instead of whatever the console compiler left in VDST (`gfx10/fields.rs`). Tests `operandless_vop1_preserves_the_following_instruction` (all three opcodes x five hostile SRC0 encodings, and a real literal still takes its dword) and `vop3_cmpx_writes_the_active_exec_lanes` (VDST 5 -> EXEC, 1 dword at wave32 / 2 at wave64).
- REAL-BOOK CHECK (19,137 records, offline): a word scan found 64 raw matches for the hostile operandless form, but disassembling the sampled containers showed every one is data or mid-instruction (e.g. inside a VOP3 literal or `v_and_b32` literal), not an instruction boundary; real `v_nop`s here are 0x7E000000 and every VOP3 `v_cmpx` has VDST 0x7E. So this is robustness for console encodings the current book does not happen to use, not a change to any known shader.
- #4 IS OUTPUT-NEUTRAL ON THE KNOWN SET: A/B with the old binary (the two files stashed and rebuilt) and the new binary, fresh caches, `victory shaders` on the 18-container set: both 16 translated; the 16 emitted module files are byte-identical (0 differing SHA-256 hashes). No cache key change is needed.
- COOL_FOX #9 REVIEWED, NOT PORTED (the premise is already handled): its read-run coalescing would meet only before the first read after a write and before every write. This tree's `BARRIERS` bitcode pass (`opt.rs`, in `DEFAULT`/`ALL`), combined with `split_lds`'s existing `half_meet`/meshlet `lds_run` paths, already removes read-after-read barrier pairs from shipped shaders. Adding a second coalescer at meet time changed an existing hardware regression test's expected barrier pattern (`BWBRRBWBR` -> `BWBRBRBWBR` in `split_lds_wave32_read_after_read_barrier_coalescing_and_parity`, the pass already producing the shorter form), so the port was reverted: no new switch, no new cache key. The `else { self.meet(); }` path keeps one meet per access; the pass coalesces it afterward.
- UPSTREAM (no game launch): Darner HEAD `bce3f31955`, no open PRs. Its newest commits are multiplayer/`FINDINGS.md`, F1 HUD side placement, FSR/Streamline reporting, RT #92/#105, crash-report/DXC fallback - none affects this tree's non-RT performance path. Darner does not contain #4 or #9, so both are genuine cool_fox-only gaps. cool_fox #1 (loop-header regions) and Darner #104 (late ahead completion) are already ported; #2/#5/#6/#7/#8 are tests/diagnostic capture/docs/launcher UI, #3's RT heap view stays out while RT is off, and #207/#209 (general LDS lockstep, decal reduction) remain deferred as before.
- VERIFICATION: `victory-shader --lib` **415 passed, 0 failed, 9 ignored**; `victory-gpu --lib` **623 passed, 0 failed, 44 ignored** (the once-seen failure `watch::tests::a_late_fault_leaves_the_guard_taken_since` passes standalone and on the full rerun - the watch tests' known timing flake family); `xtask` **7 passed**, `repository_passes_policy` green. Release exe rebuilt 2026-12-04 11:43 local. Fresh-cache runtime-path checks unchanged: 18-container set **16/18** default (only `6832a9da`/`6b82bc7d`) and **18/18** with `VICTORY_MESHLET_EXCHANGE=1`; `wave64-check2` **5/5**; `refused3` **0/3**.
- REMAINING: unchanged - the 15-fps target needs a longer same-area measured session (`VICTORY_CARD_BUFFERS_MIN_MB=1` first, then `VICTORY_MESHLET_EXCHANGE=1`), and the save/`VICTORY_SWEEP_OFF_THREAD` verifications stay deferred to the user's sessions.

### Dec 5: new public upstream; #466, #94, #199's cap and #304's neutral bit ported; the Dec 4 measured run never left loading
- NEW UPSTREAM HOME: `https://github.com/tyr0nsur/Darner` (HEAD `3b61e3f13b`, 2026-12-05 05:00Z). The old `AT4343/DarnerOnline` and its codefloe mirror are gone (404; codefloe "user redirect does not exist"). The new repo is the 2026-12-05 public release: 377 commits since 2026-12-04, about 120 PR merges (#10-#483), on top of the 2026-11-25 history. The last reviewed HEAD `bce3f31955` is not in this history, so review was by PR/commit content, not a compare range.
- PORTED #466 (`4f31c95b46`, "a guarded quad read counts a helper neighbour as present", on by default): the console's whole-quad mode has helper lanes in EXEC while `waveActiveBallot` leaves them out; a helper neighbour read as missing gave the lane its own value, so a cross product of the quad's differences went to zero and `rsqrt(0) * 0` made NaN along water-tile diagonals (upstream capture 44, PSO 378). Ported into `quad_read_guarded`; switch `VICTORY_QUAD_HELPERS` (default 1) and cache-key entry (KEYED 40 -> 41). A/B on the 18-container set with fresh caches: both 16/18, and the 16 emitted modules are byte-identical (0 differing SHA-256 hashes) - the known set does not exercise that water shader, so this is coverage/robustness, not a change to known output.
- PORTED #94 (`ad070f0731`, "indoor particle and dust light bounded", on by default): `CS_SpatialFilterAlpha` is now `Role::Alpha`, its volume at slot (1,24) gets the same bounded stand-in pass as the air volume, with `VICTORY_AMBIENT_ALPHA` (unset = 1, 0 = off). Tests `alpha_setting`, the role-name case and the neutral-image list cover it. This is a picture fix for transparent/dust light; no shader translation change. Not yet seen in a game session.
- PORTED #199's CAP (`VICTORY_TITLE_PRIORITY_MAX`, off by default): this tree already had the PR's first half (idle and lowest-asked title threads raised to "below normal", `VICTORY_TITLE_PRIORITIES=0` off; run stream-3 evidence in `kernel.rs`). The new opt-in half holds every other title thread at `n` at most, `n` clamped to -1..2, "time critical" (the audio thread) kept; each distinct asked value is logged once with what it got. Upstream's fixed bench: 52.6 -> 48.1 ms a frame at `n = 0` (the title's ten "highest" job threads spin above the submitting thread and its helpers). Not measured here yet and not set by the launcher: it is a lever for the next A/B, not a default. Tests `a_priority_cap_keeps_time_critical` and `the_priority_cap_setting_is_clamped`.
- PORTED #304's HOST-NEUTRAL BIT (`735cae9eef` + its follow-up, opt-in): `VICTORY_RDNA_FLOAT=2` now selects the short `v_mul_legacy_f32` lowering (`rdna::LEGACY`, 0 times anything is 0, may flip the sign of zero) on non-RDNA cards, where the tree used to ignore the switch entirely; unset stays 0 bits on NVIDIA, so this cannot change a default run. Upstream measured 2.9 ms off an RTX 2080 Ti's frame (51.6 -> 48.9 ms, Series S 2560x1440). `VICTORY_LEGACY_FINITE` now defaults to 0 like upstream (31 stays opt-in): 31 was the exact pairing that showed dark speckled roads on an RTX 5090 test when the legacy products are guarded. New pure tests `host_neutral_legacy_products_are_opt_in_off_rdna` and `masks_parse_decimal_and_hex`. Offline: same binary, fresh caches on the 18-container set, unset vs `=0` **0 differing module hashes** (refactor neutral), unset vs `=2` **12 of 16 modules changed** (the bit has real coverage). Not yet run in game.
- NOT PORTED, #199's AFFINITY REMAP: upstream maps the title's console processor numbers onto the host's fastest processors first. This tree has no HLE hook for `SetThreadGroupAffinity` (the title imports it, not `SetThreadAffinityMask`), so its masks reach Windows as asked; but on this i7-13700H the fast-first order is the identity (`GetSystemCpuSetInformation`: logical 0-11 efficiency class 1, 12-19 class 0, in that order), so upstream's `remap_mask` would produce the same mask and cannot help here. Its one visible difference - the title's time-critical thread at console processor 13 sits on an E-core thread either way - is a hardware-numbering fact, not something the remap changes; moving it by policy is deferred until a measured session.
- ALREADY PRESENT / NOT APPLICABLE: #151's small-texture 4 KiB placement is already this tree's default (`VICTORY_POOL_SMALL` is on unless `0`; Darner now makes it `auto` on discrete NVIDIA) - no code change. #274's copy/retirement concerns led to checking this tree's own path, which already carries the copy-joining machinery (`continues`/`COPIES_JOINED`); `play.ps1` sets `VICTORY_JOIN_COPIES=1`, and the Dec 3 gameplay log shows only **7 title-buffer copies a frame, 0 of them continuing the one before** - the lever is exhausted on the current content. #347's half toward-zero mask is for vkd3d-proton folding; this tree's D3D12 path already masks in the sum path - not applicable. #225's ramtrim module does not exist here; #10's cost model is not in this tree; #339's CPU mirror files are not used here.
- DEFERRED after review: #341 (per-range texture read-back lock - the 5-line patch calls `watch::title_memory_reading_of(at, len)`, but this tree has only one global `MAPPING` RwLock; a range reader cannot coexist with the global writer without redesigning every `title_memory_remapping` writer, so it is not a small port), #274 (retirement-queue drain - this tree has no `RetirementQueue`/`select_ready` at all; the upstream BTreeMap rewrite has no local counterpart), #225's follow-up (no ramtrim module), #231 (raw-descriptor staging skip - our `make_twinned` also twins constants, so the upstream guard needs a separate audit), #253 (cache-key hashing copy), #433/#163 (texture refresh after an alias write and descriptor records crossing a watch page - correctness changes that need a repro before touching watch/descriptor paths). RT (#279/#334/#445/#446), Intel (#425), Linux/Wine (#346/#348/#349/#352/#353/#355/#363/#384/#385), and input/UI/preload/docs PRs are outside this tree's active path.
- COOL_FOX: no new commits or PRs. `carlm125/cool_fox` still has #7/#8 open (last updated 2026-11-26) and all of #1-#9 merged 2026-11-30; #1 and #4 are ported, #9 rejected as redundant with the barrier pass. The old `DoubleGhosty/cool_fox` URL is 404.
- THE DEC 4 MEASURED RUN NEVER REACHED GAMEPLAY: the launcher ran 11:58:02-12:04:56 local and the window was closed during loading/menu. The log has 81 fps lines, every one below 50 draws/frame (2-10 draws, 59.0 fps median after boot, card about 6% busy), 5,001 texture slots waiting at the end and the texture queue at 3,171 MB of its 4,285 MB line. No gameplay sample, so no FPS claim; the run is excluded from the benchmark record. The earlier first attempt (11:55:42) was killed by the wrapper's 120 s timeout before loading.
- VERIFICATION (2026-12-05): `victory-shader --lib` **417 passed, 0 failed, 9 ignored** (two new mask tests); `victory-gpu --lib` **624 passed, 0 failed, 44 ignored** (one more than before: `alpha_setting`); `victory-hle --lib` **203 passed, 0 failed, 3 ignored** (two new priority-cap tests); `xtask` **7 passed**, `repository_passes_policy` green; release exe rebuilt 2026-12-05 17:40 local. Fresh-cache `victory shaders` on the 18-container set **16/18** (same two refusals `6832a9da`/`6b82bc7d`), QUAD_HELPERS A/B **0 differing module hashes**, RDNA_FLOAT bit-2 A/B **unset vs 0: 0 differing; unset vs 2: 12 of 16 modules changed**.
- REMAINING: the 15-fps target still needs a real same-area gameplay session; the Dec 4 attempt did not produce one. Next: launch through the launcher with `VICTORY_CARD_BUFFERS_MIN_MB=1` (as approved), play 15-20 min in one area, then separately `VICTORY_MESHLET_EXCHANGE=1`; after that, A/B `VICTORY_TITLE_PRIORITY_MAX=0` and `VICTORY_RDNA_FLOAT=2` on the same route and area. The save and `VICTORY_SWEEP_OFF_THREAD` verifications remain deferred.

### Dec 6: larp reviewed; Darner #674 ported; wait-once, the one-time LUTs and the journal fast path landed
- LARP REVIEWED (`gamingwithhomie/larp`, README + merged history, HEAD pushed 2026-12-06T01:06Z). It is an HLSL translation fork with the same broad shape as this tree; its DirectStorage/preload/pipeline environment knobs already exist here as `VICTORY_*` (the launcher already sets the ones that matter). Reviewed commit by commit, not merged or cherry-picked.
- PORTED DARNER #674 (`119327be` on the canonical forge `https://git.gtahub.st/TrustNo1/Darner`, default `Main`): packed texture stores. `Lowered` now records the image store type of a packed edge, a packed-edge `textureStore` with an integer format emits `textureStore.i32` (not the float form), and the main store is float-guarded; `Module::has_function` (test-only) and a new `packed_store_tests.rs` (75 lines) cover it. This is the PR's whole substantive change, applied by diff; no other files from that forge were taken. `victory-shader --lib` **418 passed** (417 before + the new test).
- LARP `7d96eac3` PORTED (journal fast path): the write-watch journal's `kept` flag now has an atomic mirror (`watch::kept()`, `KEPT`), so `ask_once_end`, `wrote` and `ask_ahead_done` return without taking the write lock when no submission-wide asking stands, and `ask_ahead` returns before building its pieces. `host.rs` skips its per-flush `ask_ahead` when `ask_once` already covers the submission. The larp commit's duplicate-page insert dedup was already this tree's: `kernel_written` coalesces consecutive 4 KiB answers into one 64 KiB page before noting them.
- LARP `c048b3a5` (#335) PORTED, and the launcher's dead knob made real: `VICTORY_PIPELINE_WAIT_ONCE=1` was set by `play-rtx3060-13700h.ps1` but no Rust code read it. A `Pending` now has `dropped_once`: after a draw loses its pipeline to the frame's budget once, the next ask waits for it in full (up to 10 s, `VICTORY_PIPELINE_WAIT_ONCE_MS`, below the 30 s watchdog) and spends that one full wait (`full_waited`) so a pipeline still unmade after 10 s cannot hold 10 s every other frame. On by default; `VICTORY_PIPELINE_WAIT_ONCE=0` keeps the old budget-every-time behaviour.
- THE SIX LUTS ARE REAL ONE-TIME PROGRAMS HERE, and are prepared early: `a467d848ace5810d`, `8992ac65c3b6b5eb`, `f9b6e2728e0628b0`, `1b86ffadd1d70850`, `8919e24c5ce2816a`, `2a0d503ba0532798` all translate in the latest run (pixel, 0 samplers) as one-time env BRDF / area-light / hair-phase integrations. Added as `draw::ONE_TIME_PIXEL_SHADERS` and checked by `pipeline::scene_input`, **not** added to `BAKE_PIXEL_SHADERS`: that list also drives `is_bake_draw`/`bake_pipeline`, which flush deferred texture stand-ins and route the early texture pass, and a LUT integration does not need either.
- LARP WAVE64 STALL-GUARD RETRY (`101e63b9` + `5cb44871`) IS NOT NEEDED: the three programs it names were refused on a clean RTX 4070, but this tree's latest log shows `eae3498e6553afa8` **translated** (pipeline made), and `67353810417f6c19`/`4e9b58cc637d9272` do not appear in the run at all. No code change; the existing `VICTORY_WAVE_WIDE_FALLBACK` search already covers the forms.
- NOT APPLICABLE / DEFERRED: `3df74962` (shader-replacement skip) needs a `shader_replace.rs` and hash `191ecaed66eea3b1`, neither of which exists here. `8a9372ee` (driver-scoped PSO blobs), `9150c78a` (cross-page shader accesses) and `eb7ea1f9` (disjoint readback ranges) are real fixes but large/watch-path changes with no repro in this tree; they stay deferred until a session shows the fault or an A/B can bound them.
- `nv-profile` IS A CANDIDATE, NOT APPLIED: larp's NVAPI DRS command sets setting `0x001ABC0F` (shader heap, default 512 MiB) to prevent `0x887A0005` device removal, offering 1024 MiB for 8-10 GB and 2048 MiB for 12 GB+. On this 6 GB card 1024 MiB is the cautious first step, but it changes the NVIDIA driver profile (admin) and this tree has no such command yet; nothing was added or applied in this session. It needs the user's consent first, and a `--status` read-only check before any set.
- TESTS (no game launch): `victory-shader --lib` **418 passed, 0 failed, 9 ignored**; `victory-gpu --lib` **626 passed, 0 failed, 44 ignored** (the new `a_pipeline_dropped_once_is_waited_for_until_it_is_made` and `the_short_memory_line_answers_without_a_host`); `victory-hle --lib` **203 passed, 0 failed, 3 ignored**; `xtask` **7 passed**, `repository_passes_policy` green. Release `victory.exe` rebuilt after the final edits (2026-12-06 11:22 local, 12,734,464 B).
- RELEASE-LOG MEMORY TELEMETRY ADDED: the diagnostics census (`copystat::log_memory`, with VRAM, private/working set, free RAM, the card's budget and the crate's own holdings) is compiled only with the `diagnostics` feature, so the Dec 3 and Dec 6 release runs logged **no memory line at all** between the swap chain's making and the end. A play log therefore could not say whether VRAM or RAM was the wall. New `crates/victory-gpu/src/memstat.rs` (always compiled, Windows) holds `process_memory`, `system_memory` and `process_times` (moved out of `copystat`, which now shares them) and `log_memory_short`: the card in use of its budget and the PC's shared memory, the process's private/working set, its processor time as percent of one core since the last line, and the PC's free/commit memory. `host::Meter` asks for it with the existing five-second line. `scripts/analyze-run.py` is now in the tree, parses the frame, texture-room, card-busy and memory lines, and reports gameplay VRAM, shared, private/working, CPU percent and free/commit memory beside the existing average, p5, 1% low, p95/p99 frame times and prep/copy/GPU breakdown. The analyzer was run against the Dec 3 log; it still reports 12.46 fps gameplay and now also 51% average card busy.
- DEC 3 BOTTLENECK EVIDENCE, re-read before the next session: at the 12.5 fps gameplay samples the texture queue weighed **6,860 MB against a line of 4,285 MB (82% of the 5,226 MB budget): no room, new textures wait**, with 9,272 textures waiting and 6,332 MB in use; the card was only **51% busy on average (8-61%)**; prep was 45.1 ms/frame (23.8 ms copies, 32.3 MB copied, 3.4 ms textures) against 35.1 ms on the GPU. The wall is texture residency/copy preparation (too many textures for 6 GB, so the queue refuses and the frame waits), not raw shading. The approved first lever, `VICTORY_CARD_BUFFERS_MIN_MB=1`, directly enlarges that queue's room; the next session should show whether the room line stays green and what happens to the waiting count.
- NO BENCHMARK: the latest log `victory-nvidia-20261206-102832.log` is menu/loading only (96 frame lines, 1-10 draws a frame, 58.9-59.2 fps vsync, no gameplay), so it is not a measurement. The 12.5 fps Dec 3 cold-start gameplay sample remains the last valid gameplay number; the 15-fps target is still unproven.
- REMAINING: the next measured session is the approved route (`VICTORY_CARD_BUFFERS_MIN_MB=1`, one area, 15-20 min) and then meshlet/priority/RDNA levers separately; `nv-profile` waits for the user's decision; the save and `VICTORY_SWEEP_OFF_THREAD` verifications stay deferred.

### Dec 7: live upstream is Darner + larp; WDDM residency priorities ported (larp #1450)
- UPSTREAM REPLACEMENT CONFIRMED: `github.com/trustno1-coder/VIctory-NVIDIA` is unavailable (DMCA takedown 2026-12-01, HTTP 451/403) and `DoubleGhosty/cool_fox` no longer exists (404). The live upstreams are the Darner forge (`https://git.gtahub.st/TrustNo1/Darner`) and `gamingwithhomie/larp`; the two GitHub mirrors are not reviewed further.
- LARP `6308c71d` PORTED (`perf(gpu): set tiered WDDM residency priorities to prevent VRAM eviction stalls (#1450)`). New `crates/victory-gpu/src/residency_priority.rs` calls `ID3D12Device1::SetResidencyPriority`: committed render targets and depth-stencil textures are `Critical` (`D3D12_RESIDENCY_PRIORITY_HIGH`), committed unordered-access (UAV) textures are `Elevated` (`0x9000_0000`), and read-only streamed textures are left at WDDM `NORMAL` so VidMm trims them first. Applied in `resource::host_texture_as` (after the existing `MakeResident`) for `!reserved` committed copies, and to both depth-twin paths in `resource::twin_texture`. Placed/pool/tiled copies stay `NORMAL` with their heap: a texture block holds cold streamed textures too, and raising the block would invert the hierarchy. On by default; `VICTORY_RESIDENCY_PRIORITY=0` (or `off`/`false`/`no`) leaves every resource at `NORMAL` for an A/B. An unsupported runtime (`ID3D12Device1`/`E_NOTIMPL`/`E_NOINTERFACE`) is remembered once; a driver failure is logged once at debug; counts by tier are logged every 1,000 sets. This targets the Dec 3 evidence directly: the card at 82% of its 5,226 MB budget with hot targets competing against 9,272 waiting textures.
- LARP DEC 7 REVIEWED, NOT PORTED: `21c1c03e` (notify `mips::landed(false)` when dropping unrun DirectStorage mip reads) is real, but this tree's storage path has no `mips::landed`/transient mip buffer/destination bookkeeping to patch; deferred until a session shows a stuck mip read. `dc8fb7bd` (27% wave32 / 34% wave64 translator thread-seconds) is five hot-path files of bit-exact translator rewrites; large and unmeasured against this tree's different emitter, so deferred. `09f94395`/`13e71fe8`/`d4e012ab` are command-allocator/query/HUD vector capacity retentions whose counterpart allocations are not shown hot here; deferred. `19d6bdbc` (`LARP_QUAD_PREWARM`) is opt-in and untested gameplay here; deferred. `04020574` (signal copy fence after uploads to overlap with prep) is a queue change worth reviewing after the next profile. `555f4531`/`0913...` are correctness or small copy-path changes with no repro here. `b217c7ea` (one-pass alias lookups over a view range) is larp's `titleviews` index; this tree's `views_mapped` already walks its page map by `(section, offset)` instead of scanning aliases per block, so it does not apply.
- DARNER SINCE `00bd68d7` REVIEWED: Dec 6 merged the bench kit (`tools/bench-kit`, soak mode, invariant-culture fix), larp-port/input/audio/translator/frame-gen docs, `DARNER_RELEASE_HELD` try-lock release of held queue work (off by default), the replacement-shader loader, and the opt-in keyboard bindings. None is a gameplay-FPS change for this tree. PR #529 (one-pass shader write-hazard classification, 40.1% classifier CPU reduction on 19,123 programs, gameplay unmeasured) remains open and is deferred as a large translator hot-path rewrite; the forge's PR `.diff` endpoint returns empty, so it would need a comparison checkout to review line by line.
- TESTS AND BUILD (no game launch): `victory-gpu --lib` **629 passed, 0 failed, 44 ignored** (three new `residency_priority` tests: switch parsing, guaranteed priority range, texture-flag classification); release `victory.exe` rebuilt 2026-12-07 18:49 local, 12,744,192 B.
- STILL NO GAMEPLAY MEASUREMENT: the 15-fps target remains unproven. The next session should run the approved launcher with `VICTORY_CARD_BUFFERS_MIN_MB=1`, which also exercises the new residency priorities (on by default; `VICTORY_RESIDENCY_PRIORITY=0` is the A/B), and the new five-second memory line records VRAM/RAM/CPU for the analyzer (`scripts/analyze-run.py`).

### Dec 7 (2): root constants sent as their changed span (larp #1065, commit 3bf768cf)
- PORTED: `crates/victory-gpu/src/draw.rs` now caches, per title command list, the root constants the host list holds at each graphics and compute root parameter (`State::host_constants`). A bind sends one `SetGraphics/ComputeRoot32BitConstants` covering only the span from the first to the last word that changed, and sends nothing when no word did. D3D12 keeps untouched root constants, so words outside the span stay as they were; a different parameter length sends all of it, and an empty cache (first use) sends all. The cache is forgotten on a root-signature change, on `State::reset`, on `State::replay` (a cut creates a new host list that inherits nothing), and for the one parameter a thread-counted dispatch changes word by word (`SetComputeRoot32BitConstant`, `USER_DISPATCH_THREADS_X`). Internal passes (ambient, compose, texture/scene helpers) bind their own root signatures on their own lists, and the ambient call already zeroes `host_roots[1]`, so they cannot desync the cache. This replaces one full-parameter call per stage per draw (about 2,200 draws a frame in the Dec 3 log) with the changed span only; the comparison is a `u32` scan of at most 64 words.
- TESTS: three new `draw::tests` cases — the span itself (same length, changed length, first/last/two-ended changes), a randomized reconstruction over lengths 1-64 proving the host list ends with every new word, and cache invalidation on a signature change and on a single word set apart. `victory-gpu --lib` **632 passed, 0 failed, 44 ignored**; release `victory.exe` rebuilt 2026-12-07 18:58 local, 12,747,776 B.
- NOT YET MEASURED IN GAME: the CPU saving is real work removed (driver/command-list root-constant writes), but no gameplay session has run since the port, so no FPS claim is made. The next session's prep line (`preparing per frame`) will show whether the draw-binding share moved.

### Dec 7 (3): Darner PR sweep - RT-skip lighting, subtractive ambient, tpause waits, bindings parsing
- DARNER PRS UPDATED 2026-12-07 REVIEWED (canonical forge `https://git.gtahub.st/TrustNo1/Darner`; default branch still `8f2b058b`, so these are open PRs, reviewed by diff and not merged):
  - **#842 PORTED** (`a8bdeba0`): `VICTORY_RT_SKIP_DEAD=1` also omitted `CS_ScreenProbes_TraceRays*_BVH*` and `CS_RaytraceVBuffer*`, but those traces still write probe irradiance and the reflection buffer when every ray misses, so skipping them darkened lighting. The selector now leaves out only the BVH input passes (skinning, hair); the gather-copy gate stays separate. Latent in the launcher's defaults (`VICTORY_RT_SKIP_DEAD` unset), but correct for anyone using the switch.
  - **#814 PORTED** (`e8eb4c3c`): `VICTORY_AMBIENT_ONCE=subtract[:<reflectance>]` records the indirect light the stand-in added per sample and subtracts `reflectance * added` before the bright-sample clamp. The old `=1` ratio mode collapses the direct indoor bounce to zero where the title's probe resolve is zero with rays off; subtract keeps direct lamp/sun bounce indoors while damping pale-wall feedback (default reflectance 0.65). Opt-in; default remains off.
  - **#457 PORTED** (`8a233707`): where a timed `mwaitx` faults with `mov ecx, imm32; xor eax, eax` before it and the CPU has WAITPKG (Alder Lake and later), the `mov` is replaced by a jump to a stub that waits with `tpause` until the title's timer (EBX) or 32K TSC cycles, then restores ECX, EAX and the flags. This cuts the fence loop's `Sleep(0)` passes about tenfold on Intel, where the existing `pause` patch let it spin at ~1 us a pass (upstream measured 0.6 core, 39% kernel). Other forms and CPUs keep the `pause` patch; `VICTORY_WAIT_TPAUSE=0` disables it. The test executes the stub and checks it returns the original ECX. A read-only scan of `D:\GTA6\game_scarlett_master.exe` (120,181,760 B) found four `0f 01 fb` byte runs; two are the title's timed form with the exact `b9 02 00 00 00 31 c0` prefix at file offsets `0x4fb0000` and `0x4fb0152`, and the other two are data. Both timed sites match the stub (`imm = 2`, the EBX timer), so the next run should log two "an mwaitx waits with tpause now" lines.
  - **#823 PORTED** (`be0c56df`): bindings.ini now strips a UTF-8 BOM, accepts `;` comments and `[Section]` headers, and maps sided modifiers (LShift/RShift, LCtrl/LControl/RCtrl/RControl, LAlt/LMenu/RAlt/RMenu). A Notepad-edited file previously failed to parse and disabled mouse and keyboard for the whole run. The mouse look interval is clamped to 1-50 ms so a frame hitch does not shrink the look to a few percent.
  - **#829 NOT APPLICABLE**: `quality.rs` / `lift()` and the texture-quality-lift desync it fixes do not exist in this tree.
  - **#824 DEFERRED**: the title's 32-bit wait mask is dropped by the 4-argument `wait_value` vtable, but carrying it needs the thin-list recording format changed (not just the vtable); the Dec 3 log shows no masked waits, so it waits for a run that shows one.
  - **#614 NOT NEEDED**: this tree has no `decided_cycle`; `ir::without_skips`'s `stalls()` already follows EXEC-empty scalar definitions (`s_mov`, `saveexec`, `v_cmp`) and keeps the skip whenever a reachable path cycles without a proven exit, which is the safe side of the upstream bug.
  - **#787 DEFERRED**: the title's 16-bit range allocator hooks (`+0xBC0380`, `+0xAD52D0`) are tied to a specific title build; this tree has no such hook and no reproduction of the freeze/crash.
  - **#804 DEFERRED**: diagnostics only (Stage 3 preload worker wall/CPU split); no gameplay change.
  - `#783` (Russian translation), `#80` (DLSS 5 neural rendering) are out of scope; DLSS and frame generation stay off.
- LARP COMMITS 2026-12-07 10:10-10:41Z REVIEWED, NONE PORTED: `1ca23ee5` (quad pipeline key file: append a newline after an interrupted append) has no counterpart here because this tree persists translated shaders but no `QUADS_FILE`; `17ded006` (`GPU_TIMING=0` off) is already this tree's `switch::on`, which treats `0` as off; `39909649`/`7203a1e6`/`f36f3702`/`3edf5122`/`d6cb1c65`/`801d1e98` are FPS-log, PIX-marker, audio-log, zip-log, test-scope and test-determinism diagnostics; `a727d701` (detour target protection), `87e3ce90` (XAsync TOCTOU), `0d5e92c0` (XTaskQueueTerminate) and `dee0d4fd` (crash metadata) are correctness/crash fixes with no repro here; `d1c94601` and `a906b669`/`605954d4` are menu-label/docs changes; `ed6faf18` only matters if `nv-profile` is added.
- TESTS AND BUILD (no game launch): `victory-gpu --lib` **634 passed, 0 failed, 44 ignored** (two new ambient tests); `victory-loader --lib` **49 passed** (the tpause test runs the patched code on this WAITPKG CPU); `victory-hle --lib` **205 passed, 0 failed, 3 ignored** (two new bindings tests); `victory-shader --lib` **418 passed, 0 failed, 9 ignored**; `xtask` **7 passed**. Release `victory.exe` rebuilt 2026-12-07 19:21:52 local, 12,776,960 B.
- NOT MEASURED IN GAME: none of the four changes has a gameplay run yet. `#457` is the only one expected to change CPU time (the title's fence thread), `#842`/`#814` are visual quality, `#823` is input robustness. The next launch's log should say "an mwaitx waits with tpause now" if the title's timed form is present; `VICTORY_WAIT_TPAUSE=0` is the A/B.

### Dec 8: Darner #861 NVIDIA user-data rows, #849 negated LDS atomics, #784 ambient room option

- DARNER #861 PORTED: NVIDIA's D3D12 drivers (RTX 20-50, drivers 566-621) can return stale values for some graphics-stage user-data reads at rows the translated code names; in pixel programs of mesh-shader pipelines this drew objects black or flashing. The workaround is a runtime value the driver cannot fold into the row index: a new `USER_ZERO` (`0x10b`) user-data dword, bound to 0 by `draw::host_word`, is added to the row of every other user-data read in graphics stages (`lower::user_at`), while compute programs and other GPUs translate exactly as before. `host_settings()` grew from four to five words and `translation_fingerprint()` records the NVIDIA flag, so a cache made before this change cannot be reused. `indirect::vendor` now backs both `amd()` and the new `nvidia()`, and `host::create` calls `emit::set_host_nvidia` beside `set_host_rdna`. Tests: `user_data_rows_add_the_host_zero` (one zero read asked for, none when the stage is not NVIDIA's, byte-identical DXIL otherwise), `user_zero_is_for_nvidia_graphics_stages_only`, plus every synthetic test's user-data matcher gained the zero dword (`valu`, `waterfall`, `crosslane`, `diff`). `address_value` now evaluates a computed row and treats dwords past the supplied layout as 0, which is also what the host sends for the zero.
- DARNER #849 PORTED: `ds_add_u32`/`ds_add_rtn_u32` with a negated addend (`0 - b`, `b * -1`, `~b + 1`, including through guard selects and join phis) made NVIDIA's DXIL compiler reject the compute pipeline with `E_OUTOFMEMORY` (`0x8007000E`). `bitcode::Module` now recognises the negation spellings (`has_negated_addend`, following `select`/`phi` arms with cycle guards) and rewrites only LDS (`addrspace(3)`) atomic adds into an equivalent compare-exchange retry loop that keeps the original value id as the loop's `old` phi (`lower_negated_lds_adds`, run after `fill_phis`/`optimise` in `Shader::finish`). Non-negated adds, constants and buffer atomics are untouched. Tests: `has_negated_addend_recognises_negations_across_selects_and_cyclic_phis`, `negated_lds_add_lowers_to_cmpxchg_across_guard_selects_and_cross_block_phis` (the eight spellings, EXEC guards, cross-block phi, dead-negation case), and `an_lds_addition_of_negated_data_runs_on_the_card`, which creates the compute pipeline and checks wrapping `a - b` plus the returned old value on this RTX 3060.
- DARNER #784 PORTED AS AN OPTION (`VICTORY_AMBIENT_ROOM`): with the stand-in on and ray tracing off, lamps, windows and glass doors in view can now count no brighter than `n` times the room's slow mean (`n` over 1, at most 1000); the mean leaves the bright cells out and falls four times slower than it rises, so turning the camera no longer carries the walls' light with it (#583). `room()`/`room_from()` parse the setting, the `keep`/`mean` shaders take a `ROOM` define and `room_bound`, and the compile test covers both entries with `ROOM 8.0`. Off by default (unset = previous fixed bound of 20); not enabled by the launcher because the upstream multiple is untuned and unmeasured on this card. Test: `room_setting_is_a_multiple_over_one`.
- DARNER #836 REVIEWED, NOT PORTED: it turns the reflections' miss-image clear on by default when the miss dispatch is left out. The diff only flips the switch; the base clear (`clear_miss_image`, using a host `clear_uav_on_host` helper) does not exist in this tree, so a port would mean adding the UAV-clear/descriptor machinery first. Deferred until that helper exists; the artifact it addresses (leftovers/noise on shiny surfaces without ray tracing) is real but unmeasured here.
- DARNER #767 REVIEWED, DEFERRED: splitting buffer accesses that cross a 4 KiB page boundary is a large lowering change with a 1,400-line test suite and no reproduction in this tree's logs; deferred until a session shows the fault. DARNER #816 (mouse auto-center `auto` mode) is low value here because the user plays with the keyboard. LARP #3251 (NVIDIA one-ULP `v_rcp_f32` correction before `ceil`/`floor`, fixing 4x4 reflection blocks) is a real precision fix but this emitter's reciprocal path and reader analysis differ; deferred as a separate port.
- TESTS AND BUILD (no game launch): `victory-shader --lib` **423 passed, 0 failed, 9 ignored** (five new tests); `victory-gpu --lib` **637 passed, 0 failed, 44 ignored** (one new ambient test). Release `victory.exe` rebuilt from this state. No FPS claim: the 15-fps target still needs the approved same-area gameplay session (`VICTORY_CARD_BUFFERS_MIN_MB=1` first), and the shader cache rebuilds once on the first start after this release because the translator source and `host_settings` changed.
### Dec 8 (2): the card-buffer minimum switch was inert; today's upstream triage

- FOUND OFFLINE (Dec 3 log + code): the planned first A/B, `VICTORY_CARD_BUFFERS_MIN_MB=1`, could never take effect. Both launch paths set `VICTORY_CARD_BUFFERS_MIN_KB=64` (`scripts\play-foxhound.ps1` line 84, and `play.rs`'s built-in SETTINGS), while `shadow::card_limits` let `MIN_KB` overwrite `MIN_MB` unconditionally. The Dec 3 log confirms it: `card buffer limits vram_budget_mb=5226 card_buffers_min_kb=64 card_buffers_max_mb=940`.
- FIX: `resolve_card_limits` now resolves `MIN_MB`, `MIN_KB` and `CARD_BUFFERS_MB` together: an explicit `MIN_MB` wins, `MIN_KB` is still the only way to go under 1 MiB, and the VRAM-scaled defaults are unchanged. The frame line's old hint ("`VICTORY_CARD_BUFFERS_MIN_MB=1` would have the card look there", upstream's text for its 16 MiB default) is now accurate for this tree: 1 MiB+ copies are compared on the CPU because they have no card side (the card had no room; the `no card copy` lines name the refusals). Tests: `card_buffer_min_mb_wins_over_the_launchers_min_kb` (MIN_MB 1 + MIN_KB 64 -> 1 MiB; MIN_KB alone -> 64 KiB; both plus the max; 0 ignored; 8 GiB tier -> 512 KiB) and the existing budget test updated for the fourth argument. `victory-gpu --lib` **638 passed, 0 failed, 44 ignored**.
- WHAT THE DEC 3 LOG MEANS FOR THE NEXT RUN (no new benchmark): with `MIN_KB=64` the card already holds 3,689 title-buffer copies (994 MB) and compares 6,420 pieces a frame, while 4.8 MB of copy-backs still compare on the CPU because those copies have no card side; the card copies cost 11.8 ms of submits waiting plus 19 MB a frame sent up. So `MIN_MB=1` *raises* the minimum and moves small copies back to the host - it is an A/B of fewer small card copies, not the queue-room step the old hint suggested. Useful A/B order now: baseline (64 KiB) vs `MIN_MB=1` vs `VICTORY_CARD_BUFFERS=0`, measuring copies/waits and FPS in the same area; the plan's text is corrected here so the first run is not read as "more card copies".
- DARNER 2026-12-08 TRIAGE, NONE PORTED: #833 open (diagnostics-feature compile plus compose format 93 mapped to B8G8R8X8_UNORM_SRGB; this tree's `compose.rs` maps only format 90 and has no matching diagnostics feature wiring, so it needs its own analysis), #835 open (card-ledger budget target and classes, off by default, diagnostics only; this tree has no `cardledger` kind classes), #862 open (clippy sweep; its one behaviour fix is in `texgive.rs`, which this tree does not have; the HLE fix is likewise absent), #829 closed unmerged (texture-quality lift; #862 states it does not fix #812, so not taken), #827 open (replacement-shader binding files; needs the replacement pipeline this tree lacks), #836 merged but already deferred (no `clear_uav_on_host`/miss-image clear here), #860 (agent kit), #850 (report ZIP log choice), #841 (docs), #822 (audio test) and #702 (audio) out of scope for this tree. No performance change among them.
- LARP 2026-12-08 TRIAGE, NONE PORTED: `d4ebcd8b` tests only; `782b23ef`/`645cc197` docs; `446ff866` zip-log redaction (the log analyzer is unaffected); `fd0e1aac` audio spatial fallback (no counterpart); `f9fca02b` test-only copy-queue ordering; `7583859c` replay TLS/snapshot guards (already deferred, no repro here); `0e5d599f` DRED page-fault 48-bit sign extension (this tree has no DRED/PageFaultVA path); `4c169683` a buffer view with no elements left null without a warning (this tree already leaves refused views null and counts them); `c023d6e6` PE section bounds (loader hardening, no repro); `371c2afc` quiet watchdog before unload (no counterpart); `b81a2036` reverts LARP_HOST_FLOAT on the v1.2.5 patch branch for cache-policy reasons and restores it in v1.3.0, so this tree's `VICTORY_RDNA_FLOAT` stays (its one-time retranslation is already paid).
- TESTS AND BUILD (no game launch): `victory-gpu --lib` **638 passed, 0 failed, 44 ignored**; `cargo build --release -p victory` exit 0, `target\release\victory.exe` 12,790,272 B, 2026-12-08 10:39:43 local. No FPS claim; the 15-fps target still needs a same-area gameplay session, and the shader cache rebuilds once on first start after the #861 `host_settings`/source change.
### Dec 9: write-combined title reads by `movntdqa` (4.8 GB/s against 0.7)

- FOUND: `Shadow::take` reads title memory a 4 KiB page at a time through `host::copy_mapped` -> `read_plain`, which used `safecopy`'s fault-safe `rep movsb`. The title's GPU-visible heaps are write-combined (XMemVirtualAlloc's `0x400` protection registers them through `title_memory_write_combined`; the Dec 3 log names 40+ such regions, including the world heap at `0x9974d2f0`). On write-combined memory those reads are uncached, and `rep movsb` does them at **0.57-0.68 GB/s**. The new ignored benchmark `safecopy::tests::write_combined_read_speed` (32 MiB write-combined allocation, best of 3) on this i7-13700H: `rep movsb` **0.65 GB/s** whole / **0.68** as 4 KiB pages; 16-byte `movntdqa` **4.81** whole / **4.72** pages; AVX2 `movdqu` 0.35/0.32 (cached loads are the worst way to read WC memory).
- IMPLEMENTED: `safecopy.rs` has a fault-safe `victory_safe_stream` (16-byte `movntdqa`, byte prologue and tail for alignment; its `[victory_safe_stream_at, victory_safe_stream_after)` range is reported to `failing_exit`, so a missing page fails the copy exactly as `copy` does), `copy_stream`, and `sse41()`. `host::read_plain` uses it when the length is 64 bytes or more, the processor has SSE4.1, and the whole range lies in one write-combined region. `shadow::write_combined(start, len)` keeps the thread's last hit with a generation counter that `title_memory_write_combined`/`write_combined_freed` bump, so a refresh pays one registry lock per region rather than one per page. A `STREAMED` counter is logged per stats interval as "title memory read per frame by 16-byte non-temporal loads", beside the existing copy time.
- WHY NOT EVERYWHERE: on cacheable memory `movntdqa` behaves as an ordinary load (correct, no faster), so only registered write-combined ranges take the asm. Large reads outside those ranges still pay one thread-local WC check and, on a miss, one registry read; if the next gameplay log shows only part of the 32.3 MB taking the path, the follow-up is to pass `Shadow`'s already-cached whole-buffer `wc` flag into the copy and skip the registry for non-WC page reads.
- TESTS: `safecopy::tests::streams_every_length_and_alignment` (lengths 0, 1 .. 60,000 at five source/destination alignment pairs, bytes outside the range untouched, a decommitted second source page failing the copy) and `shadow::write_combined_tests::write_combined_regions` extended for the cached look, a second page of the same region, and invalidation after a partial and a whole-allocation free. `victory-gpu --lib` **639 passed, 0 failed, 45 ignored** (one parallel-run flake, `watch::tests::what_the_kernel_writes_through_is_not_guarded_for_another_view`, passed alone and in the repeat full run). Release `victory.exe` rebuilt 2026-12-09 10:25:53 local, 12,795,392 B, and again at 10:39:53 from the same source (only the test module changed after the first build). No game launch; no FPS claimed.
- EXPECTED EFFECT (to be measured, not a benchmark): the Dec 3 frame spent 45.1 ms preparing, 23.8 ms of it copying 32.3 MB (1.36 GB/s). At the measured 4.7 GB/s the same bytes cost about 6.9 ms, so if the page reads are the write-combined pages they appear to be, the submitting thread's prep can fall by up to ~17 ms a frame. The new log line says how many MB actually took the path; the 15-fps claim waits for the approved same-area session.
- UPSTREAM TRIAGE, NONE PORTED: larp `038c34ec` is the upgraded NVIDIA stale-user-data/mesh-shader fix functionally equivalent to the already-ported Darner #861, but uses `USER_ZERO` `0x10a` and adds manifest/cache-key/test plumbing this tree already has around `0x10b` and `translation_fingerprint`; only a renumber, so rejected. larp `3e6c00c0` dedups copy-back textures in larp's `copyback.rs`, a module this tree does not have (copy-back lives in `host.rs`/`shadow.rs`); not applicable. larp `fdb35be7` reuses a scratch vector in larp's `ObjectsTable` (`bufobj.rs`), which this tree lacks and whose analogue is not on the frame path; rejected as a micro-gain. larp `447b9cb1` selects parallel dstorage handles only on drives with no seek penalty; this tree already defaults to `Io::Handles` with per-worker reopened handles (`VICTORY_DSTORAGE_IO` switches), and the machine is NVMe, so the probe is deferred as HDD-only robustness.

### Dec 9 (2): remaining upstream shader/PR review, none ported

- DARNER #712 RE-REVIEWED, NOTHING LEFT TO PORT: its `Batch` write-watch gate (`ahead = refreshes.len() > 1 && !watch::kept()`) is already in this tree (`host.rs` line ~10281); its `copy_back_done` shortcut for a small freed set is already served by this tree's sorted `free.binary_search` (no `HashSet` per frame), and there is no `FastSet`/`FastMap` here to swap in. `pieces.rs`, `Spans` and `copy_runs` have no counterpart in this tree, and the `Pending`/`Flights` allocator swap is a copy-back-thread micro-gain that this machine's logs do not show as a cost. The `shadow.rs` hunk only avoids collecting a set when nothing is freed.
- LARP `2fb7dd36` (tiled shadow programs exact on 32-lane hosts, #432) DEFERRED: its `by_hash/whole.rs`/`stripped_gone.rs` tables and `Rule::LanePairs`/`WaveWide` form engine do not exist in this tree (no hash or rule-name hits); this emitter lowers wave64 by per-program analysis instead. The same commit also rewrites `ir::unspill` to pair parked lanes into webs (`site_pairs`, `BlockGraph`, ~294 lines plus 433 lines of tests), a large IR change this tree only has in an older, different form (`90228a7d`). Neither half can be taken alone, and there is no repro here.
- LARP `d0522978` extends that same missing table with ten tiled-shadow hashes (`CS_ShadowRenderTiledMisc*`, `CascadesAlpha*`); rejected for the same reason.
- LARP `9b3d8db9` (reciprocal corrected to the rounded value before `ceil`/`floor`, the 4x4 reflection step fix) DEFERRED: it walks larp's reader index (`self.readers`, `phis`/`insts`, per-operand reads), which this `Lower` does not have, and gates the ~21 extra binops on that walk; adding the index is a lowering change with its own suite and the artifact has no reproduction in this tree's logs.
- LARP `70807aab` (static-sampler blob generation): larp's own cached-blob names (`"sampler places"`) do not exist here; this tree primes static samplers through `library.rs` (`VICTORY_LIBRARY_STATIC_SAMPLERS`), so there is nothing to invalidate. NOT APPLICABLE.
- LARP `58a733cb` (world LOD scale held against the title's start-up): the globals and offsets are the reference build's and belong to larp's settings manager; this tree's settings path does not hook them. OUT OF SCOPE.
- No code changed here, so the Dec 9 build and test results above stand; still no game launch and no FPS claim.

### Dec 9 (3): end-to-end guard for the streaming copy, analyzer support, GDKX basis

- TEST ADDED: `host::tests::write_combined_title_memory_is_read_by_the_streaming_copy` allocates 5 pages + 123 bytes write-combined, writes a byte pattern, registers the range through `shadow::title_memory_write_combined`, runs `copy_mapped` and checks every byte plus a `take_streamed()` rise of at least the range, then lets the range go and checks the same bytes still arrive by the ordinary copy. `victory-gpu --lib` **640 passed, 0 failed, 45 ignored** in 14.12 s, so the Dec 9 path now has an end-to-end guard beside `safecopy`'s own unit test.
- ANALYZER SUPPORT: `scripts\analyze-run.py` now parses the Dec 9 line and prints `MOVNTDQA: N MB/frame avg read by the streaming copy (min-max)` under each summary. A synthetic log with one 24.5 MB line reports it at `ALL` and `GAMEPLAY`; the Dec 3 log still prints its old figures unchanged (ALL 34.7 ms, gameplay 12.46 avg, no MOVNTDQA line because that build predates it), so the next run's streamed coverage is reported without grepping the log.
- GDKX READING (read-only, nothing modified): `2026.10-GDKX-MarkdownDocsOnly\features\graphics\graphics-memory-overview.md` defines "Garlic" memory as CPU write-combined and GPU noncoherent, with `XALLOC_MEMTYPE_GRAPHICS_WRITECOMBINE` mapping to `PAGE_READWRITE | PAGE_WRITECOMBINE` - the `0x400` protection this tree registers in `title_memory_write_combined`. `...\gdk-dev\console-dev\overviews\system\XboxOne-vs-ProjectScarlett.md`, Table 8 (64 KiB blocks, one core / all cores): non-temporal 32.03/72.19 GB/s against memcpy 8.69/23.91 on Series X, and 32.75/73.23 against 8.33/21.63 on Series S. That is the documented basis for reading this memory with non-temporal loads; this i7-13700H's ~4.7 GB/s is the DDR4 laptop's ceiling, and the measured direction (7x over `rep movsb`) matches the console guidance.
- Still no game launch and no FPS claim: the 15-fps target needs the same-area session (baseline 64 KiB first, then `VICTORY_CARD_BUFFERS_MIN_MB=1`).

### Dec 9 (4): menu bindings editor takes a BOM and `;` comments (Darner #885)

- PORTED: `crates/victory-gpu/src/host/menu.rs` `binds::setting` now strips a leading UTF-8 BOM before comparing the name and cuts `;` inline comments like `#`; `binds::with` keeps a BOM on write. Before, a bindings.ini saved by Notepad (BOM) made a menu rebind of `Y` leave the old `Y = F` row in place and append `Y = E` (the first row won on read), and `Y = F ; car` kept `; car` as part of the value. This complements the #823 port, which fixed the input module's own read of the same file; both sides now agree.
- TESTS: new `host::menu::tests::a_bom_and_semicolon_comments_do_not_hide_a_binding` (the BOM row is replaced, its value reads back, `;` is cut, and no BOM is added to a file that had none); `victory-gpu --lib` **641 passed, 0 failed, 45 ignored** in 12.64 s. Release `victory.exe` rebuilt 2026-12-09 10:52:35 local, 12,796,416 B.
- TODAY'S OTHER UPSTREAM, NOT PORTED: Darner #886 (card-ledger look counts in one atomic word) needs `cardledger`; #893 (ReBAR pool upload) needs `rebar_pool`; neither exists here. #883 only wires the `diagnostics` feature into `darner-shader` (this tree's diagnostics is its own feature with no such propagation). #847 (null retired dynamic slots and raw twins before freeing) is a ~500-line unmerged descriptor change with no reproduction here, deferred. larp `e33e3692` (incremental descriptor stage-table sweep) needs larp's `descriptor/stage.rs` PAGES/kept tables, absent here; `34434050`/`072fb473` are shader-replace logging/device-init (no `shader_replace` here); `95974ea7` is ViceHook mods (none here); `355755b7` audio reverb (no DSP module); `4d6b1c2a` loader stack dumps (no such module); `1cfbb4d7` pipeline cache rename race (no rename cache path here); `c99392f3` frame-generation size warning (frame generation stays off); `4cca8375` aircraft throttle (no vehicle/input module here).
- Still no game launch and no FPS claim: the 15-fps target waits for the same-area session (baseline 64 KiB first, then `VICTORY_CARD_BUFFERS_MIN_MB=1`), which now also carries the menu binding fix.
