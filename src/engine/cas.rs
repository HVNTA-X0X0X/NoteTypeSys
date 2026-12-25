//! Pure-Rust Symbolic Computer Algebra System (CAS) for NoteTypeSys.
//!
//! Zero external runtimes (no Python/SymPy bloat): provides AST parsing, algebraic
//! simplification, exact symbolic differentiation (sum/product/quotient/chain rules),
//! symbolic polynomial & elementary integration, linear/quadratic symbolic equation solving,
//! numeric evaluation, and canonical LaTeX formatting.

use std::fmt::Write as _;

#[derive(Debug, Clone, PartialEq)]
pub enum Expr {
    Num(f64),
    Var(String),
    Neg(Box<Expr>),
    Add(Box<Expr>, Box<Expr>),
    Sub(Box<Expr>, Box<Expr>),
    Mul(Box<Expr>, Box<Expr>),
    Div(Box<Expr>, Box<Expr>),
    Pow(Box<Expr>, Box<Expr>),
    Func(String, Box<Expr>),
}

impl Expr {
    pub fn num(v: f64) -> Self {
        Self::Num(if v == -0.0 { 0.0 } else { v })
    }
    pub fn var(name: impl Into<String>) -> Self {
        Self::Var(name.into())
    }
    #[allow(clippy::should_implement_trait)]
    pub fn add(a: Self, b: Self) -> Self {
        Self::Add(Box::new(a), Box::new(b))
    }
    #[allow(clippy::should_implement_trait)]
    pub fn sub(a: Self, b: Self) -> Self {
        Self::Sub(Box::new(a), Box::new(b))
    }
    #[allow(clippy::should_implement_trait)]
    pub fn mul(a: Self, b: Self) -> Self {
        Self::Mul(Box::new(a), Box::new(b))
    }
    #[allow(clippy::should_implement_trait)]
    pub fn div(a: Self, b: Self) -> Self {
        Self::Div(Box::new(a), Box::new(b))
    }
    pub fn pow(a: Self, b: Self) -> Self {
        Self::Pow(Box::new(a), Box::new(b))
    }
    pub fn func(name: impl Into<String>, arg: Self) -> Self {
        Self::Func(name.into(), Box::new(arg))
    }

    pub fn depends_on(&self, v: &str) -> bool {
        match self {
            Self::Num(_) => false,
            Self::Var(name) => name == v,
            Self::Neg(a) | Self::Func(_, a) => a.depends_on(v),
            Self::Add(a, b)
            | Self::Sub(a, b)
            | Self::Mul(a, b)
            | Self::Div(a, b)
            | Self::Pow(a, b) => a.depends_on(v) || b.depends_on(v),
        }
    }

    pub fn eval_with(&self, var: &str, x: f64, params: &[(String, f64)]) -> f64 {
        match self {
            Self::Num(n) => *n,
            Self::Var(name) => {
                if name == var {
                    x
                } else if name.eq_ignore_ascii_case("pi") || name == "π" {
                    std::f64::consts::PI
                } else if name == "e" {
                    std::f64::consts::E
                } else {
                    params
                        .iter()
                        .find(|(k, _)| k == name)
                        .map_or(f64::NAN, |(_, v)| *v)
                }
            }
            Self::Neg(a) => -a.eval_with(var, x, params),
            Self::Add(a, b) => a.eval_with(var, x, params) + b.eval_with(var, x, params),
            Self::Sub(a, b) => a.eval_with(var, x, params) - b.eval_with(var, x, params),
            Self::Mul(a, b) => a.eval_with(var, x, params) * b.eval_with(var, x, params),
            Self::Div(a, b) => a.eval_with(var, x, params) / b.eval_with(var, x, params),
            Self::Pow(a, b) => a
                .eval_with(var, x, params)
                .powf(b.eval_with(var, x, params)),
            Self::Func(f, a) => {
                let v = a.eval_with(var, x, params);
                match f.as_str() {
                    "sin" => v.sin(),
                    "cos" => v.cos(),
                    "tan" => v.tan(),
                    "asin" | "arcsin" => v.asin(),
                    "acos" | "arccos" => v.acos(),
                    "atan" | "arctan" => v.atan(),
                    "sinh" => v.sinh(),
                    "cosh" => v.cosh(),
                    "tanh" => v.tanh(),
                    "exp" => v.exp(),
                    "ln" => v.ln(),
                    "log" | "log10" => v.log10(),
                    "log2" => v.log2(),
                    "sqrt" => v.sqrt(),
                    "abs" => v.abs(),
                    "floor" => v.floor(),
                    "ceil" => v.ceil(),
                    _ => f64::NAN,
                }
            }
        }
    }

