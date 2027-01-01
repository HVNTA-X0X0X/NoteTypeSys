//! What the buttons do to everything that is marked, over any number of paragraphs.

use super::{Act, ParaStyle};
use crate::engine::richtext::*;
use crate::engine::wordcraft::{
    DocBlock, ListKind, ParaProps, WordCraftState, indent, sort_paragraphs, toggle_list,
};

/// Paragraph, and the marked characters in it.
pub(super) type Part = (usize, usize, usize);

fn len(blocks: &[DocBlock], at: usize) -> Option<usize> {
    match blocks.get(at)? {
        DocBlock::Paragraph { text, .. } => Some(char_len(text)),
        _ => None,
    }
}

/// The marked paragraphs, or the one with the cursor.
pub(super) fn parts(wc: &WordCraftState, blocks: &[DocBlock]) -> Vec<Part> {
    let Some(cs) = wc.cross_sel.filter(|c| c.spans_multiple_blocks()) else {
        let at = wc.active_block_idx;
        let (a, b) = wc.active_sel;
        let (lo, hi) = (a.min(b), a.max(b));
        return (len(blocks, at).map(|n| (at, lo.min(n), hi.min(n))))
            .into_iter()
            .collect();
    };
    let ((b0, c0), (b1, c1)) = cs.ordered();
    let part = |i: usize| {
        let n = len(blocks, i)?;
        // Nothing of the last one is marked.
        if i == b1 && c1 == 0 {
            return None;
        }
        let from = if i == b0 { c0.min(n) } else { 0 };
        Some((i, from, if i == b1 { c1.min(n) } else { n }))
    };
    (b0..=b1).filter_map(part).collect()
}

/// Changes the letters of all parts. False if the act is not about letters.
pub(super) fn letters(
    blocks: &mut [DocBlock],
    parts: &[Part],
    act: &Act,
    default_pt: u8,
    painted: Option<CharStyle>,
) -> bool {
    if let Act::ChangeCase(mode) = act {
        for &(i, a, b) in parts {
            if let DocBlock::Paragraph { text, .. } = &mut blocks[i] {
                change_case(text, a, b, *mode);
            }
        }
        return true;
    }
    let all = match act {
        Act::Toggle(flag) => parts.iter().all(|&(i, a, b)| match &blocks[i] {
            DocBlock::Paragraph { text, runs, .. } => {
                let looks = decode_runs(runs, char_len(text));
                looks[a..b].iter().all(|l| l.has(*flag))
            }
            _ => true,
        }),
        Act::FormatPainter if painted.is_none() => return false,
        Act::Effect(..)
        | Act::LetterSpacing(_)
        | Act::Size(_)
        | Act::SizeDelta(_)
        | Act::Font(_)
        | Act::Color(_)
        | Act::Highlight(_)
        | Act::ClearFormat
        | Act::ResetLetters
        | Act::FormatPainter => false,
        _ => return false,
    };
    for &(i, a, b) in parts {
        let DocBlock::Paragraph {
            text, runs, props, ..
        } = &mut blocks[i]
        else {
            continue;
        };
        let mut looks = decode_runs(runs, char_len(text));
        for l in &mut looks[a..b] {
            restyle(l, act, all, default_pt, painted);
        }
        *runs = encode_runs(&looks);
        if matches!(act, Act::ClearFormat) {
            props.heading_level = 0;
            props.quote_bar = false;
        }
    }
    true
}

