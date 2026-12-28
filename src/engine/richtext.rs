//! Rich text document engine (Word-style character formatting over a plain `String`).
//!
//! The text lives in a normal `String` (so egui's native caret, selection, IME and clipboard
//! all keep working) and a parallel `Vec<CharStyle>` holds one style per character. After each
//! edit the attribute vector is re-synced by diffing old/new text.

use serde::{Deserialize, Serialize};

pub const BOLD: u8 = 1;
pub const ITALIC: u8 = 2;
pub const UNDERLINE: u8 = 4;
pub const STRIKE: u8 = 8;
pub const SUPER: u8 = 16;
pub const SUB: u8 = 32;
/// Half a point more than `size_pt`, for sizes like 10.5.
pub const HALF: u8 = 64;
/// Small letters are drawn as small capitals.
pub const SMALL_CAPS: u8 = 128;
/// How large a small capital is.
pub const SMALL_CAP: f32 = 0.8;

/// A small letter as the capital it is drawn as. The number of letters stays the same.
pub fn small_cap(c: char) -> Option<char> {
    let mut up = c.is_lowercase().then(|| c.to_uppercase())?;
    let first = up.next()?;
    up.next().is_none().then_some(first)
}

/// The parts of `s` drawn as they are and those drawn as small capitals.
pub fn small_cap_parts(s: &str) -> Vec<(bool, String)> {
    let mut out: Vec<(bool, String)> = Vec::new();
    for c in s.chars() {
        let cap = small_cap(c);
        let shown = cap.unwrap_or(c);
        match out.last_mut() {
            Some((small, t)) if *small == cap.is_some() => t.push(shown),
            _ => out.push((cap.is_some(), shown.to_string())),
        }
    }
    out
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct CharStyle {
    pub flags: u8,
    /// Point size, 0 = document default.
    pub size_pt: u8,
    /// See [`font_name`], 0 = document default.
    #[serde(with = "font_by_name")]
    pub font: u16,
    /// 0 = automatic, else 0xFF000000 | rgb.
    pub color: u32,
    /// 0 = none, else 0xFF000000 | rgb.
    pub bg: u32,
    /// Letter spacing in tenths of a point (negative = condensed).
    #[serde(default)]
    pub spacing: i8,
    /// [`CAPS`] and the like, and the kind of line below in the bits of [`LINE`].
    #[serde(default, skip_serializing_if = "no_fx")]
    pub fx: u16,
}

fn no_fx(fx: &u16) -> bool {
    *fx == 0
}

/// Letters are drawn as capitals of full size.
pub const CAPS: u16 = 1;
pub const DOUBLE_STRIKE: u16 = 2;
/// Seen while writing, but neither printed nor exported as a PDF.
pub const HIDDEN: u16 = 4;
/// How the line below looks: one of [`LINES`], 0 for a plain one.
pub const LINE: u16 = 0x70;
/// The lines below as Word names them, in the order of their numbers.
pub const LINES: [&str; 6] = ["single", "double", "dotted", "dash", "wave", "thick"];

impl CharStyle {
    /// Which of [`LINES`] is drawn below, if any.
    pub fn line_below(&self) -> Option<usize> {
        let kind = usize::from((self.fx & LINE) >> 4).min(LINES.len() - 1);
        self.has(UNDERLINE).then_some(kind)
    }

    pub fn set_line_below(&mut self, kind: usize) {
        self.flags |= UNDERLINE;
        self.fx = (self.fx & !LINE) | ((kind as u16) << 4 & LINE);
    }

    pub fn has(&self, f: u8) -> bool {
        self.flags & f != 0
    }

    /// The size in half points, `default_pt` when the letters have none of their own.
    pub fn half_points(&self, default_pt: u8) -> u16 {
        if self.size_pt == 0 {
            u16::from(default_pt) * 2
        } else {
            u16::from(self.size_pt) * 2 + u16::from(self.has(HALF))
        }
    }

    pub fn set_half_points(&mut self, halves: u16) {
        self.size_pt = (halves / 2).clamp(1, 255) as u8;
        self.flags = self.flags & !HALF | if halves % 2 == 1 { HALF } else { 0 };
    }

    /// The size in points, if the letters have their own.
    pub fn points(&self) -> Option<f32> {
        (self.size_pt > 0).then(|| f32::from(self.half_points(0)) / 2.0)
    }
}

pub fn rgb_u32(c: [u8; 3]) -> u32 {
    0xFF00_0000 | (c[0] as u32) << 16 | (c[1] as u32) << 8 | c[2] as u32
}
pub fn u32_rgb(v: u32) -> [u8; 3] {
    [(v >> 16) as u8, (v >> 8) as u8, v as u8]
}

/// Document-level layout settings.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct FlowMeta {
    /// 0 left, 1 center, 2 right, 3 justify
    pub align: u8,
    pub line_spacing: f32,
    #[serde(with = "font_by_name")]
    pub default_font: u16,
    pub default_size_pt: u8,
    /// 0 white, 1 cream, 2 dark
    pub paper: u8,
}

impl Default for FlowMeta {
    fn default() -> Self {
        Self {
            align: 0,
            line_spacing: 1.15,
            default_font: 2,
            default_size_pt: 11,
            paper: 0,
        }
    }
}

/// Run-length encoded attributes for storage.
pub type AttrRuns = Vec<(u32, CharStyle)>;

pub fn encode_runs(attrs: &[CharStyle]) -> AttrRuns {
    let mut out: AttrRuns = Vec::new();
    for a in attrs {
        match out.last_mut() {
            Some((n, s)) if s == a => *n += 1,
            _ => out.push((1, *a)),
        }
    }
    out
}

