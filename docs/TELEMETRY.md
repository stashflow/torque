# Telemetry (P1): what is verified, from where

## Frame timing: PresentMon

Torque does not reimplement the present-lifecycle ETW analysis. PresentMon
(MIT, Intel) consumes the providers and Torque ingests its CSV.

Verified against **PresentMon 2.6.1**, commit
`e580ac87f21ce7885df7bce46d5022ad789a2eac` (`Version.props`):

| Fact | Source file |
|---|---|
| Default-mode CSV header order (base columns; `TimeIn*`/`MsBetweenSimulationStart`/`MsBetweenPresents`/`MsBetweenDisplayChange`/`MsInPresentAPI`/`MsRenderPresentLatency`/`MsUntilDisplayed`; `CPUStartTime*`/`MsBetweenAppStart`/`MsCPUBusy`/`MsCPUWait`/`MsGPULatency`/`MsGPUTime`/`MsGPUBusy`/`MsGPUWait`; display/input extras) | `PresentMon/CsvOutput.cpp` `WriteCsvHeader<FrameMetrics>` |
| `NA` = not displayed / absent display metric | `CsvOutput.cpp` row writer |
| `MsBetweenAppStart`, `MsCPUBusy`, `MsCPUWait` are written as **0 when missing** | `WriteMetricOrZero` |
| Missing metrics are NaN internally and GPU columns are printed raw (`%.4lf`) | `IntelPresentMon/CommonUtilities/mc/MetricsTypes.h` `MissingFrameMetricValue` |
| `FrameType` strings: Application, Intel XeSS-FG, AMD AFMF, AMD FSR-FG, Unknown | `FrameTypeToString` |
| CLI flag names used by the runner | `PresentMon/CommandLine.cpp` `ParseArg` calls |
| Requires admin or the "Performance Log Users" group | `README.md` |
| ETW providers it consumes, e.g. Microsoft-Windows-DXGI `{CA11C036-0102-4A2D-A6AD-F03CFED5D3C9}`, Microsoft-Windows-DxgKrnl `{802EC45A-1E99-4B83-9920-87C98277BA9D}` | `PresentData/ETW/*.h` (for reference; Torque does not open these sessions itself) |

Not verified: how MSVC actually prints NaN in PresentMon's release build
(the parser treats any token containing `nan` or `inf` as missing, so both
`nan` and `-nan(ind)` are handled), and real output on the owner's machine
(LAB-TEL-1).

Rendered vs displayed: `ms_between_presents` of rendered frames is the
rendered frame time. Generated frames are identifiable only with
`--track_frame_type`; a capture without it is `Untracked` and cannot back a
claim on a frame-generation configuration.

## System counters (Windows)

Signatures type-checked against Microsoft's metadata via `windows` 0.101.0.
Semantics from Microsoft Learn (read in P1):

| API | Fact used |
|---|---|
| `GetSystemTimes` | 100 ns ticks summed across processors; **kernel time includes idle**; on >64 logical processors only the caller's primary group is summed (U-TEL-4) |
| `GlobalMemoryStatusEx` / `MEMORYSTATUSEX` | `dwLength` must be set first; `ullAvailPhys` = standby + free + zero lists |
| `GetSystemPowerStatus` / `SYSTEM_POWER_STATUS` | `ACLineStatus` 0 offline, 1 online, 255 unknown |
| `IDXGIAdapter1::GetDesc1` / `DXGI_ADAPTER_DESC1` | `DedicatedVideoMemory` = dedicated video memory not shared with the CPU; `DXGI_ADAPTER_FLAG_SOFTWARE` (2) marks a software adapter |
| `IDXGIAdapter3::QueryVideoMemoryInfo` | **`CurrentUsage` is the calling application's usage**, so it cannot measure a game's VRAM from the service. Not used for that. |

## GPU telemetry

`GpuTelemetry` trait plus a scripted adapter. Vendor adapters (ADLX, IGCL,
NVML) are license-gated (THIRD_PARTY.md); until the owner decides, GPU
utilization/clock/temperature/power stay `None`. Per-frame GPU busy, which
is what Bottleneck Radar needs, comes from PresentMon and is vendor-neutral.

## Native ETW consumer

Not written. PresentMon already consumes the providers above; in-process
integration (PresentMon SDK/service, or a native consumer) is P11 and
tracked as U-TEL-7.
