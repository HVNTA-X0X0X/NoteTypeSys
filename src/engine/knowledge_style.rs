//! The style sheet of the user for Knowledge: the part of CSS that pages in the app can show.
//! A website made from Knowledge gets the whole file.

use std::sync::RwLock;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Look {
    pub color: Option<[u8; 3]>,
    /// Times the usual size.
    pub size: Option<f32>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Styles {
    /// Text, then the headings of the first to third level.
    looks: [Look; 4],
}

static NOW: RwLock<Styles> = RwLock::new(Styles {
    looks: [Look {
        color: None,
        size: None,
    }; 4],
});

pub fn set(styles: Styles) {
    if let Ok(mut now) = NOW.write() {
        *now = styles;
    }
}

/// How text (0) or a heading (1 to 3) looks.
pub fn look(level: usize) -> Look {
    let now = NOW.read().map(|n| *n).unwrap_or_default();
    now.looks[level.min(3)]
}

fn color(v: &str) -> Option<[u8; 3]> {
    let named = [
        ("black", [0, 0, 0]),
        ("white", [255; 3]),
        ("gray", [128; 3]),
        ("red", [220, 38, 38]),
        ("orange", [234, 88, 12]),
        ("green", [22, 163, 74]),
        ("blue", [37, 99, 235]),
        ("purple", [147, 51, 234]),
    ];
    if let Some((_, c)) = named.iter().find(|(n, _)| v.eq_ignore_ascii_case(n)) {
        return Some(*c);
    }
    let hex = v.strip_prefix('#')?;
    let n = u32::from_str_radix(hex, 16).ok()?;
    let long = match hex.len() {
        6 => n,
        3 => (((n >> 8) * 17) << 16) | (((n >> 4 & 15) * 17) << 8) | ((n & 15) * 17),
        _ => return None,
    };
    let [_, r, g, b] = long.to_be_bytes();
    Some([r, g, b])
}

fn size(v: &str, usual: f32) -> Option<f32> {
    let number = |unit: &str| v.strip_suffix(unit)?.trim().parse::<f32>().ok();
    let times = number("px")
        .map(|n| n / usual)
        .or_else(|| number("%").map(|n| n / 100.0))
        .or_else(|| number("em"))?;
    times.is_finite().then_some(times.clamp(0.5, 3.0))
}

/// Reads what it knows and leaves out the rest.
pub fn parse(css: &str) -> Styles {
    let mut clean = String::with_capacity(css.len());
    let mut rest = css;
    while let Some((before, after)) = rest.split_once("/*") {
        clean.push_str(before);
        rest = after.split_once("*/").map_or("", |a| a.1);
    }
    clean.push_str(rest);
    let mut out = Styles::default();
    for rule in clean.split('}') {
        let Some((names, body)) = rule.split_once('{') else {
            continue;
        };
        for name in names.split(',').map(str::trim) {
            let (level, usual) = match name.to_lowercase().as_str() {
                "body" | "p" | "main" => (0, 14.5),
                "h1" => (1, 26.0),
                "h2" => (2, 21.0),
                "h3" => (3, 17.0),
                _ => continue,
            };
            for line in body.split(';') {
                let Some((key, value)) = line.split_once(':') else {
                    continue;
                };
                let value = value.trim();
                let look = &mut out.looks[level];
                match key.trim().to_lowercase().as_str() {
                    "color" => look.color = color(value).or(look.color),
                    "font-size" => look.size = size(value, usual).or(look.size),
                    _ => {}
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
    fn the_known_part_of_a_style_sheet_is_used() {
        let s = parse(
            "/* h1{color:red} */ h1, H2 { color: #0a8; font-size: 200%; margin: 0 }\n\
             body{color:nonsense;font-size:29px} a:hover{color:red} h3{font-size:1.5em",
        );
        assert_eq!(
            s.looks[0],
            Look {
                color: None,
                size: Some(2.0)
            }
        );
        assert_eq!(
            s.looks[1],
            Look {
                color: Some([0, 170, 136]),
                size: Some(2.0)
            }
        );
        assert_eq!(s.looks[2], s.looks[1]);
        assert_eq!(s.looks[3].size, Some(1.5));
        assert_eq!(parse("}}{{;:"), Styles::default());
    }
}