pub fn decode_runs(runs: &[(u32, CharStyle)], len: usize) -> Vec<CharStyle> {
    let mut v = Vec::with_capacity(len);
    for (n, s) in runs {
        v.extend(std::iter::repeat_n(*s, *n as usize));
    }
    v.resize(len, CharStyle::default());
    v
}

/// Return the style at `char_idx` in O(runs) time with zero heap allocations.
pub fn style_at(runs: &[(u32, CharStyle)], char_idx: usize) -> CharStyle {
    let mut pos = 0usize;
    for &(n, s) in runs {
        let next = pos.saturating_add(n as usize);
        if char_idx < next {
            return s;
        }
        pos = next;
    }
    CharStyle::default()
}

pub fn char_len(s: &str) -> usize {
    s.chars().count()
}

fn byte_of(s: &str, char_idx: usize) -> usize {
    s.char_indices()
        .nth(char_idx)
        .map(|(b, _)| b)
        .unwrap_or(s.len())
}

/// Re-sync `attrs` after `old` became `new` with zero heap allocations. Inserted characters take
/// `typing` if set, else the style of the character before the edit point (or after it at the start).
pub fn sync_attrs(old: &str, new: &str, attrs: &mut Vec<CharStyle>, typing: Option<CharStyle>) {
    if old == new {
        attrs.resize(char_len(old), CharStyle::default());
        return;
    }

    // SIMD-friendly byte common prefix, stepped back to a valid UTF-8 char boundary.
    let ob = old.as_bytes();
    let nb = new.as_bytes();
    let mut prefix_b = ob.iter().zip(nb.iter()).take_while(|(a, b)| a == b).count();
    while prefix_b > 0 && (!old.is_char_boundary(prefix_b) || !new.is_char_boundary(prefix_b)) {
        prefix_b -= 1;
    }
    let p = char_len(&old[..prefix_b]);

    let mut ro_it = old[prefix_b..].chars().rev();
    let mut rn_it = new[prefix_b..].chars().rev();
    let mut s = 0usize;
    let mut rem_o = 0usize;
    let mut rem_n = 0usize;
    loop {
        match (ro_it.next(), rn_it.next()) {
            (Some(co), Some(cn)) if co == cn => s += 1,
            (Some(_), Some(_)) => {
                rem_o = 1 + ro_it.count();
                rem_n = 1 + rn_it.count();
                break;
            }
            (Some(_), None) => {
                rem_o = 1 + ro_it.count();
                break;
            }
            (None, Some(_)) => {
                rem_n = 1 + rn_it.count();
                break;
            }
            (None, None) => break,
        }
    }

    let o_len = p + s + rem_o;
    let n_len = p + s + rem_n;
    attrs.resize(o_len, CharStyle::default());
    let inherit = typing.unwrap_or_else(|| {
        if p > 0 {
            attrs[p - 1]
        } else {
            attrs.first().copied().unwrap_or_default()
        }
    });
    if rem_o == 0 && rem_n == 1 && p == attrs.len() {
        attrs.push(inherit);
    } else {
        attrs.splice(p..p + rem_o, std::iter::repeat_n(inherit, rem_n));
        attrs.resize(n_len, inherit);
    }
}

/// Replace chars `[a, b)` with `ins`, giving the new text `style`. Keeps `attrs` in step.
pub fn replace_range(
    text: &mut String,
    attrs: &mut Vec<CharStyle>,
    a: usize,
    b: usize,
    ins: &str,
    style: CharStyle,
) {
    let len = char_len(text);
    let (a, b) = (a.min(len), b.min(len).max(a.min(len)));
    let (ba, bb) = (byte_of(text, a), byte_of(text, b));
    text.replace_range(ba..bb, ins);
    attrs.resize(len, CharStyle::default());
    attrs.splice(a..b, std::iter::repeat_n(style, char_len(ins)));
}

/// Apply `f` to every style in `[a, b)`.
pub fn modify_range(attrs: &mut [CharStyle], a: usize, b: usize, f: impl Fn(&mut CharStyle)) {
    for s in attrs.iter_mut().take(b).skip(a) {
        f(s);
    }
}

/// Start/end (char idx, end exclusive of '\n') of every line touched by `[a, b]`.
pub fn lines_in(text: &str, a: usize, b: usize) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut start = 0;
    for (idx, c) in text.chars().chain(std::iter::once('\n')).enumerate() {
        if c == '\n' {
            let end = idx;
            // line [start, end] touches selection if start <= b && end >= a
            if start <= b && end >= a {
                out.push((start, end));
            }
            start = idx + 1;
        }
    }
    out
}

pub fn line_prefix(line: &str) -> Option<(&'static str, usize)> {
    for p in ["• ", "◦ ", "▪ ", "[ ] ", "[x] "] {
        if line.starts_with(p) {
            return Some((p, p.chars().count()));
        }
    }
    if let Some((head, _)) = line.split_once(". ")
        && !head.is_empty()
        && head.len() <= 12
    {
        // Decimal & hierarchical numbers (`1. `, `1.1. `, `1.1.1. `)
        if head.chars().all(|c| c.is_ascii_digit() || c == '.')
            && head.chars().any(|c| c.is_ascii_digit())
        {
            return Some(("N. ", head.len() + 2));
        }
        // Lowercase roman numerals (`i. `, `ii. `, `iii. `, `iv. `, `v. `, ...)
        if head
            .chars()
            .all(|c| matches!(c, 'i' | 'v' | 'x' | 'l' | 'c'))
            && head.len() <= 6
        {
            return Some(("i. ", head.len() + 2));
        }
        // Lowercase alpha (`a. ` .. `z. `)
        if head.len() == 1 && head.as_bytes()[0].is_ascii_lowercase() {
            return Some(("a. ", 3));
        }
    }
    None
}

