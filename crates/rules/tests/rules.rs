#![allow(clippy::unwrap_used, clippy::float_cmp)]

use ed25519_dalek::{Signer, SigningKey};
use proptest::prelude::*;
use serde_json::json;
use std::collections::BTreeSet;
use torque_rules::*;
use torque_signing::{domain, signed_message, SignatureEnvelope, TrustedKeys, SIGNATURE_FORMAT};

fn lim() -> Limits {
    Limits::default()
}

fn facts(pairs: &[(&str, FactValue)]) -> Facts {
    pairs
        .iter()
        .map(|(k, v)| ((*k).to_owned(), v.clone()))
        .collect()
}

fn eval_str(src: &str, f: &Facts) -> Result<Value, EvalError> {
    evaluate(&parse(src, &lim()).unwrap(), f, &lim())
}

#[test]
fn arithmetic_comparison_and_functions() {
    let f = facts(&[
        ("display.refresh_hz", FactValue::Number(60.0)),
        ("display.max_refresh_hz", FactValue::Number(144.0)),
        ("power.plan", FactValue::Text("balanced".into())),
        ("power.on_battery", FactValue::Bool(false)),
    ]);
    assert_eq!(
        eval_str("display.refresh_hz < display.max_refresh_hz", &f),
        Ok(Value::Bool(true))
    );
    assert_eq!(
        eval_str(
            "(display.max_refresh_hz - display.refresh_hz) / 2 == 42",
            &f
        ),
        Ok(Value::Bool(true))
    );
    assert_eq!(eval_str("1 + 2 * 3 == 7", &f), Ok(Value::Bool(true)));
    assert_eq!(eval_str("-abs(-3) == -3", &f), Ok(Value::Bool(true)));
    assert_eq!(
        eval_str("min(1, 2) + max(1, 2) == 3", &f),
        Ok(Value::Bool(true))
    );
    assert_eq!(
        eval_str("between(display.refresh_hz, 59.5, 60.5)", &f),
        Ok(Value::Bool(true))
    );
    assert_eq!(
        eval_str(r#"power.plan == "balanced" && !power.on_battery"#, &f),
        Ok(Value::Bool(true))
    );
    assert_eq!(
        eval_str("known(display.refresh_hz) && !known(gpu.temp_c)", &f),
        Ok(Value::Bool(true))
    );
}

#[test]
fn kleene_logic_over_unknown_facts() {
    let f = facts(&[
        ("t", FactValue::Bool(true)),
        ("f", FactValue::Bool(false)),
        ("u", FactValue::Unknown),
    ]);
    let cases = [
        ("t && u", Value::Unknown),
        ("f && u", Value::Bool(false)),
        ("u && f", Value::Bool(false)),
        ("t || u", Value::Bool(true)),
        ("f || u", Value::Unknown),
        ("!u", Value::Unknown),
        ("missing.fact > 3", Value::Unknown),
        ("missing.fact > 3 || t", Value::Bool(true)),
        ("abs(missing.fact) == 1", Value::Unknown),
    ];
    for (src, want) in cases {
        assert_eq!(eval_str(src, &f), Ok(want), "{src}");
    }
}

#[test]
fn type_errors_and_arithmetic_faults_are_errors_not_silent_false() {
    let f = facts(&[
        ("s", FactValue::Text("x".into())),
        ("n", FactValue::Number(1.0)),
    ]);
    assert!(matches!(eval_str("s + 1 > 0", &f), Err(EvalError::Type(_))));
    assert!(matches!(eval_str("s == n", &f), Err(EvalError::Type(_))));
    assert!(matches!(eval_str("n && true", &f), Err(EvalError::Type(_))));
    assert_eq!(eval_str("n / 0 > 1", &f), Err(EvalError::DivisionByZero));
    let huge = facts(&[("n", FactValue::Number(f64::MAX))]);
    assert_eq!(eval_str("n * 10 > 1", &huge), Err(EvalError::NonFinite));
    // A non-finite fact value is treated as unknown, never as a number.
    let nan = facts(&[("n", FactValue::Number(f64::NAN))]);
    assert_eq!(eval_str("n > 1", &nan), Ok(Value::Unknown));
    assert_eq!(eval_str("known(n)", &nan), Ok(Value::Bool(false)));
}

#[test]
fn grammar_rejections() {
    for bad in [
        "",
        "1 <",
        "a < b < c",
        "foo(1)",
        "known(1)",
        "abs(1, 2)",
        "between(1, 2)",
        "1.",
        "1x",
        "\"unterminated",
        "a..b",
        "a.",
        "A > 1",
        "a = 1",
        "a & b",
        "system(\"rm\")",
        "(1",
        "1)",
        "\"tab\there\"",
        "\u{e9} > 1",
    ] {
        assert!(parse(bad, &lim()).is_err(), "{bad:?} parsed");
    }
}

#[test]
fn limits_hold_without_stack_overflow() {
    let deep = format!("{}1{}", "(".repeat(10_000), ")".repeat(10_000));
    let big = Limits {
        max_source_bytes: 100_000,
        max_tokens: 100_000,
        ..lim()
    };
    assert!(matches!(parse(&deep, &big), Err(ParseError::TooDeep(_))));
    let nots = format!("{}true", "!".repeat(10_000));
    assert!(matches!(parse(&nots, &big), Err(ParseError::TooDeep(_))));
    assert!(matches!(
        parse(&"1+".repeat(600), &lim()),
        Err(ParseError::TooLong(_) | ParseError::TooManyTokens(_))
    ));
    let wide = vec!["a > 1"; 200].join(" || ");
    let wide_limits = Limits {
        max_source_bytes: 10_000,
        max_tokens: 10_000,
        ..lim()
    };
    assert!(matches!(
        parse(&wide, &wide_limits),
        Err(ParseError::TooManyNodes(_))
    ));
    // Reasonable nesting is fine.
    assert!(parse("((((((((a > 1))))))))", &lim()).is_ok());
    // Fuel bounds evaluation even for an expression that parsed.
    let e = parse(&vec!["1"; 100].join(" + "), &lim()).unwrap();
    let starved = Limits { fuel: 10, ..lim() };
    assert_eq!(
        evaluate(&e, &Facts::new(), &starved),
        Err(EvalError::OutOfFuel)
    );
}

// ---- generated-expression round trip ----

fn print(e: &Expr) -> String {
    match e {
        Expr::Number(v) => format!("{v:?}"),
        Expr::Text(s) => format!("{:?}", s),
        Expr::Bool(b) => b.to_string(),
        Expr::Fact(p) => p.clone(),
        Expr::Not(x) => format!("!({})", print(x)),
        Expr::Neg(x) => format!("-({})", print(x)),
        Expr::Binary(op, a, b) => {
            let o = match op {
                BinaryOp::Or => "||",
                BinaryOp::And => "&&",
                BinaryOp::Eq => "==",
                BinaryOp::Ne => "!=",
                BinaryOp::Lt => "<",
                BinaryOp::Le => "<=",
                BinaryOp::Gt => ">",
                BinaryOp::Ge => ">=",
                BinaryOp::Add => "+",
                BinaryOp::Sub => "-",
                BinaryOp::Mul => "*",
                BinaryOp::Div => "/",
            };
            format!("({}) {o} ({})", print(a), print(b))
        }
        Expr::Call(f, args) => format!(
            "{}({})",
            f.name(),
            args.iter().map(print).collect::<Vec<_>>().join(", ")
        ),
    }
}

fn arb_expr() -> impl Strategy<Value = Expr> {
    let leaf = prop_oneof![
        (0u32..10_000).prop_map(|n| Expr::Number(f64::from(n) / 4.0)),
        "[a-z]{1,6}(\\.[a-z_]{1,6}){0,2}"
            .prop_filter("keywords", |s| s != "true"
                && s != "false"
                && !["known", "abs", "min", "max", "between"].contains(&s.as_str()))
            .prop_map(Expr::Fact),
        any::<bool>().prop_map(Expr::Bool),
        "[a-z ]{0,8}".prop_map(Expr::Text),
    ];
    leaf.prop_recursive(5, 48, 3, |inner| {
        let ops = prop_oneof![
            Just(BinaryOp::Or),
            Just(BinaryOp::And),
            Just(BinaryOp::Eq),
            Just(BinaryOp::Lt),
            Just(BinaryOp::Add),
            Just(BinaryOp::Mul),
            Just(BinaryOp::Div),
            Just(BinaryOp::Ge),
        ];
        prop_oneof![
            inner.clone().prop_map(|e| Expr::Not(Box::new(e))),
            (ops, inner.clone(), inner.clone()).prop_map(|(o, a, b)| Expr::Binary(
                o,
                Box::new(a),
                Box::new(b)
            )),
            (inner.clone(), inner.clone()).prop_map(|(a, b)| Expr::Call(Func::Min, vec![a, b])),
        ]
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(2000))]

    /// Fuzz: arbitrary text never panics the lexer, parser or evaluator.
    #[test]
    fn arbitrary_text_never_panics(src in ".{0,200}") {
        if let Ok(e) = parse(&src, &lim()) {
            let _ = evaluate(&e, &Facts::new(), &lim());
        }
    }

    /// Fuzz with grammar-shaped noise for deeper parser coverage.
    #[test]
    fn grammar_shaped_noise_never_panics(src in "[a-z0-9 ().,!<>=&|+*/\"-]{0,120}") {
        if let Ok(e) = parse(&src, &lim()) {
            let _ = evaluate(&e, &Facts::new(), &lim());
        }
    }

    /// Generated ASTs print and re-parse to the same tree, and evaluation is
    /// deterministic and within fuel.
    #[test]
    fn generated_expressions_round_trip(e in arb_expr(), n in -100i32..100, b in any::<bool>()) {
        let wide = Limits { max_source_bytes: 1 << 16, max_tokens: 1 << 12, max_depth: 64, max_nodes: 1 << 10, fuel: 1 << 12 };
        let src = print(&e);
        let back = parse(&src, &wide).unwrap();
        prop_assert_eq!(&back, &e);
        let f: Facts = e.facts().into_iter().enumerate()
            .map(|(i, k)| (k, if i % 2 == 0 { FactValue::Number(f64::from(n)) } else { FactValue::Bool(b) }))
            .collect();
        prop_assert_eq!(evaluate(&e, &f, &wide), evaluate(&back, &f, &wide));
    }
}

// ---- packs ----

const SEED: [u8; 32] = [3u8; 32];

fn keys() -> TrustedKeys {
    let mut k = TrustedKeys::new();
    k.add_hex(
        "rules-test",
        &hex::encode(SigningKey::from_bytes(&SEED).verifying_key().to_bytes()),
    )
    .unwrap();
    k
}

fn sign(d: &[u8], payload: &[u8]) -> SignatureEnvelope {
    SignatureEnvelope {
        format: SIGNATURE_FORMAT.into(),
        algorithm: "ed25519".into(),
        key_id: "rules-test".into(),
        signature_hex: hex::encode(
            SigningKey::from_bytes(&SEED)
                .sign(&signed_message(d, "rules-test", payload))
                .to_bytes(),
        ),
    }
}

fn actuators() -> BTreeSet<String> {
    ["sim.setting".to_owned()].into()
}

fn pack(rules: serde_json::Value) -> Vec<u8> {
    serde_json::to_vec(&json!({"schema_version": 1, "pack_id": "display-doctor", "pack_version": 1, "rules": rules})).unwrap()
}

fn refresh_rule() -> serde_json::Value {
    json!({
        "id": "display.refresh_below_max",
        "feature_id": "display-doctor",
        "condition": "display.refresh_hz < display.max_refresh_hz",
        "finding": {"severity": "advisory", "why_key": "finding.refresh_below_max",
                    "evidence": ["display.refresh_hz", "display.max_refresh_hz"], "claims_allowed": ["diagnostic_only"]},
        "action": {"kind": "propose_change", "actuator_id": "sim.setting", "target": "display/refresh_hz",
                   "intended": {"present": true, "value": 144}, "why_key": "ledger.refresh_to_max"}
    })
}

#[test]
fn signed_pack_loads_and_evaluates_all_outcomes() {
    let mut err_rule = refresh_rule();
    err_rule["id"] = json!("broken.type");
    err_rule["condition"] = json!("display.name > 3");
    err_rule["finding"]["evidence"] = json!(["display.name"]);
    let payload = pack(json!([refresh_rule(), err_rule]));
    let compiled = load_signed(
        &payload,
        &sign(domain::RULE_PACK, &payload),
        &keys(),
        &actuators(),
        &lim(),
    )
    .unwrap();
    let f = facts(&[
        ("display.refresh_hz", FactValue::Number(60.0)),
        ("display.max_refresh_hz", FactValue::Number(144.0)),
        ("display.name", FactValue::Text("x".into())),
    ]);
    let out = evaluate_pack(&compiled, &f, &lim());
    assert_eq!(
        out[0],
        RuleOutcome::Fired {
            rule_id: "display.refresh_below_max".into()
        }
    );
    assert!(matches!(&out[1], RuleOutcome::Error { .. }));

    let unknown = facts(&[("display.refresh_hz", FactValue::Number(60.0))]);
    assert_eq!(
        evaluate_pack(&compiled, &unknown, &lim())[0],
        RuleOutcome::Undetermined {
            rule_id: "display.refresh_below_max".into(),
            unknown_facts: vec!["display.max_refresh_hz".into()]
        }
    );
}

#[test]
fn signature_and_domain_are_enforced() {
    let payload = pack(json!([refresh_rule()]));
    for d in [domain::PROFILE_PACK, domain::KILL_SWITCH] {
        assert!(matches!(
            load_signed(&payload, &sign(d, &payload), &keys(), &actuators(), &lim()),
            Err(RulePackError::Signature(_))
        ));
    }
}

#[test]
fn validation_rejections() {
    let check = |mutate: &dyn Fn(&mut serde_json::Value)| {
        let mut r = refresh_rule();
        mutate(&mut r);
        let payload = pack(json!([r]));
        load_signed(
            &payload,
            &sign(domain::RULE_PACK, &payload),
            &keys(),
            &actuators(),
            &lim(),
        )
    };
    assert!(matches!(
        check(&|r| r["finding"]["evidence"] = json!(["display.refresh_hz"])),
        Err(RulePackError::EvidenceIncomplete { .. })
    ));
    assert!(matches!(
        check(&|r| r["action"]["actuator_id"] = json!("registry.raw_write")),
        Err(RulePackError::UnknownActuator { .. })
    ));
    assert!(matches!(
        check(&|r| r["finding"]["claims_allowed"] = json!(["rendered_fps_measured"])),
        Err(RulePackError::ChangeClaimsGain { .. })
    ));
    assert!(matches!(
        check(&|r| r["finding"]["claims_allowed"] = json!([])),
        Err(RulePackError::NoClaims { .. })
    ));
    assert!(matches!(
        check(&|r| r["finding"]["claims_allowed"] = json!(["makes_pc_faster"])),
        Err(RulePackError::Schema(_))
    ));
    assert!(matches!(
        check(&|r| r["condition"] = json!("exec(1)")),
        Err(RulePackError::Condition { .. })
    ));
    assert!(matches!(
        check(&|r| r["action"] = json!({"kind": "run_script", "script": "x"})),
        Err(RulePackError::Schema(_))
    ));
    assert!(matches!(
        check(&|r| r["id"] = json!("Bad Id")),
        Err(RulePackError::BadIdentifier(_))
    ));
    let dup = pack(json!([refresh_rule(), refresh_rule()]));
    assert!(matches!(
        load_signed(
            &dup,
            &sign(domain::RULE_PACK, &dup),
            &keys(),
            &actuators(),
            &lim()
        ),
        Err(RulePackError::DuplicateRule(_))
    ));
}
