# Unverified items

Every platform fact, API, or behavior the code depends on but that has **not**
been confirmed against official documentation or a real-hardware run. Each
entry names the feature it gates; gated features stay disabled.

| ID | What is unverified | Where to verify | What it gates | Status |
|---|---|---|---|---|
| U-JRN-1 | That `std::fs::File::sync_all` (documented by Rust std as `FlushFileBuffers` on Windows) gives power-loss durability for appended journal bytes on NTFS on the owner's storage, including drives with volatile write caches. | Rust std docs for `File::sync_all`; Microsoft docs for `FlushFileBuffers`; power-pull test in LAB-JRN-1. | Journal durability claim on Windows (A6.1). Code is written; the claim is not made until LAB-JRN-1 passes. | open |
| U-JRN-2 | Whether a newly created journal file's directory entry is durable on NTFS after `sync_all` on the file alone (on Unix we also fsync the parent directory; on Windows we do not, because std cannot open a directory handle without `FILE_FLAG_BACKUP_SEMANTICS`). | Microsoft file-system docs; LAB-JRN-1. | First-ever journal creation durability on Windows. | open |
| U-JRN-3 | Whether the journal directory ACL can be restricted to SYSTEM and Administrators so a standard user cannot truncate the journal (the hash chain cannot detect removal of trailing records). | Windows ACL docs; P2 threat model `docs/THREATS.md`. | Journal tamper-resistance claim. | open (P2) |
| U-API-1 | Named-pipe transport details: `PIPE_REJECT_REMOTE_CLIENTS`, a DACL limiting the pipe to the interactive user's SID plus SYSTEM, and how the service identifies the calling client (e.g. impersonation or client-process-id APIs). Names here are from memory, not checked. | Microsoft docs: Named Pipe Security and Access Rights; `CreateNamedPipe`; `GetNamedPipeClientProcessId`; `ImpersonateNamedPipeClient`. | Local API transport (P13). No transport code exists yet. | open |
| U-API-2 | Whether JSON-RPC 2.0 over a named pipe is the right transport versus protobuf/gRPC for UI-stack candidates (E7). | E7 prototype measurements. | Transport choice only; the schema types are transport-independent. | open |
| U-TS-1 | Node's built-in type stripping (`--experimental-strip-types`) behavior and stability on the Node version used in production for `torque-cloud`. Works on Node 22.23.5 in this container. | Node release notes for the deployment version. | Cloud test runner only. | open |
| U-TS-2 | TypeScript 7.0.2 (the version npm resolved) option support: `erasableSyntaxOnly`, `allowImportingTsExtensions` with `noEmit`. Typecheck passes in this container. | TypeScript release notes. | Cloud typecheck config only. | open |
| U-CI-1 | The GitHub Actions workflow (`.github/workflows/ci.yml`) has not run; runner images, action versions (`actions/checkout@v4`, `actions/setup-node@v4`) and the MSVC preset on `windows-latest` are unverified. | First CI run on GitHub. | CI only. | open |
| U-MSVC-1 | The C++ bench model compiles under MSVC with `/W4 /WX /permissive-`. Compiled only with g++ 13.3 here. | LAB-BUILD-1. | Windows build of `native/`. | open |
| U-WIN-1 | The Rust workspace compiles and all tests pass on Windows (x86_64-pc-windows-msvc). Compiled and tested only on Linux here. | LAB-BUILD-1. | Every Rust component on the target OS. | open |

Values that are **intentionally** `unset` (not unverified facts but missing
data) live in profile packs with `status: unset`, e.g. the example UE settings
path in `fixtures/profile-pack/test-vector-1/pack.json`.
