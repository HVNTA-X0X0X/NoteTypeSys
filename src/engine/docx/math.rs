//! Equations of Word as LaTeX, or as letters where they stand among other words.

use super::look::attr;
use super::*;

fn parts<'a, 'i>(n: Node<'a, 'i>, name: &'static str) -> impl Iterator<Item = Node<'a, 'i>> {
    n.children()
        .filter(move |c| c.is_element() && c.tag_name().name() == name)
}

fn setting<'a>(n: Node<'a, '_>, of: &str, name: &str) -> Option<&'a str> {
    w(n, of)
        .and_then(|p| w(p, name))
        .and_then(|c| attr(c, "val"))
}

fn inside(n: Node) -> String {
    n.children().filter(Node::is_element).map(latex).collect()
}

pub(super) fn latex(n: Node) -> String {
    let of = |name: &str| w(n, name).map(inside).unwrap_or_default();
    match n.tag_name().name() {
        "t" => n.text().unwrap_or_default().to_owned(),
        "f" => format!("\\frac{{{}}}{{{}}}", of("num"), of("den")),
        "rad" => match of("deg") {
            deg if deg.trim().is_empty() => format!("\\sqrt{{{}}}", of("e")),
            deg => format!("\\sqrt[{deg}]{{{}}}", of("e")),
        },
        "sSup" => format!("{}^{{{}}}", of("e"), of("sup")),
        "sSub" => format!("{}_{{{}}}", of("e"), of("sub")),
        "sSubSup" => format!("{}_{{{}}}^{{{}}}", of("e"), of("sub"), of("sup")),
        "limLow" => format!("{}_{{{}}}", of("e"), of("lim")),
        "limUpp" => format!("{}^{{{}}}", of("e"), of("lim")),
        "nary" => {
            let mut out = match setting(n, "naryPr", "chr").unwrap_or("∫") {
                "∑" => "\\sum".to_owned(),
                "∫" => "\\int".to_owned(),
                "∏" => "\\prod".to_owned(),
                other => other.to_owned(),
            };
            for (sign, name) in [('_', "sub"), ('^', "sup")] {
                let limit = of(name);
                if !limit.is_empty() {
                    out += &format!("{sign}{{{limit}}}");
                }
            }
            out + " " + &of("e")
        }
        "d" => {
            let all: Vec<String> = parts(n, "e").map(inside).collect();
            let sign = |name, usual| setting(n, "dPr", name).unwrap_or(usual);
            let (open, close) = (sign("begChr", "("), sign("endChr", ")"));
            format!("{open}{}{close}", all.join(sign("sepChr", "|")))
        }
        "func" => format!("{} {}", of("fName"), of("e")),
        "m" | "eqArr" => {
            let rows: Vec<String> = if n.tag_name().name() == "m" {
                let row = |r| parts(r, "e").map(inside).collect::<Vec<_>>().join(" & ");
                parts(n, "mr").map(row).collect()
            } else {
                parts(n, "e").map(inside).collect()
            };
            format!("\\begin{{matrix}}{}\\end{{matrix}}", rows.join(" \\\\ "))
        }
        // How something looks, not what it says.
        name if name.ends_with("Pr") => String::new(),
        _ => inside(n),
    }
}

/// The same for the middle of a line, where the app has no room for a real equation.
pub(super) fn letters(n: Node, style: CharStyle, out: &mut Vec<(char, CharStyle)>) {
    let all = |n: Node, style, out: &mut Vec<_>| {
        for c in n.children().filter(Node::is_element) {
            letters(c, style, out);
        }
    };
    let of = |name: &str, extra: u8, out: &mut Vec<_>| {
        let mut style = style;
        style.flags |= extra;
        if let Some(c) = w(n, name) {
            all(c, style, out);
        }
    };
    let put = |s: &str, out: &mut Vec<_>| out.extend(s.chars().map(|c| (c, style)));
    let wrapped = |name: &str, out: &mut Vec<(char, CharStyle)>| {
        let from = out.len();
        of(name, 0, out);
        if out.len() > from + 1 {
            out.insert(from, ('(', style));
            out.push((')', style));
        }
    };
    match n.tag_name().name() {
        "t" => put(n.text().unwrap_or_default(), out),
        "f" => {
            wrapped("num", out);
            put("/", out);
            wrapped("den", out);
        }
        "rad" => {
            of("deg", SUPER, out);
            put("√", out);
            wrapped("e", out);
        }
        "nary" => {
            put(setting(n, "naryPr", "chr").unwrap_or("∫"), out);
            of("sub", SUB, out);
            of("sup", SUPER, out);
            put(" ", out);
            of("e", 0, out);
        }
        "d" => {
            let sign = |name, usual| setting(n, "dPr", name).unwrap_or(usual);
            put(sign("begChr", "("), out);
            for (i, e) in parts(n, "e").enumerate() {
                if i > 0 {
                    put(sign("sepChr", "|"), out);
                }
                all(e, style, out);
            }
            put(sign("endChr", ")"), out);
        }
        "func" => {
            of("fName", 0, out);
            put(" ", out);
            of("e", 0, out);
        }
        "mr" => {
            for e in parts(n, "e") {
                all(e, style, out);
                put(" ", out);
            }
            put("; ", out);
        }
        "sSup" | "sSub" | "sSubSup" | "limLow" | "limUpp" => {
            of("e", 0, out);
            of("sub", SUB, out);
            of("sup", SUPER, out);
            of("lim", SUB, out);
        }
        name if name.ends_with("Pr") => {}
        _ => all(n, style, out),
    }
}