    pub fn eval(&self, var: &str, x: f64) -> f64 {
        self.eval_with(var, x, &[])
    }

    pub fn simplify(&self) -> Self {
        let mut cur = self.simplify_once();
        for _ in 0..4 {
            let next = cur.simplify_once();
            if next == cur {
                break;
            }
            cur = next;
        }
        cur
    }

    fn simplify_once(&self) -> Self {
        match self {
            Self::Num(n) => Self::num(*n),
            Self::Var(v) => Self::Var(v.clone()),
            Self::Neg(a) => match a.simplify_once() {
                Self::Num(n) => Self::num(-n),
                Self::Neg(inner) => *inner,
                other => Self::Neg(Box::new(other)),
            },
            Self::Add(a, b) => {
                let (la, lb) = (a.simplify_once(), b.simplify_once());
                match (la, lb) {
                    (Self::Num(x), Self::Num(y)) => Self::num(x + y),
                    (Self::Num(0.0), r) => r,
                    (l, Self::Num(0.0)) => l,
                    (l, Self::Neg(r)) => Self::sub(l, *r).simplify_once(),
                    (l, r) if l == r => Self::mul(Self::num(2.0), l).simplify_once(),
                    (Self::Mul(c1, e1), Self::Mul(c2, e2)) if e1 == e2 => {
                        if let (Self::Num(n1), Self::Num(n2)) = (c1.as_ref(), c2.as_ref()) {
                            Self::mul(Self::num(n1 + n2), *e1).simplify_once()
                        } else {
                            Self::add(Self::Mul(c1, e1), Self::Mul(c2, e2))
                        }
                    }
                    (l, r) => Self::add(l, r),
                }
            }
            Self::Sub(a, b) => {
                let (la, lb) = (a.simplify_once(), b.simplify_once());
                match (la, lb) {
                    (Self::Num(x), Self::Num(y)) => Self::num(x - y),
                    (l, Self::Num(0.0)) => l,
                    (Self::Num(0.0), r) => Self::Neg(Box::new(r)).simplify_once(),
                    (l, Self::Neg(r)) => Self::add(l, *r).simplify_once(),
                    (l, r) if l == r => Self::num(0.0),
                    (l, r) => Self::sub(l, r),
                }
            }
            Self::Mul(a, b) => {
                let (la, lb) = (a.simplify_once(), b.simplify_once());
                match (la, lb) {
                    (Self::Num(x), Self::Num(y)) => Self::num(x * y),
                    (Self::Num(0.0), _) | (_, Self::Num(0.0)) => Self::num(0.0),
                    (Self::Num(1.0), r) => r,
                    (l, Self::Num(1.0)) => l,
                    (Self::Num(-1.0), r) | (r, Self::Num(-1.0)) => {
                        Self::Neg(Box::new(r)).simplify_once()
                    }
                    (l, Self::Num(n)) => Self::mul(Self::num(n), l).simplify_once(),
                    (Self::Num(n1), Self::Mul(c2, e)) if matches!(c2.as_ref(), Self::Num(_)) => {
                        if let Self::Num(n2) = *c2 {
                            Self::mul(Self::num(n1 * n2), *e).simplify_once()
                        } else {
                            Self::mul(Self::num(n1), Self::Mul(c2, e))
                        }
                    }
                    (l, r) if l == r => Self::pow(l, Self::num(2.0)),
                    (Self::Pow(b1, e1), Self::Pow(b2, e2)) if b1 == b2 => {
                        Self::pow(*b1, Self::add(*e1, *e2).simplify_once())
                    }
                    (l, r) => Self::mul(l, r),
                }
            }
            Self::Div(a, b) => {
                let (la, lb) = (a.simplify_once(), b.simplify_once());
                match (la, lb) {
                    (Self::Num(x), Self::Num(y)) if y.abs() > 1e-15 => {
                        let q = x / y;
                        if (q - q.round()).abs() < 1e-12 {
                            Self::num(q.round())
                        } else {
                            Self::div(Self::num(x), Self::num(y))
                        }
                    }
                    (Self::Num(0.0), _) => Self::num(0.0),
                    (l, Self::Num(1.0)) => l,
                    (l, r) if l == r => Self::num(1.0),
                    (l, r) => Self::div(l, r),
                }
            }
            Self::Pow(a, b) => {
                let (la, lb) = (a.simplify_once(), b.simplify_once());
                match (la, lb) {
                    (_, Self::Num(0.0)) => Self::num(1.0),
                    (l, Self::Num(1.0)) => l,
                    (Self::Num(0.0), _) => Self::num(0.0),
                    (Self::Num(1.0), _) => Self::num(1.0),
                    (Self::Num(x), Self::Num(y)) => Self::num(x.powf(y)),
                    (Self::Pow(base, e1), e2) => {
                        Self::pow(*base, Self::mul(*e1, e2).simplify_once())
                    }
                    (l, r) => Self::pow(l, r),
                }
            }
            Self::Func(name, arg) => {
                let inner = arg.simplify_once();
                if let Self::Num(v) = inner {
                    let evaluated = Self::Func(name.clone(), Box::new(Self::num(v))).eval("x", 0.0);
                    if evaluated.is_finite() && (evaluated - evaluated.round()).abs() < 1e-12 {
                        return Self::num(evaluated.round());
                    }
                }
                Self::Func(name.clone(), Box::new(inner))
            }
        }
    }

