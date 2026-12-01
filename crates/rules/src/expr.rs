use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use thiserror::Error;

/// Hard limits. Defaults are conservative sanity bounds, not tuned numbers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    pub max_source_bytes: usize,
    pub max_tokens: usize,
    pub max_depth: usize,
    pub max_nodes: usize,
    pub fuel: u32,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_source_bytes: 1024,
            max_tokens: 256,
            max_depth: 32,
            max_nodes: 256,
            fuel: 1024,
        }
    }
}

/// A fact as provided by probes. `Unknown` carries no value.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
pub enum FactValue {
    Number(f64),
    Bool(bool),
    Text(String),
    Unknown,
}

pub type Facts = BTreeMap<String, FactValue>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinaryOp {
    Or,
    And,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    Add,
    Sub,
    Mul,
    Div,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Func {
    Known,
    Abs,
    Min,
    Max,
    Between,
}

impl Func {
    fn from_name(s: &str) -> Option<Self> {
        Some(match s {
            "known" => Self::Known,
            "abs" => Self::Abs,
            "min" => Self::Min,
            "max" => Self::Max,
            "between" => Self::Between,
            _ => return None,
        })
    }

    fn arity(self) -> usize {
        match self {
            Self::Known | Self::Abs => 1,
            Self::Min | Self::Max => 2,
            Self::Between => 3,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Known => "known",
            Self::Abs => "abs",
            Self::Min => "min",
            Self::Max => "max",
            Self::Between => "between",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Expr {
    Number(f64),
    Text(String),
    Bool(bool),
    Fact(String),
    Not(Box<Expr>),
    Neg(Box<Expr>),
    Binary(BinaryOp, Box<Expr>, Box<Expr>),
    Call(Func, Vec<Expr>),
}

impl Expr {
    /// Every fact path the expression reads.
    pub fn facts(&self) -> BTreeSet<String> {
        let mut out = BTreeSet::new();
        self.collect_facts(&mut out);
        out
    }

    fn collect_facts(&self, out: &mut BTreeSet<String>) {
        match self {
            Self::Fact(p) => {
                out.insert(p.clone());
            }
            Self::Not(e) | Self::Neg(e) => e.collect_facts(out),
            Self::Binary(_, a, b) => {
                a.collect_facts(out);
                b.collect_facts(out);
            }
            Self::Call(_, args) => args.iter().for_each(|a| a.collect_facts(out)),
            Self::Number(_) | Self::Text(_) | Self::Bool(_) => {}
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ParseError {
    #[error("expression exceeds {0} bytes")]
    TooLong(usize),
    #[error("expression exceeds {0} tokens")]
    TooManyTokens(usize),
    #[error("expression nests deeper than {0}")]
    TooDeep(usize),
    #[error("expression exceeds {0} nodes")]
    TooManyNodes(usize),
    #[error("unexpected character {0:?} at byte {1}")]
    BadChar(char, usize),
    #[error("malformed number at byte {0}")]
    BadNumber(usize),
    #[error("unterminated or invalid string at byte {0}")]
    BadString(usize),
    #[error("unknown function {0:?}")]
    UnknownFunction(String),
    #[error("function {name} takes {expected} argument(s), got {got}")]
    Arity {
        name: &'static str,
        expected: usize,
        got: usize,
    },
    #[error("known() takes a fact path")]
    KnownNeedsFact,
    #[error("unexpected token {0}")]
    Unexpected(String),
    #[error("unexpected end of expression")]
    UnexpectedEnd,
}

#[derive(Debug, Clone, PartialEq)]
enum Tok {
    Num(f64),
    Str(String),
    Ident(String),
    LParen,
    RParen,
    Comma,
    Op(&'static str),
}

fn lex(src: &str, limits: &Limits) -> Result<Vec<Tok>, ParseError> {
    if src.len() > limits.max_source_bytes {
        return Err(ParseError::TooLong(limits.max_source_bytes));
    }
    let b = src.as_bytes();
    let mut i = 0;
    let mut out = Vec::new();
    while i < b.len() {
        if out.len() >= limits.max_tokens {
            return Err(ParseError::TooManyTokens(limits.max_tokens));
        }
        let c = b[i];
        match c {
            b' ' | b'\t' | b'\n' | b'\r' => i += 1,
            b'(' => {
                out.push(Tok::LParen);
                i += 1;
            }
            b')' => {
                out.push(Tok::RParen);
                i += 1;
            }
            b',' => {
                out.push(Tok::Comma);
                i += 1;
            }
            b'0'..=b'9' => {
                let start = i;
                while i < b.len() && b[i].is_ascii_digit() {
                    i += 1;
                }
                if i < b.len() && b[i] == b'.' {
                    i += 1;
                    let frac = i;
                    while i < b.len() && b[i].is_ascii_digit() {
                        i += 1;
                    }
                    if i == frac {
                        return Err(ParseError::BadNumber(start));
                    }
                }
                if i < b.len() && (b[i].is_ascii_alphabetic() || b[i] == b'_') {
                    return Err(ParseError::BadNumber(start));
                }
                let v: f64 = src[start..i]
                    .parse()
                    .map_err(|_| ParseError::BadNumber(start))?;
                if !v.is_finite() {
                    return Err(ParseError::BadNumber(start));
                }
                out.push(Tok::Num(v));
            }
            b'"' => {
                let start = i;
                i += 1;
                let mut s = String::new();
                loop {
                    let Some(&ch) = b.get(i) else {
                        return Err(ParseError::BadString(start));
                    };
                    match ch {
                        b'"' => {
                            i += 1;
                            break;
                        }
                        b'\\' => match b.get(i + 1) {
                            Some(b'"') => {
                                s.push('"');
                                i += 2;
                            }
                            Some(b'\\') => {
                                s.push('\\');
                                i += 2;
                            }
                            _ => return Err(ParseError::BadString(start)),
                        },
                        0x20..=0x7e => {
                            s.push(ch as char);
                            i += 1;
                        }
                        _ => return Err(ParseError::BadString(start)),
                    }
                    if s.len() > 256 {
                        return Err(ParseError::BadString(start));
                    }
                }
                out.push(Tok::Str(s));
            }
            b'a'..=b'z' => {
                let start = i;
                while i < b.len()
                    && (b[i].is_ascii_lowercase()
                        || b[i].is_ascii_digit()
                        || b[i] == b'_'
                        || b[i] == b'.')
                {
                    i += 1;
                }
                let ident = &src[start..i];
                if ident.ends_with('.') || ident.contains("..") || ident.len() > 128 {
                    return Err(ParseError::BadChar('.', i - 1));
                }
                out.push(Tok::Ident(ident.to_owned()));
            }
            _ => {
                let two = src.get(i..i + 2);
                let op: Option<&'static str> = match two {
                    Some("&&") => Some("&&"),
                    Some("||") => Some("||"),
                    Some("==") => Some("=="),
                    Some("!=") => Some("!="),
                    Some("<=") => Some("<="),
                    Some(">=") => Some(">="),
                    _ => None,
                };
                if let Some(op) = op {
                    out.push(Tok::Op(op));
                    i += 2;
                    continue;
                }
                let one: &'static str = match c {
                    b'<' => "<",
                    b'>' => ">",
                    b'+' => "+",
                    b'-' => "-",
                    b'*' => "*",
                    b'/' => "/",
                    b'!' => "!",
                    _ => {
                        let ch = src[i..].chars().next().unwrap_or('\u{fffd}');
                        return Err(ParseError::BadChar(ch, i));
                    }
                };
                out.push(Tok::Op(one));
                i += 1;
            }
        }
    }
    Ok(out)
}

struct Parser<'a> {
    toks: &'a [Tok],
    pos: usize,
    nodes: usize,
    limits: &'a Limits,
}

impl Parser<'_> {
    fn peek(&self) -> Option<&Tok> {
        self.toks.get(self.pos)
    }

    fn next(&mut self) -> Result<Tok, ParseError> {
        let t = self
            .toks
            .get(self.pos)
            .cloned()
            .ok_or(ParseError::UnexpectedEnd)?;
        self.pos += 1;
        Ok(t)
    }

    fn node(&mut self, e: Expr) -> Result<Expr, ParseError> {
        self.nodes += 1;
        if self.nodes > self.limits.max_nodes {
            return Err(ParseError::TooManyNodes(self.limits.max_nodes));
        }
        Ok(e)
    }

    fn check_depth(&self, depth: usize) -> Result<(), ParseError> {
        if depth > self.limits.max_depth {
            Err(ParseError::TooDeep(self.limits.max_depth))
        } else {
            Ok(())
        }
    }

    fn binary_level(
        &mut self,
        depth: usize,
        ops: &[(&str, BinaryOp)],
        next: fn(&mut Self, usize) -> Result<Expr, ParseError>,
        chain: bool,
    ) -> Result<Expr, ParseError> {
        self.check_depth(depth)?;
        let mut lhs = next(self, depth)?;
        loop {
            let op = match self.peek() {
                Some(Tok::Op(s)) => ops.iter().find(|(o, _)| o == s).map(|(_, op)| *op),
                _ => None,
            };
            let Some(op) = op else { return Ok(lhs) };
            self.pos += 1;
            let rhs = next(self, depth)?;
            lhs = self.node(Expr::Binary(op, Box::new(lhs), Box::new(rhs)))?;
            if !chain {
                // Comparisons do not chain: `a < b < c` is rejected.
                if let Some(Tok::Op(s)) = self.peek() {
                    if ops.iter().any(|(o, _)| o == s) {
                        return Err(ParseError::Unexpected((*s).to_owned()));
                    }
                }
                return Ok(lhs);
            }
        }
    }

    fn or(&mut self, d: usize) -> Result<Expr, ParseError> {
        self.binary_level(d, &[("||", BinaryOp::Or)], Self::and, true)
    }

    fn and(&mut self, d: usize) -> Result<Expr, ParseError> {
        self.binary_level(d, &[("&&", BinaryOp::And)], Self::cmp, true)
    }

    fn cmp(&mut self, d: usize) -> Result<Expr, ParseError> {
        self.binary_level(
            d,
            &[
                ("==", BinaryOp::Eq),
                ("!=", BinaryOp::Ne),
                ("<", BinaryOp::Lt),
                ("<=", BinaryOp::Le),
                (">", BinaryOp::Gt),
                (">=", BinaryOp::Ge),
            ],
            Self::sum,
            false,
        )
    }

    fn sum(&mut self, d: usize) -> Result<Expr, ParseError> {
        self.binary_level(
            d,
            &[("+", BinaryOp::Add), ("-", BinaryOp::Sub)],
            Self::term,
            true,
        )
    }

    fn term(&mut self, d: usize) -> Result<Expr, ParseError> {
        self.binary_level(
            d,
            &[("*", BinaryOp::Mul), ("/", BinaryOp::Div)],
            Self::unary,
            true,
        )
    }

    fn unary(&mut self, d: usize) -> Result<Expr, ParseError> {
        self.check_depth(d)?;
        match self.peek() {
            Some(Tok::Op("!")) => {
                self.pos += 1;
                let e = self.unary(d + 1)?;
                self.node(Expr::Not(Box::new(e)))
            }
            Some(Tok::Op("-")) => {
                self.pos += 1;
                let e = self.unary(d + 1)?;
                self.node(Expr::Neg(Box::new(e)))
            }
            _ => self.primary(d),
        }
    }

    fn primary(&mut self, d: usize) -> Result<Expr, ParseError> {
        self.check_depth(d)?;
        match self.next()? {
            Tok::Num(v) => self.node(Expr::Number(v)),
            Tok::Str(s) => self.node(Expr::Text(s)),
            Tok::LParen => {
                let e = self.or(d + 1)?;
                match self.next()? {
                    Tok::RParen => Ok(e),
                    t => Err(ParseError::Unexpected(format!("{t:?}"))),
                }
            }
            Tok::Ident(id) => match id.as_str() {
                "true" => self.node(Expr::Bool(true)),
                "false" => self.node(Expr::Bool(false)),
                _ if self.peek() == Some(&Tok::LParen) => {
                    let f = Func::from_name(&id).ok_or(ParseError::UnknownFunction(id.clone()))?;
                    self.pos += 1;
                    let mut args = Vec::new();
                    if self.peek() != Some(&Tok::RParen) {
                        loop {
                            args.push(self.or(d + 1)?);
                            match self.next()? {
                                Tok::Comma => continue,
                                Tok::RParen => break,
                                t => return Err(ParseError::Unexpected(format!("{t:?}"))),
                            }
                        }
                    } else {
                        self.pos += 1;
                    }
                    if args.len() != f.arity() {
                        return Err(ParseError::Arity {
                            name: f.name(),
                            expected: f.arity(),
                            got: args.len(),
                        });
                    }
                    if f == Func::Known && !matches!(args[0], Expr::Fact(_)) {
                        return Err(ParseError::KnownNeedsFact);
                    }
                    self.node(Expr::Call(f, args))
                }
                _ => self.node(Expr::Fact(id)),
            },
            t => Err(ParseError::Unexpected(format!("{t:?}"))),
        }
    }
}

pub fn parse(src: &str, limits: &Limits) -> Result<Expr, ParseError> {
    let toks = lex(src, limits)?;
    let mut p = Parser {
        toks: &toks,
        pos: 0,
        nodes: 0,
        limits,
    };
    let e = p.or(0)?;
    match p.peek() {
        None => Ok(e),
        Some(t) => Err(ParseError::Unexpected(format!("{t:?}"))),
    }
}

/// Runtime value. `Unknown` propagates (Kleene logic for `&&`, `||`, `!`).
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Number(f64),
    Bool(bool),
    Text(String),
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum EvalError {
    #[error("evaluation ran out of fuel")]
    OutOfFuel,
    #[error("type mismatch: {0}")]
    Type(String),
    #[error("arithmetic produced a non-finite value")]
    NonFinite,
    #[error("division by zero")]
    DivisionByZero,
}

fn num(v: f64) -> Result<Value, EvalError> {
    if v.is_finite() {
        Ok(Value::Number(v))
    } else {
        Err(EvalError::NonFinite)
    }
}

fn kind(v: &Value) -> &'static str {
    match v {
        Value::Number(_) => "number",
        Value::Bool(_) => "bool",
        Value::Text(_) => "text",
        Value::Unknown => "unknown",
    }
}

pub fn evaluate(e: &Expr, facts: &Facts, limits: &Limits) -> Result<Value, EvalError> {
    let mut fuel = limits.fuel;
    eval(e, facts, &mut fuel)
}

fn eval(e: &Expr, facts: &Facts, fuel: &mut u32) -> Result<Value, EvalError> {
    *fuel = fuel.checked_sub(1).ok_or(EvalError::OutOfFuel)?;
    Ok(match e {
        Expr::Number(v) => Value::Number(*v),
        Expr::Text(s) => Value::Text(s.clone()),
        Expr::Bool(b) => Value::Bool(*b),
        Expr::Fact(p) => match facts.get(p) {
            Some(FactValue::Number(v)) if v.is_finite() => Value::Number(*v),
            Some(FactValue::Bool(b)) => Value::Bool(*b),
            Some(FactValue::Text(s)) => Value::Text(s.clone()),
            _ => Value::Unknown,
        },
        Expr::Not(x) => match eval(x, facts, fuel)? {
            Value::Bool(b) => Value::Bool(!b),
            Value::Unknown => Value::Unknown,
            v => return Err(EvalError::Type(format!("! on {}", kind(&v)))),
        },
        Expr::Neg(x) => match eval(x, facts, fuel)? {
            Value::Number(v) => Value::Number(-v),
            Value::Unknown => Value::Unknown,
            v => return Err(EvalError::Type(format!("- on {}", kind(&v)))),
        },
        Expr::Binary(op, a, b) => binary(*op, a, b, facts, fuel)?,
        Expr::Call(f, args) => call(*f, args, facts, fuel)?,
    })
}

fn as_bool(v: &Value, op: &str) -> Result<Option<bool>, EvalError> {
    match v {
        Value::Bool(b) => Ok(Some(*b)),
        Value::Unknown => Ok(None),
        other => Err(EvalError::Type(format!("{op} on {}", kind(other)))),
    }
}

// `==` on numbers is exact equality by definition of the rule language (docs/RULES.md).
#[allow(clippy::float_cmp)]
fn binary(
    op: BinaryOp,
    a: &Expr,
    b: &Expr,
    facts: &Facts,
    fuel: &mut u32,
) -> Result<Value, EvalError> {
    use BinaryOp as B;
    let l = eval(a, facts, fuel)?;
    let r = eval(b, facts, fuel)?;
    match op {
        B::And | B::Or => {
            let (x, y) = (as_bool(&l, "logic")?, as_bool(&r, "logic")?);
            let and = op == B::And;
            Ok(match (x, y) {
                (Some(x), Some(y)) => Value::Bool(if and { x && y } else { x || y }),
                (Some(v), None) | (None, Some(v)) if v != and => Value::Bool(v),
                _ => Value::Unknown,
            })
        }
        _ if matches!(l, Value::Unknown) || matches!(r, Value::Unknown) => Ok(Value::Unknown),
        B::Eq | B::Ne => {
            let eq = match (&l, &r) {
                (Value::Number(x), Value::Number(y)) => x == y,
                (Value::Bool(x), Value::Bool(y)) => x == y,
                (Value::Text(x), Value::Text(y)) => x == y,
                _ => {
                    return Err(EvalError::Type(format!(
                        "compare {} with {}",
                        kind(&l),
                        kind(&r)
                    )))
                }
            };
            Ok(Value::Bool(if op == B::Eq { eq } else { !eq }))
        }
        _ => {
            let (Value::Number(x), Value::Number(y)) = (&l, &r) else {
                return Err(EvalError::Type(format!(
                    "{op:?} on {} and {}",
                    kind(&l),
                    kind(&r)
                )));
            };
            let (x, y) = (*x, *y);
            match op {
                B::Lt => Ok(Value::Bool(x < y)),
                B::Le => Ok(Value::Bool(x <= y)),
                B::Gt => Ok(Value::Bool(x > y)),
                B::Ge => Ok(Value::Bool(x >= y)),
                B::Add => num(x + y),
                B::Sub => num(x - y),
                B::Mul => num(x * y),
                B::Div if y == 0.0 => Err(EvalError::DivisionByZero),
                B::Div => num(x / y),
                _ => Err(EvalError::Type("unreachable operator".into())),
            }
        }
    }
}

fn call(f: Func, args: &[Expr], facts: &Facts, fuel: &mut u32) -> Result<Value, EvalError> {
    if f == Func::Known {
        let Some(Expr::Fact(p)) = args.first() else {
            return Err(EvalError::Type("known() needs a fact".into()));
        };
        return Ok(Value::Bool(
            matches!(
                facts.get(p),
                Some(FactValue::Number(v)) if v.is_finite()
            ) || matches!(facts.get(p), Some(FactValue::Bool(_) | FactValue::Text(_))),
        ));
    }
    let mut nums = Vec::with_capacity(args.len());
    for a in args {
        match eval(a, facts, fuel)? {
            Value::Number(v) => nums.push(v),
            Value::Unknown => return Ok(Value::Unknown),
            v => return Err(EvalError::Type(format!("{} on {}", f.name(), kind(&v)))),
        }
    }
    match (f, nums.as_slice()) {
        (Func::Abs, [x]) => num(x.abs()),
        (Func::Min, [x, y]) => num(x.min(*y)),
        (Func::Max, [x, y]) => num(x.max(*y)),
        (Func::Between, [x, lo, hi]) => Ok(Value::Bool(lo <= x && x <= hi)),
        _ => Err(EvalError::Type("bad call".into())),
    }
}
