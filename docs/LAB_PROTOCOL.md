# Lab protocol (owner-run)

The builder cannot run Windows, MSVC, games or GPUs. Each entry says exactly
what to run on the owner's lab PC (Ryzen 7 7700X + Radeon RX 9060 XT 16GB, per
C5) and what to paste back. Nothing here is LAB-VERIFIED until the owner
reports the output.

## LAB-0: machine facts (needed by every later phase)

Paste the output of, in PowerShell:

```powershell
Get-ComputerInfo -Property OsName,OsVersion,OsBuildNumber,WindowsVersion | Format-List
Get-CimInstance Win32_PhysicalMemory | Select-Object BankLabel,DeviceLocator,Capacity,Speed,ConfiguredClockSpeed | Format-Table
Get-CimInstance Win32_VideoController | Select-Object Name,DriverVersion | Format-Table
Get-CimInstance Win32_BaseBoard | Select-Object Manufacturer,Product | Format-List
```

Also state: monitor model and max refresh rate, whether the CPU's iGPU is
enabled in BIOS, and the storage drive the games are on. (WMI field names above
are standard CIM classes; their exact semantics for rated vs configured memory
speed are themselves a C2 verify-first item for P2.)

## LAB-BUILD-1: Windows build and tests (P0)

Prerequisites: Rust via rustup, Visual Studio 2022 with the "Desktop
development with C++" workload, CMake ≥ 3.25, Node ≥ 22.18, Python 3.

```powershell
git clone -b claude/torque-master-build-prompt-x5odns https://github.com/stashflow/torque torque; cd torque
cargo test --workspace --locked
cargo clippy --workspace --all-targets --locked -- -D warnings
cd native
cmake --preset msvc-x64
cmake --build --preset msvc-x64-release
ctest --preset msvc-x64-release
cd ..\cloud; npm ci; npm run typecheck; npm test; cd ..
python tools/check_licenses.py
```

Paste back: the final summary lines of each command, and any error in full.
Closes U-WIN-1 and U-MSVC-1 if everything passes.

## LAB-JRN-1: journal power-loss test (P0; required before any durability claim)

Purpose: confirm U-JRN-1/U-JRN-2. Use a spare folder on the game drive.

```powershell
cargo build --release -p torque-journal --example journal_soak
.\target\release\examples\journal_soak.exe append C:\torque-lab\soak.journal
```

While it prints `acked seq N` lines, **cut power at the wall** (not a software
shutdown). Photograph the screen first if you can, so the last printed N is
known. After boot:

```powershell
.\target\release\examples\journal_soak.exe verify C:\torque-lab\soak.journal
```

Paste back: the last `acked seq` you saw and the full `verify` output.
Pass = `verify` exits without an integrity error and `records verified` - 1 is
at least the last acknowledged seq (the extra record is the session start; a
truncated, unacknowledged tail is expected). The appended records use a dummy
txn id and are not a valid transaction history; do not point the service at
this file.

## LAB-FP-1: footprint pilot (blocked on U-FP-1)

Purpose: measure the service's idle footprint so `budgets/service-idle.json`
can get real numbers (D1.5, F5). Blocked until the Windows sampling backend
exists; there is also no service process yet (P2). Nothing to run now.

## LAB-TEL-1: first real PresentMon capture (P1)

1. Download the PresentMon console release 2.6.1 from the GameTechDev
   PresentMon GitHub releases page. Run in PowerShell:
   `Get-FileHash .\PresentMon-2.6.1-x64.exe -Algorithm SHA256`.
2. As administrator, start Fortnite (or any game), get into a repeatable
   scene, then run:

```powershell
.\PresentMon-2.6.1-x64.exe --process_name FortniteClient-Win64-Shipping.exe --output_file C:\torque-lab\cap1.csv --no_console_stats --session_name TorqueCapture --stop_existing_session --timed 30 --terminate_after_timed
```

   (Replace the process name if the game's executable differs; Task
   Manager → Details shows it. The Fortnite name above is a guess: please
   confirm it.)
3. Repeat with `--track_frame_type` added, writing `cap2.csv`.
4. Paste back: the SHA-256 from step 1, the first line (header) of each CSV,
   five data rows of each, PresentMon's console output, and whether any
   AFMF/frame generation was enabled.
5. If you can, also run `cargo run --release -p torque-radar --example radar
   -- classify fixtures/profile-pack/radar-sim/pack.json C:\torque-lab\cap1.csv 600`
   and paste the output (it uses simulator placeholder thresholds, so the
   labels are not meaningful yet; the point is that parsing works).

Closes U-TEL-1 (real output matches the verified layout) and gives the pinned
hash for the runner.

## LAB-RADAR-1: Radar calibration by intervention (P1 protocol, run after LAB-TEL-1)

Ground truth comes from interventions, not from the classifier. For one game
and one repeatable scene, capture 60 s each (same command as LAB-TEL-1):

| Capture | Settings | Intended truth |
|---|---|---|
| A | Highest preset, native resolution, uncapped, VSync off | gpu_bound (verify: step C must raise FPS) |
| B | Lowest preset, lowest resolution / render scale, uncapped, VSync off | cpu_bound (verify: step D changes FPS by less than run-to-run noise) |
| C | As A but render scale reduced (e.g. 50%) | intervention check for A |
| D | As B but render scale reduced further if possible | intervention check for B |
| E | Any preset with the in-game frame cap set clearly below what B achieves | frame_limited |

Repeat A–E three times on different days (thermal state and background
noise differ), and twice more for a second game if available. Then build a
manifest (`captures` with `truth` and `split`: put one day's captures in
`test`, the rest in `train`) and run:

```powershell
cargo run --release -p torque-radar --example radar -- calibrate C:\torque-lab\manifest.json
```

Paste back the full JSON output, the FPS of each capture, and which
interventions agreed. Only thresholds whose held-out accuracy and
intervention agreement are acceptable may be entered in a pack as
`verified`, with provenance `lab_measured` and the run as receipt. With one
PC (C5), the result applies to this machine class only.

The Torque Bench Rig renderer (P3) will add synthetic scenes with designed
bottlenecks as a second, game-independent calibration set.
