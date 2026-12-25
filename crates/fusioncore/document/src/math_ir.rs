use serde::{Deserialize, Serialize};

use crate::ir::MathExpression;

/// Lightweight mathematical AST supporting LaTeX, MathML, and structural validation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "node", rename_all = "snake_case")]
pub enum MathNode {
    Row {
        children: Vec<MathNode>,
    },
    Fraction {
        num: Box<MathNode>,
        den: Box<MathNode>,
    },
    Sqrt {
        radicand: Box<MathNode>,
    },
    Sup {
        base: Box<MathNode>,
        exp: Box<MathNode>,
    },
    Sub {
        base: Box<MathNode>,
        sub: Box<MathNode>,
    },
    Symbol {
        value: String,
    },
    Number {
        value: String,
    },
    Operator {
        value: String,
    },
    Group {
        child: Box<MathNode>,
    },
}

/// Parse a subset of LaTeX into a `MathNode` AST and return `(ast, valid)`.
pub fn parse_latex_to_ast(raw: &str) -> (MathNode, bool) {
    let chars: Vec<char> = raw.trim().trim_matches('$').chars().collect();
    let mut pos = 0usize;
    let mut valid = true;
    let children = parse_sequence(&chars, &mut pos, false, &mut valid);
    if pos < chars.len() {
        valid = false;
    }
    (wrap_row(children), valid)
}

fn wrap_row(mut nodes: Vec<MathNode>) -> MathNode {
    if nodes.len() == 1 {
        nodes.remove(0)
    } else {
        MathNode::Row { children: nodes }
    }
}

fn skip_ws(chars: &[char], pos: &mut usize) {
    while *pos < chars.len() && chars[*pos].is_whitespace() {
        *pos += 1;
    }
}

fn parse_group_or_atom(chars: &[char], pos: &mut usize, valid: &mut bool) -> MathNode {
    skip_ws(chars, pos);
    if *pos >= chars.len() {
        *valid = false;
        return MathNode::Symbol {
            value: String::new(),
        };
    }
    match chars[*pos] {
        '{' => {
            *pos += 1;
            let inner = parse_sequence(chars, pos, true, valid);
            if *pos < chars.len() && chars[*pos] == '}' {
                *pos += 1;
            } else {
                *valid = false;
            }
            MathNode::Group {
                child: Box::new(wrap_row(inner)),
            }
        }
        '\\' => parse_command(chars, pos, valid),
        c if c.is_ascii_digit() || c == '.' => {
            let start = *pos;
            while *pos < chars.len() && (chars[*pos].is_ascii_digit() || chars[*pos] == '.') {
                *pos += 1;
            }
            MathNode::Number {
                value: chars[start..*pos].iter().collect(),
            }
        }
        c if "+-*/=<>(),[]".contains(c) => {
            *pos += 1;
            MathNode::Operator {
                value: c.to_string(),
            }
        }
        c => {
            *pos += 1;
            MathNode::Symbol {
                value: c.to_string(),
            }
        }
    }
}

fn parse_command(chars: &[char], pos: &mut usize, valid: &mut bool) -> MathNode {
    *pos += 1; // skip '\\'
    let start = *pos;
    while *pos < chars.len() && chars[*pos].is_ascii_alphabetic() {
        *pos += 1;
    }
    let cmd: String = chars[start..*pos].iter().collect();
    match cmd.as_str() {
        "frac" => {
            let num = parse_group_or_atom(chars, pos, valid);
            let den = parse_group_or_atom(chars, pos, valid);
            MathNode::Fraction {
                num: Box::new(num),
                den: Box::new(den),
            }
        }
        "sqrt" => {
            let rad = parse_group_or_atom(chars, pos, valid);
            MathNode::Sqrt {
                radicand: Box::new(rad),
            }
        }
        "alpha" => MathNode::Symbol { value: "α".into() },
        "beta" => MathNode::Symbol { value: "β".into() },
        "gamma" => MathNode::Symbol { value: "γ".into() },
        "delta" => MathNode::Symbol { value: "δ".into() },
        "partial" => MathNode::Operator {
            value: "∂".into()
        },
        "int" => MathNode::Operator {
            value: "∫".into()
        },
        "sum" => MathNode::Operator {
            value: "∑".into()
        },
        "cdot" => MathNode::Operator { value: "·".into() },
        "times" => MathNode::Operator { value: "×".into() },
        "pi" => MathNode::Symbol { value: "π".into() },
        "theta" => MathNode::Symbol { value: "θ".into() },
        "infty" => MathNode::Symbol {
            value: "∞".into()
        },
        "" => {
            if *pos < chars.len() {
                let c = chars[*pos];
                *pos += 1;
                MathNode::Symbol {
                    value: c.to_string(),
                }
            } else {
                MathNode::Symbol {
                    value: String::new(),
                }
            }
        }
        other => MathNode::Symbol {
            value: other.to_string(),
        },
    }
}