/// Change the case of chars `[a, b)` in place (char count is preserved so styles stay aligned).
pub fn change_case(text: &mut String, a: usize, b: usize, mode: u8) {
    let chars: Vec<char> = text.chars().collect();
    let mut out: Vec<char> = chars.clone();
    let mut start_of_sentence = true;
    let mut start_of_word = true;
    for i in a..b.min(chars.len()) {
        let c = chars[i];
        let one = |it: &mut dyn Iterator<Item = char>| it.next().unwrap_or(c);
        out[i] = match mode {
            0 => one(&mut c.to_uppercase()),
            1 => one(&mut c.to_lowercase()),
            2 => {
                if start_of_word {
                    one(&mut c.to_uppercase())
                } else {
                    one(&mut c.to_lowercase())
                }
            }
            3 => {
                if start_of_sentence && c.is_alphabetic() {
                    one(&mut c.to_uppercase())
                } else {
                    one(&mut c.to_lowercase())
                }
            }
            _ => {
                if c.is_uppercase() {
                    one(&mut c.to_lowercase())
                } else {
                    one(&mut c.to_uppercase())
                }
            }
        };
        if c.is_alphabetic() {
            start_of_sentence = false;
        }
        if matches!(c, '.' | '!' | '?' | '\n') {
            start_of_sentence = true;
        }
        start_of_word = !c.is_alphanumeric();
    }
    *text = out.into_iter().collect();
}

#[cfg(test)]
/// (word count, char count, reading minutes at 230 wpm)
pub fn stats(text: &str) -> (usize, usize, f32) {
    let w = text.split_whitespace().count();
    (
        w,
        text.chars().filter(|c| !c.is_whitespace()).count(),
        w as f32 / 230.0,
    )
}

/// How to search: plain text, whole words, or a regular expression.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct FindOpts {
    pub match_case: bool,
    pub whole_word: bool,
    pub regex: bool,
}

fn build_regex(needle: &str, o: FindOpts) -> Result<regex::Regex, String> {
    use std::cell::RefCell;
    type RegKey = (String, bool, bool, bool);
    thread_local! {
        static CACHE: RefCell<Vec<(RegKey, Result<regex::Regex, String>)>> = const { RefCell::new(Vec::new()) };
    }
    CACHE.with(|c| {
        let mut list = c.borrow_mut();
        if let Some(pos) = list.iter().position(|(k, _)| {
            k.1 == o.match_case && k.2 == o.whole_word && k.3 == o.regex && k.0 == needle
        }) {
            if pos + 1 != list.len() {
                let entry = list.remove(pos);
                let res = entry.1.clone();
                list.push(entry);
                return res;
            }
            return list[pos].1.clone();
        }
        let key: RegKey = (needle.to_owned(), o.match_case, o.whole_word, o.regex);
        let mut pat = if o.regex {
            needle.to_owned()
        } else {
            regex::escape(needle)
        };
        if o.whole_word {
            pat = format!(r"\b(?:{pat})\b");
        }
        let res = regex::RegexBuilder::new(&pat)
            .case_insensitive(!o.match_case)
            .multi_line(true)
            .size_limit(1 << 20)
            .build()
            .map_err(|e| {
                // Show only the first line of the engine's explanation.
                e.to_string()
                    .lines()
                    .last()
                    .unwrap_or("invalid pattern")
                    .trim()
                    .to_owned()
            });
        if list.len() >= 16 {
            let _ = list.swap_remove(0);
        }
        list.push((key, res.clone()));
        res
    })
}

/// Advances a byte offset to a char offset monotonically without allocating a full lookup table.
struct CharOffsetCursor<'a> {
    s: &'a str,
    byte: usize,
    ch: usize,
}

impl<'a> CharOffsetCursor<'a> {
    fn new(s: &'a str) -> Self {
        Self { s, byte: 0, ch: 0 }
    }

    fn advance_to(&mut self, target_byte: usize) -> usize {
        if target_byte > self.byte {
            self.ch += self.s[self.byte..target_byte].chars().count();
            self.byte = target_byte;
        }
        self.ch
    }
}

/// Char-range matches of `needle`, plain, whole-word or regex. An invalid pattern is an error
/// (shown beside the find box); an empty needle matches nothing; empty regex matches are skipped.
/// Precompiled search matcher reused across thousands of spans with zero per-span allocations.
/// Expand Latin typographic ligatures (U+FB00..=U+FB06) and strip invisible soft hyphens (U+00AD)
/// so searching `"office"` finds `"o\u{FB03}ce"` and `"example"` finds `"ex\u{00AD}ample"`.
#[inline]
pub fn expand_ligature(c: char) -> Option<&'static str> {
    match c {
        '\u{FB00}' => Some("ff"),
        '\u{FB01}' => Some("fi"),
        '\u{FB02}' => Some("fl"),
        '\u{FB03}' => Some("ffi"),
        '\u{FB04}' => Some("ffl"),
        '\u{FB05}' | '\u{FB06}' => Some("st"),
        _ => None,
    }
}

#[inline]
fn needs_search_normalization(text: &str) -> bool {
    !text.is_ascii()
        && text
            .chars()
            .any(|c| c == '\u{00AD}' || ('\u{FB00}'..='\u{FB06}').contains(&c))
}

