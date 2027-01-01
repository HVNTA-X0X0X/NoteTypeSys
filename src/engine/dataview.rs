//! Obsidian's Dataview queries and Bases files over the pages of Knowledge.
//!
//! Both become one [`View`]: where the pages come from, which are kept, and what is shown of
//! them. They share one language for expressions. Nothing here runs code: `dataviewjs` is refused.

use std::cell::OnceCell;
use std::cmp::Ordering;
use std::collections::BTreeMap;
use std::rc::Rc;

use chrono::{Datelike, Duration, Local, Months, NaiveDate, NaiveDateTime, Timelike, Utc};
use rustc_hash::FxHashMap;
use uuid::Uuid;

use super::knowledge_inline::note_tags;
use super::knowledge_standalone::{KnowledgeNote, KnowledgeSpace, NotionBlock, NotionBlockKind};

// ---- values -------------------------------------------------------------------------------------

/// A length of time. Months are kept apart, because they differ in length.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Span {
    months: i32,
    seconds: i64,
}

#[derive(Clone, Debug)]
pub enum Value {
    Null,
    Bool(bool),
    Num(f64),
    Text(String),
    Date(NaiveDateTime),
    Span(Span),
    /// A page by its name; the number is its place, when it exists.
    Link(String, Option<usize>),
    List(Vec<Value>),
    /// What `file` stands for.
    File(usize),
    Row(Rc<Row>),
}

/// One line of a result while it is made.
#[derive(Clone, Debug, Default)]
pub struct Row {
    note: Option<usize>,
    task: Option<Uuid>,
    /// Fields that the query itself made, and those of a to-do.
    own: Vec<(String, Value)>,
}

impl Value {
    fn holds(&self) -> bool {
        match self {
            Self::Null => false,
            Self::Bool(b) => *b,
            Self::Num(n) => *n != 0.0,
            Self::Text(t) => !t.is_empty(),
            Self::List(l) => !l.is_empty(),
            Self::Span(s) => s.months != 0 || s.seconds != 0,
            _ => true,
        }
    }

    fn date(&self) -> Option<NaiveDateTime> {
        match self {
            Self::Date(d) => Some(*d),
            Self::Text(t) => read_date(t),
            Self::Link(t, _) => read_date(t),
            _ => None,
        }
    }

    fn num(&self) -> Option<f64> {
        match self {
            Self::Num(n) => Some(*n),
            Self::Bool(b) => Some(f64::from(u8::from(*b))),
            Self::Text(t) => t.trim().parse().ok(),
            Self::Date(d) => Some(d.and_utc().timestamp_millis() as f64),
            Self::Span(s) => Some((s.seconds + i64::from(s.months) * 2_629_746) as f64 * 1000.0),
            _ => None,
        }
    }

    /// The items of a list. A property with commas is one, too.
    fn items(&self) -> Vec<Value> {
        match self {
            Self::List(l) => l.clone(),
            Self::Null => Vec::new(),
            Self::Text(t) if t.contains(", ") => t.split(", ").map(|p| guess(p.trim())).collect(),
            v => vec![v.clone()],
        }
    }

    /// As it is shown.
    pub fn shown(&self) -> String {
        match self {
            Self::Null => String::new(),
            Self::Bool(b) => if *b { "✓" } else { "–" }.into(),
            Self::Num(n) => number(*n),
            Self::Text(t) | Self::Link(t, _) => t.clone(),
            Self::Date(d) if d.hour() == 0 && d.minute() == 0 => d.format("%Y-%m-%d").to_string(),
            Self::Date(d) => d.format("%Y-%m-%d %H:%M").to_string(),
            Self::Span(s) => span_text(*s),
            Self::List(l) => l.iter().map(Self::shown).collect::<Vec<_>>().join(", "),
            Self::File(_) => "file".into(),
            Self::Row(r) => r
                .own
                .iter()
                .find(|f| f.0 == "text")
                .map(|f| f.1.shown())
                .unwrap_or_default(),
        }
    }

    fn rank(&self) -> u8 {
        match self {
            Self::Null => 9,
            Self::Bool(_) => 0,
            Self::Num(_) => 1,
            Self::Date(_) => 2,
            Self::Span(_) => 3,
            Self::Text(_) | Self::Link(..) => 4,
            _ => 5,
        }
    }
}

fn number(n: f64) -> String {
    let n = (n * 1e6).round() / 1e6;
    if n == 0.0 { "0".into() } else { n.to_string() }
}

fn span_text(s: Span) -> String {
    let mut parts = Vec::new();
    let mut add = |n: i64, name: &str| {
        if n != 0 {
            parts.push(format!("{n} {name}{}", if n.abs() == 1 { "" } else { "s" }));
        }
    };
    add(i64::from(s.months / 12), "year");
    add(i64::from(s.months % 12), "month");
    add(s.seconds / 86_400, "day");
    add(s.seconds % 86_400 / 3600, "hour");
    add(s.seconds % 3600 / 60, "minute");
    if parts.is_empty() {
        return format!("{} seconds", s.seconds);
    }
    parts.join(", ")
}

fn read_date(text: &str) -> Option<NaiveDateTime> {
    let t = text.trim();
    if !t.as_bytes().first()?.is_ascii_digit() || t.len() > 35 {
        return None;
    }
    if let Ok(d) = NaiveDate::parse_from_str(t, "%Y-%m-%d") {
        return d.and_hms_opt(0, 0, 0);
    }
    if t.len() == 7
        && let Ok(d) = NaiveDate::parse_from_str(&format!("{t}-01"), "%Y-%m-%d")
    {
        return d.and_hms_opt(0, 0, 0);
    }
    if let Ok(d) = chrono::DateTime::parse_from_rfc3339(t) {
        return Some(d.with_timezone(&Local).naive_local());
    }
    [
        "%Y-%m-%dT%H:%M:%S%.f",
        "%Y-%m-%dT%H:%M",
        "%Y-%m-%d %H:%M:%S",
        "%Y-%m-%d %H:%M",
    ]
    .iter()
    .find_map(|f| NaiveDateTime::parse_from_str(t, f).ok())
}

/// `7 days`, `1w 2d`, `3M`.
fn read_span(text: &str) -> Option<Span> {
    let mut out = Span::default();
    let mut rest = text.trim();
    if rest.is_empty() {
        return None;
    }
    while !rest.is_empty() {
        let end = rest
            .find(|c: char| !c.is_ascii_digit() && c != '.' && c != '-')
            .unwrap_or(rest.len());
        let n: f64 = rest[..end].parse().ok()?;
        rest = rest[end..].trim_start();
        let end = rest
            .find(|c: char| !c.is_alphabetic())
            .unwrap_or(rest.len());
        let unit = &rest[..end];
        rest = rest[end..].trim_start_matches([' ', ',']);
        let seconds = match unit {
            "M" => return add_months(out, n, rest),
            _ => match unit.to_lowercase().as_str() {
                "s" | "sec" | "secs" | "second" | "seconds" => 1.0,
                "m" | "min" | "mins" | "minute" | "minutes" => 60.0,
                "h" | "hr" | "hrs" | "hour" | "hours" => 3600.0,
                "d" | "day" | "days" => 86_400.0,
                "w" | "wk" | "wks" | "week" | "weeks" => 604_800.0,
                "mo" | "month" | "months" => return add_months(out, n, rest),
                "y" | "yr" | "yrs" | "year" | "years" => return add_months(out, n * 12.0, rest),
                _ => return None,
            },
        };
        out.seconds = out.seconds.saturating_add((n * seconds) as i64);
    }
    Some(out)
}

fn add_months(mut out: Span, n: f64, rest: &str) -> Option<Span> {
    out.months = out.months.saturating_add(n as i32);
    if !rest.is_empty() {
        let more = read_span(rest)?;
        out.months = out.months.saturating_add(more.months);
        out.seconds = out.seconds.saturating_add(more.seconds);
    }
    Some(out)
}

fn moved(d: NaiveDateTime, s: Span, sign: i64) -> Value {
    let months = i64::from(s.months) * sign;
    let by = Months::new(months.unsigned_abs().min(120_000) as u32);
    let d = if months < 0 {
        d.checked_sub_months(by)
    } else {
        d.checked_add_months(by)
    };
    d.and_then(|d| d.checked_add_signed(Duration::try_seconds(s.seconds.checked_mul(sign)?)?))
        .map_or(Value::Null, Value::Date)
}

/// What the text of a property most likely is.
fn guess(text: &str) -> Value {
    let t = text.trim();
    match t {
        "" | "null" => return Value::Null,
        "true" => return Value::Bool(true),
        "false" => return Value::Bool(false),
        _ => {}
    }
    if t.as_bytes()[0].is_ascii_digit() || t.starts_with('-') {
        if let Ok(n) = t.parse::<f64>()
            && n.is_finite()
        {
            return Value::Num(n);
        }
        if let Some(d) = read_date(t) {
            return Value::Date(d);
        }
    }
    if let Some(inner) = t.strip_prefix("[[").and_then(|t| t.strip_suffix("]]"))
        && !inner.contains("]]")
    {
        return Value::Link(link_name(inner), None);
    }
    Value::Text(t.to_owned())
}

/// The page a link names: without its path, heading and label.
fn link_name(inner: &str) -> String {
    let t = inner.split(['|', '#', '^']).next().unwrap_or_default();
    let t = t.rsplit('/').next().unwrap_or(t).trim();
    t.strip_suffix(".md").unwrap_or(t).to_owned()
}

fn compare(a: &Value, b: &Value) -> Ordering {
    use Value::{Bool, Date, Link, List, Num, Text};
    match (a, b) {
        (Num(x), Num(y)) => x.total_cmp(y),
        (Bool(x), Bool(y)) => x.cmp(y),
        (Date(x), Date(y)) => x.cmp(y),
        (Date(x), y) if y.date().is_some() => Some(*x).cmp(&y.date()),
        (x, Date(y)) if x.date().is_some() => x.date().cmp(&Some(*y)),
        (Num(x), Text(_)) if b.num().is_some() => x.total_cmp(&b.num().unwrap_or(0.0)),
        (Text(_), Num(y)) if a.num().is_some() => a.num().unwrap_or(0.0).total_cmp(y),
        (Text(x) | Link(x, _), Text(y) | Link(y, _)) => x
            .to_lowercase()
            .cmp(&y.to_lowercase())
            .then_with(|| x.cmp(y)),
        (Value::Span(_), Value::Span(_)) => {
            a.num().unwrap_or(0.0).total_cmp(&b.num().unwrap_or(0.0))
        }
        (List(x), List(y)) => x
            .iter()
            .zip(y)
            .map(|(x, y)| compare(x, y))
            .find(|o| o.is_ne())
            .unwrap_or_else(|| x.len().cmp(&y.len())),
        (Value::File(x), Value::File(y)) => x.cmp(y),
        _ => a.rank().cmp(&b.rank()),
    }
}

fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Text(x), Value::Text(y)) => x == y,
        // A file and a link to it are the same page.
        (Value::File(x), Value::Link(_, Some(y))) | (Value::Link(_, Some(y)), Value::File(x)) => {
            x == y
        }
        _ => {
            a.rank() == b.rank() && compare(a, b).is_eq() || {
                let dates = matches!(a, Value::Date(_)) || matches!(b, Value::Date(_));
                let nums = matches!(a, Value::Num(_)) || matches!(b, Value::Num(_));
                (dates || nums)
                    && !matches!(a, Value::Null)
                    && compare(a, b).is_eq()
                    && a.rank() != 9
            }
        }
    }
}

// ---- the language -------------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
enum Token {
    Word(String),
    Num(f64),
    Str(String),
    Date(NaiveDateTime),
    Tag(String),
    Link(String),
    /// The words inside `dur(…)`.
    Span(Span),
    Op(&'static str),
}

const OPS: [&str; 27] = [
    "&&", "||", "==", "!=", "<=", ">=", "=>", "(", ")", "[", "]", "{", "}", ",", ".", "=", "<",
    ">", "+", "-", "*", "/", "%", "!", ":", "?", ";",
];

fn lex(text: &str, bases: bool) -> Result<Vec<Token>, String> {
    let mut out = Vec::new();
    let mut at = 0;
    'next: while let Some(c) = text[at..].chars().next() {
        let rest = &text[at..];
        if c.is_whitespace() {
            at += c.len_utf8();
            continue;
        }
        if c == '"' || c == '\'' {
            let mut s = String::new();
            let mut chars = rest.char_indices().skip(1);
            while let Some((i, d)) = chars.next() {
                match d {
                    '\\' => match chars.next() {
                        Some((_, 'n')) => s.push('\n'),
                        Some((_, e)) if e == c || e == '\\' => s.push(e),
                        Some((_, e)) => s.extend(['\\', e]),
                        None => break,
                    },
                    d if d == c => {
                        out.push(Token::Str(s));
                        at += i + 1;
                        continue 'next;
                    }
                    d => s.push(d),
                }
            }
            return Err("A quotation mark is missing".into());
        }
        if rest.starts_with("[[")
            && let Some(end) = rest.find("]]")
        {
            out.push(Token::Link(link_name(&rest[2..end])));
            at += end + 2;
            continue;
        }
        if c == '#' {
            let end = rest[1..]
                .find(|c: char| !(c.is_alphanumeric() || "/_-".contains(c)))
                .map_or(rest.len(), |i| i + 1);
            out.push(Token::Tag(rest[1..end].to_owned()));
            at += end;
            continue;
        }
        if c.is_ascii_digit() {
            let end = rest
                .find(|c: char| !(c.is_ascii_digit() || "-:.TZ+".contains(c)))
                .unwrap_or(rest.len());
            // The longest beginning that is a date.
            if rest.as_bytes().get(4) == Some(&b'-')
                && let Some((n, d)) = [end, 16, 10, 7]
                    .into_iter()
                    .filter(|&n| n <= end)
                    .find_map(|n| Some((n, read_date(rest.get(..n)?)?)))
            {
                out.push(Token::Date(d));
                at += n;
                continue;
            }
            let mut end = rest
                .find(|c: char| !(c.is_ascii_digit() || c == '.'))
                .unwrap_or(rest.len());
            if rest[..end].ends_with('.') {
                end -= 1;
            }
            out.push(Token::Num(rest[..end].parse().map_err(|_| "Not a number")?));
            at += end;
            continue;
        }
        if c.is_alphabetic() || c == '_' || c == '$' || c as u32 > 0x2190 {
            let end = rest
                .char_indices()
                .find(|&(i, c)| {
                    let inside = rest[i + c.len_utf8()..].starts_with(char::is_alphanumeric);
                    !(c.is_alphanumeric()
                        || c == '_'
                        || c == '$'
                        || c as u32 > 0x2190
                        || c == '-' && !bases && inside)
                })
                .map_or(rest.len(), |f| f.0);
            let word = &rest[..end];
            at += end;
            if !bases
                && word.eq_ignore_ascii_case("dur")
                && let Some(inner) = text[at..].trim_start().strip_prefix('(')
                && let Some(close) = inner.find(')')
                && let Some(s) = read_span(inner[..close].trim_matches(['"', '\'', ' ']))
            {
                out.push(Token::Span(s));
                at = text.len() - inner.len() + close + 1;
                continue;
            }
            out.push(Token::Word(word.to_owned()));
            continue;
        }
        let Some(op) = OPS.iter().find(|o| rest.starts_with(**o)) else {
            return Err(format!("“{c}” is not understood here"));
        };
        out.push(Token::Op(op));
        at += op.len();
    }
    Ok(out)
}

#[derive(Clone, Debug)]
enum Expr {
    Is(Value),
    Name(String),
    Tag(String),
    Of(Box<Expr>, String),
    At(Box<Expr>, Box<Expr>),
    Call(String, Vec<Expr>),
    List(Vec<Expr>),
    Not(Box<Expr>),
    Minus(Box<Expr>),
    Two(&'static str, Box<Expr>, Box<Expr>),
    /// `(x) => …`, or in Bases an expression about `value`.
    Rule(String, Box<Expr>),
}

struct Parser {
    tokens: Vec<Token>,
    at: usize,
    deep: usize,
}

const KEYWORDS: [&str; 7] = ["from", "where", "sort", "group", "flatten", "limit", "as"];

impl Parser {
    fn new(text: &str, bases: bool) -> Result<Self, String> {
        let tokens = lex(text, bases)?;
        Ok(Self {
            tokens,
            at: 0,
            deep: 0,
        })
    }

    fn peek(&self) -> Option<&Token> {
        self.tokens.get(self.at)
    }

    fn op(&mut self, op: &str) -> bool {
        let yes = matches!(self.peek(), Some(Token::Op(o)) if *o == op);
        self.at += usize::from(yes);
        yes
    }

    fn is_word(&self, word: &str) -> bool {
        matches!(self.peek(), Some(Token::Word(w)) if w.eq_ignore_ascii_case(word))
    }

    fn word(&mut self, word: &str) -> bool {
        let yes = self.is_word(word);
        self.at += usize::from(yes);
        yes
    }

    fn need(&mut self, op: &str) -> Result<(), String> {
        if self.op(op) {
            Ok(())
        } else {
            Err(format!("“{op}” is missing"))
        }
    }

    fn expr(&mut self) -> Result<Expr, String> {
        self.level(0)
    }

    fn level(&mut self, least: u8) -> Result<Expr, String> {
        self.deep += 1;
        if self.deep > 60 {
            return Err("This is nested too deeply".into());
        }
        let mut left = self.unary()?;
        loop {
            let (op, power) = match self.peek() {
                Some(Token::Op(o)) => match *o {
                    "||" => ("||", 1),
                    "&&" => ("&&", 2),
                    "=" | "==" => ("=", 3),
                    "!=" => ("!=", 3),
                    "<" => ("<", 4),
                    "<=" => ("<=", 4),
                    ">" => (">", 4),
                    ">=" => (">=", 4),
                    "+" => ("+", 5),
                    "-" => ("-", 5),
                    "*" => ("*", 6),
                    "/" => ("/", 6),
                    "%" => ("%", 6),
                    _ => break,
                },
                Some(Token::Word(w)) if w.eq_ignore_ascii_case("or") => ("||", 1),
                Some(Token::Word(w)) if w.eq_ignore_ascii_case("and") => ("&&", 2),
                _ => break,
            };
            if power <= least {
                break;
            }
            self.at += 1;
            let right = self.level(power)?;
            left = Expr::Two(op, Box::new(left), Box::new(right));
        }
        self.deep -= 1;
        Ok(left)
    }

    fn unary(&mut self) -> Result<Expr, String> {
        self.deep += 1;
        if self.deep > 60 {
            return Err("This is nested too deeply".into());
        }
        let e = if self.op("!") {
            Expr::Not(Box::new(self.unary()?))
        } else if self.op("-") {
            Expr::Minus(Box::new(self.unary()?))
        } else {
            self.after()?
        };
        self.deep -= 1;
        Ok(e)
    }

    /// `(x) =>` and `x =>`.
    fn rule(&mut self) -> Option<String> {
        let name = |t: Option<&Token>| match t {
            Some(Token::Word(w)) => Some(w.to_lowercase()),
            _ => None,
        };
        let is = |i: usize, op: &str| matches!(self.tokens.get(i), Some(Token::Op(o)) if *o == op);
        let (at, n) = (self.at, self.tokens.get(self.at + 1));
        let (found, skip) = if is(at + 1, "=>") {
            (name(self.peek())?, 2)
        } else if is(at, "(") && is(at + 2, ")") && is(at + 3, "=>") {
            (name(n)?, 4)
        } else {
            return None;
        };
        self.at += skip;
        Some(found)
    }

    fn after(&mut self) -> Result<Expr, String> {
        if let Some(name) = self.rule() {
            return Ok(Expr::Rule(name, Box::new(self.expr()?)));
        }
        let Some(token) = self.peek().cloned() else {
            return Err("Something is missing at the end".into());
        };
        self.at += 1;
        let mut e = match token {
            Token::Num(n) => Expr::Is(Value::Num(n)),
            Token::Str(s) => Expr::Is(Value::Text(s)),
            Token::Date(d) => Expr::Is(Value::Date(d)),
            Token::Span(s) => Expr::Is(Value::Span(s)),
            Token::Tag(t) => Expr::Tag(t),
            Token::Link(t) => Expr::Is(Value::Link(t, None)),
            Token::Op("(") => {
                let e = self.expr()?;
                self.need(")")?;
                e
            }
            Token::Op("[") => Expr::List(self.args("]")?),
            Token::Word(w) => match w.to_lowercase().as_str() {
                "true" => Expr::Is(Value::Bool(true)),
                "false" => Expr::Is(Value::Bool(false)),
                "null" => Expr::Is(Value::Null),
                low => {
                    if self.op("(") {
                        // `date(today)`: the word is a name for a day, not a field.
                        if low == "date"
                            && let Some(Token::Word(day)) = self.peek().cloned()
                            && self.tokens.get(self.at + 1) == Some(&Token::Op(")"))
                            && named_day(&day).is_some()
                        {
                            self.at += 2;
                            Expr::Call("date".into(), vec![Expr::Is(Value::Text(day))])
                        } else {
                            Expr::Call(low.into(), self.args(")")?)
                        }
                    } else {
                        Expr::Name(w)
                    }
                }
            },
            Token::Op(o) => return Err(format!("“{o}” is not expected here")),
        };
        loop {
            if self.op(".") {
                let Some(Token::Word(name)) = self.peek().cloned() else {
                    return Err("A name is missing after the dot".into());
                };
                self.at += 1;
                if self.op("(") {
                    let mut args = vec![e];
                    args.extend(self.args(")")?);
                    e = Expr::Call(name.to_lowercase(), args);
                } else {
                    e = Expr::Of(Box::new(e), name);
                }
            } else if self.op("[") {
                let key = self.expr()?;
                self.need("]")?;
                e = Expr::At(Box::new(e), Box::new(key));
            } else {
                return Ok(e);
            }
        }
    }

    fn args(&mut self, end: &str) -> Result<Vec<Expr>, String> {
        let mut out = Vec::new();
        while !self.op(end) {
            if !out.is_empty() {
                self.need(",")?;
            }
            out.push(self.expr()?);
        }
        Ok(out)
    }

