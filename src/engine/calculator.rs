//! What the calculator and "maths notes" work out: sums, names for values, percentages, units and money.
//! The arithmetic itself is in [`super::math`].

use super::math::{BinOp, Expr, MathAngleUnit, eval_ast_vars, format_grouped, parse_ast};
use super::units::{self, Rates, Unit};

#[derive(Debug, Clone, PartialEq)]
pub struct Answer {
    pub value: f64,
    /// "km", "EUR", or nothing.
    pub unit: String,
}

impl Answer {
    fn plain(value: f64) -> Self {
        Self {
            value,
            unit: String::new(),
        }
    }

    /// For people: thousands apart, and the unit.
    pub fn shown(&self) -> String {
        let money = self.unit.len() == 3 && self.unit.bytes().all(|b| b.is_ascii_uppercase());
        let number = if money {
            format_grouped((self.value * 100.0).round() / 100.0)
        } else {
            format_grouped(self.value)
        };
        match self.unit.as_str() {
            "" => number,
            "°" => format!("{number}°"),
            unit => format!("{number} {unit}"),
        }
    }
}

/// Values that have a name, the last answer among them.
#[derive(Debug, Clone, Default)]
pub struct Names(Vec<(String, f64)>);

impl Names {
    pub fn set(&mut self, name: &str, value: f64) {
        match self.0.iter_mut().find(|(n, _)| n == name) {
            Some((_, v)) => *v = value,
            None => self.0.push((name.to_owned(), value)),
        }
    }

    pub fn iter(&self) -> impl Iterator<Item = (&str, f64)> {
        self.0.iter().map(|(n, v)| (n.as_str(), *v))
    }
}

pub struct Setting<'a> {
    pub angle: MathAngleUnit,
    pub rates: Option<&'a Rates>,
}

/// Works out one line, such as "12 × 4", "80 + 10%", "15% of 60", "5 km in miles" or "20 usd in eur".
pub fn work_out(line: &str, names: &Names, with: &Setting) -> Result<Answer, String> {
    let line = line.trim().trim_end_matches('=').trim_end();
    if line.is_empty() {
        return Err(String::new());
    }
    if let Some(done) = change_unit(line, names, with) {
        return done;
    }
    if let Some((percent, whole, off)) = share(line) {
        let part = number(percent, names, with)? / 100.0;
        let whole = number(whole, names, with)?;
        let part = if off { 1.0 - part } else { part };
        return Ok(Answer::plain(whole * part));
    }
    number(line, names, with).map(Answer::plain)
}

fn number(text: &str, names: &Names, with: &Setting) -> Result<f64, String> {
    let ast = with_percent(parse_ast(text)?);
    let vars: Vec<(&str, f64)> = names.iter().collect();
    eval_ast_vars(&ast, &vars, with.angle)
}

/// "80 + 10%" adds ten percent of the 80, as on any pocket calculator.
fn with_percent(e: Expr) -> Expr {
    let again = |e: Box<Expr>| Box::new(with_percent(*e));
    match e {
        Expr::Binary(op @ (BinOp::Add | BinOp::Sub), l, r) => {
            let l = again(l);
            match *r {
                Expr::Percent(_) => {
                    let share = Expr::Binary(op, Box::new(Expr::Num(1.0)), r);
                    Expr::Binary(BinOp::Mul, l, Box::new(share))
                }
                r => Expr::Binary(op, l, Box::new(with_percent(r))),
            }
        }
        Expr::Binary(op, l, r) => Expr::Binary(op, again(l), again(r)),
        Expr::UnaryNeg(a) => Expr::UnaryNeg(again(a)),
        Expr::UnaryPos(a) => Expr::UnaryPos(again(a)),
        Expr::Factorial(a) => Expr::Factorial(again(a)),
        Expr::Percent(a) => Expr::Percent(again(a)),
        Expr::Abs(a) => Expr::Abs(again(a)),
        Expr::Group(k, a) => Expr::Group(k, again(a)),
        Expr::Call(name, args) => Expr::Call(name, args.into_iter().map(with_percent).collect()),
        other => other,
    }
}

/// "15% of 60" and "20% off 50": the percentage, the whole, and whether it comes off.
fn share(line: &str) -> Option<(&str, &str, bool)> {
    for (word, off) in [("% of ", false), ("% off ", true)] {
        if let Some(at) = line.to_ascii_lowercase().find(word) {
            return Some((&line[..at], &line[at + word.len()..], off));
        }
    }
    None
}

/// "… in km", "… to eur". `None` when the line asks for no such thing.
fn change_unit(line: &str, names: &Names, with: &Setting) -> Option<Result<Answer, String>> {
    let lower = line.to_ascii_lowercase();
    let (at, long) = [" in ", " to ", " as "]
        .iter()
        .filter_map(|w| lower.rfind(w).map(|at| (at, w.len())))
        .max()?;
    let (left, wanted) = (line[..at].trim(), line[at + long..].trim());
    let money = |word: &str| {
        with.rates
            .and_then(|r| r.code(word).map(|c| (r, c.to_owned())))
    };
    // The unit stands at the end of the left side: everything after the last digit or bracket.
    // "$20" has it in front.
    if let Some(rest) = left.strip_prefix(['$', '€', '£', '¥']) {
        let sign = &left[..left.len() - rest.len()];
        let ((rates, from), (_, to)) = (money(sign)?, money(wanted)?);
        return Some(number(rest, names, with).and_then(|v| exchange(rates, v, &from, &to)));
    }
    let end = left
        .char_indices()
        .filter(|(_, c)| c.is_whitespace() || c.is_ascii_digit() || matches!(c, ')' | '%'))
        .map(|(i, c)| i + c.len_utf8())
        .collect::<Vec<_>>();
    for cut in end {
        let (amount, word) = (left[..cut].trim(), left[cut..].trim());
        if word.is_empty() || amount.is_empty() {
            continue;
        }
        if let (Some(from), Some(to)) = (units::find(word), units::find(wanted)) {
            // "1 min in s" and "20 c in f" are never money.
            return Some(number(amount, names, with).and_then(|v| measure(v, from, to)));
        }
        if let (Some((rates, from)), Some((_, to))) = (money(word), money(wanted)) {
            return Some(number(amount, names, with).and_then(|v| exchange(rates, v, &from, &to)));
        }
    }
    None
}

