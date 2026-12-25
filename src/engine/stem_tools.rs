//! Pure-Rust STEM Utility Suite for NoteTypeSys:
//! - Chemical Formula Parser & IUPAC Molar Mass Calculator (`Ca(NO3)2 -> 164.088 g/mol`)
//! - Exact Stoichiometric Chemical Equation Balancer (`Fe + O2 -> Fe2O3` -> `4 Fe + 3 O2 -> 2 Fe2O3`)
//! - Physics & Engineering Unit Converter (SI / Imperial / Energy / Pressure / Temperature)
//! - Interactive 3D Educational Geometry Solids (Cube, Cylinder, Cone, Sphere, Pyramid) -> Canvas `VectorShape`s

use std::collections::BTreeMap;

use crate::model::ink::{DashStyle, RgbaColor, ShapeKind, VectorShape};

/// Atomic masses (g/mol, IUPAC standard weights) for common and full-table elements.
pub fn atomic_mass(symbol: &str) -> Option<f64> {
    const TABLE: &[(&str, f64)] = &[
        ("H", 1.008),
        ("He", 4.0026),
        ("Li", 6.94),
        ("Be", 9.0122),
        ("B", 10.81),
        ("C", 12.011),
        ("N", 14.007),
        ("O", 15.999),
        ("F", 18.998),
        ("Ne", 20.180),
        ("Na", 22.990),
        ("Mg", 24.305),
        ("Al", 26.982),
        ("Si", 28.085),
        ("P", 30.974),
        ("S", 32.06),
        ("Cl", 35.45),
        ("Ar", 39.948),
        ("K", 39.098),
        ("Ca", 40.078),
        ("Sc", 44.956),
        ("Ti", 47.867),
        ("V", 50.942),
        ("Cr", 51.996),
        ("Mn", 54.938),
        ("Fe", 55.845),
        ("Co", 58.933),
        ("Ni", 58.693),
        ("Cu", 63.546),
        ("Zn", 65.38),
        ("Ga", 69.723),
        ("Ge", 72.630),
        ("As", 74.922),
        ("Se", 78.971),
        ("Br", 79.904),
        ("Kr", 83.798),
        ("Rb", 85.468),
        ("Sr", 87.62),
        ("Y", 88.906),
        ("Zr", 91.224),
        ("Nb", 92.906),
        ("Mo", 95.95),
        ("Ag", 107.868),
        ("Cd", 112.414),
        ("In", 114.818),
        ("Sn", 118.710),
        ("Sb", 121.760),
        ("Te", 127.60),
        ("I", 126.904),
        ("Xe", 131.293),
        ("Cs", 132.905),
        ("Ba", 137.327),
        ("La", 138.905),
        ("Ce", 140.116),
        ("W", 183.84),
        ("Pt", 195.084),
        ("Au", 196.967),
        ("Hg", 200.592),
        ("Pb", 207.2),
        ("Bi", 208.980),
        ("Ra", 226.0),
        ("U", 238.029),
    ];
    TABLE
        .iter()
        .find(|&&(sym, _)| sym == symbol)
        .map(|&(_, m)| m)
}

/// Parse a chemical formula (e.g. `Ca(NO3)2`) via [`crate::engine::notation::parse_chem_formula`]
/// and verify every element has a known IUPAC atomic mass.
pub fn parse_chem_formula(formula: &str) -> Result<BTreeMap<String, u32>, String> {
    let (counts, _) = crate::engine::notation::parse_chem_formula(formula)?;
    for sym in counts.keys() {
        if atomic_mass(sym).is_none() {
            return Err(format!("Unknown chemical element `{sym}`"));
        }
    }
    Ok(counts)
}

/// Compute molar mass in g/mol and elemental breakdown for a chemical formula.
pub fn molar_mass(formula: &str) -> Result<(f64, BTreeMap<String, u32>), String> {
    let counts = parse_chem_formula(formula)?;
    let mut total = 0.0_f64;
    for (sym, &n) in &counts {
        if let Some(m) = atomic_mass(sym) {
            total += m * n as f64;
        }
    }
    Ok((total, counts))
}

