# Statistics used by A/B Proof (`crates/stats`)

All functions are pure. Random procedures take an explicit seed (SplitMix64),
so every receipt is reproducible from its inputs.

## Frame metrics (`FrameTimes`)

Input: rendered frame times `t_i` in milliseconds, capture order. Zero,
negative and non-finite values are rejected (never coerced to 0).

| Metric | Formula |
|---|---|
| Average FPS | `1000 · n / Σ t_i` (frames per elapsed second; not the mean of per-frame FPS) |
| Percentile `p` | Hyndman–Fan type 7: `h = (n−1)·p/100`, `x[⌊h⌋] + (h−⌊h⌋)(x[⌊h⌋+1] − x[⌊h⌋])` on ascending `x` |
| x% low, `PercentileFrameTime` | `1000 / P(100−x)` of frame time |
| x% low, `MeanOfSlowest` | `k = ⌈n·x/100⌉` (≥1); `1000·k / Σ(slowest k)` — FPS over the time spent in the slowest x% |
| Frame-time variance | population variance (Welford), ms² |
| Mean successive delta | mean of `|t_{i+1} − t_i|`, ms (pacing indicator) |

Both low definitions exist because they disagree sharply on short hitches:
99 frames at 10 ms + one 50 ms frame gives a 1% low of 96.15 FPS
(`PercentileFrameTime`) vs 20 FPS (`MeanOfSlowest`). Every summary carries the
`low_definition` used, and the UI must show its label. Which one is the
product default is an owner/UX decision; the experiment engine (P3) records
both.

Displayed (generated) FPS is never computed from these inputs; it is a separate
field everywhere (A7.5).

## Paired inference (`paired_analysis`)

Input: per-block pairs `(baseline_i, treatment_i)` from interleaved runs
(ABBA or randomized blocks; the design itself is P3). `d_i = treatment_i −
baseline_i`.

* **CI:** percentile bootstrap of `mean(d)`, `B` resamples (default 10 000),
  quantiles at `α/2`, `1−α/2` with the type-7 rule. Known to under-cover for
  very small `n`; the coverage test in `tests/known_answers.rs` checks
  `n = 20` Gaussian data lands in [0.88, 0.99] at 95%.
* **p-value:** shift `d` to mean 0, bootstrap the mean, `p = (1 + #{|m*| ≥
  |mean(d)|}) / (1 + B)`.
* **Verdict:** `Improvement` if the CI excludes 0 in the metric's good
  direction, `Regression` if it excludes 0 in the bad direction, else
  `NoMeasurableChange` (a first-class result, A2.6).
* **Multiple features:** `holm_adjust` (Holm–Bonferroni step-down,
  monotone-adjusted, capped at 1). A feature is "proven" only if its verdict is
  `Improvement`, its Holm-adjusted p ≤ α, and no guard metric regresses beyond
  tolerance (guard logic is P3).
* **Outliers:** `mad_flags` flags run-level summaries whose robust z-score
  `|x − median| / (1.4826·MAD)` exceeds a threshold. It never removes data,
  and it must never be applied to individual frame times (spikes are the
  signal). Excluding a flagged run is a pre-registered rule recorded in the
  receipt.

Run counts, `B`, α and the outlier threshold are initial defaults; they are
calibrated from measured run-to-run variance in the P3 pilot and the
calibration is recorded (A7.3).
