//! Rule packs: "condition over facts -> finding -> advice or an existing
//! actuator id" (D3.3).
//!
//! The expression language (see `docs/RULES.md`) has no loops, no variables,
//! no I/O and no host calls beyond a fixed set of pure functions. Parsing is
//! bounded by source length, token count, nesting depth and node count;
//! evaluation by a fuel counter. Missing facts evaluate to `Unknown` under
//! Kleene three-valued logic, and a rule fires only on a definite `true`.
//! A rule never changes anything itself: a `propose_change` action is handed
//! to the feature runtime, which must go through the policy engine and the
//! journaled `Engine`.

mod expr;
mod pack;

pub use expr::{
    evaluate, parse, BinaryOp, EvalError, Expr, FactValue, Facts, Func, Limits, ParseError, Value,
};
pub use pack::{
    evaluate_pack, load_signed, Action, CompiledPack, FindingTemplate, Rule, RuleOutcome, RulePack,
    RulePackError, Severity, RULE_PACK_SCHEMA_VERSION,
};
