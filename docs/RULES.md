# Rule-pack expression language (`crates/rules`)

Rule packs are signed **data** (domain `torque-rule-pack-v1`). A rule is
`condition over facts -> finding -> advice or an existing actuator id`.

## Grammar

```
expr    := or
or      := and ( "||" and )*
and     := cmp ( "&&" cmp )*
cmp     := sum ( ("=="|"!="|"<"|"<="|">"|">=") sum )?      -- comparisons do not chain
sum     := term ( ("+"|"-") term )*
term    := unary ( ("*"|"/") unary )*
unary   := "!" unary | "-" unary | primary
primary := number | string | "true" | "false" | fact | call | "(" expr ")"
fact    := [a-z][a-z0-9_]* ( "." [a-z0-9_]+ )*                -- e.g. display.refresh_hz
call    := ("known"|"abs"|"min"|"max"|"between") "(" args ")"
number  := digits ( "." digits )?                             -- finite only, no exponent
string  := '"' printable ASCII, escapes \" and \\ only '"'   -- at most 256 bytes
```

Functions: `known(fact)` (true iff the fact is present and not Unknown; the
argument must be a fact), `abs(x)`, `min(a, b)`, `max(a, b)`,
`between(x, lo, hi)` (inclusive). Nothing else exists: no variables, loops,
I/O, time, randomness or host calls.

## Semantics

* Facts are `number | bool | text | unknown`. A missing or non-finite fact
  is `unknown`.
* Kleene three-valued logic: `false && unknown = false`,
  `true || unknown = true`, otherwise `unknown` propagates through
  arithmetic, comparisons and `!`.
* A rule **fires only on a definite `true`**. `unknown` yields an
  `Undetermined` outcome listing the unknown facts.
* Type mismatches, division by zero and non-finite arithmetic are
  **errors**, reported per rule, never silently false.

## Limits (defaults; `Limits`)

| Limit | Default |
|---|---|
| Source length | 1024 bytes |
| Tokens | 256 |
| Nesting depth (parens, unary, call args) | 32 |
| AST nodes | 256 |
| Evaluation fuel (node visits) | 1024 |

These are sanity bounds, not tuned values. The parser is recursive with
depth checked before descent, so hostile input (10 000 nested parens) fails
with `TooDeep` rather than overflowing the stack.

## Pack validation (at load, after signature verification)

* Rule ids unique; identifiers lowercase.
* `finding.evidence` must include every fact the condition reads.
* `claims_allowed` non-empty, from the closed vocabulary in
  `torque_policy::claims::Claim`.
* `propose_change` must name an actuator registered in this build, carry a
  `why_key`, and may only claim `diagnostic_only` (gains need A/B receipts).
* `torque-dev check` additionally requires each rule's claims to be within
  its feature manifest's `claims_allowed`; `RulePackAnalyzer` intersects them
  at runtime as well.

A proposal never applies itself: the feature runtime routes it through
`Engine::apply_change`, so the Never-list policy, the journal, verification
and revert all apply.