fn normalize_query_for_search(needle: &str) -> std::borrow::Cow<'_, str> {
    if !needs_search_normalization(needle) {
        return std::borrow::Cow::Borrowed(needle);
    }
    let mut out = String::with_capacity(needle.len() + 8);
    for c in needle.chars() {
        if c == '\u{00AD}' {
            continue;
        }
        if let Some(exp) = expand_ligature(c) {
            out.push_str(exp);
        } else {
            out.push(c);
        }
    }
    std::borrow::Cow::Owned(out)
}

pub struct CompiledQuery {
    re: regex::Regex,
    min_bytes: usize,
    is_regex: bool,
}

impl CompiledQuery {
    pub fn compile(needle: &str, o: FindOpts) -> Result<Self, String> {
        let norm = if o.regex {
            std::borrow::Cow::Borrowed(needle)
        } else {
            normalize_query_for_search(needle)
        };
        let re = build_regex(&norm, o)?;
        let min_bytes = if !o.regex && norm.is_ascii() {
            norm.len()
        } else {
            1
        };
        Ok(Self {
            re,
            min_bytes,
            is_regex: o.regex,
        })
    }

    /// Populate `out` (cleared first) with `(char_start, char_end)` matches in `text`.
    /// Uses a zero-allocation SIMD fast path for normal text, and automatically maps matches back
    /// through ligature expansion (U+FB00..=U+FB06) and soft hyphens (U+00AD) when present.
    pub fn find_into(&self, text: &str, out: &mut Vec<(usize, usize)>) {
        out.clear();
        if text.is_empty() {
            return;
        }
        if !self.is_regex && needs_search_normalization(text) {
            let mut folded = String::with_capacity(text.len() + 16);
            // Maps each byte offset in `folded` back to its owning original char index in `text`.
            let mut byte_to_char: Vec<usize> = Vec::with_capacity(text.len() + 16);
            let mut orig_total_chars = 0usize;
            for (ci, c) in text.chars().enumerate() {
                orig_total_chars = ci + 1;
                if c == '\u{00AD}' {
                    continue;
                }
                if let Some(exp) = expand_ligature(c) {
                    folded.push_str(exp);
                    for _ in 0..exp.len() {
                        byte_to_char.push(ci);
                    }
                } else {
                    let mut buf = [0u8; 4];
                    let enc = c.encode_utf8(&mut buf);
                    folded.push_str(enc);
                    for _ in 0..enc.len() {
                        byte_to_char.push(ci);
                    }
                }
            }
            if folded.len() < self.min_bytes {
                return;
            }
            for m in self.re.find_iter(&folded) {
                if m.start() < m.end()
                    && let (Some(&s), Some(&e_last)) =
                        (byte_to_char.get(m.start()), byte_to_char.get(m.end() - 1))
                {
                    out.push((s, (e_last + 1).min(orig_total_chars)));
                }
            }
            return;
        }
        if text.len() < self.min_bytes {
            return;
        }
        let mut cur = CharOffsetCursor::new(text);
        for m in self.re.find_iter(text) {
            if m.start() != m.end() {
                let s = cur.advance_to(m.start());
                let e = cur.advance_to(m.end());
                out.push((s, e));
            }
        }
    }
}

pub fn find_matches(text: &str, needle: &str, o: FindOpts) -> Result<Vec<(usize, usize)>, String> {
    if needle.is_empty() {
        return Ok(Vec::new());
    }
    let compiled = CompiledQuery::compile(needle, o)?;
    let mut out = Vec::new();
    compiled.find_into(text, &mut out);
    Ok(out)
}

/// Replace every match, keeping formatting aligned. In regex mode `$1` and `${name}` expand to
/// captures. Returns how many were replaced.
#[cfg(test)]
pub fn replace_matches(
    text: &mut String,
    attrs: &mut Vec<CharStyle>,
    needle: &str,
    with: &str,
    o: FindOpts,
) -> Result<usize, String> {
    replace_formatted(text, attrs, needle, with, o, FormatFind::default())
}

/// What the letters must look like to be found, and how the new ones are to look.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FormatFind {
    /// Flags a match must have.
    pub only: u8,
    /// Flags the replacement gets.
    pub add: u8,
    pub mark: bool,
}

impl FormatFind {
    pub fn finds(self, at: Option<&CharStyle>) -> bool {
        self.only == 0 || at.is_some_and(|s| s.flags & self.only == self.only)
    }

    pub const fn changes(self) -> bool {
        self.add != 0 || self.mark
    }

    pub fn applied(self, mut style: CharStyle) -> CharStyle {
        style.flags |= self.add;
        if self.mark {
            style.bg = 0xFFFF_E566;
        }
        style
    }
}

/// [`replace_matches`] with formatting. An empty replacement with a format only formats.
pub fn replace_formatted(
    text: &mut String,
    attrs: &mut Vec<CharStyle>,
    needle: &str,
    with: &str,
    o: FindOpts,
    format: FormatFind,
) -> Result<usize, String> {
    if needle.is_empty() {
        return Ok(0);
    }
    let re = build_regex(needle, o)?;
    let mut edits: Vec<(usize, usize, String)> = Vec::new();
    {
        let mut cur = CharOffsetCursor::new(text.as_str());
        for caps in re.captures_iter(text.as_str()) {
            let Some(m) = caps.get(0) else {
                continue;
            };
            if m.start() == m.end() {
                continue;
            }
            let s = cur.advance_to(m.start());
            let e = cur.advance_to(m.end());
            if !format.finds(attrs.get(s)) {
                continue;
            }
            let mut rep = String::new();
            if with.is_empty() && format.changes() {
                rep.push_str(m.as_str());
            } else if o.regex {
                caps.expand(with, &mut rep);
            } else {
                rep.push_str(with);
            }
            edits.push((s, e, rep));
        }
    }
    let n = edits.len();
    // Back to front, so earlier char positions stay valid.
    for (a, b, rep) in edits.into_iter().rev() {
        let st = format.applied(attrs.get(a).copied().unwrap_or_default());
        replace_range(text, attrs, a, b, &rep, st);
    }
    Ok(n)
}