    pub fn diff(&self, var: &str) -> Self {
        let raw = match self {
            Self::Num(_) => Self::num(0.0),
            Self::Var(name) => Self::num(if name == var { 1.0 } else { 0.0 }),
            Self::Neg(a) => Self::Neg(Box::new(a.diff(var))),
            Self::Add(a, b) => Self::add(a.diff(var), b.diff(var)),
            Self::Sub(a, b) => Self::sub(a.diff(var), b.diff(var)),
            Self::Mul(a, b) => Self::add(
                Self::mul(a.diff(var), (**b).clone()),
                Self::mul((**a).clone(), b.diff(var)),
            ),
            Self::Div(a, b) => Self::div(
                Self::sub(
                    Self::mul(a.diff(var), (**b).clone()),
                    Self::mul((**a).clone(), b.diff(var)),
                ),
                Self::pow((**b).clone(), Self::num(2.0)),
            ),
            Self::Pow(base, exp) => {
                let b_dep = base.depends_on(var);
                let e_dep = exp.depends_on(var);
                match (b_dep, e_dep) {
                    (false, false) => Self::num(0.0),
                    (true, false) => Self::mul(
                        Self::mul(
                            (**exp).clone(),
                            Self::pow((**base).clone(), Self::sub((**exp).clone(), Self::num(1.0))),
                        ),
                        base.diff(var),
                    ),
                    (false, true) => Self::mul(
                        Self::mul(self.clone(), Self::func("ln", (**base).clone())),
                        exp.diff(var),
                    ),
                    (true, true) => {
                        let term1 = Self::mul(exp.diff(var), Self::func("ln", (**base).clone()));
                        let term2 =
                            Self::mul((**exp).clone(), Self::div(base.diff(var), (**base).clone()));
                        Self::mul(self.clone(), Self::add(term1, term2))
                    }
                }
            }
            Self::Func(name, arg) => {
                let u = (**arg).clone();
                let du = u.diff(var);
                let outer = match name.as_str() {
                    "sin" => Self::func("cos", u),
                    "cos" => Self::Neg(Box::new(Self::func("sin", u))),
                    "tan" => Self::div(
                        Self::num(1.0),
                        Self::pow(Self::func("cos", u), Self::num(2.0)),
                    ),
                    "exp" => Self::func("exp", u),
                    "ln" => Self::div(Self::num(1.0), u),
                    "sqrt" => Self::div(
                        Self::num(1.0),
                        Self::mul(Self::num(2.0), Self::func("sqrt", u)),
                    ),
                    "asin" | "arcsin" => Self::div(
                        Self::num(1.0),
                        Self::func(
                            "sqrt",
                            Self::sub(Self::num(1.0), Self::pow(u, Self::num(2.0))),
                        ),
                    ),
                    "acos" | "arccos" => Self::Neg(Box::new(Self::div(
                        Self::num(1.0),
                        Self::func(
                            "sqrt",
                            Self::sub(Self::num(1.0), Self::pow(u, Self::num(2.0))),
                        ),
                    ))),
                    "atan" | "arctan" => Self::div(
                        Self::num(1.0),
                        Self::add(Self::num(1.0), Self::pow(u, Self::num(2.0))),
                    ),
                    "sinh" => Self::func("cosh", u),
                    "cosh" => Self::func("sinh", u),
                    _ => return Self::num(0.0),
                };
                Self::mul(outer, du)
            }
        };
        raw.simplify()
    }