fn restyle(l: &mut CharStyle, act: &Act, all: bool, default_pt: u8, painted: Option<CharStyle>) {
    match act {
        Act::Toggle(flag) if all => l.flags &= !flag,
        Act::Toggle(flag) => {
            let clash = match *flag {
                SUPER => SUB,
                SUB => SUPER,
                _ => 0,
            };
            l.flags = (l.flags | flag) & !clash;
        }
        Act::Effect(mask, to) => {
            l.fx = (l.fx & !mask) | (to & mask);
            // Picking a kind of line below also draws one.
            if *mask == LINE {
                l.flags |= UNDERLINE;
            }
            if *mask == DOUBLE_STRIKE {
                l.flags = l.flags & !STRIKE | if *to == 0 { 0 } else { STRIKE };
            }
        }
        Act::LetterSpacing(v) => l.spacing = *v,
        Act::Size(v) => l.set_half_points(*v),
        Act::SizeDelta(d) => {
            let now = l.half_points(default_pt) as i16;
            l.set_half_points((now + i16::from(*d) * 2).clamp(12, 192) as u16);
        }
        Act::Font(id) => l.font = *id,
        Act::Color(c) => l.color = *c,
        Act::Highlight(c) => l.bg = *c,
        Act::ClearFormat | Act::ResetLetters => *l = CharStyle::default(),
        Act::FormatPainter => *l = painted.unwrap_or(*l),
        _ => {}
    }
}

/// Changes whole paragraphs. `None` if the act is not about them, else whether something changed.
pub(super) fn paragraphs(
    blocks: &mut [DocBlock],
    parts: &[Part],
    act: &Act,
    wc: &mut WordCraftState,
) -> Option<bool> {
    let at: Vec<usize> = parts.iter().map(|p| p.0).collect();
    let mut each = |edit: &dyn Fn(&mut ParaProps)| {
        for &i in &at {
            if let DocBlock::Paragraph { props, .. } = &mut blocks[i] {
                edit(props);
            }
        }
        !at.is_empty()
    };
    let (scheme, counts) = (wc.list_scheme, &mut wc.list_counts);
    Some(match act {
        Act::Align(v) => each(&|p| p.align = Some(*v)),
        Act::Spacing(v) => each(&|p| p.line_spacing = Some(*v)),
        Act::ResetParagraph => each(&|p| {
            *p = ParaProps {
                heading_level: p.heading_level,
                quote_bar: p.quote_bar,
                ..Default::default()
            }
        }),
        Act::Preset(style) => {
            for &i in &at {
                if let DocBlock::Paragraph {
                    text, runs, props, ..
                } = &mut blocks[i]
                {
                    let sig = style.signature();
                    let mut looks = decode_runs(runs, char_len(text));
                    for c in &mut looks {
                        c.size_pt = sig.size_pt;
                        c.flags = sig.flags;
                        c.color = sig.color;
                        c.font = sig.font;
                        c.bg = sig.bg;
                    }
                    *runs = encode_runs(&looks);
                    props.heading_level = match style {
                        ParaStyle::Heading(n @ 1..=3) => *n,
                        ParaStyle::Title => 4,
                        _ => 0,
                    };
                    props.quote_bar = matches!(style, ParaStyle::Quote);
                }
            }
            wc.typing_style = None;
            !at.is_empty()
        }
        Act::Bullet => toggle_list(blocks, &at, ListKind::Bullet, counts),
        Act::Number => toggle_list(blocks, &at, ListKind::Number(scheme), counts),
        Act::Check => toggle_list(blocks, &at, ListKind::Check, counts),
        Act::Indent => indent(blocks, &at, true, scheme, counts),
        Act::Outdent => indent(blocks, &at, false, scheme, counts),
        Act::HangingIndent => each(&|p| {
            if p.first_line_mm < -0.5 {
                p.first_line_mm = 0.0;
            } else {
                if p.indent_left_mm < 12.7 {
                    p.indent_left_mm = 12.7;
                }
                p.first_line_mm = -12.7;
            }
        }),
        Act::SortAlpha(up) => {
            let some = if at.len() > 1 { &at[..] } else { &[] };
            sort_paragraphs(blocks, some, at.first().copied()?, !up)
        }
        _ => return None,
    })
}