#[cfg(test)]
/// Char-index matches of `needle` in `text`.
pub fn find_all(text: &str, needle: &str, match_case: bool) -> Vec<(usize, usize)> {
    if needle.is_empty() {
        return Vec::new();
    }
    let fold = |c: char| {
        if match_case {
            c
        } else {
            c.to_lowercase().next().unwrap_or(c)
        }
    };
    let h: Vec<char> = text.chars().map(fold).collect();
    let n: Vec<char> = needle.chars().map(fold).collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i + n.len() <= h.len() {
        if h[i..i + n.len()] == n[..] {
            out.push((i, i + n.len()));
            i += n.len();
        } else {
            i += 1;
        }
    }
    out
}

#[cfg(test)]
pub fn replace_all(
    text: &mut String,
    attrs: &mut Vec<CharStyle>,
    needle: &str,
    with: &str,
    match_case: bool,
) -> usize {
    let ms = find_all(text, needle, match_case);
    for &(a, b) in ms.iter().rev() {
        let st = attrs.get(a).copied().unwrap_or_default();
        replace_range(text, attrs, a, b, with, st);
    }
    ms.len()
}

// ---------------------------------------------------------------------------------------------
// Export
// ---------------------------------------------------------------------------------------------

fn runs_of(text: &str, attrs: &[CharStyle]) -> Vec<(String, CharStyle)> {
    let mut out: Vec<(String, CharStyle)> = Vec::new();
    for (i, c) in text.chars().enumerate() {
        let st = attrs.get(i).copied().unwrap_or_default();
        match out.last_mut() {
            Some((s, ls)) if *ls == st => s.push(c),
            _ => out.push((c.to_string(), st)),
        }
    }
    out
}

/// Fonts with a number of their own, which older documents use. All others get one from
/// [`NAMED`] on, which holds until the program ends; files keep their names.
const FIXED: [(u16, &str); 10] = [
    (1, "Consolas"),
    (2, "Calibri"),
    (3, "Arial"),
    (4, "Times New Roman"),
    (5, "Georgia"),
    (6, "Segoe UI"),
    (7, "Courier New"),
    (8, "Allo"),
    (9, "SF Pro Text"),
    (10, "SF Pro Display"),
];
pub const NAMED: u16 = 100;
static NAMES: std::sync::RwLock<Vec<&'static str>> = std::sync::RwLock::new(Vec::new());

pub fn font_name(id: u16) -> &'static str {
    if let Some(at) = id.checked_sub(NAMED) {
        let names = NAMES.read().unwrap_or_else(|e| e.into_inner());
        return names.get(usize::from(at)).copied().unwrap_or("Calibri");
    }
    FIXED.iter().find(|f| f.0 == id).map_or("Calibri", |f| f.1)
}

/// The number of the font called `name`. 0 if there is no name.
pub fn font_id(name: &str) -> u16 {
    let name = name.trim();
    if name.is_empty() {
        return 0;
    }
    if let Some(f) = FIXED.iter().find(|f| f.1.eq_ignore_ascii_case(name)) {
        return f.0;
    }
    let mut names = NAMES.write().unwrap_or_else(|e| e.into_inner());
    let at = names.iter().position(|n| n.eq_ignore_ascii_case(name));
    let at = at.unwrap_or_else(|| {
        // A damaged file must not fill the memory with names.
        if names.len() < 20_000 {
            names.push(Box::leak(name.to_owned().into_boxed_str()));
        }
        names.len() - 1
    });
    NAMED + at as u16
}

/// Fixed numbers are written as before, all other fonts by name.
mod font_by_name {
    use serde::{Deserialize, Deserializer, Serializer};

    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Font {
        Number(u16),
        Name(String),
    }

