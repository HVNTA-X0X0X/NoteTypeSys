//! Page setup for text documents: paper size, orientation, margins, columns, header and footer.
//!
//! Header and footer text may contain the fields `{page}`, `{pages}`, `{title}` and `{date}`.
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PageSetup {
    /// 0 A4, 1 US Letter, 2 A5, 3 US Legal.
    pub size: u8,
    /// Width and height in millimetres of a paper that is none of the usual ones.
    #[serde(default = "a4")]
    pub own_mm: (f32, f32),
    pub landscape: bool,
    /// Top, right, bottom, left in millimetres.
    pub margins_mm: [f32; 4],
    pub header: String,
    pub footer: String,
    /// 1 to 3 text columns.
    pub columns: u8,
    /// Optional diagonal page watermark (`""`, `"CONFIDENTIAL"`, `"DRAFT"`, `"SAMPLE"`, custom).
    #[serde(default)]
    pub watermark: String,
    /// Page border style: 0 None, 1 Hairline, 2 Box, 3 Double.
    #[serde(default)]
    pub page_border: u8,
    /// Show continuous line numbers in the left page gutter.
    #[serde(default)]
    pub line_numbers: bool,
    /// Enable automatic hyphenation hints on export/layout.
    #[serde(default)]
    pub hyphenation: bool,
    /// Paragraph spacing before/after in points (Word Layout > Paragraph).
    #[serde(default)]
    pub para_before_pt: f32,
    #[serde(default = "default_para_after_pt")]
    pub para_after_pt: f32,
    /// Paragraph left/right indent in millimetres.
    #[serde(default)]
    pub indent_left_mm: f32,
    #[serde(default)]
    pub indent_right_mm: f32,
    /// Suppress or use separate header/footer on Page 1 (`<w:titlePg/>`).
    #[serde(default)]
    pub different_first_page: bool,
    /// Use separate headers/footers on even vs odd pages (`<w:evenAndOddHeaders/>`).
    #[serde(default)]
    pub different_odd_even: bool,
    #[serde(default)]
    pub first_header: String,
    #[serde(default)]
    pub first_footer: String,
    #[serde(default)]
    pub even_header: String,
    #[serde(default)]
    pub even_footer: String,
    /// Enable Word widow/orphan pagination control (`<w:widowControl/>`).
    #[serde(default = "default_true")]
    pub widow_orphan: bool,
    /// Page number format: 0 decimal (1,2,3), 1 lower roman (i,ii,iii), 2 upper roman (I,II,III),
    /// 3 lower alpha (a,b,c), 4 upper alpha (A,B,C).
    #[serde(default)]
    pub page_num_format: u8,
    /// First page number displayed in headers/footers and generated listings.
    #[serde(default = "default_one_u32")]
    pub start_page_number: u32,
    /// Distance from top edge to header in millimetres.
    #[serde(default = "default_hf_mm")]
    pub header_mm: f32,
    /// Distance from bottom edge to footer in millimetres.
    #[serde(default = "default_hf_mm")]
    pub footer_mm: f32,
}

fn default_para_after_pt() -> f32 {
    8.0
}

fn a4() -> (f32, f32) {
    (210.0, 297.0)
}

fn default_true() -> bool {
    true
}

fn default_one_u32() -> u32 {
    1
}

fn default_hf_mm() -> f32 {
    12.7
}

impl Default for PageSetup {
    fn default() -> Self {
        Self {
            size: 0,
            own_mm: a4(),
            landscape: false,
            margins_mm: [25.4; 4],
            header: String::new(),
            footer: String::new(),
            columns: 1,
            watermark: String::new(),
            page_border: 0,
            line_numbers: false,
            hyphenation: false,
            para_before_pt: 0.0,
            para_after_pt: 8.0,
            indent_left_mm: 0.0,
            indent_right_mm: 0.0,
            different_first_page: false,
            different_odd_even: false,
            first_header: String::new(),
            first_footer: String::new(),
            even_header: String::new(),
            even_footer: String::new(),
            widow_orphan: true,
            page_num_format: 0,
            start_page_number: 1,
            header_mm: 12.7,
            footer_mm: 12.7,
        }
    }
}

pub const SIZE_NAMES: [&str; 9] = [
    "A4",
    "Letter",
    "A5",
    "Legal",
    "A3",
    "B5",
    "A6",
    "Executive",
    "Tabloid",
];
/// The paper is `own_mm` large.
pub const OWN_SIZE: u8 = 255;