    pub fn integrate(&self, var: &str) -> Option<Self> {
        let s = self.simplify();
        if !s.depends_on(var) {
            return Some(Self::mul(s, Self::var(var)).simplify());
        }
        match &s {
            Self::Var(v) if v == var => Some(
                Self::div(Self::pow(Self::var(var), Self::num(2.0)), Self::num(2.0)).simplify(),
            ),
            Self::Neg(a) => Some(Self::Neg(Box::new(a.integrate(var)?)).simplify()),
            Self::Add(a, b) => Some(Self::add(a.integrate(var)?, b.integrate(var)?).simplify()),
            Self::Sub(a, b) => Some(Self::sub(a.integrate(var)?, b.integrate(var)?).simplify()),
            Self::Mul(a, b) if !a.depends_on(var) => {
                Some(Self::mul((**a).clone(), b.integrate(var)?).simplify())
            }
            Self::Mul(a, b) if !b.depends_on(var) => {
                Some(Self::mul((**b).clone(), a.integrate(var)?).simplify())
            }
            Self::Div(a, b) if !b.depends_on(var) => {
                Some(Self::div(a.integrate(var)?, (**b).clone()).simplify())
            }
            Self::Div(a, b)
                if !a.depends_on(var) && matches!(b.as_ref(), Self::Var(v) if v == var) =>
            {
                Some(
                    Self::mul(
                        (**a).clone(),
                        Self::func("ln", Self::func("abs", Self::var(var))),
                    )
                    .simplify(),
                )
            }
            Self::Pow(base, exp)
                if matches!(base.as_ref(), Self::Var(v) if v == var) && !exp.depends_on(var) =>
            {
                if let Self::Num(n) = exp.as_ref()
                    && (*n + 1.0).abs() < 1e-12
                {
                    return Some(Self::func("ln", Self::func("abs", Self::var(var))));
                }
                let next_p = Self::add((**exp).clone(), Self::num(1.0)).simplify();
                Some(Self::div(Self::pow(Self::var(var), next_p.clone()), next_p).simplify())
            }
            Self::Func(name, arg) if matches!(arg.as_ref(), Self::Var(v) if v == var) => {
                let x = Self::var(var);
                let res = match name.as_str() {
                    "sin" => Self::Neg(Box::new(Self::func("cos", x))),
                    "cos" => Self::func("sin", x),
                    "exp" => Self::func("exp", x),
                    "sqrt" => Self::mul(
                        Self::div(Self::num(2.0), Self::num(3.0)),
                        Self::pow(x, Self::div(Self::num(3.0), Self::num(2.0))),
                    ),
                    _ => return None,
                };
                Some(res.simplify())
            }
            _ => None,
        }
    }

