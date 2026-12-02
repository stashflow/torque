# Go-to-market playbook (from the EXM teardown)

Source: EXM video "The ONLY Windows Optimization App You Will EVER Need"
(https://www.youtube.com/watch?v=O2gsXHBdjIA, 54.7K subs, 13K views in 4 days).
A 7-minute product demo presented as a tutorial; nearly every line has a job.
Product name is a placeholder (see README).

## What EXM does and why

| Move | Where | Purpose |
|---|---|---|
| "ONLY... EVER NEED" title; keyword-dump description (Fortnite, Valorant, CS2, Warzone, "debloat Windows 11"); keyword-named chapters | Title, description | Search traffic and the click |
| Stock FPS shown in the first 20 s, "after" promised later | 0:16 | Retention hook |
| "Is it safe?" chapter: "zero detections", "4.6 on Trustpilot" | 0:23 | Pre-empts the biggest objection |
| Auto-backup, Fixes tab, red and temperature warnings, "always read it" | 0:46-1:26 | Looks honest; shifts blame to the user if something breaks |
| Three Premium pitches: mid-video aside (2:29), pinned "YOUTUBE" 10% code, Free vs Premium benchmark (6:36) | Throughout | The upsell is the real goal; a real free tier makes paid credible |
| "Comment your CPU/GPU/RAM and I'll tell you which value" | 1:38 | Comment boost, free spec data, personal-service feel |
| "At 2,000 likes, a Premium giveaway in our Discord" | 4:06 | Likes plus Discord growth (video has 328 likes vs that goal) |
| "Please leave a Trustpilot review" | 6:50 | Feeds the trust badge used at 0:30 |
| Game Mode and some network tweaks made free "to get used to it" before "Game Mode 2.0" | 5:25-6:08 | Habit formation, release teaser, free-for-paid "balance" |
| "Specifically tailored for you", "any game", "over 1,000 optimizations" | 0:00 | Personalization and scale as selling points, with no measurement behind them |
| "Been waiting for this update" comments; update videos; test builds shown on camera | Comments, 4:29 | Anticipated release cadence |

Comments are mostly one-liners ("Exm on top", "W update"), many posted within
hours of each other. Cannot tell fanbase from seeding, but it is thin social
proof.

## Where Torque beats it

EXM's proof is one PC's before and after: no method, no confidence interval,
"gained like 150 fps" anecdotes. Torque already has what it cannot copy: the
A/B proof engine (`docs/PROOF.md`: ABBA ordering, paired bootstrap CI,
Proven / NoMeasurableGain / Regression verdicts) and a journaled undo. Steal
the structure; replace claims with receipts.

## Playbook

1. **Trust before FPS.** Open with the proof and the undo: show a change, the
   receipt, then one-click revert. Replace "is it safe?" with "what we touch,
   what we never touch, how you undo it." No network egress yet
   (`docs/EGRESS_ALLOWLIST.md`), so "it doesn't phone home" is a real claim.
   Show the anti-cheat position from `docs/THREATS.md`; add a VirusTotal
   result once builds exist.
2. **Measured honesty as the content engine.** Series: "We tested [popular
   tweak]. Verdict: NoMeasurableGain / Regression / Proven." EXM cannot make
   this without exposing its own tweaks. Demand signal: "I Tested If PC Tweaks
   Are Actually Worth It..." 10K views in 4 days; "I Paid ChatGPT $100 to
   Optimize My PC" 1.9M.
3. **Free tier proves value, paid tier goes deeper.** *Proposal, not decided.*
   Free: scan, Bottleneck Radar diagnosis, clean-sweep, proof run for single
   features. Paid: Sweet Spot, stacked-feature proof, overlay tier, cloud rule
   packs. Ship free-feature drops as dated events with the paid roadmap teased.
4. **Engagement that yields verifiable proof.** Replace "comment your specs"
   with "share your Rig Report" (card with CI and verdict). Replace "like for
   a giveaway" with a Discord where people post receipts. One pinned promo
   code, tracked per video, disclosed as a promo/affiliate code.
5. **Release cadence as content.** One video per phase or release, built from
   `docs/STATUS/`. Tease the next at the end.
6. **Search structure.** Keyword chapters, a "stock vs after" result on screen
   in the first 20 s, and a title with a category claim that can be backed.

## Do not copy

- "Any game", "absolutely insane results", 150 fps anecdotes. The
  `claims_allowed` gate refuses these; that refusal is the differentiator.
- Blanket "apply literally everything." EXM's own warnings admit tweaks break
  features and raise temperatures.
- Seeded-looking comments. They destroy the trust being built.
- Incentivized reviews. Reward honest receipts, not stars; disclose any promo
  code.

## Constraint

Per `docs/STATUS/`, nothing is `LAB-VERIFIED` yet and the Fortnite pack ships
`unset`. No FPS number goes in a public video until lab runs land. Until then,
publish only the method, the undo, and the privacy/egress posture. The first
FPS claim must come straight from a real Rig Report.

## First three videos (draft)

1. "Every PC tweak changes something. Here's how we prove it and undo it" -
   method, receipt, revert demo. No FPS claims.
2. "We tested [most popular tweak]" - first verdict video, once a lab run
   exists.
3. Release walkthrough tied to the next phase's `docs/STATUS/` entry, with a
   free-feature drop and a teaser for what is next.
