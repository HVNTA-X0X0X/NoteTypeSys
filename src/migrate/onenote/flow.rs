//! Sets typed text on a page from the top down, as OneNote does. A text box of the app has one look,
//! so a paragraph with one look is one box (with the like paragraphs around it), and a paragraph with
//! bold words, links or colours in it becomes one box for each stretch.

use rustc_hash::FxHashMap;
use uuid::Uuid;

use crate::engine::text_outline::{self, LINE_HEIGHT, PAD_MM, Style};
use crate::model::document::Page;
use crate::model::ink::{
    HyperlinkTarget, PageHyperlink, RgbaColor, TextAlign, TextBox, TextMarkup, TextMarkupKind,
};

const PT_MM: f32 = 25.4 / 72.0;
/// Above this a text is measured by counting its letters.
const LONG: usize = 20_000;

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum Shift {
    #[default]
    None,
    Up,
    Down,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Look {
    pub size_pt: f32,
    pub color: RgbaColor,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strike: bool,
    pub marker: Option<RgbaColor>,
    pub font: Option<String>,
    pub shift: Shift,
    pub link: Option<String>,
}

impl Look {
    /// The same letters without what belongs to single words.
    pub fn plain(&self) -> Self {
        Self {
            underline: false,
            strike: false,
            marker: None,
            shift: Shift::None,
            link: None,
            ..self.clone()
        }
    }

    fn is_plain(&self) -> bool {
        !self.strike && self.marker.is_none() && self.shift == Shift::None && self.link.is_none()
    }

    fn size(&self) -> f32 {
        match self.shift {
            Shift::None => self.size_pt,
            _ => self.size_pt * 0.65,
        }
    }

    /// How far apart lines are, in units of the app's own.
    fn spacing(&self) -> f32 {
        let font = self.font.as_deref().unwrap_or("");
        let natural = match () {
            () if font.starts_with("Segoe UI") => 1.33,
            () if font.starts_with("Arial") || font.starts_with("Times") => 1.15,
            () => 1.22,
        };
        natural / LINE_HEIGHT
    }

    fn line_mm(&self) -> f32 {
        self.size() * PT_MM * LINE_HEIGHT * self.spacing()
    }
}

#[derive(Clone, PartialEq, Debug)]
pub struct Run {
    pub text: String,
    pub look: Look,
}

/// Where a paragraph goes, in millimetres.
#[derive(Clone, Copy, PartialEq)]
pub struct Place {
    pub x: f32,
    pub width: f32,
    pub align: TextAlign,
    /// The height of a line, when it is given.
    pub line: Option<f32>,
}

/// The text box that the next paragraph may join.
struct Open {
    at: usize,
    look: Look,
    place: Place,
    blank_lines: usize,
}

pub struct Flow {
    pub page: Page,
    /// Where the next thing goes.
    pub y: f32,
    open: Option<Open>,
    widths: FxHashMap<String, Vec<(Look, f32)>>,
}

/// A piece of a line.
struct Piece<'a> {
    look: &'a Look,
    text: String,
    from: f32,
    to: f32,
}

impl Flow {
    pub fn new(page: Page) -> Self {
        Self {
            page,
            y: 0.0,
            open: None,
            widths: FxHashMap::default(),
        }
    }

    /// Whatever comes next begins a new box.
    pub fn close(&mut self) {
        self.open = None;
    }

    pub fn paragraph(&mut self, runs: &[Run], place: Place) {
        let Some(first) = runs.first() else { return };
        let written = |r: &&Run| !r.text.trim().is_empty();
        let look = runs.iter().find(written).unwrap_or(first).look.clone();
        let line = place.line.unwrap_or(look.line_mm());
        if !runs.iter().any(|r| written(&r)) {
            match &mut self.open {
                Some(o) if o.look == look && o.place == place => o.blank_lines += 1,
                _ => self.close(),
            }
            self.y += line;
            return;
        }
        let from_right = runs
            .iter()
            .flat_map(|r| r.text.chars())
            .any(|c| matches!(c, '\u{590}'..='\u{8ff}' | '\u{fb1d}'..='\u{fdcf}' | '\u{fe70}'..='\u{feff}'));
        let one_look = look.is_plain() && runs.iter().filter(written).all(|r| r.look == look);
        if !one_look && !from_right {
            self.close();
            self.mixed(runs, place);
            return;
        }
        // Stretches from right to left cannot be put side by side here: they keep one look.
        let look = if one_look { look } else { look.plain() };
        let text: String = runs.iter().map(|r| r.text.as_str()).collect();
        let text = text.trim_end();
        let height = line * self.lines(text, &look, place.width) as f32;
        if let Some(open) = self.open.as_mut()
            && open.look == look
            && open.place == place
            && let Some(b) = self.page.text_boxes.get_mut(open.at)
        {
            b.text
                .extend(std::iter::repeat_n('\n', open.blank_lines + 1));
            b.text += text;
            b.height += line * open.blank_lines as f32 + height;
            open.blank_lines = 0;
        } else {
            self.page.text_boxes.push(TextBox {
                x: place.x - PAD_MM,
                y: self.y - PAD_MM,
                width: place.width + 2.0 * PAD_MM,
                height: height + 2.0 * PAD_MM,
                text: text.to_owned(),
                align: place.align,
                ..text_box(&look, line)
            });
            self.open = Some(Open {
                at: self.page.text_boxes.len() - 1,
                look,
                place,
                blank_lines: 0,
            });
        }
        self.y += height;
    }