    pub fn to_latex(&self) -> String {
        let mut out = String::new();
        self.write_latex(&mut out, 0);
        out
    }

    fn write_latex(&self, out: &mut String, parent_prec: u8) {
        match self {
            Self::Num(n) => {
                if (*n - n.round()).abs() < 1e-10 {
                    let _ = write!(out, "{}", n.round() as i64);
                } else {
                    let _ = write!(out, "{:.4}", n);
                    while out.ends_with('0') {
                        out.pop();
                    }
                    if out.ends_with('.') {
                        out.pop();
                    }
                }
            }
            Self::Var(v) => match v.as_str() {
                "pi" | "π" => out.push_str(r"\pi"),
                "theta" => out.push_str(r"\theta"),
                "alpha" => out.push_str(r"\alpha"),
                "beta" => out.push_str(r"\beta"),
                _ => out.push_str(v),
            },
            Self::Neg(a) => {
                if parent_prec > 2 {
                    out.push('(');
                }
                out.push('-');
                a.write_latex(out, 2);
                if parent_prec > 2 {
                    out.push(')');
                }
            }
            Self::Add(a, b) => {
                if parent_prec > 1 {
                    out.push('(');
                }
                a.write_latex(out, 1);
                out.push_str(" + ");
                b.write_latex(out, 1);
                if parent_prec > 1 {
                    out.push(')');
                }
            }
            Self::Sub(a, b) => {
                if parent_prec > 1 {
                    out.push('(');
                }
                a.write_latex(out, 1);
                out.push_str(" - ");
                b.write_latex(out, 2);
                if parent_prec > 1 {
                    out.push(')');
                }
            }
            Self::Mul(a, b) => {
                if parent_prec > 2 {
                    out.push('(');
                }
                let implicit = matches!(a.as_ref(), Self::Num(_))
                    && matches!(
                        b.as_ref(),
                        Self::Var(_) | Self::Func(_, _) | Self::Pow(_, _)
                    );
                a.write_latex(out, 2);
                if !implicit {
                    out.push_str(r" \cdot ");
                }
                b.write_latex(out, 2);
                if parent_prec > 2 {
                    out.push(')');
                }
            }
            Self::Div(a, b) => {
                out.push_str(r"\frac{");
                a.write_latex(out, 0);
                out.push_str("}{");
                b.write_latex(out, 0);
                out.push('}');
            }
            Self::Pow(a, b) => {
                let wrap_base = matches!(
                    a.as_ref(),
                    Self::Add(_, _)
                        | Self::Sub(_, _)
                        | Self::Mul(_, _)
                        | Self::Div(_, _)
                        | Self::Neg(_)
                );
                if wrap_base {
                    out.push('(');
                }
                a.write_latex(out, 3);
                if wrap_base {
                    out.push(')');
                }
                out.push_str("^{");
                b.write_latex(out, 0);
                out.push('}');
            }
            Self::Func(f, a) => {
                if f == "sqrt" {
                    out.push_str(r"\sqrt{");
                    a.write_latex(out, 0);
                    out.push('}');
                } else if f == "abs" {
                    out.push('|');
                    a.write_latex(out, 0);
                    out.push('|');
                } else {
                    let _ = write!(out, r"\{f}(");
                    a.write_latex(out, 0);
                    out.push(')');
                }
            }
        }
    }
}

