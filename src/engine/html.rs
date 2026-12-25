//! A small, forgiving HTML reader: enough to find and keep the text of a web page. It never runs
//! anything and never loads anything.

/// Elements inside one another beyond this are put beside each other instead.
const DEEPEST: usize = 300;

#[derive(Debug, Default)]
pub struct Node {
    /// Lower-case name; empty for text.
    pub tag: String,
    pub text: String,
    pub attrs: Vec<(String, String)>,
    pub children: Vec<usize>,
    pub parent: usize,
}

impl Node {
    pub fn attr(&self, name: &str) -> Option<&str> {
        self.attrs
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.trim())
    }

    pub fn is_text(&self) -> bool {
        self.tag.is_empty()
    }
}

/// The elements of a page. Number 0 is the page itself.
#[derive(Debug)]
pub struct Dom {
    pub nodes: Vec<Node>,
}

pub fn is_block(tag: &str) -> bool {
    matches!(
        tag,
        "address"
            | "article"
            | "aside"
            | "blockquote"
            | "body"
            | "center"
            | "details"
            | "dd"
            | "div"
            | "dl"
            | "dt"
            | "fieldset"
            | "figcaption"
            | "figure"
            | "footer"
            | "form"
            | "h1"
            | "h2"
            | "h3"
            | "h4"
            | "h5"
            | "h6"
            | "header"
            | "hr"
            | "html"
            | "li"
            | "main"
            | "nav"
            | "ol"
            | "p"
            | "pre"
            | "section"
            | "summary"
            | "table"
            | "tbody"
            | "td"
            | "tfoot"
            | "th"
            | "thead"
            | "tr"
            | "ul"
    )
}

fn is_void(tag: &str) -> bool {
    matches!(
        tag,
        "area"
            | "base"
            | "br"
            | "col"
            | "embed"
            | "hr"
            | "img"
            | "input"
            | "link"
            | "meta"
            | "param"
            | "source"
            | "track"
            | "wbr"
    )
}

/// Which open elements a new one ends, and where the search for them stops.
fn ended_by(tag: &str) -> (&'static [&'static str], &'static [&'static str]) {
    const NONE: &[&str] = &[];
    match tag {
        "li" => (&["li"], &["ul", "ol", "menu"]),
        "dt" | "dd" => (&["dt", "dd"], &["dl"]),
        "tr" => (&["tr", "td", "th"], &["table"]),
        "td" | "th" => (&["td", "th"], &["tr", "table"]),
        "thead" | "tbody" | "tfoot" => (&["thead", "tbody", "tfoot", "tr", "td", "th"], &["table"]),
        "option" => (&["option"], &["select"]),
        _ => (NONE, NONE),
    }
}

