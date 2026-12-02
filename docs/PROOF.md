# A/B Proof and Sweet Spot (P3)

## Experiment design (`crates/proof`)
* Arms: A = baseline (change reverted), B = treatment (change applied). The
  bench switches arms only through the journaled engine.
* Order: `Abba` (A B B A per block → one pair per block, cancels linear
  drift; tested with strong simulated heat soak) or seeded `RandomizedPairs`.
* Warm-up frames are discarded by CPU start time. Rendered frames only when
  frame type is tracked; otherwise the receipt says `untracked`.
* Thermal gate (from a pack; unset → receipt says "not verified"): cool down
  until the start temperature is under `max_start_c` and within
  `match_band_c` of the first run; abort after `max_cooldowns`. The bench is
  always returned to arm A, even on abort.
* Per-block pair = mean(A runs) vs mean(B runs); paired percentile bootstrap
  (docs/STATS.md); guard metrics fail when the mean worsens by more than
  their tolerance; any treatment-arm crash blocks the result; Holm across all
  features tested together.

## Verdicts
`Proven` (CI excludes 0, Holm-adjusted p ≤ α, guards ok, no crash),
`NoMeasurableGain`, `Regression`, `BlockedByGuard`,
`NotSignificantAfterCorrection`.

## Report generator (claims policy, A7.5)
Rendered and displayed FPS separate; displayed FPS must state whether it
includes generated frames (unknown → refused; untracked frame type with
generation → refused); no summing (`combine_individual` always refuses; >1
feature without a measured stack prints "not additive"); every gain with CI;
CI crossing zero → "No measurable gain"; simulated receipts never in a Rig
Report; every line screened against `claims_allowed`; single-machine
generalization stated.

## Sweet Spot (`crates/sweetspot`)
* Lossless INI editing (value bytes only; BOM/CRLF/comments/unknown lines
  preserved; keys never added; ambiguous keys refused).
* `UeIniAdapter`: path and keys from a pack; Fortnite pack ships fully
  `unset` (LAB-SWEET-1 supplies a real file).
* `settings.file` actuator: atomic write (temp + fsync + rename), refuses
  symlinks/oversize, and a transition is accepted only if it changes nothing
  but schema keys with allowed values.
* Image quality: SSIM (8×8 windows, stride 4) → loss = 1 − SSIM; indicator only.
* Pareto front over proven candidates (conservative gain = CI lower bound vs
  loss); recommendation within the user's quality budget, or an honest
  "keep current settings"; bottleneck-aware pruning (frame-limited → nothing).

## Bench rig
`native/bench`: scene model + CPU work kernel (tested on Linux); D3D11
renderer `d3d11/bench_d3d11.cpp` WRITTEN, Windows-only, not compiled here.
D3D12/Vulkan backends and the open-source-renderer adapter are not written.
