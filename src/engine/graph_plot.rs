//! Interactive 2D Function Grapher & Analyzer for NoteTypeSys Canvas.

use serde::{Deserialize, Serialize};

use crate::engine::cas::{Expr, parse_expr};
use crate::model::ink::{RgbaColor, ShapeKind, VectorShape};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GraphFunction {
    pub expression: String,
    pub color: RgbaColor,
    pub visible: bool,
    pub show_derivative: bool,
    pub show_tangent_at: Option<f64>,
    pub shade_integral: Option<(f64, f64)>,
}

impl GraphFunction {
    pub fn new(expression: impl Into<String>, color: RgbaColor) -> Self {
        Self {
            expression: expression.into(),
            color,
            visible: true,
            show_derivative: false,
            show_tangent_at: None,
            shade_integral: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GraphSpec {
    pub x_min: f64,
    pub x_max: f64,
    pub y_min: f64,
    pub y_max: f64,
    pub functions: Vec<GraphFunction>,
    pub params: Vec<(String, f64)>,
}

impl Default for GraphSpec {
    fn default() -> Self {
        Self {
            x_min: -10.0,
            x_max: 10.0,
            y_min: -6.0,
            y_max: 6.0,
            functions: vec![GraphFunction::new(
                "a*sin(x) + b",
                RgbaColor::rgb(0, 122, 255),
            )],
            params: vec![("a".to_owned(), 1.0), ("b".to_owned(), 0.0)],
        }
    }
}

#[derive(Debug, Clone)]
pub struct SampledCurve {
    pub segments: Vec<Vec<(f64, f64)>>,
    pub roots: Vec<f64>,
    pub integral_area: Option<f64>,
    pub derivative_latex: String,
}

pub fn normalize_graph_expr(raw: &str) -> &str {
    let t = raw.trim();
    if let Some((_, rhs)) = t.split_once('=') {
        rhs.trim()
    } else {
        t
    }
}

#[allow(clippy::too_many_arguments)]
pub fn sample_function(
    expr_str: &str,
    x_min: f64,
    x_max: f64,
    y_min: f64,
    y_max: f64,
    samples: usize,
    params: &[(String, f64)],
    integral_bounds: Option<(f64, f64)>,
) -> Result<SampledCurve, String> {
    let expr = parse_expr(normalize_graph_expr(expr_str))?;
    let n = samples.clamp(48, 2048);
    let dx = (x_max - x_min).max(1e-6) / n as f64;
    let y_span = (y_max - y_min).abs().max(1.0);
    let jump_limit = y_span * 1.75;

    let mut segments: Vec<Vec<(f64, f64)>> = Vec::new();
    let mut cur: Vec<(f64, f64)> = Vec::new();
    let mut roots: Vec<f64> = Vec::new();
    let mut extrema: Vec<(f64, f64)> = Vec::new();

    let mut prev: Option<(f64, f64)> = None;
    let mut prev2: Option<(f64, f64)> = None;

    for i in 0..=n {
        let x = x_min + i as f64 * dx;
        let y = expr.eval_with("x", x, params);
        if !y.is_finite() || y < y_min - y_span * 4.0 || y > y_max + y_span * 4.0 {
            if cur.len() >= 2 {
                segments.push(std::mem::take(&mut cur));
            } else {
                cur.clear();
            }
            prev2 = None;
            prev = None;
            continue;
        }
        if let Some((px, py)) = prev {
            if (y - py).abs() > jump_limit {
                if cur.len() >= 2 {
                    segments.push(std::mem::take(&mut cur));
                } else {
                    cur.clear();
                }
            } else if py * y <= 0.0 && (py.abs() > 1e-12 || y.abs() > 1e-12) {
                let r = bisect_root(&expr, px, x, params);
                if roots.last().is_none_or(|&last| (last - r).abs() > dx * 1.5) {
                    roots.push(r);
                }
            }
        }
        if let (Some((_, y0)), Some((x1, y1))) = (prev2, prev) {
            let is_max = y1 > y0 && y1 > y;
            let is_min = y1 < y0 && y1 < y;
            if (is_max || is_min) && y1 >= y_min && y1 <= y_max {
                extrema.push((x1, y1));
            }
        }
        cur.push((x, y));
        prev2 = prev;
        prev = Some((x, y));
    }
    if cur.len() >= 2 {
        segments.push(cur);
    }

    let integral_area = integral_bounds.map(|(a, b)| simpson_integral(&expr, a, b, 128, params));
    let derivative_latex = expr.diff("x").to_latex();

    Ok(SampledCurve {
        segments,
        roots,
        integral_area,
        derivative_latex,
    })
}

fn bisect_root(expr: &Expr, mut a: f64, mut b: f64, params: &[(String, f64)]) -> f64 {
    let mut fa = expr.eval_with("x", a, params);
    for _ in 0..24 {
        let m = 0.5 * (a + b);
        let fm = expr.eval_with("x", m, params);
        if !fm.is_finite() || fm.abs() < 1e-10 {
            return m;
        }
        if fa * fm <= 0.0 {
            b = m;
        } else {
            a = m;
            fa = fm;
        }
    }
    0.5 * (a + b)
}

pub fn simpson_integral(
    expr: &Expr,
    a: f64,
    b: f64,
    steps: usize,
    params: &[(String, f64)],
) -> f64 {
    let n = (steps.max(2) / 2) * 2;
    let h = (b - a) / n as f64;
    let mut sum = expr.eval_with("x", a, params) + expr.eval_with("x", b, params);
    for i in 1..n {
        let x = a + i as f64 * h;
        let y = expr.eval_with("x", x, params);
        if y.is_finite() {
            sum += if i % 2 == 1 { 4.0 * y } else { 2.0 * y };
        }
    }
    sum * h / 3.0
}

pub fn bake_graph_to_shapes(
    spec: &GraphSpec,
    origin_mm: (f32, f32),
    size_mm: (f32, f32),
) -> Vec<VectorShape> {
    let mut out = Vec::new();
    let (ox, oy) = origin_mm;
    let (w, h) = (size_mm.0.max(20.0), size_mm.1.max(20.0));
    let x_span = (spec.x_max - spec.x_min).max(1e-6);
    let y_span = (spec.y_max - spec.y_min).max(1e-6);

    let map_pt = |x: f64, y: f64| -> (f32, f32) {
        let u = ((x - spec.x_min) / x_span) as f32;
        let v = ((spec.y_max - y) / y_span) as f32;
        (ox + u * w, oy + v * h)
    };

    out.push(VectorShape::simple(
        ShapeKind::Rectangle,
        vec![(ox, oy), (ox + w, oy + h)],
        RgbaColor::new(120, 126, 138, 160),
        Some(RgbaColor::new(255, 255, 255, 235)),
        0.35,
    ));

    let axis_col = RgbaColor::rgb(45, 50, 60);
    if spec.y_min <= 0.0 && spec.y_max >= 0.0 {
        let (_, y0) = map_pt(spec.x_min, 0.0);
        out.push(VectorShape::simple(
            ShapeKind::Arrow,
            vec![(ox, y0), (ox + w, y0)],
            axis_col,
            None,
            0.45,
        ));
    }
    if spec.x_min <= 0.0 && spec.x_max >= 0.0 {
        let (x0, _) = map_pt(0.0, spec.y_min);
        out.push(VectorShape::simple(
            ShapeKind::Arrow,
            vec![(x0, oy + h), (x0, oy)],
            axis_col,
            None,
            0.45,
        ));
    }

    for func in &spec.functions {
        if !func.visible || func.expression.trim().is_empty() {
            continue;
        }
        if let Ok(sampled) = sample_function(
            &func.expression,
            spec.x_min,
            spec.x_max,
            spec.y_min,
            spec.y_max,
            240,
            &spec.params,
            func.shade_integral,
        ) {
            for seg in sampled.segments {
                let pts: Vec<(f32, f32)> = seg
                    .into_iter()
                    .filter(|&(_, y)| y >= spec.y_min && y <= spec.y_max)
                    .map(|(x, y)| map_pt(x, y))
                    .collect();
                if pts.len() >= 2 {
                    out.push(VectorShape::simple(
                        ShapeKind::Polyline,
                        pts,
                        func.color,
                        None,
                        0.6,
                    ));
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn graph_sampler_finds_roots_and_bakes_vector_shapes() {
        let res = sample_function(
            "y = x^2 - 4",
            -5.0,
            5.0,
            -6.0,
            6.0,
            200,
            &[],
            Some((0.0, 2.0)),
        )
        .unwrap();
        assert_eq!(res.roots.len(), 2);
        assert!((res.roots[0] + 2.0).abs() < 1e-3);
        assert!((res.roots[1] - 2.0).abs() < 1e-3);
        assert!((res.integral_area.unwrap() + 16.0 / 3.0).abs() < 1e-3);
        let shapes = bake_graph_to_shapes(&GraphSpec::default(), (10.0, 10.0), (120.0, 80.0));
        assert!(shapes.len() >= 4);
    }
}
