# Bottleneck Radar decision procedure (`crates/radar`)

Input: one window of frames (rendered frames only when frame type is
tracked) and, if a verified source exists, the target process's VRAM usage
and budget. Thresholds: the `radar.*` keys of a profile pack. An `unset` key
stops classification; `unverified` keys are used but the result is labeled
`thresholds: unverified`.

Features: `g` = median(GPU busy / frame time), `c` = median(CPU busy / frame
time) over frames where both are known; frame-time CV; P99/P50; VRAM
usage/budget.

Order of decisions:
1. Fewer than `min_frames` frames → **undetermined**.
2. Known fraction below `min_known_fraction` → **undetermined**.
3. VRAM usage/budget ≥ `vram_usage_over_budget` → **vram_bound** (only
   when a VRAM reading exists; otherwise listed in `not_evaluated`).
4. `g ≥ gpu_bound_busy_ratio` → **gpu_bound**.
5. `c ≥ cpu_bound_busy_ratio` → **cpu_bound**.
6. CV ≥ `pacing_cv` or P99/P50 ≥ `pacing_p99_over_p50` → **pacing_bound**.
7. `g` and `c` both ≤ `limited_max_busy_ratio` → **frame_limited** (a cap
   or sync sets the rate; throughput tweaks cannot help).
8. Otherwise **undetermined**.

Confidence: for CPU/GPU-bound and frame-limited, the share of frames whose
own per-frame label matches; for VRAM/pacing (window properties), the share
of frames with data. Every result lists the reasons in plain text.

Calibration (`calibration.rs`): confusion matrix, grid sweep on a training
set with deterministic tie-break, evaluation on a disjoint held-out set, and
candidate pack entries that are always `unverified`. Only an owner lab run
(LAB-RADAR-1) can justify `verified` values. A learned model may replace the
rules only if it beats them on held-out data (A8).

Simulator status: on synthetic traces (`hwsim::synth`, 5 kinds × 50 seeds)
the procedure with the simulator placeholder pack labels every window
correctly. That shows internal consistency only; it says nothing about
accuracy on real games.