fn parse_sequence(
    chars: &[char],
    pos: &mut usize,
    stop_on_brace: bool,
    valid: &mut bool,
) -> Vec<MathNode> {
    let mut nodes = Vec::new();
    while *pos < chars.len() {
        skip_ws(chars, pos);
        if *pos >= chars.len() {
            break;
        }
        if chars[*pos] == '}' {
            if stop_on_brace {
                break;
            }
            *valid = false;
            *pos += 1;
            continue;
        }
        if chars[*pos] == '^' {
            *pos += 1;
            let exp = parse_group_or_atom(chars, pos, valid);
            let base = nodes.pop().unwrap_or(MathNode::Symbol {
                value: String::new(),
            });
            nodes.push(MathNode::Sup {
                base: Box::new(base),
                exp: Box::new(exp),
            });
            continue;
        }
        if chars[*pos] == '_' {
            *pos += 1;
            let sub = parse_group_or_atom(chars, pos, valid);
            let base = nodes.pop().unwrap_or(MathNode::Symbol {
                value: String::new(),
            });
            nodes.push(MathNode::Sub {
                base: Box::new(base),
                sub: Box::new(sub),
            });
            continue;
        }
        nodes.push(parse_group_or_atom(chars, pos, valid));
    }
    nodes
}

fn escape_xml(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn render_node_xml(node: &MathNode, out: &mut String) {
    match node {
        MathNode::Row { children } => {
            out.push_str("<mrow>");
            for c in children {
                render_node_xml(c, out);
            }
            out.push_str("</mrow>");
        }
        MathNode::Fraction { num, den } => {
            out.push_str("<mfrac>");
            render_node_xml(num, out);
            render_node_xml(den, out);
            out.push_str("</mfrac>");
        }
        MathNode::Sqrt { radicand } => {
            out.push_str("<msqrt>");
            render_node_xml(radicand, out);
            out.push_str("</msqrt>");
        }
        MathNode::Sup { base, exp } => {
            out.push_str("<msup>");
            render_node_xml(base, out);
            render_node_xml(exp, out);
            out.push_str("</msup>");
        }
        MathNode::Sub { base, sub } => {
            out.push_str("<msub>");
            render_node_xml(base, out);
            render_node_xml(sub, out);
            out.push_str("</msub>");
        }
        MathNode::Group { child } => {
            out.push_str("<mrow>");
            render_node_xml(child, out);
            out.push_str("</mrow>");
        }
        MathNode::Symbol { value } => {
            out.push_str("<mi>");
            out.push_str(&escape_xml(value));
            out.push_str("</mi>");
        }
        MathNode::Number { value } => {
            out.push_str("<mn>");
            out.push_str(&escape_xml(value));
            out.push_str("</mn>");
        }
        MathNode::Operator { value } => {
            out.push_str("<mo>");
            out.push_str(&escape_xml(value));
            out.push_str("</mo>");
        }
    }
}

/// Convert a `MathNode` AST into valid MathML XML.
pub fn ast_to_mathml(node: &MathNode) -> String {
    let mut out = String::from(r#"<math xmlns="http://www.w3.org/1998/Math/MathML">"#);
    render_node_xml(node, &mut out);
    out.push_str("</math>");
    out
}

/// Build a complete `MathExpression` (LaTeX + MathML + AST + structural validity).
pub fn build_math_expression(latex: &str) -> MathExpression {
    let cleaned = latex.trim().to_string();
    let (ast, valid) = parse_latex_to_ast(&cleaned);
    let mathml = ast_to_mathml(&ast);
    MathExpression {
        latex: cleaned,
        mathml,
        ast,
        valid,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_fraction_and_emits_mathml() {
        let expr = build_math_expression(r"\frac{a^2}{b+1}");
        assert!(expr.valid);
        assert!(expr.mathml.contains("<mfrac>"));
        assert!(expr.mathml.contains("<msup>"));
        assert!(expr.mathml.contains("<mn>2</mn>"));
    }

    #[test]
    fn detects_unbalanced_latex() {
        let expr = build_math_expression(r"\frac{a}{b");
        assert!(!expr.valid);
    }
}