    /// The rest has to be used up.
    fn end(&self) -> Result<(), String> {
        match self.peek() {
            None => Ok(()),
            Some(Token::Word(w)) => Err(format!("“{w}” is not expected here")),
            Some(_) => Err("The end is not understood".into()),
        }
    }

    // `#tag or "Folder" and -[[Page]]`
    fn source(&mut self, least: u8) -> Result<Source, String> {
        self.deep += 1;
        if self.deep > 60 {
            return Err("This is nested too deeply".into());
        }
        let mut left = if self.op("-") || self.op("!") {
            Source::Not(Box::new(self.source(9)?))
        } else if self.op("(") {
            let s = self.source(0)?;
            self.need(")")?;
            s
        } else if self.word("outgoing") {
            self.need("(")?;
            let Some(Token::Link(t)) = self.peek().cloned() else {
                return Err("outgoing() needs a [[page]]".into());
            };
            self.at += 1;
            self.need(")")?;
            Source::From(t)
        } else {
            self.at += 1;
            match self.tokens.get(self.at - 1).cloned() {
                Some(Token::Tag(t)) => Source::Tag(t),
                Some(Token::Str(s)) => Source::Under(s),
                Some(Token::Link(t)) => Source::To(t),
                _ => return Err("FROM needs a #tag, a \"folder\" or a [[page]]".into()),
            }
        };
        loop {
            let or = self.is_word("or");
            let power = if or {
                1
            } else if self.is_word("and") {
                2
            } else {
                break;
            };
            if power <= least {
                break;
            }
            self.at += 1;
            let right = Box::new(self.source(power)?);
            left = if or {
                Source::Or(Box::new(left), right)
            } else {
                Source::And(Box::new(left), right)
            };
        }
        self.deep -= 1;
        Ok(left)
    }
}

#[derive(Clone, Debug)]
enum Source {
    Tag(String),
    Under(String),
    /// Pages that link to this one, and pages this one links to.
    To(String),
    From(String),
    Not(Box<Source>),
    And(Box<Source>, Box<Source>),
    Or(Box<Source>, Box<Source>),
}

fn named_day(word: &str) -> Option<NaiveDateTime> {
    let now = Local::now().naive_local();
    let today = now.date();
    let day = match word.to_lowercase().as_str() {
        "now" => return Some(now),
        "today" => today,
        "tomorrow" => today.succ_opt()?,
        "yesterday" => today.pred_opt()?,
        "sow" => today - Duration::days(i64::from(today.weekday().num_days_from_monday())),
        "eow" => today + Duration::days(6 - i64::from(today.weekday().num_days_from_monday())),
        "som" => today.with_day(1)?,
        "eom" => (today.with_day(1)? + Months::new(1)).pred_opt()?,
        "soy" => today.with_ordinal(1)?,
        "eoy" => NaiveDate::from_ymd_opt(today.year(), 12, 31)?,
        _ => return None,
    };
    day.and_hms_opt(0, 0, 0)
}

// ---- pages --------------------------------------------------------------------------------------

fn field_name(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    for c in name.trim().chars() {
        match c {
            ' ' | '_' | '-' => out.push('-'),
            '*' | '`' => {}
            c => out.extend(c.to_lowercase()),
        }
    }
    out
}

/// `key:: value` on a line of its own, and `[key:: value]` or `(key:: value)` inside one.
fn inline_fields(line: &str, out: &mut Vec<(String, Value)>) {
    let mut rest = line;
    let mut whole = true;
    while let Some(i) = rest.find("::") {
        let before = &rest[..i];
        let (key, tail) = (before, &rest[i + 2..]);
        if let Some(open) = before.rfind(['[', '(']) {
            let close = if before.as_bytes()[open] == b'[' {
                ']'
            } else {
                ')'
            };
            // A link inside the value has brackets of its own.
            let mut deep = 0;
            let end = tail.char_indices().find(|&(_, c)| {
                deep += i32::from(c == '[') - i32::from(c == ']' && deep > 0);
                c == close && deep == 0 && (close == ')' || !tail.is_empty())
            });
            if let Some((end, _)) = end {
                let key = key[open + 1..].trim();
                if !key.is_empty() && key.len() < 60 {
                    out.push((field_name(key), guess(&tail[..end])));
                }
                rest = &tail[end + 1..];
                whole = false;
                continue;
            }
        }
        let key = key.trim_start_matches(['-', '*', '>', ' ']);
        if whole && !key.is_empty() && key.len() < 60 && !key.ends_with(' ') {
            out.push((field_name(key), guess(tail)));
        }
        return;
    }
}

struct Page {
    fields: Vec<(String, Value)>,
    /// Titles of the pages above it, from the outside in.
    folder: String,
    tags: Vec<String>,
}

/// All pages, with what queries ask for read only once.
struct Pages<'a> {
    notes: Vec<&'a KnowledgeNote>,
    ks: &'a KnowledgeSpace,
    pages: Vec<OnceCell<Page>>,
    by_title: FxHashMap<String, usize>,
    links: OnceCell<Vec<Vec<(String, Option<usize>)>>>,
    /// The page the query stands on.
    own: Option<usize>,
    formulas: Vec<(String, Expr)>,
}

impl<'a> Pages<'a> {
    fn new(ks: &'a KnowledgeSpace, own: Option<Uuid>) -> Self {
        let notes: Vec<_> = ks
            .notes
            .iter()
            .filter(|n| !n.trashed)
            .map(|n| &**n)
            .collect();
        let mut by_title = FxHashMap::default();
        for (i, n) in notes.iter().enumerate() {
            by_title.entry(n.title.to_lowercase()).or_insert(i);
        }
        Self {
            own: notes.iter().position(|n| Some(n.id) == own),
            pages: notes.iter().map(|_| OnceCell::new()).collect(),
            notes,
            ks,
            by_title,
            links: OnceCell::new(),
            formulas: Vec::new(),
        }
    }

    fn page(&self, i: usize) -> &Page {
        self.pages[i].get_or_init(|| {
            let n = self.notes[i];
            let mut fields: Vec<(String, Value)> = n
                .properties
                .iter()
                .map(|(k, v)| (field_name(k), guess(v)))
                .collect();
            for b in &n.blocks {
                if b.kind != NotionBlockKind::Code && b.kind != NotionBlockKind::Todo {
                    b.text.lines().for_each(|l| inline_fields(l, &mut fields));
                }
            }
            for (_, v) in &mut fields {
                self.join(v);
            }
            let mut above = self.ks.note_breadcrumbs(n.id);
            above.retain(|(id, _)| *id != n.id);
            let above: Vec<_> = above.into_iter().map(|a| a.1).collect();
            Page {
                fields,
                folder: above.join("/"),
                tags: note_tags(n),
            }
        })
    }

    /// Finds the pages that links name.
    fn join(&self, v: &mut Value) {
        match v {
            Value::Link(t, at) => *at = self.by_title.get(&t.to_lowercase()).copied(),
            Value::List(l) => l.iter_mut().for_each(|v| self.join(v)),
            _ => {}
        }
    }

    fn link(&self, i: usize) -> Value {
        Value::Link(self.notes[i].title.clone(), Some(i))
    }

    fn links(&self, i: usize) -> &[(String, Option<usize>)] {
        &self.links.get_or_init(|| {
            let of = |n: &&KnowledgeNote| {
                let mut out: Vec<(String, Option<usize>)> = Vec::new();
                let texts = n
                    .blocks
                    .iter()
                    .map(|b| &b.text)
                    .chain(n.properties.values());
                for text in texts {
                    for part in text.split("[[").skip(1) {
                        let Some(end) = part.find("]]") else { continue };
                        let name = link_name(&part[..end]);
                        if !name.is_empty() && !out.iter().any(|o| o.0 == name) {
                            let at = self.by_title.get(&name.to_lowercase()).copied();
                            out.push((name, at));
                        }
                    }
                }
                out
            };
            self.notes.iter().map(of).collect()
        })[i]
    }

    fn inlinks(&self, i: usize) -> Vec<usize> {
        (0..self.notes.len())
            .filter(|&j| self.links(j).iter().any(|l| l.1 == Some(i)))
            .collect()
    }

    fn tagged(&self, i: usize, tag: &str) -> bool {
        let tag = tag.trim_start_matches('#').to_lowercase();
        self.page(i).tags.iter().any(|t| {
            t.to_lowercase()
                .strip_prefix(tag.as_str())
                .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
        })
    }

    fn under(&self, i: usize, folder: &str) -> bool {
        let folder = folder.trim_matches('/').to_lowercase();
        let own = self.page(i).folder.to_lowercase();
        let path = format!("{own}/{}", self.notes[i].title.to_lowercase());
        folder.is_empty()
            || own == folder
            || own
                .strip_prefix(&folder)
                .is_some_and(|r| r.starts_with('/'))
            || path.trim_start_matches('/') == folder.trim_end_matches(".md")
    }

    fn from(&self, i: usize, s: &Source) -> bool {
        let find = |t: &str| match t {
            "" => self.own,
            t => self.by_title.get(&t.to_lowercase()).copied(),
        };
        match s {
            Source::Tag(t) => self.tagged(i, t),
            Source::Under(f) => self.under(i, f),
            Source::To(t) => find(t).is_some_and(|p| self.links(i).iter().any(|l| l.1 == Some(p))),
            Source::From(t) => {
                find(t).is_some_and(|p| self.links(p).iter().any(|l| l.1 == Some(i)))
            }
            Source::Not(a) => !self.from(i, a),
            Source::And(a, b) => self.from(i, a) && self.from(i, b),
            Source::Or(a, b) => self.from(i, a) || self.from(i, b),
        }
    }

    fn of_file(&self, i: usize, name: &str) -> Value {
        let n = self.notes[i];
        let local = |d: chrono::DateTime<Utc>| d.with_timezone(&Local).naive_local();
        let day = |d: NaiveDateTime| d.date().and_hms_opt(0, 0, 0).unwrap_or(d);
        let tags = |all: bool| {
            let mut out: Vec<String> = Vec::new();
            for t in &self.page(i).tags {
                // `#a/b` counts as `#a`, too.
                let ends = t.match_indices('/').map(|m| m.0).filter(|_| all);
                for t in ends.map(|e| &t[..e]).chain([t.as_str()]) {
                    let t = format!("#{t}");
                    if !out.contains(&t) {
                        out.push(t);
                    }
                }
            }
            Value::List(out.into_iter().map(Value::Text).collect())
        };
        let folder = &self.page(i).folder;
        let slash = if folder.is_empty() { "" } else { "/" };
        match name.to_lowercase().as_str() {
            "name" | "basename" => Value::Text(n.title.clone()),
            "link" | "file" => self.link(i),
            "folder" => Value::Text(folder.clone()),
            "path" => Value::Text(format!("{folder}{slash}{}.md", n.title)),
            "ext" => Value::Text("md".into()),
            "size" => Value::Num(n.body.len() as f64),
            "ctime" => Value::Date(local(n.created_at)),
            "cday" => Value::Date(day(local(n.created_at))),
            "mtime" => Value::Date(local(n.updated_at)),
            "mday" => Value::Date(day(local(n.updated_at))),
            "day" => (0..n.title.len())
                .filter_map(|a| read_date(n.title.get(a..a + 10)?))
                .next()
                .or_else(|| self.field(i, "date").date())
                .map_or(Value::Null, |d| Value::Date(day(d))),
            "tags" => tags(true),
            "etags" => tags(false),
            "aliases" => Value::List(self.field(i, "aliases").items()),
            "starred" => Value::Bool(n.pinned),
            "properties" | "frontmatter" => Value::Row(Rc::new(Row {
                own: self.page(i).fields.clone(),
                ..Row::default()
            })),
            "outlinks" | "links" => Value::List(
                self.links(i)
                    .iter()
                    .map(|(t, at)| Value::Link(t.clone(), *at))
                    .collect(),
            ),
            "inlinks" | "backlinks" => {
                Value::List(self.inlinks(i).into_iter().map(|j| self.link(j)).collect())
            }
            "tasks" | "lists" => Value::List(
                self.tasks(i)
                    .into_iter()
                    .map(|r| Value::Row(Rc::new(r)))
                    .collect(),
            ),
            _ => Value::Null,
        }
    }

