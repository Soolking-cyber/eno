//! `src/lib/tools/expr.ts`; unit `shared:lib/tools#1`, note `shared-lib_tools-1.md`.
//!
//! The formula language of a generated tool: a tokenizer, parser, type checker and evaluator. A position in a message is a
//! UTF-16 index plus one; everything before a bad character is ASCII or U+2212, so it is the character index too.
//!
//! Others also import `RESERVED_NAMES`.

use std::collections::HashMap;

/// `FORMULA_LIMITS`.
pub const FORMULA_CHARS: usize = 300;
pub const FORMULA_DEPTH: usize = 20;
pub const FORMULA_NODES: usize = 200;
/// Past this, a figure is a typo or an overflow, not an answer.
pub const MAX_MAGNITUDE: f64 = 1e15;

pub const FUNCTIONS: [&str; 7] = ["if", "min", "max", "round", "floor", "ceil", "abs"];
/// Words a formula reserves: no input or output may be named one of them.
pub const RESERVED_NAMES: [&str; 12] = [
    "if", "min", "max", "round", "floor", "ceil", "abs", "and", "or", "not", "true", "false",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LogicOp {
    And,
    Or,
}

impl LogicOp {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::And => "and",
            Self::Or => "or",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Func {
    If,
    Min,
    Max,
    Round,
    Floor,
    Ceil,
    Abs,
}

impl Func {
    const ALL: [Self; 7] = [
        Self::If,
        Self::Min,
        Self::Max,
        Self::Round,
        Self::Floor,
        Self::Ceil,
        Self::Abs,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::If => "if",
            Self::Min => "min",
            Self::Max => "max",
            Self::Round => "round",
            Self::Floor => "floor",
            Self::Ceil => "ceil",
            Self::Abs => "abs",
        }
    }

    /// The fewest and the most arguments.
    const fn arity(self) -> (usize, usize) {
        match self {
            Self::If => (3, 3),
            Self::Min | Self::Max => (2, 8),
            Self::Round => (1, 2),
            Self::Floor | Self::Ceil | Self::Abs => (1, 1),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CmpOp {
    Lt,
    Le,
    Gt,
    Ge,
    Eq,
    Ne,
}

impl CmpOp {
    const ALL: [Self; 6] = [Self::Lt, Self::Le, Self::Gt, Self::Ge, Self::Eq, Self::Ne];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Lt => "<",
            Self::Le => "<=",
            Self::Gt => ">",
            Self::Ge => ">=",
            Self::Eq => "==",
            Self::Ne => "!=",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArithOp {
    Add,
    Sub,
    Mul,
    Div,
}

impl ArithOp {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Add => "+",
            Self::Sub => "-",
            Self::Mul => "*",
            Self::Div => "/",
        }
    }
}

#[derive(Clone, Debug)]
pub enum Node {
    Num(f64),
    Ref(String),
    Neg(Box<Node>),
    Not(Box<Node>),
    Arith(ArithOp, Box<Node>, Box<Node>),
    Cmp(CmpOp, Box<Node>, Box<Node>),
    Logic(LogicOp, Box<Node>, Box<Node>),
    Call(Func, Vec<Node>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Number,
    Bool,
}

/// What a name holds and what a formula gives.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Value {
    Number(f64),
    Bool(bool),
}

#[derive(Clone, Debug, PartialEq)]
enum Tok {
    Num(f64),
    Name(String),
    Op(&'static str),
    End,
}

const TWO: [&str; 4] = ["<=", ">=", "==", "!="];
const ONE: [&str; 9] = ["+", "-", "*", "/", "(", ")", ",", "<", ">"];

/// Each token with the index it starts at.
fn tokenize(src: &str) -> Result<Vec<(Tok, usize)>, String> {
    let chars: Vec<char> = src.chars().collect();
    let at = |i: usize| chars.get(i).copied().unwrap_or('\0');
    let run = |mut i: usize, keep: fn(&char) -> bool| {
        while chars.get(i).is_some_and(keep) {
            i += 1;
        }
        i
    };
    let text = |from: usize, to: usize| chars.iter().take(to).skip(from).collect::<String>();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let c = at(i);
        if matches!(c, ' ' | '\t' | '\n' | '\r') {
            i += 1;
        } else if c.is_ascii_digit() {
            let mut j = run(i, char::is_ascii_digit);
            if at(j) == '.' {
                j += 1;
                if !at(j).is_ascii_digit() {
                    return Err(format!("a number at position {} ends in a point", i + 1));
                }
                j = run(j, char::is_ascii_digit);
            }
            if j - i > 16 {
                return Err(format!("the number at position {} is too long", i + 1));
            }
            out.push((Tok::Num(js_compat::number::from_text(&text(i, j))), i));
            i = j;
        } else if c.is_ascii_alphabetic() {
            let j = run(i, char::is_ascii_alphanumeric);
            out.push((Tok::Name(text(i, j)), i));
            i = j;
        } else {
            let two = text(i, i + 2);
            if let Some(op) = TWO.iter().find(|op| **op == two) {
                out.push((Tok::Op(op), i));
                i += 2;
            } else if c == '−' {
                // The minus sign people type from a phone or copy from a page reads as a minus.
                out.push((Tok::Op("-"), i));
                i += 1;
            } else if let Some(op) = ONE.iter().find(|op| op.chars().eq([c])) {
                out.push((Tok::Op(op), i));
                i += 1;
            } else {
                // JavaScript shows one UTF-16 unit; half of a pair is not a Rust character.
                let shown = if c.len_utf16() > 1 { '\u{fffd}' } else { c };
                return Err(format!(
                    "\"{shown}\" at position {} is not part of the formula language",
                    i + 1
                ));
            }
        }
    }
    out.push((Tok::End, chars.len()));
    Ok(out)
}

struct Parser {
    toks: Vec<(Tok, usize)>,
    p: usize,
    nodes: usize,
    /// Brackets, minus signs, "not" and arguments open a level each.
    open: usize,
}

type Parsed = Result<Node, String>;

impl Parser {
    fn peek(&self) -> (Tok, usize) {
        self.toks.get(self.p).cloned().unwrap_or((Tok::End, 0))
    }

    fn is_op(&self, v: &str) -> bool {
        matches!(self.toks.get(self.p), Some((Tok::Op(op), _)) if *op == v)
    }

    fn is_word(&self, v: &str) -> bool {
        matches!(self.toks.get(self.p), Some((Tok::Name(name), _)) if name == v)
    }

    fn expect(&mut self, v: &str) -> Result<(), String> {
        if !self.is_op(v) {
            let (_, at) = self.peek();
            return Err(format!("expected \"{v}\" at position {}", at + 1));
        }
        self.p += 1;
        Ok(())
    }

    fn make(&mut self, n: Node) -> Parsed {
        self.nodes += 1;
        if self.nodes > FORMULA_NODES {
            return Err(format!("the formula has more than {FORMULA_NODES} parts"));
        }
        Ok(n)
    }

    fn nested(&mut self, read: fn(&mut Self) -> Parsed) -> Parsed {
        self.open += 1;
        if self.open > FORMULA_DEPTH {
            return Err(too_deep());
        }
        let n = read(self)?;
        self.open -= 1;
        Ok(n)
    }

    fn or_expr(&mut self) -> Parsed {
        let mut a = self.and_expr()?;
        while self.is_word("or") {
            self.p += 1;
            let b = self.and_expr()?;
            a = self.make(Node::Logic(LogicOp::Or, Box::new(a), Box::new(b)))?;
        }
        Ok(a)
    }

    fn and_expr(&mut self) -> Parsed {
        let mut a = self.not_expr()?;
        while self.is_word("and") {
            self.p += 1;
            let b = self.not_expr()?;
            a = self.make(Node::Logic(LogicOp::And, Box::new(a), Box::new(b)))?;
        }
        Ok(a)
    }

    fn not_expr(&mut self) -> Parsed {
        if self.is_word("not") {
            self.p += 1;
            let a = self.nested(Self::not_expr)?;
            return self.make(Node::Not(Box::new(a)));
        }
        self.cmp_expr()
    }

    fn peek_cmp(&self) -> Option<CmpOp> {
        CmpOp::ALL.into_iter().find(|op| self.is_op(op.as_str()))
    }

    fn cmp_expr(&mut self) -> Parsed {
        let a = self.add_expr()?;
        let Some(op) = self.peek_cmp() else {
            return Ok(a);
        };
        self.p += 1;
        let b = self.add_expr()?;
        let node = self.make(Node::Cmp(op, Box::new(a), Box::new(b)))?;
        // a < b < c reads as a chain in maths and as (a < b) < c in most languages: neither is allowed.
        if self.peek_cmp().is_some() {
            let (_, at) = self.peek();
            return Err(format!(
                "two comparisons in a row at position {}: join them with \"and\"",
                at + 1
            ));
        }
        Ok(node)
    }

    fn add_expr(&mut self) -> Parsed {
        let mut a = self.mul_expr()?;
        loop {
            let op = if self.is_op("+") {
                ArithOp::Add
            } else if self.is_op("-") {
                ArithOp::Sub
            } else {
                return Ok(a);
            };
            self.p += 1;
            let b = self.mul_expr()?;
            a = self.make(Node::Arith(op, Box::new(a), Box::new(b)))?;
        }
    }

    fn mul_expr(&mut self) -> Parsed {
        let mut a = self.unary()?;
        loop {
            let op = if self.is_op("*") {
                ArithOp::Mul
            } else if self.is_op("/") {
                ArithOp::Div
            } else {
                return Ok(a);
            };
            self.p += 1;
            let b = self.unary()?;
            a = self.make(Node::Arith(op, Box::new(a), Box::new(b)))?;
        }
    }

    fn unary(&mut self) -> Parsed {
        if self.is_op("-") {
            self.p += 1;
            let a = self.nested(Self::unary)?;
            return self.make(Node::Neg(Box::new(a)));
        }
        self.primary()
    }

    fn primary(&mut self) -> Parsed {
        let (tok, at) = self.peek();
        match tok {
            Tok::Num(v) => {
                self.p += 1;
                self.make(Node::Num(v))
            }
            Tok::Op("(") => {
                self.p += 1;
                let inner = self.nested(Self::or_expr)?;
                self.expect(")")?;
                Ok(inner)
            }
            Tok::Name(name) => {
                self.p += 1;
                if let Some(func) = Func::ALL.into_iter().find(|f| f.as_str() == name) {
                    if !self.is_op("(") {
                        return Err(format!(
                            "{name} needs its arguments in brackets, at position {}",
                            at + 1
                        ));
                    }
                    self.p += 1;
                    let mut args = Vec::new();
                    if !self.is_op(")") {
                        args.push(self.nested(Self::or_expr)?);
                        while self.is_op(",") {
                            self.p += 1;
                            args.push(self.nested(Self::or_expr)?);
                        }
                    }
                    self.expect(")")?;
                    return self.make(Node::Call(func, args));
                }
                if RESERVED_NAMES.contains(&name.as_str()) {
                    return Err(format!(
                        "\"{name}\" cannot stand here (position {})",
                        at + 1
                    ));
                }
                self.make(Node::Ref(name))
            }
            Tok::End => Err("the formula ends too early".to_owned()),
            Tok::Op(op) => Err(unexpected(op, at)),
        }
    }
}

fn too_deep() -> String {
    format!("the formula nests deeper than {FORMULA_DEPTH}")
}

fn unexpected(what: &str, at: usize) -> String {
    format!("unexpected \"{what}\" at position {}", at + 1)
}

/// A formula read into its tree, or why it cannot be. Checks the caps; types are [`check_formula`]'s job.
/// A caller holding something that is not a string passes `""`, which is refused with the same words.
pub fn parse_formula(src: &str) -> Result<Node, String> {
    if js_compat::text::trim(src).is_empty() {
        return Err("the formula is empty".to_owned());
    }
    let length = js_compat::text::utf16_len(src);
    if length > FORMULA_CHARS {
        return Err(format!(
            "the formula is {length} characters, at most {FORMULA_CHARS}"
        ));
    }
    let mut parser = Parser {
        toks: tokenize(src)?,
        p: 0,
        nodes: 0,
        open: 0,
    };
    let node = parser.or_expr()?;
    match parser.peek() {
        (Tok::End, _) => {}
        (Tok::Num(v), at) => return Err(unexpected(&js_compat::number::to_string(v), at)),
        (Tok::Name(name), at) => return Err(unexpected(&name, at)),
        (Tok::Op(op), at) => return Err(unexpected(op, at)),
    }
    if depth_of(&node) > FORMULA_DEPTH {
        return Err(too_deep());
    }
    Ok(node)
}

/// The tree's depth: a name or a number is 1.
pub fn depth_of(n: &Node) -> usize {
    match n {
        Node::Num(_) | Node::Ref(_) => 1,
        Node::Neg(a) | Node::Not(a) => 1 + depth_of(a),
        Node::Arith(_, a, b) | Node::Cmp(_, a, b) | Node::Logic(_, a, b) => {
            1 + depth_of(a).max(depth_of(b))
        }
        Node::Call(_, args) => 1 + args.iter().map(depth_of).max().unwrap_or(0),
    }
}

/// round's digits: a whole number written as one, from -9 (round to billions) to 6.
fn digits_of(n: &Node) -> Option<i32> {
    let v = match n {
        Node::Num(v) => *v,
        Node::Neg(a) => match **a {
            Node::Num(v) => -v,
            _ => return None,
        },
        _ => return None,
    };
    // Whole and in range, so the cast is exact.
    (v.fract() == 0.0 && (-9.0..=6.0).contains(&v)).then_some(v as i32)
}

/// The type a formula has with these names in scope, or the first reason it has none.
pub fn check_formula(n: &Node, names: &HashMap<String, Kind>) -> Result<Kind, String> {
    let need = |n: &Node, want: Kind, what: &dyn Fn() -> String| {
        if check_formula(n, names)? == want {
            return Ok(());
        }
        let want = match want {
            Kind::Number => "a number",
            Kind::Bool => "a yes/no condition",
        };
        Err(format!("{} must be {want}", what()))
    };
    let sides = |a: &Node, b: &Node, want: Kind, op: &str| {
        let what = || format!("each side of \"{op}\"");
        need(a, want, &what)?;
        need(b, want, &what)
    };
    match n {
        Node::Num(_) => Ok(Kind::Number),
        Node::Ref(name) => names
            .get(name)
            .copied()
            .ok_or_else(|| format!("\"{name}\" is not an input or an earlier output")),
        Node::Neg(a) => {
            need(a, Kind::Number, &|| "what follows a minus".to_owned())?;
            Ok(Kind::Number)
        }
        Node::Not(a) => {
            need(a, Kind::Bool, &|| "what follows \"not\"".to_owned())?;
            Ok(Kind::Bool)
        }
        Node::Arith(op, a, b) => {
            sides(a, b, Kind::Number, op.as_str())?;
            Ok(Kind::Number)
        }
        Node::Cmp(op, a, b) => {
            sides(a, b, Kind::Number, op.as_str())?;
            Ok(Kind::Bool)
        }
        Node::Logic(op, a, b) => {
            sides(a, b, Kind::Bool, op.as_str())?;
            Ok(Kind::Bool)
        }
        Node::Call(func, args) => {
            let (lo, hi) = func.arity();
            let name = func.as_str();
            if args.len() < lo || args.len() > hi {
                let takes = if lo == hi {
                    lo.to_string()
                } else {
                    format!("{lo} to {hi}")
                };
                let s = if hi == 1 { "" } else { "s" };
                return Err(format!(
                    "{name} takes {takes} argument{s}, not {}",
                    args.len()
                ));
            }
            if *func == Func::If
                && let [condition, yes, no] = args.as_slice()
            {
                need(condition, Kind::Bool, &|| "if's first argument".to_owned())?;
                let kind = check_formula(yes, names)?;
                if check_formula(no, names)? != kind {
                    return Err("if's two results must be the same type".to_owned());
                }
                return Ok(kind);
            }
            if *func == Func::Round
                && let [_, digits] = args.as_slice()
                && digits_of(digits).is_none()
            {
                return Err(
                    "round's digits must be a whole number from -9 to 6, written as one".to_owned(),
                );
            }
            for a in args {
                need(a, Kind::Number, &|| format!("{name}'s arguments"))?;
            }
            Ok(Kind::Number)
        }
    }
}

/// Half away from zero, at `digits` decimals (negative: to tens, hundreds…), without the 1.005 × 100 drift: the decimal point
/// is moved in the number's own digits.
pub fn round_to(x: f64, digits: i32) -> f64 {
    use js_compat::number::{from_text, round, to_string};
    let a = x.abs();
    let s = to_string(a);
    let moved = if s.contains('e') {
        f64::NAN
    } else {
        from_text(&format!("{s}e{digits}"))
    };
    let r = if moved.is_finite() && moved.abs() < 1e21 {
        from_text(&format!(
            "{}e{}",
            to_string(round(moved)),
            digits.saturating_neg()
        ))
    } else if a >= 4_503_599_627_370_496.0 {
        // 2^52: a double this large is a whole number already.
        a
    } else {
        let scale = from_text(&format!("1e{digits}"));
        round(a * scale) / scale
    };
    if r == 0.0 {
        0.0
    } else if x < 0.0 {
        -r
    } else {
        r
    }
}

/// A whole number that binary arithmetic missed by a hair, made whole again before floor or ceil.
fn whole(x: f64) -> f64 {
    let r = js_compat::number::round(x);
    if (x - r).abs() <= 16.0 * f64::EPSILON * x.abs().max(1.0) {
        r
    } else {
        x
    }
}

fn sound(v: f64) -> Option<Value> {
    (v.is_finite() && v.abs() <= MAX_MAGNITUDE).then_some(Value::Number(if v == 0.0 {
        0.0
    } else {
        v
    }))
}

/// A checked formula's value for these values, or `None` for "cannot compute". `if`, `and` and `or` evaluate only the side
/// they need.
pub fn evaluate(n: &Node, v: &HashMap<String, Value>) -> Option<Value> {
    let num = |n: &Node| match evaluate(n, v)? {
        Value::Number(x) => Some(x),
        Value::Bool(_) => None,
    };
    let boolean = |n: &Node| match evaluate(n, v)? {
        Value::Bool(x) => Some(x),
        Value::Number(_) => None,
    };
    match n {
        Node::Num(x) => Some(Value::Number(*x)),
        Node::Ref(name) => match *v.get(name)? {
            Value::Number(x) => sound(x),
            boolean @ Value::Bool(_) => Some(boolean),
        },
        Node::Neg(a) => sound(-num(a)?),
        Node::Not(a) => Some(Value::Bool(!boolean(a)?)),
        Node::Arith(op, a, b) => {
            let a = num(a)?;
            let b = num(b)?;
            sound(match op {
                ArithOp::Add => a + b,
                ArithOp::Sub => a - b,
                ArithOp::Mul => a * b,
                ArithOp::Div if b == 0.0 => return None,
                ArithOp::Div => a / b,
            })
        }
        Node::Cmp(op, a, b) => {
            let (a, b) = (num(a), num(b));
            let (a, b) = (a?, b?);
            Some(Value::Bool(match op {
                CmpOp::Lt => a < b,
                CmpOp::Le => a <= b,
                CmpOp::Gt => a > b,
                CmpOp::Ge => a >= b,
                CmpOp::Eq => a == b,
                CmpOp::Ne => a != b,
            }))
        }
        Node::Logic(op, a, b) => {
            let a = boolean(a)?;
            let settled = match op {
                LogicOp::And => !a,
                LogicOp::Or => a,
            };
            Some(Value::Bool(if settled { a } else { boolean(b)? }))
        }
        Node::Call(Func::If, args) => {
            let chosen = if boolean(args.first()?)? { 1 } else { 2 };
            evaluate(args.get(chosen)?, v)
        }
        Node::Call(func, args) => {
            let read = if *func == Func::Round { 1 } else { args.len() };
            let xs: Vec<f64> = args.iter().take(read).map(num).collect::<Option<_>>()?;
            // No value reaches here as NaN or -0, so `f64::min` and `max` agree with `Math.min` and `max`.
            match func {
                Func::Min => Some(Value::Number(xs.into_iter().fold(f64::INFINITY, f64::min))),
                Func::Max => Some(Value::Number(
                    xs.into_iter().fold(f64::NEG_INFINITY, f64::max),
                )),
                Func::Round => {
                    let digits = args.get(1).and_then(digits_of).unwrap_or(0);
                    sound(round_to(*xs.first()?, digits))
                }
                Func::Floor => sound(whole(*xs.first()?).floor()),
                Func::Ceil => sound(whole(*xs.first()?).ceil()),
                Func::Abs => sound(xs.first()?.abs()),
                Func::If => None,
            }
        }
    }
}

fn children(n: &Node) -> Vec<&Node> {
    match n {
        Node::Num(_) | Node::Ref(_) => Vec::new(),
        Node::Neg(a) | Node::Not(a) => vec![a],
        Node::Arith(_, a, b) | Node::Cmp(_, a, b) | Node::Logic(_, a, b) => vec![a, b],
        Node::Call(_, args) => args.iter().collect(),
    }
}

/// Every name a formula reads, once, in the order first met.
pub fn names_in(n: &Node) -> Vec<String> {
    fn walk(n: &Node, out: &mut Vec<String>) {
        if let Node::Ref(name) = n
            && !out.contains(name)
        {
            out.push(name.clone());
        }
        for child in children(n) {
            walk(child, out);
        }
    }
    let mut out = Vec::new();
    walk(n, &mut out);
    out
}

/// Arithmetic between numbers alone, as the operation or function that does it, or `None`.
///
/// A function other than `if` with no argument is not "numbers alone" here; the TypeScript throws on it. [`check_formula`]
/// refuses such a call anyway.
pub fn constant_arithmetic(n: &Node) -> Option<&'static str> {
    fn fixed(n: &Node) -> bool {
        match n {
            Node::Num(_) => true,
            Node::Neg(a) => fixed(a),
            Node::Arith(_, a, b) => fixed(a) && fixed(b),
            Node::Call(func, args) => {
                *func != Func::If
                    && args.first().is_some_and(fixed)
                    && (*func == Func::Round || args.iter().all(fixed))
            }
            _ => false,
        }
    }
    let operation = match n {
        Node::Arith(op, ..) => Some(op.as_str()),
        Node::Call(func, _) if *func != Func::If => Some(func.as_str()),
        _ => None,
    };
    if operation.is_some() && fixed(n) {
        return operation;
    }
    children(n).into_iter().find_map(constant_arithmetic)
}

/// Every number written into a formula, round's digits aside.
pub fn constants_in(n: &Node) -> Vec<f64> {
    fn walk(n: &Node, out: &mut Vec<f64>) {
        if let Node::Num(v) = n {
            out.push(*v);
        }
        let mut read = children(n);
        if matches!(n, Node::Call(Func::Round, _)) {
            read.truncate(1);
        }
        for child in read {
            walk(child, out);
        }
    }
    let mut out = Vec::new();
    walk(n, &mut out);
    out
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
pub(crate) mod tests {
    use super::*;
    use serde_json::{Value as Json, json};

    /// A number as the recorder writes it: NaN, the infinities and -0 as text.
    pub(crate) fn number(v: &Json) -> f64 {
        match v.as_str() {
            Some(text) => js_compat::number::from_text(text),
            None => v.as_f64().unwrap(),
        }
    }

    /// The recorded rows: the committed sample, or the full recording from the folder `TOOLS_FULL_DIR` names.
    pub(crate) fn rows(name: &str, sample: &str) -> Vec<Json> {
        let text = match std::env::var("TOOLS_FULL_DIR") {
            Ok(dir) => std::fs::read_to_string(format!("{dir}/{name}.jsonl")).unwrap(),
            Err(_) => sample.to_owned(),
        };
        text.lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect()
    }

    fn same(got: f64, want: &Json) -> bool {
        let want = number(want);
        (got.is_nan() && want.is_nan())
            || (got == want && got.is_sign_negative() == want.is_sign_negative())
    }

    fn matches_tree(n: &Node, t: &Json) -> bool {
        let pair = |a: &Node, b: &Node| matches_tree(a, &t["a"]) && matches_tree(b, &t["b"]);
        match n {
            Node::Num(v) => t["k"] == "num" && t["v"].as_f64() == Some(*v),
            Node::Ref(name) => t["k"] == "ref" && t["name"] == name.as_str(),
            Node::Neg(a) => t["k"] == "neg" && matches_tree(a, &t["a"]),
            Node::Not(a) => t["k"] == "not" && matches_tree(a, &t["a"]),
            Node::Arith(op, a, b) => t["k"] == "arith" && t["op"] == op.as_str() && pair(a, b),
            Node::Cmp(op, a, b) => t["k"] == "cmp" && t["op"] == op.as_str() && pair(a, b),
            Node::Logic(op, a, b) => t["k"] == "logic" && t["op"] == op.as_str() && pair(a, b),
            Node::Call(func, args) => {
                let want = t["args"].as_array().unwrap();
                t["k"] == "call"
                    && t["fn"] == func.as_str()
                    && want.len() == args.len()
                    && args.iter().zip(want).all(|(a, w)| matches_tree(a, w))
            }
        }
    }

    fn value_sets() -> Vec<HashMap<String, Value>> {
        let sets: Vec<serde_json::Map<String, Json>> = serde_json::from_str(include_str!(
            "../tests/fixtures/shared-lib_tools-1-values.json"
        ))
        .unwrap();
        sets.iter()
            .map(|set| {
                set.iter()
                    .map(|(k, v)| {
                        let v = match v.as_bool() {
                            Some(b) => Value::Bool(b),
                            None => Value::Number(number(v)),
                        };
                        (k.clone(), v)
                    })
                    .collect()
            })
            .collect()
    }

    fn compare(rows: &[Json]) {
        let names: HashMap<String, Kind> = [
            ("a", Kind::Number),
            ("b", Kind::Number),
            ("big", Kind::Number),
            ("ok", Kind::Bool),
            ("no", Kind::Bool),
        ]
        .into_iter()
        .map(|(k, v)| (k.to_owned(), v))
        .collect();
        let sets = value_sets();
        for row in rows {
            let src = row["s"].as_str().unwrap();
            let node = match parse_formula(src) {
                Ok(node) => node,
                Err(e) => {
                    assert_eq!(row["err"], e, "{src:?}");
                    continue;
                }
            };
            assert!(row.get("err").is_none(), "{src:?} parsed: {}", row["err"]);
            assert!(matches_tree(&node, &row["node"]), "{src:?}: {node:?}");
            let check = match check_formula(&node, &names) {
                Ok(Kind::Number) => "number".to_owned(),
                Ok(Kind::Bool) => "bool".to_owned(),
                Err(e) => format!("E {e}"),
            };
            assert_eq!(row["check"], check, "{src:?}");
            assert_eq!(row["depth"], depth_of(&node), "{src:?}");
            assert_eq!(row["names"], json!(names_in(&node)), "{src:?}");
            let consts: Vec<f64> = row["consts"]
                .as_array()
                .unwrap()
                .iter()
                .map(number)
                .collect();
            assert_eq!(consts, constants_in(&node), "{src:?}");
            if row["ca"] != "THROW" {
                assert_eq!(row["ca"], json!(constant_arithmetic(&node)), "{src:?}");
            }
            for (set, want) in sets.iter().zip(row["values"].as_array().unwrap()) {
                let got = evaluate(&node, set);
                let ok = match got {
                    None => want.is_null(),
                    Some(Value::Bool(b)) => want.as_bool() == Some(b),
                    Some(Value::Number(x)) => {
                        !want.is_null() && !want.is_boolean() && same(x, want)
                    }
                };
                assert!(ok, "{src:?} {set:?}: {got:?}, TypeScript {want}");
            }
        }
    }

    #[test]
    fn formulas_as_the_typescript_reads_them() {
        compare(&rows(
            "expr-fixed",
            include_str!("../tests/fixtures/shared-lib_tools-1-expr-fixed.jsonl"),
        ));
        compare(&rows(
            "expr",
            include_str!("../tests/fixtures/shared-lib_tools-1-expr.jsonl"),
        ));
    }

    #[test]
    fn round_to_as_the_typescript_rounds() {
        for row in rows(
            "round",
            include_str!("../tests/fixtures/shared-lib_tools-1-round.jsonl"),
        ) {
            let got = round_to(
                number(&row[0]),
                i32::try_from(row[1].as_i64().unwrap()).unwrap(),
            );
            assert!(same(got, &row[2]), "{row}: {got}");
        }
    }

    #[test]
    fn reserved_names_start_with_the_functions() {
        assert_eq!(RESERVED_NAMES[..7], FUNCTIONS);
        assert_eq!(Func::ALL.map(Func::as_str), FUNCTIONS);
    }
}
