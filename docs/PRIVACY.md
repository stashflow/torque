# Privacy (draft for legal review, F2.6)

What Torque's cloud stores:
- **Licenses:** a hash of the license key, the Stripe payment-intent id,
  status, activation limit. The buyer's e-mail is held only in the outbox
  until the key is sent (delivery not yet implemented).
- **Activations:** a salted hash of device identifiers computed on the
  device; the raw identifiers never leave it.
- **Opt-in telemetry (off by default):** hardware class, game, game build,
  setting, measured effect and its CI, and the salted device hash. No free
  text, no file paths, no user or machine names. Aggregates are released
  only when at least k distinct devices contributed.
- **Rig Ladder:** GPU model, game, settings hash, resolution, image-quality
  score, rendered FPS, salted device hash.

What it never stores: IP addresses in logs, user or machine names, raw
hardware serials, browsing data, game files.

Deletion on request: rows are keyed by the salted device hash; a deletion
tool keyed by that hash is P8 work (not built). Exports from the client
(Rig Report, support bundles) are scrubbed and re-checked (P9).