    pub fn serialize<S: Serializer>(id: &u16, to: S) -> Result<S::Ok, S::Error> {
        match *id {
            id if id < super::NAMED => to.serialize_u16(id),
            id => to.serialize_str(super::font_name(id)),
        }
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(from: D) -> Result<u16, D::Error> {
        Ok(match Font::deserialize(from)? {
            Font::Number(id) => id,
            Font::Name(name) => super::font_id(&name),
        })
    }
}

pub fn to_html(
    title: &str,
    text: &str,
    attrs: &[CharStyle],
    meta: &FlowMeta,
    hyphenate: bool,
) -> String {
    use std::fmt::Write as _;
    let write_esc = |out: &mut String, s: &str, convert_ws: bool| {
        for c in s.chars() {
            match c {
                '&' => out.push_str("&amp;"),
                '<' => out.push_str("&lt;"),
                '>' => out.push_str("&gt;"),
                '\n' if convert_ws => out.push_str("</p><p>"),
                '\t' if convert_ws => out.push_str("&emsp;"),
                _ => out.push(c),
            }
        }
    };
    let align = ["left", "center", "right", "justify"][meta.align.min(3) as usize];
    let mut h = String::with_capacity(text.len().saturating_mul(2) + 256);
    h.push_str("<!DOCTYPE html><html lang=\"en\"><head><meta charset=\"utf-8\"><title>");
    write_esc(&mut h, title, false);
    let _ = write!(
        h,
        "</title></head><body style=\"font-family:'{}';font-size:{}pt;line-height:{};text-align:{};max-width:780px;margin:40px auto{}\"><p>",
        font_name(meta.default_font),
        meta.default_size_pt,
        meta.line_spacing,
        align,
        if hyphenate { ";hyphens:auto" } else { "" }
    );
    let mut css = String::with_capacity(96);
    for (s, st) in runs_of(text, attrs) {
        css.clear();
        if st.size_pt != 0 {
            let _ = write!(css, "font-size:{}pt;", st.size_pt);
        }
        if st.font != 0 {
            let _ = write!(css, "font-family:'{}';", font_name(st.font));
        }
        if st.color != 0 {
            let c = u32_rgb(st.color);
            let _ = write!(css, "color:#{:02x}{:02x}{:02x};", c[0], c[1], c[2]);
        }
        if st.bg != 0 {
            let c = u32_rgb(st.bg);
            let _ = write!(css, "background:#{:02x}{:02x}{:02x};", c[0], c[1], c[2]);
        }
        if st.spacing != 0 {
            let _ = write!(css, "letter-spacing:{}pt;", st.spacing as f32 / 10.0);
        }
        if st.has(SUPER) {
            css.push_str("vertical-align:super;font-size:0.65em;");
        }
        if st.has(SUB) {
            css.push_str("vertical-align:sub;font-size:0.65em;");
        }
        match (st.has(UNDERLINE), st.has(STRIKE)) {
            (true, true) => css.push_str("text-decoration:underline line-through;"),
            (true, false) => css.push_str("text-decoration:underline;"),
            (false, true) => css.push_str("text-decoration:line-through;"),
            (false, false) => {}
        }
        if st.has(BOLD) {
            css.push_str("font-weight:bold;");
        }
        if st.has(ITALIC) {
            css.push_str("font-style:italic;");
        }
        let _ = write!(h, "<span style=\"{css}\">");
        write_esc(&mut h, &s, true);
        h.push_str("</span>");
    }
    h.push_str("</p></body></html>");
    h
}

pub fn to_rtf(text: &str, attrs: &[CharStyle], meta: &FlowMeta) -> String {
    use std::fmt::Write as _;
    let mut colors: Vec<u32> = Vec::new();
    let color_idx = |c: u32, colors: &mut Vec<u32>| -> usize {
        if let Some(i) = colors.iter().position(|x| *x == c) {
            i + 1
        } else {
            colors.push(c);
            colors.len()
        }
    };
    let mut body = String::with_capacity(text.len().saturating_mul(2) + 64);
    let align = ["\\ql", "\\qc", "\\qr", "\\qj"][meta.align.min(3) as usize];
    let _ = write!(
        body,
        "\\pard{align}\\sl{} \\slmult1 ",
        (meta.line_spacing * 240.0) as i32
    );
    for (s, st) in runs_of(text, attrs) {
        let fid = if st.font == 0 {
            meta.default_font
        } else {
            st.font
        } as usize;
        let size = if st.size_pt == 0 {
            meta.default_size_pt
        } else {
            st.size_pt
        };
        let _ = write!(body, "{{\\f{fid}\\fs{}", size as u32 * 2);
        if st.has(BOLD) {
            body.push_str("\\b");
        }
        if st.has(ITALIC) {
            body.push_str("\\i");
        }
        if st.has(UNDERLINE) {
            body.push_str("\\ul");
        }
        if st.has(STRIKE) {
            body.push_str("\\strike");
        }
        if st.has(SUPER) {
            body.push_str("\\super");
        }
        if st.has(SUB) {
            body.push_str("\\sub");
        }
        if st.spacing != 0 {
            let _ = write!(body, "\\expndtw{}", st.spacing as i32 * 2);
        }
        if st.color != 0 {
            let i = color_idx(st.color, &mut colors);
            let _ = write!(body, "\\cf{i}");
        }
        if st.bg != 0 {
            let i = color_idx(st.bg, &mut colors);
            let _ = write!(body, "\\highlight{i}");
        }
        body.push(' ');
        for c in s.chars() {
            match c {
                '\\' => body.push_str("\\\\"),
                '{' => body.push_str("\\{"),
                '}' => body.push_str("\\}"),
                '\n' => body.push_str("\\par\n"),
                '\t' => body.push_str("\\tab "),
                c if (c as u32) < 128 => body.push(c),
                c => {
                    let mut buf = [0u16; 2];
                    for u in c.encode_utf16(&mut buf) {
                        let _ = write!(body, "\\u{}?", *u as i16);
                    }
                }
            }
        }
        body.push('}');
    }
    let mut rtf = String::with_capacity(body.len() + 256);
    rtf.push_str("{\\rtf1\\ansi\\deff2{\\fonttbl");
    let used: std::collections::BTreeSet<u16> = attrs.iter().map(|a| a.font).collect();
    for id in (0..8).chain(used.into_iter().filter(|id| *id > 7)) {
        let _ = write!(rtf, "{{\\f{id}\\fnil {};}}", font_name(id));
    }
    rtf.push_str("}{\\colortbl;");
    for c in &colors {
        let c = u32_rgb(*c);
        let _ = write!(rtf, "\\red{}\\green{}\\blue{};", c[0], c[1], c[2]);
    }
    rtf.push('}');
    rtf.push_str(&body);
    rtf.push('}');
    rtf
}

/// Clean extracted PDF / OCR text: fix ligatures and smart punctuation, join hyphenated line
/// breaks, and unwrap artificial hard wraps inside paragraphs while preserving paragraph breaks.
pub fn clean_extracted_text(raw: &str) -> String {
    let norm = raw
        .replace("\r\n", "\n")
        .replace('\r', "\n")
        .replace('\u{fb00}', "ff")
        .replace('\u{fb01}', "fi")
        .replace('\u{fb02}', "fl")
        .replace('\u{fb03}', "ffi")
        .replace('\u{fb04}', "ffl")
        .replace(['\u{fb05}', '\u{fb06}'], "st")
        .replace('\u{00ad}', "")
        .replace(['\u{f0b7}', '\u{f0a7}'], "\u{2022} ")
        .replace('\u{00a0}', " ")
        .replace(['\u{2018}', '\u{2019}'], "'")
        .replace(['\u{201c}', '\u{201d}'], "\"");

    let mut out = String::with_capacity(norm.len());
    let mut para_buf = String::new();
    let flush_para = |buf: &mut String, out: &mut String| {
        let trimmed = buf.trim();
        if trimmed.is_empty() {
            buf.clear();
            return;
        }
        if !out.is_empty() {
            out.push_str("\n\n");
        }
        out.push_str(trimmed);
        buf.clear();
    };

    for line in norm.lines() {
        let t = line.split_whitespace().collect::<Vec<_>>().join(" ");
        if t.is_empty() {
            flush_para(&mut para_buf, &mut out);
            continue;
        }
        let is_bullet = t.starts_with("- ") || t.starts_with("* ") || t.starts_with('\u{2022}');
        if is_bullet && !para_buf.is_empty() {
            flush_para(&mut para_buf, &mut out);
        }
        if para_buf.ends_with('-')
            && para_buf
                .chars()
                .rev()
                .nth(1)
                .is_some_and(|c| c.is_alphabetic())
            && t.chars().next().is_some_and(|c| c.is_lowercase())
        {
            para_buf.pop();
            para_buf.push_str(&t);
        } else {
            if !para_buf.is_empty() {
                let last_c = para_buf.chars().next_back().unwrap_or(' ');
                let first_c = t.chars().next().unwrap_or(' ');
                if !(super::styles::is_cjk_ideograph(last_c)
                    && super::styles::is_cjk_ideograph(first_c))
                {
                    para_buf.push(' ');
                }
            }
            para_buf.push_str(&t);
        }
    }
    flush_para(&mut para_buf, &mut out);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bold() -> CharStyle {
        CharStyle {
            flags: BOLD,
            ..Default::default()
        }
    }

    #[test]
    fn attrs_follow_inserts_and_deletes() {
        let mut attrs = vec![CharStyle::default(), bold(), bold(), CharStyle::default()]; // a B B c
        sync_attrs("aBBc", "aBxBc", &mut attrs, None);
        assert_eq!(attrs.len(), 5);
        assert!(attrs[2].has(BOLD), "inserted char inherits previous style");
        sync_attrs("aBxBc", "ac", &mut attrs, None);
        assert_eq!(attrs.len(), 2);
        assert!(!attrs[1].has(BOLD));
    }

    #[test]
    fn typing_style_overrides_inheritance() {
        let mut attrs = vec![CharStyle::default(); 2];
        sync_attrs("ab", "abX", &mut attrs, Some(bold()));
        assert!(attrs[2].has(BOLD) && !attrs[1].has(BOLD));
    }

    #[test]
    fn runs_round_trip_and_find_replace() {
        let attrs = vec![bold(), bold(), CharStyle::default()];
        let enc = encode_runs(&attrs);
        assert_eq!(enc.len(), 2);
        assert_eq!(decode_runs(&enc, 3), attrs);
        let mut t = "Foo foo FOO".to_string();
        let mut a = vec![CharStyle::default(); 11];
        assert_eq!(find_all(&t, "foo", false).len(), 3);
        assert_eq!(find_all(&t, "foo", true).len(), 1);
        assert_eq!(replace_all(&mut t, &mut a, "foo", "x", false), 3);
        assert_eq!(t, "x x x");
        assert_eq!(a.len(), 5);
    }

    #[test]
    fn case_changes_keep_length() {
        let mut t = "hello world. next one".to_string();
        let n = char_len(&t);
        change_case(&mut t, 0, n, 2);
        assert_eq!(t, "Hello World. Next One");
        change_case(&mut t, 0, 5, 0);
        assert!(t.starts_with("HELLO"));
        let mut t = "HELLO. WORLD".to_string();
        let n = char_len(&t);
        change_case(&mut t, 0, n, 3);
        assert_eq!(t, "Hello. World");
    }

    #[test]
    fn lines_and_exports() {
        let t = "one\ntwo\nthree";
        assert_eq!(lines_in(t, 5, 5), vec![(4, 7)]);
        assert_eq!(lines_in(t, 2, 5).len(), 2);
        let a = vec![bold(); char_len(t)];
        let m = FlowMeta::default();
        assert!(to_rtf(t, &a, &m).contains("\\b"));
        assert!(to_html("T", t, &a, &m, false).contains("font-weight:bold"));
        assert_eq!(stats("a b  c").0, 3);
    }

    #[test]
    #[ignore]
    fn bench_richtext_sync_attrs() {
        let mut text = "The quick brown fox jumps over the lazy dog.\n".repeat(1200);
        let mut attrs = vec![CharStyle::default(); char_len(&text)];
        let t0 = std::time::Instant::now();
        for _ in 0..500 {
            let mut next = text.clone();
            next.push('!');
            sync_attrs(&text, &next, &mut attrs, None);
            text = next;
        }
        let elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;
        println!(
            "richtext::sync_attrs 500 edits on ~54k-char doc: {elapsed_ms:.2} ms (attrs={})",
            attrs.len()
        );
    }
}

#[cfg(test)]
mod find_tests {
    use super::*;

