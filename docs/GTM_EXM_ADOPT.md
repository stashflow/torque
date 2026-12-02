# What to adopt from EXM (site, installer, signup flow)

Companion to `docs/GTM.md` (video teardown). Sources: exmtweaks.com/en-us
(home, pricing, download, free-tweaks, affiliate, changelog, reviews,
services, team, support, refund and privacy policies), the 2.3.0 installer the
owner downloaded, and the owner's account of the signup flow. Crawled
2026-12-01. EXM's own numbers below are *their claims*, not verified.

## Verified facts

**Installer (read-only inspection, never executed)**
- `EXM Tweaks_2.3.0_x64-setup.exe`, 217,938,360 bytes (~208 MB).
- Authenticode status `Valid`, "Signature verified". Signer: `EXM TWEAKS,
  s.r.o.`, Bratislava SK, org no. 55 892 116. Certificate carries the Private
  Organization / jurisdiction fields that mark an EV certificate. Issuer
  DigiCert Trusted G4 Code Signing. Valid 2026-11-14 to 2027-11-17.
  DigiCert-timestamped. So EXM *is* signed, and says so on its download page.
- SHA-256 `48925306B078523F74FEBEE3899F070A61A6CFB824A3C1728D53C01BF1F8B26E`.

**Business (their claims)**
- 1,054,468 downloads; "50,000 paying customers"; 4.72/5 over 1,297 on-site
  reviews (Trustpilot showed ~4.3, so the on-site number is self-curated).
- Rough inference only: 50K buyers x ~$25-40 one-time is on the order of $1-2M
  lifetime. Roughly 5% of downloads convert.
- 18 people, fully remote: 8 of them in support, 3 engineers, 1 short-form
  content editor. Discord 150,000+ members. Entities: s.r.o. (Slovakia) and Inc.
  (Delaware), Stripe, tolt.io for affiliates, Overwolf for ads.

**Pricing**
- Free $0 (150+ tweaks). Plus $24.99 one-time (500+). Premium $39.99 one-time
  (1,000+, BIOS tuner, adapter tuner, priority support). Not subscriptions.
  Regional pricing added in 2.3. Premium upgrade from Plus at a discount.
- Services sold separately in EUR: overclocks 39.99-119.99, BIOS 49.99, chipset
  (MSR) tuner 39.99, PC checkup 24.99-39.99, "we install Premium for you" 14.99,
  stream setup 39.99. Delivered under 72 h.

## Adopt

### Acquisition and signup
1. **Account-gated download via Google sign-in.** Click Download, sign in with
   Google in seconds, download starts immediately, then the app logs into the
   same account. Gives them an email, attribution, a licence anchor, review
   prompts, and funnel data at near-zero friction. Torque needs a stance first
   (see Decisions): it claims no egress today.
2. **Download page as a trust page, not a button.** Three steps (run, log in,
   watch the guide), then an FAQ that answers every objection: false virus
   detections, "will AV flag it", "can I get banned", "can I undo", "how do I
   uninstall". Write Torque's with real answers backed by `docs/THREATS.md`.
3. **State the signature in public.** "0 VirusTotal detections and signed with
   an EV certificate" is a line on their page. Torque should say it too, and
   link the hash and the verification steps (right-click, Properties, Digital
   Signatures).
4. **Live download counter** on the hero (social proof).
5. **Free-guides library on the site** (`/free-tweaks`): dated video guides per
   game and per topic (Valorant, Fortnite, Nvidia, mouse, keyboard, XMP/EXPO,
   ping), each a search and YouTube funnel. Add one new guide every ~2 weeks.
6. **Affiliate program with tiers**: 15/20/25% commission by referral volume,
   free Premium at Silver and up, Diamond custom, 30-day attribution, refunds
   claw back commission, payouts via tolt.io, a private affiliate Discord. This
   is the cheapest way to recruit small creators. Torque should require
   disclosure in the terms.
7. **Social stack**: YouTube long form, TikTok daily short tips, Discord for
   community plus a *separate* support Discord. One person's whole job is
   short-form editing.

### Conversion
8. **Three-tier one-time pricing with a comparison matrix** (Basic / General /
   Advanced per category). One-time pricing is a selling point in a market full
   of subscriptions.
9. **Instant licence delivery**: buy, log out/in, tier updates. No key emails.
10. **Upgrade credit**: Plus to Premium costs less than buying Premium outright.
11. **Free-to-paid moves as announcements**: Game Mode and Network Priority
    went free in 2.3 and were promoted as a gift while Game Mode 2.0 was
    teased.
12. **Done-for-you services upsell** at higher margin (overclocks, BIOS,
    checkups) for the customers who will not touch settings. Torque's
    equivalent: a verified "Rig Report review" or guided tuning session once
    lab results exist.