    fn field(&self, i: usize, name: &str) -> Value {
        let name = field_name(name);
        if name == "file" {
            return Value::File(i);
        }
        let found = self.page(i).fields.iter().filter(|f| f.0 == name);
        let mut found: Vec<Value> = found.map(|f| f.1.clone()).collect();
        match found.len() {
            0 if name == "tags" => self.of_file(i, "tags"),
            0 if name == "title" => Value::Text(self.notes[i].title.clone()),
            0 => Value::Null,
            1 => found.remove(0),
            _ => Value::List(found),
        }
    }

    fn tasks(&self, i: usize) -> Vec<Row> {
        let n = self.notes[i];
        let mut section = Value::Link(n.title.clone(), Some(i));
        let mut out = Vec::new();
        for b in &n.blocks {
            use NotionBlockKind as K;
            if matches!(
                b.kind,
                K::Heading1 | K::Heading2 | K::Heading3 | K::ToggleHeading
            ) {
                section = Value::Link(b.text.clone(), Some(i));
            } else if b.kind == K::Todo && !b.text.trim().is_empty() {
                let mut own = task_fields(b);
                own.push(("section".into(), section.clone()));
                out.push(Row {
                    note: Some(i),
                    task: Some(b.id),
                    own,
                });
            }
        }
        out
    }
}

fn task_fields(b: &NotionBlock) -> Vec<(String, Value)> {
    let done = Value::Bool(b.checked);
    let mut own = vec![
        ("text".into(), Value::Text(b.text.clone())),
        ("completed".into(), done.clone()),
        ("checked".into(), done.clone()),
        ("fullycompleted".into(), done),
        ("task".into(), Value::Bool(true)),
        (
            "status".into(),
            Value::Text(if b.checked { "x" } else { " " }.into()),
        ),
    ];
    // The signs of the Tasks plugin.
    for (sign, name) in [
        ("📅", "due"),
        ("✅", "completion"),
        ("⏳", "scheduled"),
        ("🛫", "start"),
        ("➕", "created"),
    ] {
        if let Some(i) = b.text.find(sign)
            && let Some(d) = b.text[i + sign.len()..]
                .trim_start_matches([' ', '\u{fe0f}'])
                .get(..10)
                .and_then(read_date)
        {
            own.push((name.into(), Value::Date(d)));
        }
    }
    inline_fields(&b.text, &mut own);
    own
}

// ---- working out --------------------------------------------------------------------------------

struct Scope<'a, 'p> {
    pages: &'p Pages<'a>,
    row: &'p Row,
    /// Names given by `(x) => …`.
    given: Vec<(String, Value)>,
    deep: usize,
}

impl Scope<'_, '_> {
    fn name(&mut self, name: &str) -> Value {
        let low = field_name(name);
        if let Some(g) = self.given.iter().rev().find(|g| g.0 == low) {
            return g.1.clone();
        }
        if let Some(f) = self.row.own.iter().find(|f| f.0 == low) {
            return f.1.clone();
        }
        match low.as_str() {
            "this" => return self.pages.own.map_or(Value::Null, |i| self.pages.link(i)),
            "note" if !self.pages.formulas.is_empty() || self.row.note.is_some() => {
                let own = self
                    .row
                    .note
                    .map_or(Value::Null, |i| self.pages.field(i, "note"));
                if own.holds() {
                    return own;
                }
                return self.row.note.map_or(Value::Null, |i| self.pages.link(i));
            }
            _ => {}
        }
        self.row
            .note
            .map_or(Value::Null, |i| self.pages.field(i, name))
    }

    fn formula(&mut self, name: &str) -> Value {
        let low = field_name(name);
        let pages = self.pages;
        let Some((_, e)) = pages.formulas.iter().find(|f| f.0 == low) else {
            return Value::Null;
        };
        // A formula may use others, but not itself.
        if self.deep > 12 {
            return Value::Null;
        }
        self.deep += 1;
        let v = self.eval(e);
        self.deep -= 1;
        v
    }

    fn of(&mut self, v: &Value, name: &str) -> Value {
        match v {
            Value::File(i) => self.pages.of_file(*i, name),
            Value::Link(t, at) => {
                let at = at.or_else(|| self.pages.by_title.get(&t.to_lowercase()).copied());
                at.map_or(Value::Null, |i| self.pages.field(i, name))
            }
            Value::Row(r) => {
                let low = field_name(name);
                match r.own.iter().find(|f| f.0 == low) {
                    Some(f) => f.1.clone(),
                    None => r.note.map_or(Value::Null, |i| self.pages.field(i, name)),
                }
            }
            Value::List(l) if name.eq_ignore_ascii_case("length") => Value::Num(l.len() as f64),
            // A field of a list is the field of everything in it.
            Value::List(l) => {
                let mut out = Vec::new();
                for v in l {
                    match self.of(v, name) {
                        Value::List(l) => out.extend(l),
                        v => out.push(v),
                    }
                }
                Value::List(out)
            }
            Value::Text(t) if name.eq_ignore_ascii_case("length") => {
                Value::Num(t.chars().count() as f64)
            }
            Value::Date(d) => Value::Num(match name.to_lowercase().as_str() {
                "year" => f64::from(d.year()),
                "month" => f64::from(d.month()),
                "day" => f64::from(d.day()),
                "hour" => f64::from(d.hour()),
                "minute" => f64::from(d.minute()),
                "second" => f64::from(d.second()),
                "weekday" => f64::from(d.weekday().number_from_monday()),
                "week" | "weekyear" => f64::from(d.iso_week().week()),
                _ => return Value::Null,
            }),
            Value::Span(s) => {
                let days = s.seconds as f64 / 86_400.0 + f64::from(s.months) * 30.436_875;
                Value::Num(match name.to_lowercase().as_str() {
                    "years" => days / 365.2425,
                    "months" => days / 30.436_875,
                    "weeks" => days / 7.0,
                    "days" => days,
                    "hours" => days * 24.0,
                    "minutes" => days * 1440.0,
                    "seconds" => days * 86_400.0,
                    "milliseconds" => days * 86_400_000.0,
                    _ => return Value::Null,
                })
            }
            _ => Value::Null,
        }
    }

    fn eval(&mut self, e: &Expr) -> Value {
        match e {
            Expr::Is(v) => {
                let mut v = v.clone();
                self.pages.join(&mut v);
                v
            }
            Expr::Tag(t) => Value::Text(format!("#{t}")),
            Expr::Name(n) => self.name(n),
            Expr::Of(a, name) => match a.as_ref() {
                Expr::Name(n) if n.eq_ignore_ascii_case("formula") => self.formula(name),
                Expr::Name(n) if n.eq_ignore_ascii_case("this") && name == "file" => {
                    self.pages.own.map_or(Value::Null, Value::File)
                }
                a => {
                    let v = self.eval(a);
                    self.of(&v, name)
                }
            },
            Expr::At(a, key) => {
                if let (Expr::Name(n), Expr::Is(Value::Text(k))) = (a.as_ref(), key.as_ref())
                    && n.eq_ignore_ascii_case("formula")
                {
                    return self.formula(k);
                }
                let (v, key) = (self.eval(a), self.eval(key));
                match key {
                    Value::Num(n) => {
                        let l = v.items();
                        let i = if n < 0.0 { l.len() as f64 + n } else { n };
                        l.get(i.max(0.0) as usize).cloned().unwrap_or(Value::Null)
                    }
                    key => self.of(&v, &key.shown()),
                }
            }
            Expr::List(l) => Value::List(l.iter().map(|e| self.eval(e)).collect()),
            Expr::Not(a) => Value::Bool(!self.eval(a).holds()),
            Expr::Minus(a) => match self.eval(a) {
                Value::Span(s) => Value::Span(Span {
                    months: -s.months,
                    seconds: -s.seconds,
                }),
                v => v.num().map_or(Value::Null, |n| Value::Num(-n)),
            },
            Expr::Rule(..) => Value::Null,
            Expr::Two(op, a, b) => {
                let left = self.eval(a);
                match *op {
                    "&&" => {
                        return if left.holds() {
                            self.eval(b)
                        } else {
                            Value::Bool(false)
                        };
                    }
                    "||" => return if left.holds() { left } else { self.eval(b) },
                    _ => {}
                }
                let right = self.eval(b);
                two(op, left, right)
            }
            Expr::Call(name, args) => self.call(name, args),
        }
    }

    /// Works out `rule` for one item.
    fn with(&mut self, rule: &Expr, v: Value, i: usize) -> Value {
        let (name, body) = match rule {
            Expr::Rule(name, body) => (name.as_str(), body.as_ref()),
            e => ("value", e),
        };
        let was = self.given.len();
        self.given.push(("index".into(), Value::Num(i as f64)));
        self.given.push((field_name(name), v));
        let out = self.eval(body);
        self.given.truncate(was);
        out
    }