impl PageSetup {
    /// Paper width and height in millimetres, orientation applied.
    pub fn paper_mm(&self) -> (f32, f32) {
        let (w, h) = match self.size {
            1 => (215.9, 279.4),
            2 => (148.0, 210.0),
            3 => (215.9, 355.6),
            4 => (297.0, 420.0),
            5 => (176.0, 250.0),
            6 => (105.0, 148.0),
            7 => (184.2, 266.7),
            8 => (279.4, 431.8),
            OWN_SIZE => {
                let ok = |v: f32| {
                    if v.is_finite() {
                        v.clamp(50.0, 600.0)
                    } else {
                        210.0
                    }
                };
                (ok(self.own_mm.0), ok(self.own_mm.1))
            }
            _ => (210.0, 297.0),
        };
        if self.landscape { (h, w) } else { (w, h) }
    }

    /// Margins clamped so at least 40 mm of text area remains in each direction.
    pub fn safe_margins_mm(&self) -> [f32; 4] {
        let (w, h) = self.paper_mm();
        let mut m = self.margins_mm.map(|v| {
            if v.is_finite() {
                v.clamp(5.0, 80.0)
            } else {
                25.4
            }
        });
        let cap = |a: &mut f32, b: &mut f32, total: f32| {
            let room = (total - 40.0).max(10.0);
            if *a + *b > room {
                let k = room / (*a + *b);
                *a *= k;
                *b *= k;
            }
        };
        let (mut top, mut bottom) = (m[0], m[2]);
        cap(&mut top, &mut bottom, h);
        let (mut left, mut right) = (m[3], m[1]);
        cap(&mut left, &mut right, w);
        m = [top, right, bottom, left];
        m
    }

    pub fn columns(&self) -> u8 {
        self.columns.clamp(1, 3)
    }

    /// Millimetres to Word twentieths of a point.
    pub fn twips(mm: f32) -> i32 {
        (mm / 25.4 * 1440.0).round() as i32
    }

    /// Replace the header/footer fields.
    pub fn expand(template: &str, page: usize, pages: usize, title: &str, date: &str) -> String {
        template
            .replace("{pages}", &pages.to_string())
            .replace("{page}", &page.to_string())
            .replace("{title}", title)
            .replace("{date}", date)
    }

    /// Format a 1-based physical page index according to `start_page_number` and `page_num_format`.
    pub fn format_page_num(&self, one_based_page: usize) -> String {
        let n = one_based_page.saturating_add(self.start_page_number.saturating_sub(1) as usize);
        match self.page_num_format {
            1 => to_roman(n).to_ascii_lowercase(),
            2 => to_roman(n),
            3 => to_alpha(n).to_ascii_lowercase(),
            4 => to_alpha(n),
            _ => n.to_string(),
        }
    }

    /// Replace header/footer fields using this setup's page number format and starting number.
    pub fn expand_with_setup(
        &self,
        template: &str,
        page: usize,
        pages: usize,
        title: &str,
        date: &str,
    ) -> String {
        let cur = self.format_page_num(page);
        let total = pages.to_string();
        template
            .replace("{pages}", &total)
            .replace("{page}", &cur)
            .replace("{title}", title)
            .replace("{date}", date)
    }

    /// Split a tab-delimited header/footer line into `(left, center, right)` zones.
    /// A line without tabs is centered; one tab gives `(left, "", right)`.
    pub fn split_zones(expanded: &str) -> (&str, &str, &str) {
        let mut parts = expanded.splitn(3, '\t');
        let a = parts.next().unwrap_or("");
        match (parts.next(), parts.next()) {
            (None, _) => ("", a, ""),
            (Some(b), None) => (a, "", b),
            (Some(b), Some(c)) => (a, b, c),
        }
    }

    pub fn header_for_page(&self, page_num: usize) -> &str {
        if page_num == 1 && self.different_first_page {
            self.first_header.as_str()
        } else if page_num.is_multiple_of(2) && self.different_odd_even {
            if self.even_header.trim().is_empty() {
                self.header.as_str()
            } else {
                self.even_header.as_str()
            }
        } else {
            self.header.as_str()
        }
    }