### Trust and retention
13. **Refund policy written as a conversation**: 14 days, "no benchmarks
    required", support asks a few questions first, no retention script, refund
    if it does not help. This converts hesitant buyers. Torque can promise a
    stronger version because it can *measure* "it didn't help".
14. **Smart Warning System + risk badges**: per-tweak impact level, temperature
    warning, breaks-a-feature warning, "new" badge. Torque has the data model
    (tiers R0-R3); show it in the UI.
15. **Automatic restore point on first launch**, dedicated BIOS backup, "restore
    BIOS in 2 clicks", "enable first, apply later" batching. All reflect a
    safety story customers read as competence.
16. **Per-tweak revert and persisted applied state** across update and
    reinstall. Torque's journal already does this; make it the headline.
17. **In-app review prompt** (re-prompts even after a denial) feeding the
    on-site reviews page, and a nudge to Trustpilot. Torque: prompt only after a
    *successful proven run*, so reviews are about outcomes.
18. **Changelog as a product page**: dated, with MAIN and MINOR sections, and
    **patch notes shown inside the app on update**. Pair every release with a
    video.
19. **Fast support**: 8 of 18 staff on support, helpdesk, priority tier for
    paid, a Fixes tab inside the app. Plan support capacity before launch.
20. **Team page with named people and founder story** ("my laptop couldn't hold
    Fortnite"). Cheap, humanizes a tool that edits your OS.
21. **Plain-language privacy policy** with an explicit "what we do not collect"
    list (keystrokes, screenshots, files, browsing history, game credentials).
    Torque's version can go further because egress is zero today.
22. **Hardware-bound licence with free transfers** (HWID reset via ticket) and a
    statement that a Windows reinstall on the same hardware keeps it.
23. **Smart system detection / onboarding questionnaire** feeding recommended
    tweaks. Torque's Bottleneck Radar is the stronger version.
24. **Release cadence**: 2.0.1 (Dec 15) to 2.3 (Nov 27) is about 10 releases in
    a year. Users wait for the next one, and comments say so.

## Where Torque should do it better (their weak spots)

- **"All tweaks are tested and reversible", but their changelog says otherwise.**
  Releases removed or reworked tweaks that "had chances of causing issues",
  pulled network tweaks because "a small percentage experienced issues", fixed
  power plans for "potential bluescreens", and added tweaks like "Disable
  Security Profiles" and "Enable Weak Host Send/Receive". Torque's answer:
  every change journaled and reverted, A/B proven, guard metrics, a Regression
  verdict that blocks shipping the tweak.
- **Before/after numbers are one PC, no method.** The home page animates
  "0 ms" counters with no methodology. Torque's receipts carry CIs, ABBA
  ordering and a thermal gate.
- **Free tier now has ads** (Overwolf) and the privacy policy collects hardware
  config and logs. "No ads, no egress" is a real differentiator.
- **Anti-cheat claim is an assertion** ("never touches game files, memory or
  anti-cheat"). Torque can publish its actual surface in `docs/THREATS.md` and
  the per-feature manifests.
- **Refund still needs a conversation first.** Torque can offer a no-questions
  refund *plus* a measured diagnosis.
- **~208 MB installer.** A small native installer is itself a trust signal.
- Site polish gaps (the cookie banner reads "deleted and is no longer
  working"). Do not copy sloppiness on a page about trust.

## Do not copy

- Unmeasured "any game", "1,000+ optimizations" as the headline. Count of
  tweaks is not value; proven gains are.
- Disabling Windows Update, Defender or security profiles as one-click wins.
- Ads in a free tier of a tool that asks for admin rights.
- Self-curated review pages as the main proof.
- Commission on pure hype claims. Affiliates must show the receipt, not an FPS
  number.

## Suggested order for Torque

1. Code signing (EV or Microsoft Artifact Signing) and a clean small installer.
2. Download page with FAQ, hash, signature instructions, undo and uninstall.
3. Rig Report export + "what I touch" screen + refund policy.
4. Account / Google sign-in decision (below), then gated download.
5. Public changelog and in-app patch notes.
6. First three videos (`docs/GTM.md`), then guides cadence.
7. Affiliate program once there are verdicts to point at.
8. Pricing and tiers, after real lab-verified gains exist.
9. Services upsell, last.

## Decisions for the owner

- **Account gating vs. "no egress".** EXM's easy Google signup is a big win but
  needs a server and sends an email address off the machine. Options: (a)
  gate only the *download* on the website, keep the app fully offline and
  login-free for the free tier; (b) require in-app login like EXM. (a) fits
  "claims only what it can measure" and the current no-egress allowlist. Any
  change must be recorded in `docs/EGRESS_ALLOWLIST.md` and `docs/PRIVACY.md`.
- **Pricing model.** One-time vs subscription, and which crates sit in which
  tier (draft in `docs/GTM.md`).
- **Legal entity and name.** EXM has an s.r.o. and an Inc.; the signing
  certificate and Stripe both need a registered business, and the product name
  is still a placeholder.