fn poly_coeffs_deg2(e: &Expr, var: &str) -> Option<[f64; 3]> {
    let f = |x: f64| e.eval(var, x);
    let c0 = f(0.0);
    let f1 = f(1.0);
    let fm1 = f(-1.0);
    let f2 = f(2.0);
    if !(c0.is_finite() && f1.is_finite() && fm1.is_finite() && f2.is_finite()) {
        return None;
    }
    let c2 = 0.5 * (f1 + fm1) - c0;
    let c1 = 0.5 * (f1 - fm1);
    let check2 = c0 + c1 * 2.0 + c2 * 4.0;
    let check_half = c0 + c1 * 0.5 + c2 * 0.25;
    if (check2 - f2).abs() > 1e-6 || (check_half - f(0.5)).abs() > 1e-6 {
        return None;
    }
    Some([c0, c1, c2])
}

#[derive(Debug, Clone)]
pub struct CasResult {
    pub operation: String,
    pub latex: String,
    pub steps: Vec<String>,
}

pub fn solve_equation_symbolic(lhs: &Expr, rhs: &Expr, var: &str) -> Option<CasResult> {
    let diff = Expr::sub(lhs.clone(), rhs.clone()).simplify();
    if let Some([c, b, a]) = poly_coeffs_deg2(&diff, var) {
        if a.abs() < 1e-10 && b.abs() > 1e-10 {
            let root = -c / b;
            let val = Expr::num(root).to_latex();
            return Some(CasResult {
                operation: format!("Solve for {var}"),
                latex: format!("{var} = {val}"),
                steps: vec![
                    format!("Linear form: {}", diff.to_latex()),
                    format!("{var} = {val}"),
                ],
            });
        }
        if a.abs() >= 1e-10 {
            let disc = b * b - 4.0 * a * c;
            if disc >= -1e-10 {
                let sd = disc.max(0.0).sqrt();
                let r1 = (-b + sd) / (2.0 * a);
                let r2 = (-b - sd) / (2.0 * a);
                let latex = if (r1 - r2).abs() < 1e-9 {
                    format!("{var} = {}", Expr::num(r1).to_latex())
                } else {
                    format!(
                        "{var}_1 = {},\\quad {var}_2 = {}",
                        Expr::num(r1).to_latex(),
                        Expr::num(r2).to_latex()
                    )
                };
                return Some(CasResult {
                    operation: format!("Quadratic formula for {var}"),
                    latex,
                    steps: vec![
                        format!("Discriminant Δ = b² - 4ac = {:.4}", disc),
                        format!("Roots: x₁ = {:.4}, x₂ = {:.4}", r1, r2),
                    ],
                });
            }
            let re = -b / (2.0 * a);
            let im = (-disc).sqrt() / (2.0 * a).abs();
            return Some(CasResult {
                operation: format!("Complex roots for {var}"),
                latex: format!(
                    "{var} = {} \\pm {}i",
                    Expr::num(re).to_latex(),
                    Expr::num(im).to_latex()
                ),
                steps: vec![format!(
                    "Discriminant Δ = {:.4} < 0 (complex conjugate pair)",
                    disc
                )],
            });
        }
    }
    None
}