    const RE: FindOpts = FindOpts {
        match_case: false,
        whole_word: false,
        regex: true,
    };

    #[test]
    fn plain_whole_word_and_case_options() {
        let t = "Cat concat CAT cat.";
        assert_eq!(
            find_matches(t, "cat", FindOpts::default()).unwrap().len(),
            4,
            "case-insensitive, inside words"
        );
        assert_eq!(
            find_matches(
                t,
                "cat",
                FindOpts {
                    whole_word: true,
                    ..Default::default()
                }
            )
            .unwrap()
            .len(),
            3
        );
        assert_eq!(
            find_matches(
                t,
                "cat",
                FindOpts {
                    match_case: true,
                    whole_word: true,
                    ..Default::default()
                }
            )
            .unwrap(),
            vec![(15, 18)]
        );
        // Special characters are literal when regex is off.
        assert_eq!(
            find_matches("a.b a+b", "a.b", FindOpts::default()).unwrap(),
            vec![(0, 3)]
        );
        assert_eq!(
            find_matches("1+1=2", "1+1", FindOpts::default()).unwrap(),
            vec![(0, 3)]
        );
    }

    #[test]
    fn regex_mode_matches_patterns_and_reports_char_not_byte_positions() {
        assert_eq!(
            find_matches("order 66 and 7", r"\d+", RE).unwrap(),
            vec![(6, 8), (13, 14)]
        );
        // Multi-byte text: the positions are chars, so they line up with the editor's attributes.
        let t = "caf\u{e9} \u{4e2d}\u{6587} x1";
        assert_eq!(find_matches(t, r"x\d", RE).unwrap(), vec![(8, 10)]);
        assert_eq!(
            find_matches("line one\nline two", "^line", RE)
                .unwrap()
                .len(),
            2,
            "^ matches each line"
        );
    }