    /// How many lines a text takes.
    fn lines(&self, text: &str, look: &Look, width: f32) -> usize {
        if text.len() > LONG {
            let per_line = (width / (look.size() * PT_MM * 0.5)).max(1.0) as usize;
            return text.chars().count() / per_line + text.matches('\n').count() + 1;
        }
        text_outline::layout(text, &style(look, width)).len().max(1)
    }

    fn width(&mut self, text: &str, look: &Look) -> f32 {
        if text.is_empty() {
            return 0.0;
        }
        let look = look.plain_width();
        if let Some(known) = self.widths.get(text)
            && let Some((_, w)) = known.iter().find(|(l, _)| *l == look)
        {
            return *w;
        }
        let of = |t: &str| {
            let lines = text_outline::layout(t, &style(&look, 1.0e6));
            lines.first().map_or(0.0, |l| l.width)
        };
        let width = if text.chars().all(char::is_whitespace) {
            (of("n n") - of("nn")).max(0.0) * text.chars().count() as f32
        } else {
            of(text)
        };
        if self.widths.len() > 20_000 {
            self.widths.clear();
        }
        let known = self.widths.entry(text.to_owned()).or_default();
        known.push((look, width));
        width
    }

    /// A paragraph of several looks, line by line.
    fn mixed(&mut self, runs: &[Run], place: Place) {
        let mut line: Vec<Piece> = Vec::new();
        let mut at = 0.0_f32;
        let mut look = &runs[0].look;
        for run in runs {
            look = &run.look;
            for word in words(&run.text) {
                if word == "\n" {
                    self.set_line(&mut line, place, look);
                    at = 0.0;
                    continue;
                }
                let wide = self.width(word, look);
                let is_space = word.chars().all(char::is_whitespace);
                if at + wide > place.width && at > 0.0 && !is_space {
                    self.set_line(&mut line, place, look);
                    at = 0.0;
                }
                match line.last_mut() {
                    Some(p) if p.look == look => {
                        p.text += word;
                        p.to = at + wide;
                    }
                    _ => line.push(Piece {
                        look,
                        text: word.to_owned(),
                        from: at,
                        to: at + wide,
                    }),
                }
                at += wide;
            }
        }
        self.set_line(&mut line, place, look);
    }

    fn set_line(&mut self, line: &mut Vec<Piece>, place: Place, look: &Look) {
        let high = line.iter().map(|p| p.look.line_mm());
        let high = place
            .line
            .unwrap_or(high.reduce(f32::max).unwrap_or(look.line_mm()));
        let end = line
            .iter()
            .rfind(|p| !p.text.trim().is_empty())
            .map_or(0.0, |p| p.to);
        let shift = match place.align {
            TextAlign::Left => 0.0,
            TextAlign::Center => (place.width - end).max(0.0) / 2.0,
            TextAlign::Right => (place.width - end).max(0.0),
        };
        for p in line.drain(..).filter(|p| !p.text.trim().is_empty()) {
            let own = p.look.line_mm();
            let down = match p.look.shift {
                Shift::Up => 0.0,
                Shift::None => (high - own) * 0.8,
                Shift::Down => high - own,
            };
            // The box begins with the first letter, not with the space before it.
            let text = p.text.trim_start();
            let from = p.from + self.width(&p.text[..p.text.len() - text.len()], p.look);
            let wide = (p.to - from).max(0.0);
            let (x, y) = (place.x + shift + from, self.y + down);
            let area = [x, y, x + wide, y + own];
            let mut mark = |kind, color| {
                self.page.text_markups.push(TextMarkup {
                    id: Uuid::new_v4(),
                    kind,
                    quads_mm: vec![area],
                    color,
                    opacity: 1.0,
                    text_excerpt: p.text.trim().to_owned(),
                    note: String::new(),
                    author: String::new(),
                    created_at: chrono::Utc::now(),
                    replies: Vec::new(),
                    layer_id: None,
                    custom_fields: Default::default(),
                });
            };
            if let Some(color) = p.look.marker {
                mark(TextMarkupKind::Highlight, color.with_alpha(110));
            }
            if p.look.strike {
                mark(TextMarkupKind::Strikeout, p.look.color);
            }
            if let Some(url) = &p.look.link {
                self.page.hyperlinks.push(PageHyperlink {
                    id: Uuid::new_v4(),
                    rect_mm: area,
                    label: p.text.trim().to_owned(),
                    target: HyperlinkTarget::ExternalUrl(url.clone()),
                    layer_id: None,
                });
            }
            self.page.text_boxes.push(TextBox {
                x: x - PAD_MM,
                y: y - PAD_MM,
                // Some room, so that the line does not break when the letters are a little wider.
                width: wide * 1.06 + 2.0 * PAD_MM + 1.0,
                height: own + 2.0 * PAD_MM,
                text: text.trim_end().to_owned(),
                ..text_box(p.look, own)
            });
        }
        self.y += high;
    }
}