    fn call(&mut self, name: &str, args: &[Expr]) -> Value {
        // These look at their parts themselves.
        match (name, args) {
            ("choice" | "if", [test, rest @ ..]) => {
                let i = usize::from(!self.eval(test).holds());
                return rest.get(i).map_or(Value::Null, |e| self.eval(e));
            }
            ("map" | "filter" | "any" | "all" | "none", [list, rule])
                if matches!(rule, Expr::Rule(..)) || matches!(name, "map" | "filter") =>
            {
                let list = self.eval(list).items();
                let mut each = list.iter().enumerate();
                return match name {
                    "map" => {
                        Value::List(each.map(|(i, v)| self.with(rule, v.clone(), i)).collect())
                    }
                    "any" => Value::Bool(each.any(|(i, v)| self.with(rule, v.clone(), i).holds())),
                    "all" => Value::Bool(each.all(|(i, v)| self.with(rule, v.clone(), i).holds())),
                    "none" => {
                        Value::Bool(!each.any(|(i, v)| self.with(rule, v.clone(), i).holds()))
                    }
                    _ => Value::List(
                        each.filter(|(i, v)| self.with(rule, (*v).clone(), *i).holds())
                            .map(|(_, v)| v.clone())
                            .collect(),
                    ),
                };
            }
            _ => {}
        }
        let args: Vec<Value> = args.iter().map(|a| self.eval(a)).collect();
        if let Some(Value::File(i)) = args.first() {
            let i = *i;
            let texts = || args[1..].iter().flat_map(Value::items).map(|v| v.shown());
            match name {
                "hastag" => return Value::Bool(texts().any(|t| self.pages.tagged(i, &t))),
                "infolder" => return Value::Bool(texts().any(|t| self.pages.under(i, &t))),
                "haslink" => {
                    return Value::Bool(texts().any(|t| {
                        let t = link_name(&t).to_lowercase();
                        self.pages.links(i).iter().any(|l| l.0.to_lowercase() == t)
                    }));
                }
                "hasproperty" => {
                    let fields = &self.pages.page(i).fields;
                    return Value::Bool(
                        texts().any(|t| fields.iter().any(|f| f.0 == field_name(&t))),
                    );
                }
                "aslink" => return self.pages.link(i),
                _ => {}
            }
        }
        function(name, &args)
    }
}

fn two(op: &str, a: Value, b: Value) -> Value {
    use Value::{Date, Num, Span as Long, Text};
    let null = matches!(a, Value::Null) || matches!(b, Value::Null);
    match op {
        "=" => return Value::Bool(same(&a, &b)),
        "!=" => return Value::Bool(!same(&a, &b)),
        // What is not there is neither before nor after anything.
        "<" | "<=" | ">" | ">=" if null => return Value::Bool(false),
        "<" => return Value::Bool(compare(&a, &b).is_lt()),
        "<=" => return Value::Bool(compare(&a, &b).is_le()),
        ">" => return Value::Bool(compare(&a, &b).is_gt()),
        ">=" => return Value::Bool(compare(&a, &b).is_ge()),
        _ => {}
    }
    let sign = if op == "-" { -1 } else { 1 };
    match (op, &a, &b) {
        ("+" | "-", Date(d), Long(s)) => moved(*d, *s, sign),
        ("+" | "-", Date(d), Text(t)) if read_span(t).is_some() => {
            moved(*d, read_span(t).unwrap_or_default(), sign)
        }
        ("+", Long(s), Date(d)) => moved(*d, *s, 1),
        ("-", Date(_), _) if b.date().is_some() => between(a.date(), b.date()),
        ("-", _, Date(_)) if a.date().is_some() => between(a.date(), b.date()),
        ("+" | "-", Long(x), Long(y)) => Long(Span {
            months: x
                .months
                .saturating_add(y.months.saturating_mul(sign as i32)),
            seconds: x.seconds.saturating_add(y.seconds.saturating_mul(sign)),
        }),
        ("+", Value::List(x), y) => {
            let mut x = x.clone();
            x.extend(y.items());
            Value::List(x)
        }
        ("+", Text(_) | Value::Link(..), _) | ("+", _, Text(_) | Value::Link(..)) => {
            Text(a.shown() + &b.shown())
        }
        ("*", Text(t), Num(n)) if t.len() as f64 * n < 10_000.0 => {
            Text(t.repeat(n.max(0.0) as usize))
        }
        _ => match (a.num(), b.num()) {
            (Some(x), Some(y)) if !null => {
                let n = match op {
                    "+" => x + y,
                    "-" => x - y,
                    "*" => x * y,
                    "/" => x / y,
                    _ => x % y,
                };
                if n.is_finite() { Num(n) } else { Value::Null }
            }
            _ => Value::Null,
        },
    }
}

fn between(a: Option<NaiveDateTime>, b: Option<NaiveDateTime>) -> Value {
    match (a, b) {
        (Some(a), Some(b)) => Value::Span(Span {
            months: 0,
            seconds: (a - b).num_seconds(),
        }),
        _ => Value::Null,
    }
}

fn contains(v: &Value, what: &Value, loose: bool) -> bool {
    match v {
        Value::List(l) => l.iter().any(|v| {
            same(v, what)
                || matches!(v, Value::List(_)) && contains(v, what, loose)
                || loose && contains(v, what, true)
        }),
        Value::Null => false,
        v => v
            .shown()
            .to_lowercase()
            .contains(&what.shown().to_lowercase()),
    }
}

/// `yyyy-MM-dd` and `YYYY-MM-DD` as chrono writes it.
fn formatted(d: NaiveDateTime, pattern: &str) -> String {
    let mut out = String::new();
    let mut rest = pattern;
    'next: while let Some(c) = rest.chars().next() {
        if c == '[' || c == '\'' {
            let close = if c == '[' { ']' } else { '\'' };
            if let Some(end) = rest[1..].find(close) {
                out.push_str(&rest[1..=end]);
                rest = &rest[end + 2..];
                continue;
            }
        }
        for (from, to) in [
            ("yyyy", "%Y"),
            ("YYYY", "%Y"),
            ("yy", "%y"),
            ("YY", "%y"),
            ("MMMM", "%B"),
            ("LLLL", "%B"),
            ("MMM", "%b"),
            ("MM", "%m"),
            ("M", "%-m"),
            ("dddd", "%A"),
            ("cccc", "%A"),
            ("EEEE", "%A"),
            ("ddd", "%a"),
            ("ccc", "%a"),
            ("EEE", "%a"),
            ("DD", "%d"),
            ("dd", "%d"),
            ("D", "%-d"),
            ("d", "%-d"),
            ("HH", "%H"),
            ("H", "%-H"),
            ("hh", "%I"),
            ("h", "%-I"),
            ("mm", "%M"),
            ("m", "%-M"),
            ("ss", "%S"),
            ("WW", "%V"),
            ("ww", "%V"),
            ("W", "%V"),
            ("A", "%p"),
            ("a", "%p"),
        ] {
            if let Some(r) = rest.strip_prefix(from) {
                out.push_str(&d.format(to).to_string());
                rest = r;
                continue 'next;
            }
        }
        out.push(c);
        rest = &rest[c.len_utf8()..];
    }
    out
}

fn function(name: &str, args: &[Value]) -> Value {
    use Value::{Bool, Date, List, Null, Num, Text};
    let first = args.first().unwrap_or(&Null);
    let second = args.get(1).unwrap_or(&Null);
    let third = args.get(2).unwrap_or(&Null);
    // Most functions of one text or number work on each item of a list, too.
    let single = matches!(
        name,
        "lower" | "upper" | "title" | "trim" | "striptime" | "dateformat" | "regexreplace"
    );
    if single && let List(l) = first {
        let each = |v: &Value| {
            let mut a = vec![v.clone()];
            a.extend_from_slice(&args[1..]);
            function(name, &a)
        };
        return List(l.iter().map(each).collect());
    }
    let text = || first.shown();
    let num = |f: fn(f64) -> f64| first.num().map_or(Null, |n| Num(f(n)));
    let all = || -> Vec<Value> {
        match args {
            [one] => one.items(),
            more => more.to_vec(),
        }
    };
    let numbers = || all().iter().filter_map(Value::num).collect::<Vec<_>>();
    match name {
        "contains" => Bool(contains(first, second, true)),
        "icontains" => Bool(contains(first, second, true)),
        "econtains" => Bool(match first {
            List(l) => l.iter().any(|v| same(v, second)),
            v => v.shown().contains(&second.shown()),
        }),
        "containsword" => {
            let w = second.shown().to_lowercase();
            let t = text().to_lowercase();
            Bool(t.split(|c: char| !c.is_alphanumeric()).any(|p| p == w))
        }
        "containsany" => Bool(
            args[1..]
                .iter()
                .flat_map(Value::items)
                .any(|w| contains(first, &w, true)),
        ),
        "containsall" => Bool(
            args[1..]
                .iter()
                .flat_map(Value::items)
                .all(|w| contains(first, &w, true)),
        ),
        "startswith" => Bool(text().starts_with(&second.shown())),
        "endswith" => Bool(text().ends_with(&second.shown())),
        "isempty" => Bool(match first {
            Null => true,
            Text(t) => t.trim().is_empty(),
            List(l) => l.is_empty(),
            _ => false,
        }),
        "istruthy" => Bool(first.holds()),
        "istype" => Bool(type_name(first) == second.shown().to_lowercase()),
        "typeof" => Text(type_name(first).into()),
        "length" => Num(match first {
            Text(t) if !t.contains(", ") => t.chars().count() as f64,
            v => v.items().len() as f64,
        }),
        "lower" => Text(text().to_lowercase()),
        "upper" => Text(text().to_uppercase()),
        "title" => {
            let mut start = true;
            let up = |c: char| {
                let was = std::mem::replace(&mut start, c.is_whitespace());
                if was {
                    c.to_uppercase().collect::<String>()
                } else {
                    c.to_string()
                }
            };
            Text(text().chars().map(up).collect())
        }
        "trim" => Text(text().trim().to_owned()),
        "truncate" => {
            let (t, n) = (text(), second.num().unwrap_or(80.0).max(0.0) as usize);
            if t.chars().count() <= n {
                return Text(t);
            }
            let end = if args.len() > 2 {
                third.shown()
            } else {
                "…".into()
            };
            Text(t.chars().take(n).collect::<String>() + &end)
        }
        "substring" => {
            let from = second.num().unwrap_or(0.0).max(0.0) as usize;
            let to = third.num().unwrap_or(f64::MAX).max(0.0) as usize;
            Text(
                text()
                    .chars()
                    .skip(from)
                    .take(to.saturating_sub(from))
                    .collect(),
            )
        }
        "slice" => {
            let l = if let Text(t) = first {
                t.chars().map(|c| Text(c.into())).collect()
            } else {
                first.items()
            };
            let place = |v: &Value, or: usize| match v.num() {
                Some(n) if n < 0.0 => (l.len() as f64 + n).max(0.0) as usize,
                Some(n) => (n as usize).min(l.len()),
                None => or,
            };
            let (from, to) = (place(second, 0), place(third, l.len()));
            let part = l.get(from..to.max(from)).unwrap_or_default().to_vec();
            if matches!(first, Text(_)) {
                Text(part.iter().map(Value::shown).collect())
            } else {
                List(part)
            }
        }
        "replace" => Text(text().replace(&second.shown(), &third.shown())),
        "regexreplace" => match regex(&second.shown()) {
            Some(r) => Text(r.replace_all(&text(), third.shown().as_str()).into_owned()),
            None => Null,
        },
        "regextest" => Bool(regex(&first.shown()).is_some_and(|r| r.is_match(&second.shown()))),
        "regexmatch" => Bool(
            regex(&format!("^(?:{})$", first.shown())).is_some_and(|r| r.is_match(&second.shown())),
        ),
        "matches" => Bool(regex(&second.shown()).is_some_and(|r| r.is_match(&text()))),
        "split" => {
            let by = second.shown();
            let most = third.num().map_or(usize::MAX, |n| n.max(0.0) as usize);
            let t = text();
            if by.is_empty() {
                return List(t.chars().take(most).map(|c| Text(c.into())).collect());
            }
            List(
                t.split(&by)
                    .take(most)
                    .map(|p| Text(p.to_owned()))
                    .collect(),
            )
        }
        "join" => {
            let by = if args.len() > 1 {
                second.shown()
            } else {
                ", ".into()
            };
            let parts: Vec<_> = first.items().iter().map(Value::shown).collect();
            Text(parts.join(&by))
        }
        "string" | "tostring" | "text" => Text(text()),
        "link" | "elink" => match args {
            [Text(t), ..] => Value::Link(link_name(t), None),
            _ => first.clone(),
        },
        "number" => {
            let t = text();
            let from = t.find(|c: char| c.is_ascii_digit()).unwrap_or(t.len());
            let from = from - usize::from(t[..from].ends_with('-'));
            let end = t[from..]
                .char_indices()
                .find(|&(i, c)| !(c.is_ascii_digit() || c == '.' || c == '-' && i == 0))
                .map_or(t.len(), |f| from + f.0);
            if !matches!(first, Text(_)) {
                return first.num().map_or(Null, Num);
            }
            t[from..end].trim_end_matches('.').parse().map_or(Null, Num)
        }
        "round" => {
            let by = 10f64.powi(second.num().unwrap_or(0.0).clamp(0.0, 12.0) as i32);
            first.num().map_or(Null, |n| Num((n * by).round() / by))
        }
        "tofixed" => first.num().map_or(Null, |n| {
            Text(format!(
                "{n:.*}",
                second.num().unwrap_or(0.0).clamp(0.0, 12.0) as usize
            ))
        }),
        "floor" => num(f64::floor),
        "ceil" => num(f64::ceil),
        "trunc" => num(f64::trunc),
        "abs" => num(f64::abs),
        "sum" => Num(numbers().iter().sum()),
        "product" => Num(numbers().iter().product()),
        "average" | "mean" => {
            let n = numbers();
            if n.is_empty() {
                Null
            } else {
                Num(n.iter().sum::<f64>() / n.len() as f64)
            }
        }
        "min" | "max" => {
            let l = all().into_iter().filter(|v| !matches!(v, Null));
            let best = if name == "min" {
                l.min_by(compare)
            } else {
                l.max_by(compare)
            };
            best.unwrap_or(Null)
        }
        "default" | "ldefault" => if matches!(first, Null) { second } else { first }.clone(),
        "firstvalue" => all()
            .into_iter()
            .find(|v| !matches!(v, Null))
            .unwrap_or(Null),
        "nonnull" => List(
            first
                .items()
                .into_iter()
                .filter(|v| !matches!(v, Null))
                .collect(),
        ),
        "list" | "array" => match args {
            [List(l)] => List(l.clone()),
            _ => List(args.to_vec()),
        },
        "flat" => List(first.items().iter().flat_map(Value::items).collect()),
        "reverse" => List(first.items().into_iter().rev().collect()),
        "sort" => {
            let mut l = first.items();
            l.sort_by(compare);
            List(l)
        }
        "unique" => {
            let mut out: Vec<Value> = Vec::new();
            for v in first.items() {
                if !out.iter().any(|o| same(o, &v)) {
                    out.push(v);
                }
            }
            List(out)
        }
        "any" => Bool(all().iter().any(Value::holds)),
        "all" => Bool(all().iter().all(Value::holds)),
        "none" => Bool(!all().iter().any(Value::holds)),
        "now" => named_day("now").map_or(Null, Date),
        "today" => named_day("today").map_or(Null, Date),
        "date" => match first {
            Date(d) if args.len() == 1 => Date(d.date().and_hms_opt(0, 0, 0).unwrap_or(*d)),
            Text(t) if named_day(t).is_some() => named_day(t).map_or(Null, Date),
            v => v.date().map_or(Null, Date),
        },
        "striptime" => first
            .date()
            .map_or(Null, |d| Date(d.date().and_hms_opt(0, 0, 0).unwrap_or(d))),
        "time" => first
            .date()
            .map_or(Null, |d| Text(d.format("%H:%M:%S").to_string())),
        "dur" | "duration" => match first {
            Value::Span(s) => Value::Span(*s),
            v => read_span(&v.shown()).map_or(Null, Value::Span),
        },
        "dateformat" | "format" => first
            .date()
            .map_or(Null, |d| Text(formatted(d, &second.shown()))),
        "durationformat" => Text(text()),
        "localtime" => first.clone(),
        "relative" => first.date().map_or(Null, |d| {
            let now = Local::now().naive_local();
            let days = (d.date() - now.date()).num_days();
            Text(match days {
                0 => "today".into(),
                1 => "tomorrow".into(),
                -1 => "yesterday".into(),
                d if d > 0 => format!("in {d} days"),
                d => format!("{} days ago", -d),
            })
        }),
        "icon" | "image" | "html" | "escapehtml" | "display" => first.clone(),
        _ => Null,
    }
}