pub fn run_cas_command(input: &str) -> Result<CasResult, String> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Err("Empty CAS input".to_owned());
    }
    let low = trimmed.to_ascii_lowercase();
    if let Some(rest) = trimmed
        .strip_prefix("d/dx")
        .or_else(|| trimmed.strip_prefix(r"\frac{d}{dx}"))
    {
        let expr = parse_expr(rest.trim())?;
        let d = expr.diff("x");
        return Ok(CasResult {
            operation: "Derivative d/dx".to_owned(),
            latex: d.to_latex(),
            steps: vec![format!(
                r"\frac{{d}}{{dx}}\left({}\right) = {}",
                expr.to_latex(),
                d.to_latex()
            )],
        });
    }
    if low.starts_with("diff(") && trimmed.ends_with(')') {
        let inner = &trimmed[5..trimmed.len() - 1];
        let (e_str, var) = inner
            .rsplit_once(',')
            .map_or((inner, "x"), |(a, b)| (a, b.trim()));
        let expr = parse_expr(e_str)?;
        let d = expr.diff(var);
        return Ok(CasResult {
            operation: format!("Derivative d/d{var}"),
            latex: d.to_latex(),
            steps: vec![format!("d/d{var}({}) = {}", expr.to_latex(), d.to_latex())],
        });
    }
    if low.starts_with("integrate(") && trimmed.ends_with(')') {
        let inner = &trimmed[10..trimmed.len() - 1];
        let (e_str, var) = inner
            .rsplit_once(',')
            .map_or((inner, "x"), |(a, b)| (a, b.trim()));
        let expr = parse_expr(e_str)?;
        let ant = expr
            .integrate(var)
            .ok_or_else(|| "No elementary closed-form antiderivative found".to_owned())?;
        return Ok(CasResult {
            operation: format!("Integral ∫ d{var}"),
            latex: format!("{} + C", ant.to_latex()),
            steps: vec![format!(
                r"\int {} \, d{var} = {} + C",
                expr.to_latex(),
                ant.to_latex()
            )],
        });
    }
    if let Some((lhs_s, rhs_s)) = trimmed.split_once('=') {
        let lhs = parse_expr(lhs_s)?;
        let rhs = parse_expr(rhs_s)?;
        if let Some(sol) = solve_equation_symbolic(&lhs, &rhs, "x") {
            return Ok(sol);
        }
    }
    let expr = parse_expr(trimmed)?;
    let simp = expr.simplify();
    Ok(CasResult {
        operation: "Simplify".to_owned(),
        latex: simp.to_latex(),
        steps: vec![format!("{} = {}", expr.to_latex(), simp.to_latex())],
    })
}

#[derive(Debug, Clone, PartialEq)]
enum Tok {
    Num(f64),
    Ident(String),
    Plus,
    Minus,
    Star,
    Slash,
    Caret,
    LParen,
    RParen,
}

fn tokenize(raw: &str) -> Result<Vec<Tok>, String> {
    let s = raw
        .replace(r"\cdot", "*")
        .replace(r"\times", "*")
        .replace('×', "*")
        .replace('−', "-")
        .replace('·', "*")
        .replace('π', "pi")
        .replace(r"\pi", "pi")
        .replace(r"\sin", "sin")
        .replace(r"\cos", "cos")
        .replace(r"\tan", "tan")
        .replace(r"\ln", "ln")
        .replace(r"\log", "log")
        .replace(r"\exp", "exp")
        .replace(r"\sqrt", "sqrt")
        .replace('{', "(")
        .replace('}', ")");

    let bytes = s.as_bytes();
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < bytes.len() {
        let b = bytes[i];
        if b.is_ascii_whitespace() {
            i += 1;
            continue;
        }
        if b.is_ascii_digit() || b == b'.' {
            let start = i;
            while i < bytes.len() && (bytes[i].is_ascii_digit() || bytes[i] == b'.') {
                i += 1;
            }
            let num: f64 = s[start..i]
                .parse()
                .map_err(|_| format!("Invalid number `{}`", &s[start..i]))?;
            out.push(Tok::Num(num));
            continue;
        }
        if b.is_ascii_alphabetic() || b == b'_' {
            let start = i;
            while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
            out.push(Tok::Ident(s[start..i].to_owned()));
            continue;
        }
        let tok = match b {
            b'+' => Tok::Plus,
            b'-' => Tok::Minus,
            b'*' => Tok::Star,
            b'/' => Tok::Slash,
            b'^' => Tok::Caret,
            b'(' => Tok::LParen,
            b')' => Tok::RParen,
            _ => return Err(format!("Unexpected character `{}`", b as char)),
        };
        out.push(tok);
        i += 1;
    }
    let mut with_mul = Vec::with_capacity(out.len() + 4);
    for tok in out {
        let needs_mul = with_mul.last().is_some_and(|prev| {
            matches!(prev, Tok::Num(_) | Tok::RParen) && matches!(tok, Tok::Ident(_) | Tok::LParen)
        });
        if needs_mul {
            with_mul.push(Tok::Star);
        }
        with_mul.push(tok);
    }
    Ok(with_mul)
}

