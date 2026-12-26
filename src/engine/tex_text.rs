//! Short formulas in a line of text, written with the letters and signs a font has: `r_\theta` as
//! rθ, `\lambda^{-4}` as λ⁻⁴. Large formulas are drawn by `latex_svg`.

use super::latex_svg::command_symbol;

fn superscript(c: char) -> Option<char> {
    Some(match c {
        '0' => '⁰',
        '1' => '¹',
        '2' => '²',
        '3' => '³',
        '4'..='9' => char::from_u32('⁴' as u32 + (c as u32 - '4' as u32))?,
        '+' => '⁺',
        '-' | '−' => '⁻',
        '=' => '⁼',
        '(' => '⁽',
        ')' => '⁾',
        'n' => 'ⁿ',
        'i' => 'ⁱ',
        'T' => 'ᵀ',
        'a' => 'ᵃ',
        'b' => 'ᵇ',
        'k' => 'ᵏ',
        'm' => 'ᵐ',
        't' => 'ᵗ',
        'x' => 'ˣ',
        '\'' | '′' => '′',
        _ => return None,
    })
}

fn subscript(c: char) -> Option<char> {
    Some(match c {
        '0'..='9' => char::from_u32('₀' as u32 + (c as u32 - '0' as u32))?,
        '+' => '₊',
        '-' | '−' => '₋',
        '=' => '₌',
        '(' => '₍',
        ')' => '₎',
        'a' => 'ₐ',
        'e' => 'ₑ',
        'i' => 'ᵢ',
        'j' => 'ⱼ',
        'k' => 'ₖ',
        'm' => 'ₘ',
        'n' => 'ₙ',
        't' => 'ₜ',
        'x' => 'ₓ',
        _ => return None,
    })
}

/// The next group: `{…}`, a command or one character.
fn argument(s: &str) -> (&str, &str) {
    let s = s.trim_start();
    if let Some(inside) = s.strip_prefix('{') {
        let mut depth = 0;
        for (i, c) in s.char_indices() {
            match c {
                '{' => depth += 1,
                '}' => depth -= 1,
                _ => {}
            }
            if depth == 0 {
                return (&s[1..i], &s[i + 1..]);
            }
        }
        return (inside, "");
    }
    if s.starts_with('\\') {
        let (_, mut rest) = command(s);
        // `x_\text{max}`: what the command works on belongs to it.
        while rest.starts_with('{') {
            rest = argument(rest).1;
        }
        return s.split_at(s.len() - rest.len());
    }
    s.split_at(s.chars().next().map_or(0, char::len_utf8))
}

/// `\name` without what follows.
fn command(s: &str) -> (&str, &str) {
    let r = &s[1..];
    let n = r.bytes().take_while(u8::is_ascii_alphabetic).count();
    s.split_at(1 + n.max(r.chars().next().map_or(0, char::len_utf8)))
}

fn script(out: &mut String, text: &str, sign: char, map: fn(char) -> Option<char>) {
    let text: String = text.chars().filter(|c| !c.is_whitespace()).collect();
    match text.chars().map(map).collect::<Option<String>>() {
        Some(small) => out.push_str(&small),
        // A lone letter needs no brackets to be clear.
        None if text.chars().count() == 1 => {
            out.push(sign);
            out.push_str(&text);
        }
        None => out.push_str(&format!("{sign}({text})")),
    }
}