fn type_name(v: &Value) -> &'static str {
    match v {
        Value::Null => "null",
        Value::Bool(_) => "boolean",
        Value::Num(_) => "number",
        Value::Text(_) => "string",
        Value::Date(_) => "date",
        Value::Span(_) => "duration",
        Value::Link(..) => "link",
        Value::List(_) => "array",
        Value::File(_) | Value::Row(_) => "object",
    }
}

fn regex(text: &str) -> Option<regex::Regex> {
    regex::RegexBuilder::new(text)
        .size_limit(1 << 20)
        .build()
        .ok()
}

// ---- views --------------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Kind {
    #[default]
    Table,
    List,
    Tasks,
    Cards,
}

#[derive(Clone, Debug)]
enum Step {
    Where(Expr),
    Sort(Vec<(Expr, bool)>),
    Group(Expr, String),
    Flatten(Expr, String),
    Limit(Expr),
}

#[derive(Clone, Debug, Default)]
pub struct View {
    pub name: String,
    kind: Kind,
    without_id: bool,
    source: Option<Source>,
    steps: Vec<Step>,
    columns: Vec<(String, Expr)>,
    formulas: Vec<(String, Expr)>,
    /// Rows are shown under headings.
    group: Option<(Expr, bool)>,
    /// What is worked out below a column.
    totals: Vec<(usize, String)>,
}

/// One cell: its text, and the page it leads to.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Cell {
    pub parts: Vec<(String, Option<Uuid>)>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Line {
    pub page: Option<Uuid>,
    pub task: Option<Uuid>,
    pub done: bool,
    pub cells: Vec<Cell>,
}

/// What is shown.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Found {
    pub kind: Kind,
    pub columns: Vec<String>,
    pub groups: Vec<(String, Vec<Line>)>,
    pub totals: Vec<String>,
    pub count: usize,
}

/// Whether a code block of this language is a query.
pub fn is_query(language: &str) -> bool {
    ["dataview", "base", "bases", "dataviewjs"]
        .iter()
        .any(|l| language.trim().eq_ignore_ascii_case(l))
}

/// Reads the text of a code block. A base may have several views.
pub fn parse(language: &str, text: &str) -> Result<Vec<View>, String> {
    match language.trim().to_lowercase().as_str() {
        "dataview" => Ok(vec![dataview(text)?]),
        "dataviewjs" => Err(
            "This is a program in JavaScript. NoteTypeSys does not run programs in pages.".into(),
        ),
        _ => base(text),
    }
}

fn dataview(text: &str) -> Result<View, String> {
    // Lines that begin with // are remarks.
    let text: String = text
        .lines()
        .filter(|l| !l.trim_start().starts_with("//"))
        .flat_map(|l| [l, "\n"])
        .collect();
    let mut p = Parser::new(&text, false)?;
    let mut v = View::default();
    v.kind = if p.word("table") {
        Kind::Table
    } else if p.word("list") || p.word("calendar") {
        Kind::List
    } else if p.word("task") {
        Kind::Tasks
    } else {
        return Err("A query begins with TABLE, LIST, TASK or CALENDAR".into());
    };
    if p.is_word("without") {
        p.at += 1;
        if !p.word("id") {
            return Err("WITHOUT is followed by ID".into());
        }
        v.without_id = true;
    }
    let clause = |p: &Parser| {
        p.peek().is_none()
            || KEYWORDS.iter().any(|k| p.is_word(k))
                && !matches!(
                    p.tokens.get(p.at + 1),
                    Some(Token::Op("." | "," | "=" | "(" | ")"))
                )
    };
    while !clause(&p) {
        let from = p.at;
        let e = p.expr()?;
        let name = if p.word("as") {
            title(&mut p)?
        } else {
            label(&p.tokens[from..p.at])
        };
        v.columns.push((name, e));
        if !p.op(",") {
            break;
        }
    }
    while p.peek().is_some() {
        if p.word("from") {
            v.source = Some(p.source(0)?);
        } else if p.word("where") {
            let e = p.expr()?;
            v.steps.push(Step::Where(e));
        } else if p.word("sort") {
            let mut by = Vec::new();
            loop {
                let e = p.expr()?;
                let down = p.word("desc") || p.word("descending");
                let _ = p.word("asc") || p.word("ascending");
                by.push((e, down));
                if !p.op(",") {
                    break;
                }
            }
            v.steps.push(Step::Sort(by));
        } else if p.word("group") {
            if !p.word("by") {
                return Err("GROUP is followed by BY".into());
            }
            let from = p.at;
            let e = p.expr()?;
            let name = label(&p.tokens[from..p.at]);
            let name = if p.word("as") { title(&mut p)? } else { name };
            v.steps.push(Step::Group(e, name));
        } else if p.word("flatten") {
            let from = p.at;
            let e = p.expr()?;
            let name = label(&p.tokens[from..p.at]);
            let name = if p.word("as") { title(&mut p)? } else { name };
            v.steps.push(Step::Flatten(e, name));
        } else if p.word("limit") {
            let e = p.expr()?;
            v.steps.push(Step::Limit(e));
        } else {
            p.end()?;
        }
    }
    Ok(v)
}

fn title(p: &mut Parser) -> Result<String, String> {
    p.at += 1;
    match p.tokens.get(p.at - 1) {
        Some(Token::Word(w) | Token::Str(w)) => Ok(w.clone()),
        _ => Err("AS is followed by a name".into()),
    }
}

/// An expression as the heading of its column.
fn label(tokens: &[Token]) -> String {
    let mut out = String::new();
    for t in tokens {
        match t {
            Token::Word(w) | Token::Str(w) => out.push_str(w),
            Token::Num(n) => out.push_str(&number(*n)),
            Token::Date(d) => out.push_str(&Value::Date(*d).shown()),
            Token::Tag(t) => out.extend(["#", t]),
            Token::Link(t) => out.push_str(t),
            Token::Span(s) => out.push_str(&span_text(*s)),
            Token::Op(o) if ".()[],!".contains(o) => out.push_str(o),
            Token::Op(o) => out.extend([" ", o, " "]),
        }
    }
    out
}

fn one(text: &str) -> Result<Expr, String> {
    let mut p = Parser::new(text, true)?;
    let e = p.expr()?;
    p.end()?;
    Ok(e)
}

fn yaml_text(v: &serde_yaml::Value) -> String {
    use serde_yaml::Value as Y;
    match v {
        Y::String(s) => s.clone(),
        Y::Number(n) => n.to_string(),
        Y::Bool(b) => b.to_string(),
        _ => String::new(),
    }
}

