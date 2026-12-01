# Egress allowlist (D1.9)

Every network destination Torque's shipped binaries may contact. CI
(`tools/check_egress.py`) fails when shipped source references a host that
is not in this table. Adding a row requires a reason and two-person review.

As of P0B the product contacts **no** network destination: licensing,
profile-pack and kill-switch delivery, and opt-in telemetry arrive in P5 and
will add their hosts here.

| Host | Purpose | Added in |
|---|---|---|
