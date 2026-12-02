# Unverified items

Every platform fact, API, or behavior the code depends on but that has **not**
been confirmed against official documentation or a real-hardware run. Each
entry names the feature it gates; gated features stay disabled.

| ID | What is unverified | Where to verify | What it gates | Status |
|---|---|---|---|---|
| U-JRN-1 | That `std::fs::File::sync_all` (documented by Rust std as `FlushFileBuffers` on Windows) gives power-loss durability for appended journal bytes on NTFS on the owner's storage, including drives with volatile write caches. | Rust std docs for `File::sync_all`; Microsoft docs for `FlushFileBuffers`; power-pull test in LAB-JRN-1. | Journal durability claim on Windows (A6.1). Code is written; the claim is not made until LAB-JRN-1 passes. | open |
| U-JRN-2 | Whether a newly created journal file's directory entry is durable on NTFS after `sync_all` on the file alone (on Unix we also fsync the parent directory; on Windows we do not, because std cannot open a directory handle without `FILE_FLAG_BACKUP_SEMANTICS`). | Microsoft file-system docs; LAB-JRN-1. | First-ever journal creation durability on Windows. | open |
| U-JRN-3 | Whether the journal directory ACL can be restricted to SYSTEM and Administrators so a standard user cannot truncate the journal (the hash chain cannot detect removal of trailing records). | Windows ACL docs; P2 threat model `docs/THREATS.md`. | Journal tamper-resistance claim. | open (P2) |
| U-API-1 | (P13: token auth, dispatcher and Unix-socket transport done; still open:) Named-pipe transport details: `PIPE_REJECT_REMOTE_CLIENTS`, a DACL limiting the pipe to the interactive user's SID plus SYSTEM, and how the service identifies the calling client (e.g. impersonation or client-process-id APIs). Names here are from memory, not checked. | Microsoft docs: Named Pipe Security and Access Rights; `CreateNamedPipe`; `GetNamedPipeClientProcessId`; `ImpersonateNamedPipeClient`. | Local API transport (P13). No transport code exists yet. | open |
| U-API-2 | Whether JSON-RPC 2.0 over a named pipe is the right transport versus protobuf/gRPC for UI-stack candidates (E7). | E7 prototype measurements. | Transport choice only; the schema types are transport-independent. | open |
| U-TS-1 | Node's built-in type stripping (`--experimental-strip-types`) behavior and stability on the Node version used in production for `torque-cloud`. Works on Node 22.23.5 in this container. | Node release notes for the deployment version. | Cloud test runner only. | open |
| U-TS-2 | TypeScript 7.0.2 (the version npm resolved) option support: `erasableSyntaxOnly`, `allowImportingTsExtensions` with `noEmit`. Typecheck passes in this container. | TypeScript release notes. | Cloud typecheck config only. | open |
| U-CI-1 | The GitHub Actions workflow (`.github/workflows/ci.yml`) has not run; runner images, action versions (`actions/checkout@v4`, `actions/setup-node@v4`) and the MSVC preset on `windows-latest` are unverified. | First CI run on GitHub. | CI only. | open |
| U-MSVC-1 | The C++ bench model compiles under MSVC with `/W4 /WX /permissive-`. Compiled only with g++ 13.3 here. | LAB-BUILD-1. | Windows build of `native/`. | open |
| U-WIN-1 | The Rust workspace compiles and all tests pass on Windows (x86_64-pc-windows-msvc). Compiled and tested only on Linux here. | LAB-BUILD-1. | Every Rust component on the target OS. | open |