fn filters(v: &serde_yaml::Value, deep: usize) -> Result<Option<Expr>, String> {
    use serde_yaml::Value as Y;
    if deep > 20 {
        return Err("The filters are nested too deeply".into());
    }
    let mut out: Option<Expr> = None;
    let mut add = |op: &'static str, e: Option<Expr>| {
        if let Some(e) = e {
            out = Some(match out.take() {
                Some(o) => Expr::Two(op, Box::new(o), Box::new(e)),
                None => e,
            });
        }
    };
    match v {
        Y::Null => {}
        Y::String(s) if s.trim().is_empty() => {}
        Y::Sequence(l) => {
            for v in l {
                add("&&", filters(v, deep + 1)?);
            }
        }
        Y::Mapping(m) => {
            for (k, v) in m {
                let key = yaml_text(k);
                let list = match v {
                    Y::Sequence(l) => l.clone(),
                    v => vec![v.clone()],
                };
                let mut part: Option<Expr> = None;
                for v in &list {
                    let Some(e) = filters(v, deep + 1)? else {
                        continue;
                    };
                    let op = if key == "and" { "&&" } else { "||" };
                    part = Some(match part.take() {
                        Some(o) => Expr::Two(op, Box::new(o), Box::new(e)),
                        None => e,
                    });
                }
                match key.as_str() {
                    "and" | "or" => add("&&", part),
                    // None of them may hold.
                    "not" => add("&&", part.map(|e| Expr::Not(Box::new(e)))),
                    k => return Err(format!("“{k}” is not a kind of filter")),
                }
            }
        }
        v => add("&&", Some(one(&yaml_text(v))?)),
    }
    Ok(out)
}

/// `note.due date`, `file.name`, `formula.left` or just `status`.
fn property(id: &str) -> Expr {
    let (space, name) = id.split_once('.').unwrap_or(("note", id));
    match space {
        "file" if matches!(name, "name" | "file") => {
            Expr::Of(Box::new(Expr::Name("file".into())), "link".into())
        }
        "file" | "formula" | "this" => {
            Expr::Of(Box::new(Expr::Name(space.into())), name.to_owned())
        }
        "note" => Expr::Name(name.to_owned()),
        _ => Expr::Name(id.to_owned()),
    }
}

fn base(text: &str) -> Result<Vec<View>, String> {
    use serde_yaml::Value as Y;
    let doc: Y =
        serde_yaml::from_str(text).map_err(|e| format!("This base cannot be read: {e}"))?;
    if !matches!(doc, Y::Mapping(_) | Y::Null) {
        return Err("A base needs views".into());
    }
    let get = |v: &Y, key: &str| v.get(key).cloned().unwrap_or(Y::Null);
    let shared = filters(&get(&doc, "filters"), 0)?;
    let mut formulas = Vec::new();
    if let Y::Mapping(m) = get(&doc, "formulas") {
        for (k, v) in &m {
            let (name, text) = (yaml_text(k), yaml_text(v));
            let e = one(&text).map_err(|e| format!("Formula “{name}”: {e}"))?;
            formulas.push((field_name(&name), e));
        }
    }
    let mut names: BTreeMap<String, String> = BTreeMap::new();
    if let Y::Mapping(m) = get(&doc, "properties") {
        for (k, v) in &m {
            let id = yaml_text(k);
            let shown = yaml_text(&get(v, "displayName"));
            if !shown.is_empty() {
                names.insert(id.strip_prefix("note.").unwrap_or(&id).to_owned(), shown);
            }
        }
    }
    let heading = |id: &str| {
        let short = id.strip_prefix("note.").unwrap_or(id);
        names.get(short).cloned().unwrap_or_else(|| match short {
            "file.name" | "file.file" => "Name".into(),
            s => s.rsplit('.').next().unwrap_or(s).to_owned(),
        })
    };
    let list = match get(&doc, "views") {
        Y::Sequence(l) if !l.is_empty() => l,
        _ => vec![Y::Null],
    };
    let mut views = Vec::new();
    for y in &list {
        let mut v = View {
            name: yaml_text(&get(y, "name")),
            kind: match yaml_text(&get(y, "type")).as_str() {
                "cards" => Kind::Cards,
                "list" => Kind::List,
                _ => Kind::Table,
            },
            without_id: true,
            formulas: formulas.clone(),
            ..View::default()
        };
        if v.name.is_empty() {
            v.name = "View".into();
        }
        v.steps.extend(shared.clone().map(Step::Where));
        v.steps
            .extend(filters(&get(y, "filters"), 0)?.map(Step::Where));
        let down = |v: &Y| yaml_text(&get(v, "direction")).eq_ignore_ascii_case("desc");
        if let Y::Sequence(l) = get(y, "sort") {
            let by = |s: &Y| {
                let id = match yaml_text(&get(s, "property")) {
                    id if id.is_empty() => yaml_text(&get(s, "column")),
                    id => id,
                };
                (property(&id), down(s))
            };
            v.steps.push(Step::Sort(l.iter().map(by).collect()));
        }
        if let Some(n) = get(y, "limit").as_f64() {
            v.steps.push(Step::Limit(Expr::Is(Value::Num(n))));
        }
        match get(y, "groupBy") {
            Y::Null => {}
            Y::String(id) => v.group = Some((property(&id), false)),
            g => v.group = Some((property(&yaml_text(&get(&g, "property"))), down(&g))),
        }
        let order = match get(y, "order") {
            Y::Sequence(l) if !l.is_empty() => l.iter().map(yaml_text).collect(),
            _ => vec!["file.name".to_owned()],
        };
        if let Y::Mapping(m) = get(y, "summaries") {
            for (k, s) in &m {
                let id = yaml_text(k);
                let short = |s: &str| s.strip_prefix("note.").unwrap_or(s).to_owned();
                if let Some(i) = order.iter().position(|o| short(o) == short(&id)) {
                    v.totals.push((i, yaml_text(s)));
                }
            }
        }
        v.columns = order.iter().map(|id| (heading(id), property(id))).collect();
        views.push(v);
    }
    Ok(views)
}

/// As many lines as are ever shown.
const MOST: usize = 2000;

impl View {
    /// Works out the view. `own` is the page it stands on.
    pub fn run(&self, ks: &KnowledgeSpace, own: Option<Uuid>) -> Found {
        let mut pages = Pages::new(ks, own);
        pages.formulas.clone_from(&self.formulas);
        let pages = &pages;
        let value = |row: &Row, e: &Expr| {
            Scope {
                pages,
                row,
                given: Vec::new(),
                deep: 0,
            }
            .eval(e)
        };
        let mut rows: Vec<Row> = (0..pages.notes.len())
            .filter(|&i| self.source.as_ref().is_none_or(|s| pages.from(i, s)))
            .flat_map(|i| {
                if self.kind == Kind::Tasks {
                    pages.tasks(i)
                } else {
                    vec![Row {
                        note: Some(i),
                        ..Row::default()
                    }]
                }
            })
            .collect();
        rows.sort_by_cached_key(|r| r.note.map(|i| pages.notes[i].title.to_lowercase()));
        let mut grouped = false;
        for step in &self.steps {
            match step {
                Step::Where(e) => rows.retain(|r| value(r, e).holds()),
                Step::Limit(e) => {
                    rows.truncate(value(&Row::default(), e).num().unwrap_or(1e9).max(0.0) as usize);
                }
                Step::Sort(by) => {
                    let mut keyed: Vec<(Vec<Value>, Row)> = rows
                        .into_iter()
                        .map(|r| (by.iter().map(|(e, _)| value(&r, e)).collect(), r))
                        .collect();
                    keyed.sort_by(|a, b| {
                        by.iter()
                            .enumerate()
                            .map(|(i, (_, down))| ordered(&a.0[i], &b.0[i], *down))
                            .find(|o| o.is_ne())
                            .unwrap_or(Ordering::Equal)
                    });
                    rows = keyed.into_iter().map(|k| k.1).collect();
                }
                Step::Flatten(e, name) => {
                    let name = field_name(name);
                    rows = rows
                        .into_iter()
                        .flat_map(|r| {
                            let items = value(&r, e).items();
                            let with = |v: Value| {
                                let mut r = r.clone();
                                r.own.retain(|f| f.0 != name);
                                r.own.push((name.clone(), v));
                                r
                            };
                            if items.is_empty() {
                                return vec![with(Value::Null)];
                            }
                            items.into_iter().map(with).collect::<Vec<_>>()
                        })
                        .take(200_000)
                        .collect();
                }
                Step::Group(e, name) => {
                    grouped = true;
                    let mut groups: Vec<(Value, Vec<Value>)> = Vec::new();
                    let mut keyed: Vec<(Value, Row)> =
                        rows.into_iter().map(|r| (value(&r, e), r)).collect();
                    keyed.sort_by(|a, b| ordered(&a.0, &b.0, false));
                    for (key, r) in keyed {
                        let r = Value::Row(Rc::new(r));
                        match groups.last_mut() {
                            Some(g) if ordered(&g.0, &key, false).is_eq() => g.1.push(r),
                            _ => groups.push((key, vec![r])),
                        }
                    }
                    rows = groups
                        .into_iter()
                        .map(|(key, list)| Row {
                            own: vec![
                                (field_name(name), key.clone()),
                                ("key".into(), key),
                                ("rows".into(), Value::List(list)),
                            ],
                            ..Row::default()
                        })
                        .collect();
                }
            }
        }
        let count = rows.len();
        let mut found = Found {
            kind: self.kind,
            count,
            ..Found::default()
        };
        let id = |i: usize| pages.notes[i].id;
        let mut line = |r: &Row| {
            let mut cells = Vec::new();
            if self.kind == Kind::Tasks {
                cells.push(cell(&value(r, &Expr::Name("text".into())), &id));
            } else if !self.without_id {
                let first = match r.note {
                    Some(i) => pages.link(i),
                    None => value(r, &Expr::Name("key".into())),
                };
                cells.push(cell(&first, &id));
            }
            if self.kind != Kind::Tasks {
                cells.extend(self.columns.iter().map(|(_, e)| cell(&value(r, e), &id)));
            }
            Line {
                page: r.note.map(id),
                task: r.task,
                done: r.task.is_some() && value(r, &Expr::Name("checked".into())).holds(),
                cells,
            }
        };
        if self.kind != Kind::Tasks {
            if !self.without_id {
                found
                    .columns
                    .push(if grouped { "Group" } else { "Page" }.into());
            }
            found
                .columns
                .extend(self.columns.iter().map(|c| c.0.clone()));
        }
        if self.kind == Kind::Tasks && grouped {
            // To-dos stay to-dos under the name of their group.
            for r in rows.iter().take(MOST) {
                let name = value(r, &Expr::Name("key".into())).shown();
                let inside = value(r, &Expr::Name("rows".into())).items();
                let lines = inside.iter().filter_map(|v| match v {
                    Value::Row(r) => Some(line(r)),
                    _ => None,
                });
                found.groups.push((name, lines.collect()));
            }
            found.count = found.groups.iter().map(|g| g.1.len()).sum();
        } else if self.kind == Kind::Tasks {
            for r in rows.iter().take(MOST) {
                let name = r
                    .note
                    .map(|i| pages.notes[i].title.clone())
                    .unwrap_or_default();
                match found.groups.last_mut() {
                    Some(g) if g.0 == name => g.1.push(line(r)),
                    _ => found.groups.push((name, vec![line(r)])),
                }
            }
        } else if let Some((e, down)) = &self.group {
            let mut keyed: Vec<_> = rows.iter().map(|r| (value(r, e), r)).collect();
            keyed.sort_by(|a, b| ordered(&a.0, &b.0, *down));
            for (key, r) in keyed.into_iter().take(MOST) {
                let name = if key.holds() {
                    key.shown()
                } else {
                    "None".into()
                };
                match found.groups.last_mut() {
                    Some(g) if g.0 == name => g.1.push(line(r)),
                    _ => found.groups.push((name, vec![line(r)])),
                }
            }
        } else {
            let lines: Vec<_> = rows.iter().take(MOST).map(&mut line).collect();
            found.groups.push((String::new(), lines));
        }
        if !self.totals.is_empty() {
            found.totals = vec![String::new(); found.columns.len()];
            for (i, how) in &self.totals {
                let values: Vec<_> = rows.iter().map(|r| value(r, &self.columns[*i].1)).collect();
                found.totals[*i] = format!("{how}: {}", total(how, &values));
            }
        }
        found
    }
}