/// Balance a chemical reaction like `Fe + O2 -> Fe2O3` or `C6H12O6 + O2 -> CO2 + H2O`
/// using exact rational Gaussian elimination (nullspace of stoichiometric matrix).
pub fn balance_chemical_equation(raw: &str) -> Result<String, String> {
    let normalized = raw.replace("-->", "->").replace(['→', '='], "->");
    let (lhs_s, rhs_s) = normalized
        .split_once("->")
        .ok_or_else(|| "Use `->` or `=` to separate reactants and products".to_owned())?;
    let lhs_terms: Vec<String> = lhs_s
        .split('+')
        .map(|s| {
            s.trim()
                .trim_start_matches(|c: char| c.is_ascii_digit())
                .trim()
                .to_owned()
        })
        .filter(|s| !s.is_empty())
        .collect();
    let rhs_terms: Vec<String> = rhs_s
        .split('+')
        .map(|s| {
            s.trim()
                .trim_start_matches(|c: char| c.is_ascii_digit())
                .trim()
                .to_owned()
        })
        .filter(|s| !s.is_empty())
        .collect();
    if lhs_terms.is_empty() || rhs_terms.is_empty() {
        return Err("Reaction must have both reactants and products".to_owned());
    }
    let n_l = lhs_terms.len();
    let n_all = n_l + rhs_terms.len();
    let mut parsed = Vec::with_capacity(n_all);
    let mut elements = std::collections::BTreeSet::new();
    for term in lhs_terms.iter().chain(rhs_terms.iter()) {
        let m = parse_chem_formula(term)?;
        for k in m.keys() {
            elements.insert(k.clone());
        }
        parsed.push(m);
    }
    let elem_list: Vec<String> = elements.into_iter().collect();
    let rows = elem_list.len();
    // Build rational matrix M * c = 0 (last variable c_{n_all - 1} fixed to 1).
    let mut mat: Vec<Vec<f64>> = vec![vec![0.0; n_all]; rows];
    for (r, el) in elem_list.iter().enumerate() {
        for (c, comp) in parsed.iter().enumerate() {
            let cnt = *comp.get(el).unwrap_or(&0) as f64;
            mat[r][c] = if c < n_l { cnt } else { -cnt };
        }
    }

    // Reduced row echelon form (RREF)
    let mut lead = 0usize;
    for r in 0..rows {
        if lead >= n_all {
            break;
        }
        let mut i = r;
        while mat[i][lead].abs() < 1e-10 {
            i += 1;
            if i == rows {
                i = r;
                lead += 1;
                if lead == n_all {
                    break;
                }
            }
        }
        if lead >= n_all {
            break;
        }
        mat.swap(i, r);
        let lv = mat[r][lead];
        for v in &mut mat[r] {
            *v /= lv;
        }
        for row_i in 0..rows {
            if row_i != r {
                let f = mat[row_i][lead];
                if f.abs() > 1e-12 {
                    #[allow(clippy::needless_range_loop)] // the index addresses parallel arrays
                    for c in 0..n_all {
                        mat[row_i][c] -= f * mat[r][c];
                    }
                }
            }
        }
        lead += 1;
    }

    // Solve with free variable x_{n_all-1} = 1
    let mut coeffs = vec![0.0_f64; n_all];
    coeffs[n_all - 1] = 1.0;
    for row in &mat {
        if let Some(pcol) = row.iter().position(|&v| v.abs() > 1e-9)
            && pcol < n_all - 1
        {
            coeffs[pcol] = -row[n_all - 1];
        }
    }
    if coeffs.iter().any(|&c| !c.is_finite() || c <= 1e-6) {
        return Err("Could not balance reaction uniquely (check element symbols)".to_owned());
    }

    // Scale to smallest positive integers
    let mut ints = vec![1u32; n_all];
    for scale in 1..=240u32 {
        let s = scale as f64;
        if coeffs
            .iter()
            .all(|&c| ((c * s) - (c * s).round()).abs() < 1e-4)
        {
            for (dst, &c) in ints.iter_mut().zip(coeffs.iter()) {
                *dst = (c * s).round().max(1.0) as u32;
            }
            break;
        }
    }
    let fmt_side = |terms: &[String], cs: &[u32]| -> String {
        terms
            .iter()
            .zip(cs.iter())
            .map(|(t, &c)| {
                if c == 1 {
                    t.clone()
                } else {
                    format!("{c} {t}")
                }
            })
            .collect::<Vec<_>>()
            .join(" + ")
    };
    Ok(format!(
        "{} → {}",
        fmt_side(&lhs_terms, &ints[..n_l]),
        fmt_side(&rhs_terms, &ints[n_l..])
    ))
}