struct Parser<'a> {
    toks: &'a [Tok],
    pos: usize,
}

impl<'a> Parser<'a> {
    fn peek(&self) -> Option<&Tok> {
        self.toks.get(self.pos)
    }
    fn next(&mut self) -> Option<Tok> {
        let t = self.toks.get(self.pos).cloned();
        if t.is_some() {
            self.pos += 1;
        }
        t
    }

    fn parse_add(&mut self) -> Result<Expr, String> {
        let mut lhs = self.parse_mul()?;
        while let Some(tok) = self.peek() {
            match tok {
                Tok::Plus => {
                    self.next();
                    lhs = Expr::add(lhs, self.parse_mul()?);
                }
                Tok::Minus => {
                    self.next();
                    lhs = Expr::sub(lhs, self.parse_mul()?);
                }
                _ => break,
            }
        }
        Ok(lhs)
    }

    fn parse_mul(&mut self) -> Result<Expr, String> {
        let mut lhs = self.parse_pow()?;
        while let Some(tok) = self.peek() {
            match tok {
                Tok::Star => {
                    self.next();
                    lhs = Expr::mul(lhs, self.parse_pow()?);
                }
                Tok::Slash => {
                    self.next();
                    lhs = Expr::div(lhs, self.parse_pow()?);
                }
                _ => break,
            }
        }
        Ok(lhs)
    }

    fn parse_pow(&mut self) -> Result<Expr, String> {
        let base = self.parse_unary()?;
        if matches!(self.peek(), Some(Tok::Caret)) {
            self.next();
            let exp = self.parse_pow()?;
            return Ok(Expr::pow(base, exp));
        }
        Ok(base)
    }

    fn parse_unary(&mut self) -> Result<Expr, String> {
        match self.peek() {
            Some(Tok::Minus) => {
                self.next();
                Ok(Expr::Neg(Box::new(self.parse_unary()?)))
            }
            Some(Tok::Plus) => {
                self.next();
                self.parse_unary()
            }
            _ => self.parse_primary(),
        }
    }

    fn parse_primary(&mut self) -> Result<Expr, String> {
        match self.next() {
            Some(Tok::Num(n)) => Ok(Expr::num(n)),
            Some(Tok::Ident(name)) => {
                if matches!(self.peek(), Some(Tok::LParen)) {
                    self.next();
                    let arg = self.parse_add()?;
                    if !matches!(self.next(), Some(Tok::RParen)) {
                        return Err(format!("Missing closing `)` for `{name}`"));
                    }
                    Ok(Expr::func(name, arg))
                } else {
                    Ok(Expr::var(name))
                }
            }
            Some(Tok::LParen) => {
                let inner = self.parse_add()?;
                if !matches!(self.next(), Some(Tok::RParen)) {
                    return Err("Missing closing `)`".to_owned());
                }
                Ok(inner)
            }
            other => Err(format!("Unexpected token: {other:?}")),
        }
    }
}

pub fn parse_expr(input: &str) -> Result<Expr, String> {
    let toks = tokenize(input)?;
    if toks.is_empty() {
        return Err("Empty expression".to_owned());
    }
    let mut p = Parser {
        toks: &toks,
        pos: 0,
    };
    let e = p.parse_add()?;
    if p.pos != toks.len() {
        return Err(format!("Trailing tokens at position {}", p.pos));
    }
    Ok(e)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn symbolic_diff_integrate_and_quadratic_solve() {
        let e = parse_expr("3x^2 + 2x + 1").unwrap();
        let d = e.diff("x");
        assert!((d.eval("x", 2.0) - 14.0).abs() < 1e-9);
        let ant = parse_expr("3x^2").unwrap().integrate("x").unwrap();
        assert!((ant.eval("x", 2.0) - 8.0).abs() < 1e-9);
        let sol = run_cas_command("x^2 - 5x + 6 = 0").unwrap();
        assert!(sol.latex.contains("3") && sol.latex.contains("2"));
    }
}
