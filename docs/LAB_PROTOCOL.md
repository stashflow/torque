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
git clone <repo> torque; cd torque
cargo test --workspace --locked
cargo clippy --workspace --all-targets --locked -- -D warnings
cmake --preset msvc-x64
cmake --build --preset msvc-x64-release
ctest --preset msvc-x64-release
cd cloud; npm ci; npm run typecheck; npm test; cd ..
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