fn measure(value: f64, from: &Unit, to: &Unit) -> Result<Answer, String> {
    Ok(Answer {
        value: units::convert(value, from, to)?,
        unit: to.sign.to_owned(),
    })
}

fn exchange(rates: &Rates, value: f64, from: &str, to: &str) -> Result<Answer, String> {
    let value = rates.convert(value, from, to).ok_or("No rate for this")?;
    Ok(Answer {
        value,
        unit: to.to_owned(),
    })
}

/// A sheet of lines, each with its answer. "rent = 850" names a value, "total" adds up the lines
/// above until the first empty one, and words alone are just a note.
pub fn work_out_sheet(text: &str, with: &Setting) -> Vec<Option<Answer>> {
    let mut names = Names::default();
    let mut above: Vec<f64> = Vec::new();
    let mut out = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() {
            above.clear();
            out.push(None);
            continue;
        }
        // "Rent: 850" is a labelled value.
        let line = line.rsplit_once(": ").map_or(line, |(_, sum)| sum.trim());
        let low = line.to_lowercase();
        if matches!(low.as_str(), "total" | "sum" | "average") {
            let sum: f64 = above.iter().sum();
            let value = match low.as_str() {
                "average" if !above.is_empty() => sum / above.len() as f64,
                _ => sum,
            };
            names.set(&low, value);
            out.push(Some(Answer::plain(value)));
            continue;
        }
        let (name, sum) = match line.split_once('=') {
            Some((name, sum)) if is_name(name.trim()) && !sum.trim().is_empty() => {
                (Some(name.trim().to_lowercase()), sum)
            }
            _ => (None, line),
        };
        let answer = work_out(sum, &names, with).ok();
        if let Some(a) = &answer {
            above.push(a.value);
            names.set("ans", a.value);
            if let Some(name) = name {
                names.set(&name, a.value);
            }
        }
        out.push(answer);
    }
    out
}

/// Whether `word` can name a value.
pub fn is_name(word: &str) -> bool {
    let mut letters = word.chars();
    letters.next().is_some_and(char::is_alphabetic)
        && letters.all(|c| c.is_alphanumeric() || c == '_')
        && !matches!(word.to_lowercase().as_str(), "pi" | "e" | "tau" | "phi")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rates() -> Rates {
        let mut r = Rates {
            day: "2026-12-24".into(),
            ..Default::default()
        };
        for (code, rate) in [("EUR", 1.0), ("USD", 1.25), ("CHF", 0.95)] {
            r.per_euro.insert(code.into(), rate);
        }
        r
    }

    fn shown(line: &str) -> String {
        let rates = rates();
        let with = Setting {
            angle: MathAngleUnit::Degrees,
            rates: Some(&rates),
        };
        match work_out(line, &Names::default(), &with) {
            Ok(a) => a.shown(),
            Err(e) => format!("({e})"),
        }
    }

    #[test]
    fn sums_and_percentages() {
        for (line, answer) in [
            ("12 × 4 =", "48"),
            ("1200*1000", "1,200,000"),
            ("0.1+0.2", "0.3"),
            ("80 + 10%", "88"),
            ("80 − 25%", "60"),
            ("200 × 5%", "10"),
            ("15% of 60", "9"),
            ("20% off 50", "40"),
            ("sin(30)", "0.5"),
            ("2^10", "1,024"),
            ("5!", "120"),
            ("-3", "-3"),
        ] {
            assert_eq!(shown(line), answer, "{line}");
        }
        assert!(shown("1/0").starts_with('('));
        assert!(shown("buy milk").starts_with('('));
    }

    #[test]
    fn units_and_money() {
        for (line, answer) in [
            ("5 km in m", "5,000 m"),
            ("5km to mi", "3.106855961 mi"),
            ("100 °C in °F", "212 °F"),
            ("(2+3) h in min", "300 min"),
            ("10 usd in eur", "8 EUR"),
            ("$10 to eur", "8 EUR"),
            ("19 chf in dollars", "25 USD"),
            ("6 feet in cm", "182.88 cm"),
        ] {
            assert_eq!(shown(line), answer, "{line}");
        }
        assert!(shown("5 kg in m").contains("cannot become"));
    }

    #[test]
    fn a_sheet_knows_what_stands_above() {
        let with = Setting {
            angle: MathAngleUnit::Radians,
            rates: None,
        };
        let text =
            "Flat\nrent = 850\nPower: 60\ntotal\n\nper_day = rent / 30\nper_day * 7\naverage";
        let got: Vec<_> = work_out_sheet(text, &with)
            .iter()
            .map(|a| a.as_ref().map_or(String::new(), Answer::shown))
            .collect();
        let want = [
            "",
            "850",
            "60",
            "910",
            "",
            "28.33333333",
            "198.3333333",
            "113.3333333",
        ];
        assert_eq!(got, want);
    }
}