/// Convert between common Physics/Engineering SI & Imperial units.
pub fn convert_unit(value: f64, from: &str, to: &str) -> Result<f64, String> {
    let f = from.trim().to_ascii_lowercase();
    let t = to.trim().to_ascii_lowercase();
    if f == t {
        return Ok(value);
    }
    // Temperature special cases
    match (f.as_str(), t.as_str()) {
        ("c", "k") | ("°c", "k") => return Ok(value + 273.15),
        ("k", "c") | ("k", "°c") => return Ok(value - 273.15),
        ("c", "f") | ("°c", "°f") => return Ok(value * 9.0 / 5.0 + 32.0),
        ("f", "c") | ("°f", "°c") => return Ok((value - 32.0) * 5.0 / 9.0),
        ("f", "k") => return Ok((value - 32.0) * 5.0 / 9.0 + 273.15),
        ("k", "f") => return Ok((value - 273.15) * 9.0 / 5.0 + 32.0),
        _ => {}
    }
    let linear = |u: &str| -> Option<(&'static str, f64)> {
        Some(match u {
            "mm" => ("len", 1e-3),
            "cm" => ("len", 1e-2),
            "m" => ("len", 1.0),
            "km" => ("len", 1e3),
            "in" => ("len", 0.0254),
            "ft" => ("len", 0.3048),
            "mi" => ("len", 1609.344),
            "mg" => ("mass", 1e-6),
            "g" => ("mass", 1e-3),
            "kg" => ("mass", 1.0),
            "lb" => ("mass", 0.45359237),
            "ms" => ("time", 1e-3),
            "s" => ("time", 1.0),
            "min" => ("time", 60.0),
            "h" | "hr" => ("time", 3600.0),
            "m/s" => ("vel", 1.0),
            "km/h" | "kph" => ("vel", 1.0 / 3.6),
            "mph" => ("vel", 0.44704),
            "j" => ("energy", 1.0),
            "kj" => ("energy", 1e3),
            "cal" => ("energy", 4.184),
            "kcal" => ("energy", 4184.0),
            "ev" => ("energy", 1.602176634e-19),
            "pa" => ("press", 1.0),
            "kpa" => ("press", 1e3),
            "bar" => ("press", 1e5),
            "atm" => ("press", 101_325.0),
            "psi" => ("press", 6894.757),
            "deg" => ("ang", std::f64::consts::PI / 180.0),
            "rad" => ("ang", 1.0),
            _ => return None,
        })
    };
    let (dim_f, k_f) = linear(&f).ok_or_else(|| format!("Unknown unit `{from}`"))?;
    let (dim_t, k_t) = linear(&t).ok_or_else(|| format!("Unknown unit `{to}`"))?;
    if dim_f != dim_t {
        return Err(format!(
            "Incompatible unit dimensions: `{from}` ({dim_f}) vs `{to}` ({dim_t})"
        ));
    }
    Ok(value * k_f / k_t)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GeometrySolidKind {
    Cube,
    Cylinder,
    Cone,
    Sphere,
    Pyramid,
}

impl GeometrySolidKind {
    pub const ALL: [Self; 5] = [
        Self::Cube,
        Self::Cylinder,
        Self::Cone,
        Self::Sphere,
        Self::Pyramid,
    ];
    pub const fn label(self) -> &'static str {
        match self {
            Self::Cube => "Cube / Prism",
            Self::Cylinder => "Cylinder",
            Self::Cone => "Cone",
            Self::Sphere => "Sphere",
            Self::Pyramid => "Square Pyramid",
        }
    }
}

/// Compute `(Volume, Surface Area)` for a 3D educational geometry solid.
pub fn solid_metrics(kind: GeometrySolidKind, r: f64, h: f64) -> (f64, f64) {
    let pi = std::f64::consts::PI;
    match kind {
        GeometrySolidKind::Cube => (r * r * h, 2.0 * r * r + 4.0 * r * h),
        GeometrySolidKind::Cylinder => (pi * r * r * h, 2.0 * pi * r * (r + h)),
        GeometrySolidKind::Cone => {
            let slant = r.hypot(h);
            (pi * r * r * h / 3.0, pi * r * (r + slant))
        }
        GeometrySolidKind::Sphere => (4.0 / 3.0 * pi * r * r * r, 4.0 * pi * r * r),
        GeometrySolidKind::Pyramid => {
            let slant = (r * 0.5).hypot(h);
            (r * r * h / 3.0, r * r + 2.0 * r * slant)
        }
    }
}