impl Look {
    /// What decides the width of a word.
    fn plain_width(&self) -> Self {
        Self {
            size_pt: self.size(),
            color: RgbaColor::rgb(0, 0, 0),
            ..self.plain()
        }
    }
}

fn style(look: &Look, width_mm: f32) -> Style<'_> {
    Style {
        family: look.font.as_deref(),
        size_pt: look.size(),
        bold: look.bold,
        italic: look.italic,
        underline: false,
        align: TextAlign::Left,
        line_spacing: 1.0,
        letter_spacing: 0.0,
        width_mm: width_mm.max(1.0),
    }
}

fn text_box(look: &Look, line: f32) -> TextBox {
    TextBox {
        font_size_pt: look.size(),
        color: look.color,
        bold: look.bold,
        italic: look.italic,
        underline: look.underline,
        font: look.font.clone(),
        line_spacing: (line / (look.size() * PT_MM * LINE_HEIGHT)).clamp(0.6, 3.0),
        ..TextBox::default()
    }
}

/// Words, the spaces between them and line ends. Chinese and Japanese may break after each letter.
fn words(text: &str) -> impl Iterator<Item = &str> {
    #[derive(PartialEq)]
    enum Kind {
        Space,
        Word,
        Alone,
    }
    let kind = |c: char| match c {
        '\n' | '\u{2e80}'..='\u{9fff}' | '\u{ac00}'..='\u{d7af}' | '\u{f900}'..='\u{faff}' => {
            Kind::Alone
        }
        c if c.is_whitespace() => Kind::Space,
        _ => Kind::Word,
    };
    let mut rest = text;
    std::iter::from_fn(move || {
        let first = kind(rest.chars().next()?);
        let end = rest
            .char_indices()
            .enumerate()
            .skip(1)
            // A word without an end is cut, so that it can be set at all.
            .find(|(n, (_, c))| first == Kind::Alone || kind(*c) != first || *n >= 40)
            .map_or(rest.len(), |(_, (at, _))| at);
        let (word, more) = rest.split_at(end);
        rest = more;
        Some(word)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn look() -> Look {
        Look {
            size_pt: 11.0,
            color: RgbaColor::rgb(0, 0, 0),
            bold: false,
            italic: false,
            underline: false,
            strike: false,
            marker: None,
            font: None,
            shift: Shift::None,
            link: None,
        }
    }

    fn run(text: &str, look: Look) -> Run {
        Run {
            text: text.into(),
            look,
        }
    }

    const PLACE: Place = Place {
        x: 20.0,
        width: 100.0,
        align: TextAlign::Left,
        line: None,
    };

    #[test]
    fn like_paragraphs_share_a_box_and_empty_ones_keep_their_room() {
        let mut f = Flow::new(Page::default());
        for t in ["one", "", "two"] {
            f.paragraph(&[run(t, look())], PLACE);
        }
        let big = Look {
            size_pt: 20.0,
            ..look()
        };
        f.paragraph(&[run("three", big)], PLACE);
        let b = &f.page.text_boxes;
        assert_eq!(b.len(), 2);
        assert_eq!(b[0].text, "one\n\ntwo");
        assert!((b[1].y + PAD_MM - 3.0 * look().line_mm()).abs() < 0.01);
    }

    #[test]
    fn words_of_another_look_stand_side_by_side() {
        let mut f = Flow::new(Page::default());
        let bold = Look {
            bold: true,
            ..look()
        };
        let link = Look {
            link: Some("https://example.com/".into()),
            strike: true,
            ..look()
        };
        let runs = [
            run("Plain ", look()),
            run("bold ", bold),
            run("link", link),
            run(&" more".repeat(40), look()),
        ];
        f.paragraph(&runs, PLACE);
        let b = &f.page.text_boxes;
        assert!(b.len() > 4, "the end breaks into lines: {}", b.len());
        assert!(!b[0].bold && b[1].bold && b[1].x > b[0].x + 5.0 && b[1].y == b[0].y);
        assert!(b.iter().all(|b| b.x + b.width < 126.0));
        assert!(b.last().unwrap().y > b[0].y + 5.0);
        assert_eq!(f.page.hyperlinks[0].label, "link");
        assert_eq!(f.page.text_markups[0].kind, TextMarkupKind::Strikeout);
        let all: Vec<_> = b.iter().map(|b| b.text.trim()).collect();
        assert_eq!(all.join(" ").matches("more").count(), 40);
    }

    #[test]
    fn a_word_without_an_end_is_cut() {
        assert_eq!(words(&"x".repeat(1000)).count(), 25);
        assert_eq!(
            words("a b\n你好").collect::<Vec<_>>(),
            ["a", " ", "b", "\n", "你", "好"]
        );
    }
}