    #[test]
    fn bad_patterns_are_errors_and_empty_ones_match_nothing() {
        assert!(find_matches("abc", "(unclosed", RE).is_err());
        assert_eq!(find_matches("abc", "", RE).unwrap(), vec![]);
        assert_eq!(
            find_matches("abc", "x*", RE).unwrap(),
            vec![],
            "empty matches are skipped"
        );
        // A pattern that is bad as a regex is fine as plain text.
        assert_eq!(
            find_matches("a(b", "(", FindOpts::default()).unwrap(),
            vec![(1, 2)]
        );
    }

    #[test]
    fn replace_expands_captures_and_keeps_formatting_aligned() {
        let mut t = String::from("2024-01-31 and 2023-12-01");
        let mut a: Vec<CharStyle> = (0..t.chars().count())
            .map(|i| CharStyle {
                size_pt: (i % 3) as u8 + 10,
                ..Default::default()
            })
            .collect();
        let n =
            replace_matches(&mut t, &mut a, r"(\d{4})-(\d{2})-(\d{2})", "$3/$2/$1", RE).unwrap();
        assert_eq!((n, t.as_str()), (2, "31/01/2024 and 01/12/2023"));
        assert_eq!(
            a.len(),
            t.chars().count(),
            "one style per char after replacing"
        );
        // Literal mode does not expand $1.
        let mut t = String::from("price");
        let mut a = vec![CharStyle::default(); 5];
        replace_matches(&mut t, &mut a, "price", "$1", FindOpts::default()).unwrap();
        assert_eq!(t, "$1");
        assert_eq!(a.len(), 2);
    }

    #[test]
    fn replacing_with_a_longer_or_shorter_text_keeps_every_match() {
        let mut t = String::from("a a a a");
        let mut a = vec![CharStyle::default(); 7];
        assert_eq!(
            replace_matches(&mut t, &mut a, "a", "xyz", FindOpts::default()).unwrap(),
            4
        );
        assert_eq!(t, "xyz xyz xyz xyz");
        assert_eq!(a.len(), 15);
        assert_eq!(
            replace_matches(&mut t, &mut a, "xyz", "", FindOpts::default()).unwrap(),
            4
        );
        assert_eq!(t, "   ");
        assert_eq!(a.len(), 3);
        assert!(replace_matches(&mut t, &mut a, "(", "x", RE).is_err());
    }

    #[test]
    fn clean_extracted_text_joins_hyphens_ligatures_and_unwraps() {
        let raw = "A \u{fb01}ne exam-\nple with \u{201c}smart quotes\u{201d} and\nsoft wrap.\n\n- Bullet item\ncontinued here";
        let cleaned = clean_extracted_text(raw);
        assert_eq!(
            cleaned,
            "A fine example with \"smart quotes\" and soft wrap.\n\n- Bullet item continued here"
        );
    }
}

#[cfg(test)]
mod pdfcraft_inspired_tests {
    use super::*;

    #[test]
    fn search_matches_across_ligatures_and_soft_hyphens() {
        let txt = "The o\u{FB03}ce has an ex\u{00AD}ample of \u{FB02}ow.";
        let hits = find_matches(txt, "office", FindOpts::default()).expect("compile");
        assert_eq!(hits.len(), 1);
        let slice: String = txt
            .chars()
            .skip(hits[0].0)
            .take(hits[0].1 - hits[0].0)
            .collect();
        assert_eq!(slice, "o\u{FB03}ce");

        let hits2 = find_matches(txt, "example", FindOpts::default()).expect("compile");
        assert_eq!(hits2.len(), 1);
        let slice2: String = txt
            .chars()
            .skip(hits2[0].0)
            .take(hits2[0].1 - hits2[0].0)
            .collect();
        assert_eq!(slice2, "ex\u{00AD}ample");

        let hits3 = find_matches(txt, "flow", FindOpts::default()).expect("compile");
        assert_eq!(hits3.len(), 1);
    }
}