/// Bake a crisp isometric 3D educational solid (with hidden dashed back edges) into canvas [`VectorShape`]s.
pub fn bake_solid_to_shapes(
    kind: GeometrySolidKind,
    origin_mm: (f32, f32),
    size_mm: f32,
    color: RgbaColor,
) -> Vec<VectorShape> {
    let (ox, oy) = origin_mm;
    let s = size_mm.clamp(24.0, 120.0);
    let mut out = Vec::new();
    let line = |a: (f32, f32), b: (f32, f32), dashed: bool| {
        let mut sh = VectorShape::simple(ShapeKind::Line, vec![a, b], color, None, 0.55);
        if dashed {
            sh.dash = DashStyle::Dashed;
            sh.opacity = 0.55;
        }
        sh
    };
    match kind {
        GeometrySolidKind::Cube => {
            let dx = s * 0.32;
            let dy = -s * 0.24;
            let f0 = (ox, oy + s * 0.24);
            let f1 = (ox + s, oy + s * 0.24);
            let f2 = (ox + s, oy + s * 1.24);
            let f3 = (ox, oy + s * 1.24);
            let b0 = (f0.0 + dx, f0.1 + dy);
            let b1 = (f1.0 + dx, f1.1 + dy);
            let b2 = (f2.0 + dx, f2.1 + dy);
            let b3 = (f3.0 + dx, f3.1 + dy);
            for (a, b) in [
                (f0, f1),
                (f1, f2),
                (f2, f3),
                (f3, f0),
                (f0, b0),
                (f1, b1),
                (f2, b2),
                (b0, b1),
                (b1, b2),
            ] {
                out.push(line(a, b, false));
            }
            for (a, b) in [(f3, b3), (b3, b0), (b3, b2)] {
                out.push(line(a, b, true));
            }
        }
        GeometrySolidKind::Cylinder => {
            let eh = s * 0.28;
            out.push(VectorShape::simple(
                ShapeKind::Ellipse,
                vec![(ox, oy), (ox + s, oy + eh)],
                color,
                None,
                0.55,
            ));
            out.push(VectorShape::simple(
                ShapeKind::Ellipse,
                vec![(ox, oy + s), (ox + s, oy + s + eh)],
                color,
                None,
                0.55,
            ));
            out.push(line((ox, oy + eh * 0.5), (ox, oy + s + eh * 0.5), false));
            out.push(line(
                (ox + s, oy + eh * 0.5),
                (ox + s, oy + s + eh * 0.5),
                false,
            ));
        }
        GeometrySolidKind::Cone => {
            let apex = (ox + s * 0.5, oy);
            let eh = s * 0.28;
            out.push(VectorShape::simple(
                ShapeKind::Ellipse,
                vec![(ox, oy + s), (ox + s, oy + s + eh)],
                color,
                None,
                0.55,
            ));
            out.push(line(apex, (ox, oy + s + eh * 0.5), false));
            out.push(line(apex, (ox + s, oy + s + eh * 0.5), false));
            out.push(line(apex, (ox + s * 0.5, oy + s + eh * 0.5), true));
        }
        GeometrySolidKind::Sphere => {
            out.push(VectorShape::simple(
                ShapeKind::Circle,
                vec![(ox, oy), (ox + s, oy + s)],
                color,
                None,
                0.55,
            ));
            let mut eq = VectorShape::simple(
                ShapeKind::Ellipse,
                vec![(ox, oy + s * 0.34), (ox + s, oy + s * 0.66)],
                color,
                None,
                0.45,
            );
            eq.dash = DashStyle::Dashed;
            out.push(eq);
        }
        GeometrySolidKind::Pyramid => {
            let apex = (ox + s * 0.55, oy);
            let p0 = (ox, oy + s);
            let p1 = (ox + s * 0.8, oy + s);
            let p2 = (ox + s * 1.1, oy + s * 0.76);
            let p3 = (ox + s * 0.3, oy + s * 0.76);
            for (a, b) in [(p0, p1), (p1, p2), (apex, p0), (apex, p1), (apex, p2)] {
                out.push(line(a, b, false));
            }
            for (a, b) in [(p2, p3), (p3, p0), (apex, p3)] {
                out.push(line(a, b, true));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn balances_iron_oxide_and_computes_molar_mass_and_units() {
        assert_eq!(
            balance_chemical_equation("Fe + O2 -> Fe2O3").unwrap(),
            "4 Fe + 3 O2 → 2 Fe2O3"
        );
        let (mass, _) = molar_mass("H2O").unwrap();
        assert!((mass - 18.015).abs() < 0.01);
        assert!((convert_unit(100.0, "C", "F").unwrap() - 212.0).abs() < 1e-6);
        assert!((convert_unit(36.0, "km/h", "m/s").unwrap() - 10.0).abs() < 1e-6);
    }
}
