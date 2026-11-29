# XyVI

> VIctory on NVIDIA, carried on for a 6 GB RTX 3060 laptop. XyVI is a build
> line of [trustno1-coder/VIctory-NVIDIA](https://github.com/trustno1-coder/VIctory-NVIDIA),
> which is itself a fork of [VIctory](https://github.com/Marvisak/VIctory)
> standing on [foxhound](https://github.com/readmet3xt-lab/foxhound): a
> compatibility layer that runs an Xbox Series title natively on Windows from
> files **you** supply, tuned for NVIDIA RTX cards.

> **Reporting a problem?** Please attach **both** logs from the run that went
> wrong. Paste `%LOCALAPPDATA%` into the address bar of File Explorer for the
> default paths below. With `VICTORY_HOME` set, look for `logs` there.
> `victory.exe config` shows the active `data_dir` for crash logs.
>
> 1. **The play log**, in `%LOCALAPPDATA%\victory\logs\`: the newest
>    `victory-nvidia-<date>-<time>.log` (from the script launcher).
> 2. **The crash log**: `%LOCALAPPDATA%\victory\data\7952987A\crashes.log`, and,
>    if there is one from that run, the newest
>    `victory-<date>-<time>-<number>.crash.log` beside it.
>
> Also say which GPU, Windows version (10 or 11) and release you used.
>
> Many errors already have an answer in
> [docs/troubleshooting.md](docs/troubleshooting.md): look there first.

## What XyVI brings on top of the base fork

Everything here was measured on one machine: an **RTX 3060 Laptop 6 GB** with
an **i7-13700H** (6P+8E) and **32 GB DDR4**, Windows 11. The numbers live in
[CONTINUATION.md](CONTINUATION.md), the build line's own run log.

- **A profile launcher for the 6 GB card**,
  `scripts\play-rtx3060-13700h.ps1`: the Series S profile with the scene at
  1080p upscaled to the laptop's 1080p panel, a `fps` preset tier (thread
  tickets, wait-once pipelines, texture refreshes off the submitting thread),
  the card's memory shared out for the 6 GB budget, and the title's ray
  tracing staged rather than simply on (the structure builder quarantined
  first; the resolve and probes next).
- **The save system made honest.** Every GameSave operation is logged —
  containers opened, blobs read, versions written, commits and refusals with
  the result code and how long they took — so "COULDN'T SAVE" can always be
  traced to the exact call. The save quota answers the title's own manifest
  (2048 MB) instead of a smaller hard-coded one, and a title's suspend
  routines get `VICTORY_SUSPEND_SECS` (default 30 s, was a hard 1 s) to
  finish, close-time save included. The commit itself stays atomic as the
  base made it: each update writes a complete new version and one directory
  rename commits it, so a crash leaves the old version or the new one, never
  a mix.
- **Hands-free capture daemons** (`scripts\shot-daemon.ps1`,
  `scripts\clip-daemon.ps1`): rolling screenshots and short clips while a run
  plays, for comparing settings between runs.
- **`CONTINUATION.md`**: every measurement, decision and dead end of the
  build line, checkpoint by checkpoint.

## Quick start

**The easy way: a release of the base fork**

XyVI does not ship its own releases. Download `victory.exe` from the
[base fork's latest release](https://github.com/trustno1-coder/VIctory-NVIDIA/releases/latest),
put it next to `game_scarlett_master.exe` in your own dump of the title's
Xbox Series build, and double-click it. The base fork's README covers every
detail of that path.

**Building this tree instead**

Install [Rust](https://rustup.rs) and the
[Visual Studio Build Tools](https://visualstudio.microsoft.com/visual-cpp-build-tools/)
with "Desktop development with C++", then in PowerShell:

```powershell
git clone https://github.com/Xyqc/XyVI
cd XyVI
copy victory.example.toml victory.toml      # then set game_dir to your dump's folder, outside this one
.\Get-NVIDIA-DLSS.cmd                        # once: NVIDIA's DLSS files, about 70 MB (optional; DLSS off skips it)
.\scripts\play-rtx3060-13700h.ps1 -Exe 'D:\Games\MyDump\game_scarlett_master.exe' -Dlss off -Preset fps
```

Put the path to **your** `game_scarlett_master.exe` in the last line. The
first start builds the layer, which takes a few minutes. The plain
`scripts\play-foxhound.ps1` runs without the laptop profile's assumptions.
This repository contains no game files, code or assets: you need your own
legally obtained copy of the title.

**Requirements in full**: Windows 10 or 11 (x64), a CPU with AVX2, 32 GB of
RAM or more, an SSD, an NVIDIA GeForce RTX card with a recent driver, and the
title's Xbox Series build. The translated shaders need a D3D12 runtime and
driver that support Shader Model 6.6 with directly indexed descriptor heaps
(GeForce RTX 20 series and later).

## Where it stands

Measured on the laptop above, Series S profile, 1080p scene in a 1440p
output, DLSS off, the title's ray tracing off:

| | |
|---|---|
| Menus, title screens | 58–87 frames a second rendered |
| Heavy story scenes | 2.7–9.2 frames a second rendered — the honest workload of 3,000–7,700 draws a frame once every lighting and effects program translates |
| Saves | the checkpoint container and profile saves verified intact and readable; the write path is atomic and now fully logged |
| Device losses | none in the stable configuration |

What is known to be wrong is written down where the numbers are: see
[CONTINUATION.md](CONTINUATION.md) for the current walls (the CPU submitting
thread and the card's memory in the heaviest scenes) and the open items
(cutscene decode on the CPU wall, the minimap in some states, audio at low
frame rates).

## How it works, and the findings

- [docs/architecture.md](docs/architecture.md): the layer's parts.
- [docs/troubleshooting.md](docs/troubleshooting.md): common errors and what
  to do about them.
- [docs/findings.md](docs/findings.md): measurements behind the choices.
- [docs/dlss.md](docs/dlss.md): DLSS and frame generation.
- [docs/asset-policy.md](docs/asset-policy.md): what may and may not be in
  this repository.
- [CONTINUATION.md](CONTINUATION.md): this build line's own log.

## Credits

A tree of other people's work with a little on top; the history is kept.

- **[trustno1-coder/VIctory-NVIDIA](https://github.com/trustno1-coder/VIctory-NVIDIA)**:
  the base XyVI builds on, and through it:
- **[foxhound](https://github.com/readmet3xt-lab/foxhound)** by readmet3xt-lab,
- **[VIctory](https://github.com/Marvisak/VIctory)** by Marvisak and its
  contributors: the loader, the runtime services, the Direct3D 12 back end
  and the shader recompiler,
- **[fxceless/victory-fork](https://github.com/fxceless/victory-fork)**,
  **[avatarmanz/VIctory-7900XTX](https://github.com/avatarmanz/VIctory-7900XTX)**,
  **[codec-d/cool_fox](https://github.com/codec-d/cool_fox)**,
  **[DexNom/VIctory](https://github.com/DexNom/VIctory)**,
  **[Belobog/VIctory-Belobug-AMD](https://github.com/Belobog/VIctory-Belobug-AMD)**
  and the others their READMEs name.
- NVIDIA Streamline, DLSS and Reflex are NVIDIA's; they are loaded at run
  time from a folder you supply and are not part of this repository.

## License

GPL-3.0-or-later, as VIctory and foxhound. See [LICENSE](LICENSE); the one
file that is not covered is named in
[docs/asset-policy.md](docs/asset-policy.md).