/// What is empty comes last, whichever way it is sorted.
fn ordered(a: &Value, b: &Value, down: bool) -> Ordering {
    match (a, b) {
        (Value::Null, Value::Null) => Ordering::Equal,
        (Value::Null, _) => Ordering::Greater,
        (_, Value::Null) => Ordering::Less,
        _ if down => compare(b, a),
        _ => compare(a, b),
    }
}

fn total(how: &str, values: &[Value]) -> String {
    let there: Vec<Value> = values
        .iter()
        .filter(|v| !matches!(v, Value::Null))
        .cloned()
        .collect();
    let of = |name: &str| function(name, &[Value::List(there.clone())]).shown();
    match how.to_lowercase().as_str() {
        "average" | "mean" => match function("average", &[Value::List(there.clone())]) {
            Value::Num(n) => number((n * 100.0).round() / 100.0),
            _ => String::new(),
        },
        "sum" => of("sum"),
        "min" | "earliest" => of("min"),
        "max" | "latest" => of("max"),
        "median" => {
            let mut n: Vec<f64> = there.iter().filter_map(Value::num).collect();
            n.sort_by(f64::total_cmp);
            match n.len() {
                0 => String::new(),
                l if l % 2 == 1 => number(n[l / 2]),
                l => number((n[l / 2 - 1] + n[l / 2]) / 2.0),
            }
        }
        "range" => {
            let l = || Value::List(there.clone());
            two("-", function("max", &[l()]), function("min", &[l()])).shown()
        }
        "unique" => function("unique", &[Value::List(there)])
            .items()
            .len()
            .to_string(),
        "checked" => there.iter().filter(|v| v.holds()).count().to_string(),
        "unchecked" => there.iter().filter(|v| !v.holds()).count().to_string(),
        "empty" => (values.len() - there.len()).to_string(),
        "filled" => there.len().to_string(),
        _ => values.len().to_string(),
    }
}

fn cell(v: &Value, id: &impl Fn(usize) -> Uuid) -> Cell {
    let parts = match v {
        Value::Null => Vec::new(),
        Value::Link(t, at) => vec![(t.clone(), at.map(id))],
        Value::List(l) => l.iter().take(100).flat_map(|v| cell(v, id).parts).collect(),
        Value::File(i) => vec![(v.shown(), Some(id(*i)))],
        v => vec![(v.shown(), None)],
    };
    Cell { parts }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::knowledge_vault::add_markdown_page;

    fn space() -> KnowledgeSpace {
        let mut ks = KnowledgeSpace::empty();
        let books = add_markdown_page(&mut ks, "Books", "", None);
        for (title, text) in [
            (
                "Dune",
                "---\nrating: 9\nauthor: \"[[Herbert]]\"\ndue: 2020-05-01\ngenres: [scifi, epic]\ntags: [book, read/2024]\n---\nPages:: 600\n\n- [ ] write review 📅 2020-02-03\n- [x] buy it\n",
            ),
            (
                "Emma",
                "---\nrating: 7\nauthor: \"[[Austen]]\"\ndue: 2999-01-01\ngenres: [novel]\ntags: book\nlong name: yes\n---\nIt has [pages:: 400] and leads to [[Dune]].\n",
            ),
            ("Draft", "---\ntags: book\n---\nNothing yet\n"),
        ] {
            add_markdown_page(&mut ks, title, text, Some(books));
        }
        add_markdown_page(&mut ks, "Herbert", "---\nborn: 1920\n---\n", None);
        ks
    }

    fn rows(ks: &KnowledgeSpace, language: &str, text: &str) -> Vec<String> {
        let views = parse(language, text).unwrap_or_else(|e| panic!("{e}: {text}"));
        let f = views[0].run(ks, None);
        let text = |c: &Cell| {
            let t: Vec<_> = c.parts.iter().map(|p| p.0.as_str()).collect();
            t.join("+")
        };
        f.groups
            .iter()
            .flat_map(|g| {
                g.1.iter()
                    .map(|l| l.cells.iter().map(text).collect::<Vec<_>>().join("|"))
            })
            .collect()
    }

    #[test]
    fn dataview_queries_answer_as_in_obsidian() {
        let ks = space();
        let q = |t: &str| rows(&ks, "dataview", t);
        assert_eq!(
            q(
                "TABLE rating AS \"Mark\", pages, author.born\nFROM #book AND -\"Archive\"\nWHERE rating >= 7\nSORT rating DESC"
            ),
            ["Dune|9|600|1920", "Emma|7|400|"]
        );
        assert_eq!(
            q("LIST FROM \"Books\" SORT file.name DESC LIMIT 2"),
            ["Emma", "Dune"]
        );
        assert_eq!(q("LIST FROM #read"), ["Dune"]);
        assert_eq!(q("list from [[Dune]]"), ["Emma"]);
        assert_eq!(q("LIST FROM outgoing([[Emma]])"), ["Dune"]);
        assert_eq!(q("LIST WHERE due < date(today)"), ["Dune"]);
        assert_eq!(
            q("LIST WHERE due > date(2020-04-30) + dur(1 month)"),
            ["Emma"]
        );
        assert_eq!(q("LIST WHERE contains(genres, \"epic\")"), ["Dune"]);
        assert_eq!(
            q("LIST WHERE !rating AND contains(file.tags, \"#book\")"),
            ["Draft"]
        );
        assert_eq!(q("LIST WHERE author = [[Austen]]"), ["Emma"]);
        assert_eq!(
            q("LIST WHERE long-name = true or long-name = \"yes\""),
            ["Emma"]
        );
        assert_eq!(
            q(
                "TABLE WITHOUT ID g, length(rows), rows.file.link FROM #book FLATTEN genres AS g WHERE g GROUP BY g"
            ),
            ["epic|1|Dune", "novel|1|Emma", "scifi|1|Dune"]
        );
        assert_eq!(
            q(
                "TABLE WITHOUT ID sum(rows.pages), round(average(rows.rating), 1) FROM #book GROUP BY true"
            ),
            ["1000|8"]
        );
        assert_eq!(
            q(
                "TABLE WITHOUT ID choice(rating > 8, \"top\", \"ok\"), dateformat(due, \"dd.MM.yyyy\"), (date(2020-05-03) - due).days FROM #book WHERE rating SORT file.name LIMIT 1"
            ),
            ["top|01.05.2020|2"]
        );
        assert_eq!(
            q("TASK WHERE !completed AND due < date(today)"),
            ["write review 📅 2020-02-03"]
        );
        assert_eq!(
            q("LIST WHERE any(genres, (g) => startswith(g, \"nov\"))"),
            ["Emma"]
        );
        assert_eq!(q("LIST rating FROM #book WHERE file.inlinks"), ["Dune|9"]);
    }

    #[test]
    fn a_base_filters_sorts_groups_and_adds_up() {
        let ks = space();
        let text = r##"
filters:
  and:
    - file.hasTag("book")
    - not:
        - file.name == "Draft"
formulas:
  per page: note.pages / rating
  label: if(rating > 8, "top".upper(), author)
properties:
  note.pages:
    displayName: Length
views:
  - type: table
    name: All
    order: [file.name, pages, formula.per page, formula.label]
    sort:
      - property: rating
        direction: DESC
    summaries:
      pages: Sum
  - type: cards
    name: Late
    filters: due < today() && file.inFolder("Books")
    groupBy: { property: author, direction: ASC }
"##;
        let got = rows(&ks, "base", text);
        assert_eq!(got, ["Dune|600|66.666667|TOP", "Emma|400|57.142857|Austen"]);
        let views = parse("base", text).unwrap();
        let all = views[0].run(&ks, None);
        assert_eq!(all.columns, ["Name", "Length", "per page", "label"]);
        assert_eq!(all.totals[1], "Sum: 1000");
        let late = views[1].run(&ks, None);
        assert_eq!((views[1].name.as_str(), late.kind), ("Late", Kind::Cards));
        assert_eq!((late.groups[0].0.as_str(), late.count), ("Herbert", 1));
    }

    #[test]
    fn nonsense_is_an_error_and_never_a_crash() {
        let ks = space();
        for bad in [
            "",
            "TABLES",
            "TABLE (",
            "LIST FROM",
            "LIST WHERE a =",
            "LIST SORT",
            "LIST \"x",
            "LIST WHERE ~",
        ] {
            assert!(parse("dataview", bad).is_err(), "{bad}");
        }
        assert!(parse("dataviewjs", "dv.pages()").is_err());
        assert!(parse("dataview", &format!("LIST WHERE {}1", "(".repeat(5000))).is_err());
        assert!(parse("dataview", &format!("LIST WHERE {}1", "!".repeat(5000))).is_err());
        assert!(parse("base", "views: [").is_err());
        let _ = parse(
            "base",
            "formulas:\n  a: formula.a + 1\nviews:\n  - type: table\n    order: [formula.a]",
        )
        .unwrap()[0]
            .run(&ks, None);
        // Every beginning of a long query, and each with one sign taken out.
        let long = "TABLE WITHOUT ID a.b[0] AS \"ä\", date(2024-01-31) + dur(1 month), -x * 3 % 2, [1, 2] FROM (#a/b or -\"c\") and [[d]] WHERE f(x, (y) => y > 1) SORT a DESC, b GROUP BY c FLATTEN d AS e LIMIT 3";
        for (i, c) in long.char_indices() {
            for t in [
                long[..i].to_owned(),
                format!("{}{}", &long[..i], &long[i + c.len_utf8()..]),
            ] {
                if let Ok(v) = parse("dataview", &t) {
                    v[0].run(&ks, None);
                }
            }
        }
        assert_eq!(
            moved(
                read_date("2024-01-31").unwrap(),
                read_span("1 month").unwrap(),
                1
            )
            .shown(),
            "2024-02-29"
        );
    }
}