| U-POL-1 | Completeness of `PROTECTED_KEYWORDS` in `crates/policy` (registry/file/process keywords for security products, Windows Update, UAC, VBS/HVCI, boot configuration, hosts file, anti-cheat, system-critical processes). Entries are from memory; over-matching is safe, but a *missing* keyword is a gap. The categorical Never-list classes are the primary protection; the keyword screen is defense in depth. | Microsoft docs for each protected area; anti-cheat vendor docs; P2 threat model. | Policy coverage of free-form targets (all actuators). | open |
| U-FP-1 | Windows process-sampling backend for the footprint harness. Not written. Candidate APIs (names from memory, unchecked): process times, memory counters and I/O counters queries. | Microsoft docs for the process status / process times APIs. | Every footprint budget check on the real product (D1.5); only the Linux backend exists. | open |
| U-FP-2 | `/proc/<pid>/schedstat` first field as cumulative on-CPU time in ns. Observed here (0.5 s busy loop read 501743299) but kernel documentation not checked; may be absent on kernels without schedstats. | Linux kernel `Documentation/scheduler/sched-stats.rst`. | Linux footprint sampling (dev/CI only). | open |
| U-SBOM-1 | CycloneDX 1.5 conformance of `tools/sbom.py` output. Validated once in P0B against the official `bom-1.5.schema.json` (fetched from the CycloneDX specification repository): 0 errors. Not re-validated in CI. | Add schema validation to CI with a vendored, license-checked schema. | SBOM gate. | partially verified |
| U-REL-1 | Name and requirements of the current Microsoft code-signing service and EV/OV certificate options. | Microsoft code-signing docs. | Release signing (P8). | open |
| U-REL-2 | Choice of build-provenance framework for D1.9. | Framework docs. | Signer accepting only CI-provenanced artifacts (P8). | open |
| U-CI-2 | `cargo install --locked cargo-deny@0.22.2` on GitHub runners, and `npm audit` registry access in CI. Both ran in this container. | First CI run. | CI supply-chain job. | open |
| U-OWN-1 | GitHub handle(s) for CODEOWNERS (user vs organization team syntax). | Owner. | Two-person review gate. | open (owner) |