/// `&amp;`, `&#39;` and the like as characters.
pub fn decode(text: &str) -> String {
    if !text.contains('&') {
        return text.to_owned();
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let name_len = rest[1..]
            .bytes()
            .take(32)
            .take_while(|b| b.is_ascii_alphanumeric() || *b == b'#')
            .count();
        let name = &rest[1..=name_len];
        let ends = rest[1 + name_len..].starts_with(';');
        let c = match name.strip_prefix('#') {
            Some(n) => match n.strip_prefix(['x', 'X']) {
                Some(h) => u32::from_str_radix(h, 16).ok(),
                None => n.parse().ok(),
            }
            // Old pages number the letters of Windows' own table.
            .map(|n| match n {
                0x80..=0x9f => encoding_rs::WINDOWS_1252
                    .decode_without_bom_handling(&[n as u8])
                    .0
                    .chars()
                    .next()
                    .unwrap_or('\u{fffd}'),
                _ => char::from_u32(n)
                    .filter(|c| *c != '\0')
                    .unwrap_or('\u{fffd}'),
            }),
            None => entity(name).filter(|_| ends || matches!(name, "amp" | "lt" | "gt" | "nbsp")),
        };
        match c {
            Some(c) => {
                out.push(c);
                rest = &rest[1 + name_len + usize::from(ends)..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

fn entity(name: &str) -> Option<char> {
    // The Latin-1 letters stand in the order of their numbers.
    const LATIN: &str = "nbsp iexcl cent pound curren yen brvbar sect uml copy ordf laquo not shy reg macr deg plusmn sup2 sup3 acute micro para middot cedil sup1 ordm raquo frac14 frac12 frac34 iquest Agrave Aacute Acirc Atilde Auml Aring AElig Ccedil Egrave Eacute Ecirc Euml Igrave Iacute Icirc Iuml ETH Ntilde Ograve Oacute Ocirc Otilde Ouml times Oslash Ugrave Uacute Ucirc Uuml Yacute THORN szlig agrave aacute acirc atilde auml aring aelig ccedil egrave eacute ecirc euml igrave iacute icirc iuml eth ntilde ograve oacute ocirc otilde ouml divide oslash ugrave uacute ucirc uuml yacute thorn yuml";
    const OTHERS: &[(&str, char)] = &[
        ("amp", '&'),
        ("lt", '<'),
        ("gt", '>'),
        ("quot", '"'),
        ("apos", '\''),
        ("ndash", '\u{2013}'),
        ("mdash", '\u{2014}'),
        ("lsquo", '\u{2018}'),
        ("rsquo", '\u{2019}'),
        ("sbquo", '\u{201a}'),
        ("ldquo", '\u{201c}'),
        ("rdquo", '\u{201d}'),
        ("bdquo", '\u{201e}'),
        ("hellip", '\u{2026}'),
        ("bull", '\u{2022}'),
        ("dagger", '\u{2020}'),
        ("prime", '\u{2032}'),
        ("Prime", '\u{2033}'),
        ("lsaquo", '\u{2039}'),
        ("rsaquo", '\u{203a}'),
        ("euro", '\u{20ac}'),
        ("trade", '\u{2122}'),
        ("ensp", '\u{2002}'),
        ("emsp", '\u{2003}'),
        ("thinsp", '\u{2009}'),
        ("zwnj", '\u{200c}'),
        ("zwj", '\u{200d}'),
        ("larr", '\u{2190}'),
        ("uarr", '\u{2191}'),
        ("rarr", '\u{2192}'),
        ("darr", '\u{2193}'),
        ("harr", '\u{2194}'),
        ("rArr", '\u{21d2}'),
        ("hArr", '\u{21d4}'),
        ("minus", '\u{2212}'),
        ("infin", '\u{221e}'),
        ("ne", '\u{2260}'),
        ("le", '\u{2264}'),
        ("ge", '\u{2265}'),
        ("asymp", '\u{2248}'),
        ("equiv", '\u{2261}'),
        ("sum", '\u{2211}'),
        ("prod", '\u{220f}'),
        ("int", '\u{222b}'),
        ("radic", '\u{221a}'),
        ("part", '\u{2202}'),
        ("nabla", '\u{2207}'),
        ("isin", '\u{2208}'),
        ("cap", '\u{2229}'),
        ("cup", '\u{222a}'),
        ("sub", '\u{2282}'),
        ("forall", '\u{2200}'),
        ("exist", '\u{2203}'),
        ("empty", '\u{2205}'),
        ("sdot", '\u{22c5}'),
        ("alpha", 'α'),
        ("beta", 'β'),
        ("gamma", 'γ'),
        ("delta", 'δ'),
        ("epsilon", 'ε'),
        ("zeta", 'ζ'),
        ("eta", 'η'),
        ("theta", 'θ'),
        ("kappa", 'κ'),
        ("lambda", 'λ'),
        ("mu", 'μ'),
        ("nu", 'ν'),
        ("xi", 'ξ'),
        ("pi", 'π'),
        ("rho", 'ρ'),
        ("sigma", 'σ'),
        ("tau", 'τ'),
        ("phi", 'φ'),
        ("chi", 'χ'),
        ("psi", 'ψ'),
        ("omega", 'ω'),
        ("Gamma", 'Γ'),
        ("Delta", 'Δ'),
        ("Theta", 'Θ'),
        ("Lambda", 'Λ'),
        ("Sigma", 'Σ'),
        ("Phi", 'Φ'),
        ("Psi", 'Ψ'),
        ("Omega", 'Ω'),
        ("scaron", 'š'),
        ("Scaron", 'Š'),
        ("oelig", 'œ'),
        ("OElig", 'Œ'),
        ("check", '✓'),
    ];
    if let Some((_, c)) = OTHERS.iter().find(|(n, _)| *n == name) {
        return Some(*c);
    }
    let i = LATIN.split(' ').position(|n| n == name)?;
    char::from_u32(0xa0 + i as u32)
}

/// Where `what` starts in `text`, whatever the case of its letters.
fn find_no_case(text: &str, what: &str) -> Option<usize> {
    let (t, w) = (text.as_bytes(), what.as_bytes());
    (0..=t.len().checked_sub(w.len())?).find(|&i| t[i..i + w.len()].eq_ignore_ascii_case(w))
}

/// Name, attributes and whether it closes itself; and what follows the tag.
fn read_tag(s: &str) -> Option<(Node, &str)> {
    let end = s
        .find(|c: char| c.is_whitespace() || matches!(c, '>' | '/'))
        .unwrap_or(s.len());
    let mut node = Node {
        tag: s[..end].to_ascii_lowercase(),
        ..Node::default()
    };
    let mut rest = &s[end..];
    loop {
        rest = rest.trim_start_matches(|c: char| c.is_whitespace() || c == '/');
        if let Some(r) = rest.strip_prefix('>') {
            return Some((node, r));
        }
        if rest.is_empty() {
            return None;
        }
        // A name may start with `=`, as browsers see it.
        let first = rest.chars().next().map_or(1, char::len_utf8);
        let len = rest[first..]
            .find(|c: char| c.is_whitespace() || matches!(c, '=' | '>' | '/'))
            .map_or(rest.len(), |n| n + first);
        let name = rest[..len].to_ascii_lowercase();
        rest = rest[len..].trim_start();
        let mut value = "";
        if let Some(r) = rest.strip_prefix('=') {
            let r = r.trim_start();
            (value, rest) = match r.chars().next() {
                Some(q @ ('"' | '\'')) => {
                    let r = &r[1..];
                    let e = r.find(q)?;
                    (&r[..e], &r[e + 1..])
                }
                _ => {
                    let e = r
                        .find(|c: char| c.is_whitespace() || c == '>')
                        .unwrap_or(r.len());
                    (&r[..e], &r[e..])
                }
            };
        }
        if node.attr(&name).is_none() {
            node.attrs.push((name, decode(value)));
        }
    }
}

impl Dom {
    pub fn parse(html: &str) -> Self {
        let mut dom = Self {
            nodes: vec![Node {
                tag: "#page".into(),
                ..Node::default()
            }],
        };
        let mut open = vec![0usize];
        let mut rest = html;
        while !rest.is_empty() {
            let Some(at) = rest.find('<') else {
                dom.add_text(&open, rest);
                break;
            };
            dom.add_text(&open, &rest[..at]);
            rest = &rest[at..];
            let next = rest.as_bytes().get(1).copied().unwrap_or(0);
            if let Some(r) = rest.strip_prefix("<!--") {
                rest = r.find("-->").map_or("", |e| &r[e + 3..]);
            } else if matches!(next, b'!' | b'?') {
                rest = rest.find('>').map_or("", |e| &rest[e + 1..]);
            } else if next == b'/' {
                let end = rest.find('>').unwrap_or(rest.len() - 1);
                let name = rest[2..end.max(2)].trim().to_ascii_lowercase();
                rest = &rest[end + 1..];
                dom.close(&mut open, &name);
            } else if next.is_ascii_alphabetic() {
                let Some((node, r)) = read_tag(&rest[1..]) else {
                    break;
                };
                rest = r;
                let tag = node.tag.clone();
                dom.open(&mut open, node);
                if matches!(
                    tag.as_str(),
                    "script" | "style" | "noscript" | "textarea" | "title" | "iframe" | "xmp"
                ) {
                    let end = find_no_case(rest, &format!("</{tag}")).unwrap_or(rest.len());
                    let raw = &rest[..end];
                    if matches!(tag.as_str(), "title" | "textarea") {
                        dom.add_text(&open, raw);
                    } else if tag == "script" {
                        dom.push(
                            &open,
                            Node {
                                text: raw.to_owned(),
                                ..Node::default()
                            },
                        );
                    }
                    rest = &rest[end..];
                }
            } else {
                dom.add_text(&open, "<");
                rest = &rest[1..];
            }
        }
        dom
    }

    fn push(&mut self, open: &[usize], mut node: Node) -> usize {
        let id = self.nodes.len();
        let parent = open.last().copied().unwrap_or(0);
        node.parent = parent;
        self.nodes.push(node);
        self.nodes[parent].children.push(id);
        id
    }

    fn add_text(&mut self, open: &[usize], raw: &str) {
        if !raw.is_empty() {
            let text = decode(raw);
            self.push(
                open,
                Node {
                    text,
                    ..Node::default()
                },
            );
        }
    }

    fn tag(&self, id: usize) -> &str {
        &self.nodes[id].tag
    }

    /// End the elements that a new `tag` cannot stand in.
    fn make_room(&self, open: &mut Vec<usize>, tag: &str) {
        let (ends, stops) = ended_by(tag);
        if !ends.is_empty() {
            let mut cut = None;
            for i in (1..open.len()).rev() {
                let t = self.tag(open[i]);
                if stops.contains(&t) {
                    break;
                }
                if ends.contains(&t) {
                    cut = Some(i);
                }
            }
            if let Some(i) = cut {
                open.truncate(i);
            }
        }
        // A block ends the paragraph it would stand in.
        if is_block(tag)
            && let Some(i) = open.iter().rposition(|i| self.tag(*i) == "p")
            && !open[i..]
                .iter()
                .any(|n| matches!(self.tag(*n), "td" | "th" | "button" | "object"))
        {
            open.truncate(i);
        }
    }

    fn open(&mut self, open: &mut Vec<usize>, node: Node) {
        self.make_room(open, &node.tag);
        let void = is_void(&node.tag);
        let id = self.push(open, node);
        if !void && open.len() < DEEPEST {
            open.push(id);
        }
    }

    fn close(&self, open: &mut Vec<usize>, name: &str) {
        if let Some(i) = open.iter().rposition(|i| self.tag(*i) == name)
            && i > 0
        {
            // `</b>` in a cell does not end the table around it.
            let crosses = !is_block(name)
                && open[i..]
                    .iter()
                    .any(|n| matches!(self.tag(*n), "td" | "th" | "table" | "li"));
            if !crosses {
                open.truncate(i);
            }
        }
    }

    pub fn walk(&self, id: usize) -> impl Iterator<Item = usize> + '_ {
        let mut todo = vec![id];
        std::iter::from_fn(move || {
            let next = todo.pop()?;
            todo.extend(self.nodes[next].children.iter().rev());
            Some(next)
        })
    }

    pub fn find(&self, tag: &str) -> Option<usize> {
        self.walk(0).find(|i| self.tag(*i) == tag)
    }

    /// All text of an element, with single spaces.
    pub fn text(&self, id: usize) -> String {
        let mut raw = String::new();
        for i in self.walk(id) {
            let n = &self.nodes[i];
            if n.is_text() {
                raw.push_str(&n.text);
            } else if is_block(&n.tag) || n.tag == "br" {
                raw.push(' ');
            }
        }
        raw.split_whitespace().collect::<Vec<_>>().join(" ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shape(d: &Dom, id: usize) -> String {
        let n = &d.nodes[id];
        if n.is_text() {
            return n.text.trim().to_owned();
        }
        let inner: Vec<String> = n.children.iter().map(|c| shape(d, *c)).collect();
        format!("{}({})", n.tag, inner.join(" "))
    }

    #[test]
    fn careless_pages_are_understood() {
        let is = |html: &str, want: &str| assert_eq!(shape(&Dom::parse(html), 0), want);
        is(
            "<p>one<p>two<ul><li>a<li>b</ul>c",
            "#page(p(one) p(two) ul(li(a) li(b)) c)",
        );
        is(
            "<table><tr><td>1<td>2<tr><td><b>3</table>x",
            "#page(table(tr(td(1) td(2)) tr(td(b(3)))) x)",
        );
        is("a<br/>b<img src=x>c</i>", "#page(a br() b img() c)");
        is(
            "<script>if (a<b) '</p>'</script>1 < 2 &lt; 3",
            "#page(script(if (a<b) '</p>') 1 < 2 < 3)",
        );
        is(
            "<!DOCTYPE html><!-- <p>no --><P Class='X'>yes",
            "#page(p(yes))",
        );
        is("<p>cut off <a href=\"", "#page(p(cut off))");
        let d = Dom::parse("<a HREF = 'x&amp;y' b=1 c>t</a>");
        assert_eq!(d.nodes[1].attr("href"), Some("x&y"));
        assert_eq!(
            (d.nodes[1].attr("b"), d.nodes[1].attr("c")),
            (Some("1"), Some(""))
        );
    }

    #[test]
    fn entities_become_characters() {
        assert_eq!(
            decode("&eacute;&#233;&#xE9;&yuml;&nbsp;|"),
            "ééé\u{ff}\u{a0}|"
        );
        assert_eq!(
            decode("&#146;&hellip; a&b &copy;2 &bogus; &"),
            "’… a&b ©2 &bogus; &"
        );
    }

    #[test]
    fn thousands_of_elements_in_each_other_are_no_problem() {
        let d = Dom::parse(&"<div>".repeat(50_000));
        assert_eq!(d.nodes.len(), 50_001);
        assert_eq!(d.text(0), "");
    }
}