/// lower case, Every Word, UPPER CASE, and again.
pub(super) fn next_case(words: &str) -> u8 {
    let mut letters = words.chars().filter(|c| c.is_alphabetic());
    if letters.clone().all(char::is_lowercase) {
        2
    } else if letters.clone().count() > 1 && letters.all(char::is_uppercase) {
        1
    } else {
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::wordcraft::CrossBlockSelection;

    fn setup() -> (WordCraftState, Vec<DocBlock>) {
        let mut wc = WordCraftState::default();
        wc.cross_sel = Some(CrossBlockSelection {
            anchor_block: 3,
            anchor_char: 2,
            focus_block: 0,
            focus_char: 1,
        });
        let one = |(i, t): (usize, &&str)| DocBlock::Paragraph {
            id: i as u32,
            text: (*t).into(),
            runs: Vec::new(),
            props: ParaProps::default(),
        };
        let mut blocks: Vec<_> = ["bcd", "a", "xyz"].iter().enumerate().map(one).collect();
        blocks.insert(1, DocBlock::PageBreak { id: 9 });
        (wc, blocks)
    }

    fn bold(blocks: &[DocBlock]) -> Vec<String> {
        let one = |b: &DocBlock| match b {
            DocBlock::Paragraph { text, runs, .. } => decode_runs(runs, char_len(text))
                .iter()
                .map(|l| if l.has(BOLD) { 'b' } else { '-' })
                .collect(),
            _ => String::new(),
        };
        blocks.iter().map(one).collect()
    }

    #[test]
    fn letters_change_in_every_marked_paragraph() {
        let (wc, mut blocks) = setup();
        let marked = parts(&wc, &blocks);
        assert_eq!(marked, [(0, 1, 3), (2, 0, 1), (3, 0, 2)]);
        let act = Act::Toggle(BOLD);
        letters(&mut blocks, &[(2, 0, 1)], &act, 11, None);
        // One is bold already: all become bold, and only then none.
        letters(&mut blocks, &marked, &act, 11, None);
        assert_eq!(bold(&blocks), ["-bb", "", "b", "bb-"]);
        letters(&mut blocks, &marked, &act, 11, None);
        assert_eq!(bold(&blocks), ["---", "", "-", "---"]);
        assert!(letters(&mut blocks, &marked, &Act::Size(30), 11, None));
        assert!(matches!(&blocks[2], DocBlock::Paragraph { runs, .. }
            if runs[0].1.points() == Some(15.0)));
        assert!(!letters(&mut blocks, &marked, &Act::Indent, 11, None));
    }

    #[test]
    fn paragraph_looks_are_for_the_marked_ones_only() {
        let (mut wc, mut blocks) = setup();
        wc.cross_sel = None;
        wc.active_block_idx = 2;
        let one = parts(&wc, &blocks);
        assert_eq!(
            paragraphs(&mut blocks, &one, &Act::Align(1), &mut wc),
            Some(true)
        );
        paragraphs(&mut blocks, &one, &Act::Spacing(2.0), &mut wc);
        let props = |b: &DocBlock| match b {
            DocBlock::Paragraph { props, .. } => (props.align, props.line_spacing),
            _ => (None, None),
        };
        assert_eq!(props(&blocks[0]), (None, None));
        assert_eq!(props(&blocks[2]), (Some(1), Some(2.0)));
        let (mut wc, _) = setup();
        let all = parts(&wc, &blocks);
        paragraphs(&mut blocks, &all, &Act::SortAlpha(true), &mut wc);
        assert!(matches!(&blocks[0], DocBlock::Paragraph { text, .. } if text == "a"));
        paragraphs(&mut blocks, &all, &Act::Bullet, &mut wc);
        assert!(matches!(&blocks[3], DocBlock::Paragraph { text, .. } if text == "• xyz"));
    }

    #[test]
    fn case_goes_round() {
        assert_eq!(
            [next_case("ab c"), next_case("Ab C"), next_case("AB C")],
            [2, 0, 1]
        );
    }
}