| U-TEL-1 | PresentMon 2.6.1 real output on the owner's Windows build matches the source-verified CSV layout, and how NaN prints in the release build. | LAB-TEL-1. | Every frame-based metric on real hardware. | open |
| U-TEL-2 | The running PresentMon binary is 2.6.1 and its SHA-256 (the runner refuses any other hash). | LAB-TEL-1 step 1. | `run_capture` on the owner's PC. | open (owner) |
| U-TEL-3 | A per-process VRAM usage source for *another* process. DXGI `QueryVideoMemoryInfo` reports only the caller's usage (verified), so it cannot be used. Candidates (unverified): GPU performance counters per process; DxgKrnl ETW allocation events. | Microsoft docs for the GPU performance counters; PresentMon's ETW usage. | Radar `vram_bound` on real hardware (always `not_evaluated` until then). | open |
| U-TEL-4 | `GetSystemTimes` on machines with more than 64 logical processors sums only the calling thread's primary processor group (documented); multi-group handling not implemented. | Microsoft docs (read). | CPU busy % on >64-thread machines. | known limit |
| U-TEL-5 | `torque-telemetry::windows_probe` (DXGI adapter enumeration, GetSystemTimes, GlobalMemoryStatusEx, GetSystemPowerStatus): type-checked for x86_64-pc-windows-msvc only; never linked or run. | LAB-BUILD-1 plus a probe run (P2 adds a CLI). | Real CapabilityMap GPU facts and system counters. | open |
| U-TEL-6 | Running PresentMon from the Torque service account: privilege model (admin vs Performance Log Users) and interaction with protected/anti-cheat titles (PresentMon is ETW-based and opens no handle to the game, but each anti-cheat's view of an active ETW session is unreviewed). | PresentMon docs; per-anti-cheat review (A4, P8). | Frame capture in protected titles. | open |
| U-TEL-7 | Native in-process ETW consumption (PresentMon SDK/service or own consumer). Not written; P11. | PresentMon SDK docs (README-Service.md). | Removing the external-process dependency. | deferred |
| U-LIC-1 | AMD ADLX SDK license acceptance (read in P1; see THIRD_PARTY.md). | Owner (and counsel). | AMD GPU telemetry/tuning (the owner's lab GPU). | blocked (owner) |
| U-LIC-2 | Intel IGCL license sign-off (read in P1). | Owner/counsel. | Intel GPU telemetry. | blocked (owner) |
| U-LIC-3 | NVIDIA NVML/NVAPI license: not obtained or read. | NVIDIA developer site. | NVIDIA GPU telemetry. | open |
| U-RAD-1 | Every `radar.*` threshold. The simulator pack holds placeholders (`assumption`, `unverified`). | LAB-RADAR-1. | Radar labels on real hardware. | open |
| U-RAD-2 | The intervention hypothesis (render-scale reduction raises FPS when GPU-bound and not when CPU-bound or capped). Standard reasoning, but it is what LAB-RADAR-1 tests. | LAB-RADAR-1. | Calibration ground truth. | open |

| U-SYS-1 | Memory channel count and rated vs configured speed (WMI `Win32_PhysicalMemory` fields). No probe written; Rig Doctor's memory checks are Undetermined until then. | Microsoft WMI class docs; LAB-0 output. | Rig Doctor memory findings. | open |
| U-SYS-2 | `torque-system::windows_platform` (registry, power, display, services, processes, CPU sets): type-checked for Windows only; never built or run. | LAB-BUILD-1; LAB protocols in docs/lab/{rig-doctor,quiet-mode,power-steward}.md. | Every P2 actuator on real Windows. | open |
| U-SYS-3 | Completeness of the Quiet Mode hard denylist (service short names from memory). Missing names are a gap; the policy keyword screen is a second layer. | Microsoft service documentation; owner's services.msc list. | Quiet Mode safety. | open |
| U-SYS-4 | Access right needed by `GetProcessDefaultCpuSets` (code requests PROCESS_QUERY_LIMITED_INFORMATION). | Microsoft Learn page for the function. | Hybrid Steer snapshot. | open |
| U-SYS-5 | Registry storage of GPU preference, MPO, HAGS, windowed-game optimizations: no official documentation found. | Further documentation search; owner decision on experiments. | Clean Lane toggles (refused while unverified). | open |
| U-SYS-6 | Anti-cheat marker list (names from memory). Over-matching is safe; under-matching yields Unknown (still treated as protected). | Anti-cheat vendor docs; P8 per-anti-cheat review. | Protected-title classification precision. | open |

| U-P3-1 | `native/bench/d3d11/bench_d3d11.cpp` (D3D11 device/swap chain, runtime D3DCompile of the HLSL, flip-discard present): written from the D3D11 API as remembered; never compiled. | LAB-BUILD-1 (`cmake --preset msvc-x64`), then run `torque_bench_d3d11 gpu-bound` with PresentMon. | Bench-rig calibration scenes. | open |
| U-P3-2 | Default A/B design numbers (8 blocks, 5 s runs, 0.5 s warm-up, guard tolerances, thermal gate values in tests) are starting points, not calibrated. | P3 pilot on the owner's PC (A7.3). | Every receipt's power and false-positive rate. | open |
| U-P3-3 | Fortnite settings file location and keys (`features/sweet-spot/fortnite.pack.json` is entirely unset). | LAB-SWEET-1. | Sweet Spot for Fortnite. | open (owner) |

| U-P4-1 | Queue Zero controller parameters (target queue, dead band, step, max margin, throughput tolerance) are simulator starting points. | LAB-QZ-1 then LAB-LAT-1. | Any Queue Zero claim. | open |
| U-P4-2 | Detection/enablement of in-game Reflex / Anti-Lag 2 / XeLL: not implemented. PresentMon has a verified `--track_pc_latency` flag (PC Latency events) that could detect Reflex-instrumented games; Torque's runner does not pass it yet. Anti-Lag 2 and XeLL detection need game settings keys (unset). | PresentMon source for the PC Latency provider; per-game settings files. | Queue Zero's in-game low-latency detection. | open |
| U-P4-3 | Vendor driver frame limiters / low-latency modes (AMD Chill/Anti-Lag via ADLX, NVIDIA via NVAPI, Intel via IGCL): license-gated (U-LIC-1..3). | Owner license decision. | Vendor cap path. | blocked (owner) |

| U-CS-1 | Clean Sweep root locations other than user temp and Torque logs (crash dumps, thumbnail cache, browser and launcher caches): unverified/unset, so never scanned. | Microsoft and vendor docs; LAB-CS-1. | Clean Sweep coverage. | open |
| U-CS-2 | Exclusion component names (shader caches, update caches, saves, sync folders), from memory; over-matching only skips more. | Vendor docs; owner's folder listings. | Clean Sweep safety. | open |
| U-CS-3 | Windows in-use check via exclusive open (`share_mode(0)`); type-checked only. | LAB-CS-1 with a file held open. | Skipping locked files on Windows. | open |
| U-CS-4 | Shell recycle-bin deletion for Space Map: not implemented (IFileOperation semantics unverified). | Microsoft docs. | Space Map deletion (read-only meanwhile). | open |
| U-CS-5 | Volume free-space measurement on Windows (`GetDiskFreeSpaceExW`): type-checked only; Linux `statvfs` exercised in tests. | LAB-CS-1. | "Freed" figure on Windows. | open |

| U-P9-1 | Stutter detection parameters (window 60, factor 2.0, floor 25 ms) and Cause Finder slack are starting points. | LAB-DIAG-1. | Stutter Map / Cause Finder precision. | open |
| U-P9-2 | Event provider names and ids in `features/crash-coach/event-map.pack.json` (from memory, shipped unverified; findings say "possible"). | Microsoft docs; LAB-DIAG-1 Event Viewer entries. | Crash Coach / Stability Sentinel. | open |
| U-P9-3 | Probes producing Cause Finder signals (shader-compile, disk stall, DPC/ISR, throttling, background process start) and the Event Log reader: not written; the analysis is pure over supplied signals. | ETW provider docs (P11). | Real-hardware cause attribution. | open |
| U-P9-4 | Export scrubber patterns (user/home paths, e-mail, IPv4, MAC, listed keys) are a defensive set, not proven complete; IPv6 and free-text names are not detected. | Privacy review (P8). | Rig Report / support bundle privacy. | open |

| U-P10-1 | Probes for the P10 rule-pack facts (disk free, pending reboot, display bit depth/VRR, storage type/TRIM, memory commit/pagefile, GPU/CPU temperature and limits, driver age, mouse polling, USB selective suspend, maintenance schedule) are not written; their checks report undetermined. Rule thresholds (e.g. 20 GB, 10%, 16 GB, 365 days, 500 Hz) are heuristics in data, not measurements. | Microsoft/vendor docs per fact; LAB-HK-1. | Every P10 doctor finding on real hardware. | open |
| U-P10-2 | Steam `appmanifest` field names (`appid`, `name`, `installdir`) and Epic `.item` fields (`AppName`, `DisplayName`, `InstallLocation`, `LaunchExecutable`), from memory. | LAB-HK-1 step 3 (real manifests). | Library Radar. | open |
| U-P10-3 | Run-key *enumeration* for Startup Steward's list view needs a Platform method (RegEnumValueW) not yet written; the actuator itself is done (documented Run key paths verified on Microsoft Learn in P10). | Microsoft docs; LAB-HK-1 step 1. | Startup Steward UI list. | open |
| U-P10-4 | Uninstall `InstallDate` format is not documented (Microsoft Learn read in P10); App Radar sorts by it only when it parses as YYYYMMDD. | Owner's real entries. | App Radar ordering. | open |

| U-P5-1 | Stripe details taken from the fetcher's page summary rather than verbatim text (v1/v0 semantics, signed-payload construction, 5-minute library tolerance). Header format, raw-body requirement, duplicate handling and event names were verbatim. | Re-read docs.stripe.com/webhooks; Stripe test-mode delivery (F2.7). | Webhook verification. | partially verified |
| U-P5-2 | Stripe object fields used (`payment_intent`, `payment_status`, `customer_details.email`, `amount`, `amount_refunded`), from memory. | Stripe API reference; a test-mode event. | License creation and refund handling. | open |
| U-P5-3 | Dockerfile / docker-compose / CI Postgres service: written, never built or run. The Postgres store itself is integration-tested against PostgreSQL 16.15 here. | First container build; first CI run. | Deployment. | open |
| U-P5-4 | Config values: k-anonymity k, Rig Ladder minimum machines and quality tolerance have no defaults in production (main.ts requires them); test values are placeholders. | Owner/privacy review. | Telemetry release and equivalence claims. | open (owner) |

Values that are **intentionally** `unset` (not unverified facts but missing
data) live in profile packs with `status: unset`, e.g. the example UE settings
path in `fixtures/profile-pack/test-vector-1/pack.json`.
