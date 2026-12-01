# System optimization engine (P2): verified facts and decisions

## Documented APIs used (read on Microsoft Learn in P2)

| API | Fact relied on |
|---|---|
| `PowerGetActiveScheme` / `PowerSetActiveScheme` (powrprof) | Returned GUID buffer freed with `LocalFree`; `UserRootPowerKey` must be NULL; returns ERROR_SUCCESS on success. Default scheme GUIDs from the Win32 metadata (`GUID_MAX/TYPICAL/MIN_POWER_SAVINGS`). |
| `EnumDisplaySettingsW` | `ENUM_CURRENT_SETTINGS`; mode indexes start at 0 and enumeration ends when it returns 0; `dmSize` must be set. |
| `ChangeDisplaySettingsExW` | `CDS_TEST` tests without changing; `CDS_UPDATEREGISTRY`; `DISP_CHANGE_RESTART` means a restart is required. |
| `ControlService(SERVICE_CONTROL_STOP)` | Needs `SERVICE_STOP`; may block up to 30 s; no further controls after stop. |
| `StartServiceW`, `QueryServiceStatusEx` | Standard start/status. Start type is never changed by Torque. |
| `SetProcessDefaultCpuSets` | Needs `PROCESS_SET_LIMITED_INFORMATION`; NULL list clears the assignment. `GetProcessDefaultCpuSets` access right assumed `PROCESS_QUERY_LIMITED_INFORMATION` (U-SYS-4). |
| `SYSTEM_CPU_SET_INFORMATION` | `EfficiencyClass` (higher = faster, less efficient), `LastLevelCacheIndex`. |
| Registry `RegGetValueW` / `RegSetKeyValueW` / `RegDeleteKeyValueW` | Signatures from metadata; used only for catalog entries. |

## Not documented officially (catalog entries stay `unverified`)

Per-app GPU preference registry storage (the DXGI `DXGI_GPU_PREFERENCE`
enum 0/1/2 is documented, the registry override is not), MPO
`OverlayTestMode`, HAGS `HwSchMode` (only the Settings toggle is described,
in a 2020 DirectX blog post), and "optimizations for windowed games" storage.
The registry actuator refuses every unverified entry, so Clean Lane's
toggles are advisory until documentation is found or the owner explicitly
opts into an experiment.

## Feature summary

| Feature | Actuators | Status | Notes |
|---|---|---|---|
| Rig Doctor | display.refresh, power.plan | simulated | Rule pack detects; only refresh-below-max and power-saver-on-AC have fixes; memory/BIOS items are guidance only; memory facts unknown until a WMI probe exists (U-SYS-1) |
| Clean Lane | display.refresh, registry.value | draft | Registry toggles blocked (above) |
| Quiet Mode | service.quiesce | simulated | Allowlist empty by default; hard denylist |
| Power Steward | power.plan | simulated | EPP / processor power settings and GPU power headroom not implemented (vendor SDK gate, unverified APIs) |
| Hybrid Steer | process.cpu_sets | draft, disabled | Cannot be verified on the owner's PC (C5) |
