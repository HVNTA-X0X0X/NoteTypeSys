//! The NoteTypeSys layout grid. Every margin, gap, radius and control size is a multiple of 4 px
//! (8 px for the larger steps), and corner radii nest: `R_outer = R_inner + padding`.
//!
//! The regression test at the bottom scans the UI sources and fails if an off-grid margin or
//! radius is reintroduced, so the grid stays enforced rather than aspirational.

/// Height and width of every icon button and compact control.
pub const CONTROL: f32 = 32.0;
/// Compact control for dense rows (thumbnail lists, inline fields).
pub const COMPACT: f32 = 24.0;

/// Concentric nested corner radius accounting for padding AND outer edge/border thickness:
/// `inner = (outer - pad - edge).max(0.0)`.
pub fn nested_radius(outer: f32, pad: f32, edge: f32) -> f32 {
    (outer - pad - edge).max(0.0)
}

#[cfg(test)]
/// Base unit.
pub const U: f32 = 4.0;

#[cfg(test)]
pub fn on_grid(v: f32) -> bool {
    (v / U - (v / U).round()).abs() < 1e-4
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snapping_and_nesting() {
        assert!(on_grid(24.0) && !on_grid(10.0));
        assert_eq!(nested_radius(20.0, 5.0, 4.0), 11.0);
    }

    /// Every `Margin::same/symmetric` and `CornerRadius::same` literal in the UI must be on the
    /// grid (0-2 px hairline values are allowed for strokes and tiny chips).
    #[test]
    fn ui_sources_stay_on_the_grid() {
        fn walk(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
            for e in std::fs::read_dir(dir).unwrap().flatten() {
                let p = e.path();
                if p.is_dir() {
                    walk(&p, out);
                } else if p.extension().is_some_and(|x| x == "rs") {
                    out.push(p);
                }
            }
        }
        let mut files = Vec::new();
        walk(
            &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/ui"),
            &mut files,
        );
        let mut bad = Vec::new();
        for f in files {
            if f.ends_with("grid.rs") {
                continue;
            }
            let src = std::fs::read_to_string(&f).unwrap();
            for (ln, line) in src.lines().enumerate() {
                for pat in ["Margin::same(", "Margin::symmetric(", "CornerRadius::same("] {
                    let mut rest = line;
                    while let Some(i) = rest.find(pat) {
                        let args = &rest[i + pat.len()..];
                        let end = args.find(')').unwrap_or(args.len());
                        for n in args[..end].split(',') {
                            if let Ok(v) = n.trim().parse::<f32>()
                                && v > 2.0
                                && !on_grid(v)
                            {
                                bad.push(format!("{}:{}: {} {}", f.display(), ln + 1, pat, v));
                            }
                        }
                        rest = &args[end..];
                    }
                }
            }
        }
        assert!(bad.is_empty(), "off-grid values:\n{}", bad.join("\n"));
    }
}