    pub fn footer_for_page(&self, page_num: usize) -> &str {
        if page_num == 1 && self.different_first_page {
            self.first_footer.as_str()
        } else if page_num.is_multiple_of(2) && self.different_odd_even {
            if self.even_footer.trim().is_empty() {
                self.footer.as_str()
            } else {
                self.even_footer.as_str()
            }
        } else {
            self.footer.as_str()
        }
    }
}

fn to_roman(mut n: usize) -> String {
    if n == 0 {
        return "0".into();
    }
    const MAP: [(usize, &str); 13] = [
        (1000, "M"),
        (900, "CM"),
        (500, "D"),
        (400, "CD"),
        (100, "C"),
        (90, "XC"),
        (50, "L"),
        (40, "XL"),
        (10, "X"),
        (9, "IX"),
        (5, "V"),
        (4, "IV"),
        (1, "I"),
    ];
    let mut out = String::new();
    for (v, sym) in MAP {
        while n >= v && out.len() < 32 {
            out.push_str(sym);
            n -= v;
        }
    }
    out
}

fn to_alpha(mut n: usize) -> String {
    if n == 0 {
        return "A".into();
    }
    let mut chars = Vec::new();
    while n > 0 && chars.len() < 8 {
        n -= 1;
        chars.push((b'A' + (n % 26) as u8) as char);
        n /= 26;
    }
    chars.into_iter().rev().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_and_orientation() {
        let mut s = PageSetup::default();
        assert_eq!(s.paper_mm(), (210.0, 297.0));
        s.landscape = true;
        assert_eq!(s.paper_mm(), (297.0, 210.0));
        s.size = 1;
        assert_eq!(s.paper_mm(), (279.4, 215.9));
    }

    #[test]
    fn absurd_margins_still_leave_a_text_area() {
        let s = PageSetup {
            margins_mm: [500.0, 500.0, 500.0, 500.0],
            size: 2,
            ..Default::default()
        };
        let m = s.safe_margins_mm();
        let (w, h) = s.paper_mm();
        assert!(w - m[1] - m[3] >= 39.0 && h - m[0] - m[2] >= 39.0, "{m:?}");
        let n = PageSetup {
            margins_mm: [f32::NAN, 1.0, -4.0, 25.0],
            ..Default::default()
        }
        .safe_margins_mm();
        assert!(n.iter().all(|v| v.is_finite() && *v >= 5.0));
    }

    #[test]
    fn fields_expand() {
        assert_eq!(
            PageSetup::expand(
                "{title} - page {page} of {pages} ({date})",
                2,
                9,
                "Plan",
                "1 Jan"
            ),
            "Plan - page 2 of 9 (1 Jan)"
        );
        assert_eq!(PageSetup::twips(25.4), 1440);
    }

    #[test]
    fn page_num_formats_and_zones() {
        let mut s = PageSetup {
            start_page_number: 3,
            page_num_format: 0,
            ..Default::default()
        };
        assert_eq!(s.format_page_num(1), "3");
        s.page_num_format = 1;
        assert_eq!(s.format_page_num(2), "iv");
        s.page_num_format = 2;
        assert_eq!(s.format_page_num(2), "IV");
        s.page_num_format = 3;
        assert_eq!(s.format_page_num(1), "c");
        s.page_num_format = 4;
        assert_eq!(s.format_page_num(25), "AA");
        assert_eq!(
            s.expand_with_setup("Left\t{page}\tRight", 1, 5, "T", "D"),
            "Left\tC\tRight"
        );
        assert_eq!(PageSetup::split_zones("Only"), ("", "Only", ""));
        assert_eq!(PageSetup::split_zones("L\tR"), ("L", "", "R"));
        assert_eq!(PageSetup::split_zones("L\tC\tR"), ("L", "C", "R"));
    }

    #[test]
    fn old_files_without_the_field_load_with_defaults() {
        let s: PageSetup = serde_json::from_str("{}").unwrap();
        assert_eq!(s, PageSetup::default());
        assert_eq!(s.start_page_number, 1);
        assert_eq!(s.page_num_format, 0);
        assert!((s.header_mm - 12.7).abs() < 0.01);
        assert!((s.footer_mm - 12.7).abs() < 0.01);
        let c: PageSetup = serde_json::from_str(r#"{"columns": 9}"#).unwrap();
        assert_eq!(c.columns(), 3);
    }
}