fn write(tex: &str, out: &mut String, depth: usize) {
    if depth > 12 {
        out.push_str(tex);
        return;
    }
    let inner = |s: &str| {
        let mut o = String::new();
        write(s, &mut o, depth + 1);
        o.trim().to_owned()
    };
    // What stands above or below a line needs brackets once it is more than one thing.
    let part = |s: &str| {
        let o = inner(s);
        if o.chars().all(|c| c.is_alphanumeric() || c == '.') {
            o
        } else {
            format!("({o})")
        }
    };
    let mut rest = tex;
    while let Some(c) = rest.chars().next() {
        match c {
            '\\' => {
                let (cmd, after) = command(rest);
                let name = &cmd[1..];
                rest = after;
                match name {
                    "frac" | "dfrac" | "tfrac" => {
                        let (a, r) = argument(rest);
                        let (b, r) = argument(r);
                        out.push_str(&format!("{}/{}", part(a), part(b)));
                        rest = r;
                    }
                    "sqrt" => {
                        let (a, r) = argument(rest);
                        out.push_str(&format!("√{}", part(a)));
                        rest = r;
                    }
                    "text" | "mathrm" | "operatorname" | "textbf" | "textit" | "mathbf"
                    | "boldsymbol" | "mathit" | "mathsf" | "mathtt" | "mathcal" | "mathbb"
                    | "mathfrak" | "bm" => {
                        let (a, r) = argument(rest);
                        out.push_str(&match (name, a) {
                            ("mathbb", "R") => "ℝ".to_owned(),
                            ("mathbb", "N") => "ℕ".to_owned(),
                            ("mathbb", "Z") => "ℤ".to_owned(),
                            ("mathbb", "Q") => "ℚ".to_owned(),
                            ("mathbb", "C") => "ℂ".to_owned(),
                            ("text", _) => a.to_owned(),
                            _ => inner(a),
                        });
                        rest = r;
                    }
                    "hat" | "bar" | "tilde" | "vec" | "dot" | "ddot" | "overline" => {
                        let (a, r) = argument(rest);
                        out.push_str(&inner(a));
                        out.push(match name {
                            "hat" => '\u{302}',
                            "tilde" => '\u{303}',
                            "vec" => '\u{20d7}',
                            "dot" => '\u{307}',
                            "ddot" => '\u{308}',
                            _ => '\u{304}',
                        });
                        rest = r;
                    }
                    "left" | "right" | "big" | "Big" | "bigl" | "bigr" | "Bigl" | "Bigr"
                    | "displaystyle" | "limits" | "!" => {}
                    "," | ";" | ":" | " " | "quad" | "qquad" | "\\" => out.push(' '),
                    "{" | "}" | "$" | "_" | "&" | "#" | "%" => out.push_str(name),
                    "|" => out.push('‖'),
                    _ => match command_symbol(name) {
                        Some((s, _)) => out.push(s),
                        // `\sin`, `\log` and whatever is unknown read well as words.
                        None => out.push_str(name),
                    },
                }
            }
            '^' | '_' => {
                let (a, r) = argument(&rest[1..]);
                let map = if c == '^' { superscript } else { subscript };
                script(out, &inner(a), c, map);
                rest = r;
            }
            '{' => {
                let (a, r) = argument(rest);
                write(a, out, depth + 1);
                rest = r;
            }
            '}' => rest = &rest[1..],
            '-' => {
                out.push('−');
                rest = &rest[1..];
            }
            _ => {
                if !(c.is_whitespace() && out.ends_with(' ')) {
                    out.push(c);
                }
                rest = &rest[c.len_utf8()..];
            }
        }
    }
}

/// The formula in letters and signs.
pub fn plain(tex: &str) -> String {
    let mut out = String::with_capacity(tex.len());
    write(tex, &mut out, 0);
    out.trim().to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formulas_read_like_text() {
        for (tex, want) in [
            ("r_\\theta", "r_θ"),
            ("\\lambda^{-4}", "λ⁻⁴"),
            ("x_1^2 + y_{12}", "x₁² + y₁₂"),
            ("\\frac{a+b}{2}", "(a+b)/2"),
            ("\\sqrt{x}", "√x"),
            ("n_1 \\sin(\\theta_1) = 0", "n₁ sin(θ₁) = 0"),
            (
                "r = r_\\theta - \\lambda r_\\text{KL}",
                "r = r_θ − λ r_(KL)",
            ),
            ("x \\in \\mathbb{R}^n", "x ∈ ℝⁿ"),
            ("\\{a, b\\", "{a, b"),
            ("\\frac{1", "1/"),
        ] {
            assert_eq!(plain(tex), want, "{tex}");
        }
        plain(&"{".repeat(5000));
        plain(&"\\sqrt".repeat(5000));
    }
}
