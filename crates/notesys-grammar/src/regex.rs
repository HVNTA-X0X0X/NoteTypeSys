//! A small matcher for the word patterns in the rule files: letters, classes, groups and
//! repetition. It follows all paths at once, so a pattern takes linear time on any word.

#[derive(Debug, Clone)]
enum Step {
    Any,
    Class(Vec<(char, char)>, bool),
    /// Continue here and there.
    Fork(usize, usize),
    Go(usize),
    Done,
}

#[derive(Debug, Clone)]
pub struct Regex(Vec<Step>);

enum Node {
    Empty,
    Step(Step),
    Row(Vec<Node>),
    Either(Vec<Node>),
    Repeat(Box<Node>, u32, Option<u32>),
}

/// Patterns longer than this are refused.
const MOST_STEPS: usize = 3000;

#[derive(Default)]
pub struct Scratch {
    now: Set,
    next: Set,
    open: Vec<usize>,
}

impl Regex {
    pub fn new(pattern: &str) -> Result<Self, String> {
        let chars: Vec<char> = pattern.chars().collect();
        let mut at = 0;
        let node = either(&chars, &mut at, 0)?;
        if at != chars.len() {
            return Err(format!("odd ) in {pattern}"));
        }
        let mut steps = Vec::new();
        write(&node, &mut steps)?;
        steps.push(Step::Done);
        Ok(Self(steps))
    }

    #[cfg(test)]
    pub fn reads(&self, word: &str) -> bool {
        self.reads_with(word, &mut Scratch::default())
    }

    /// Whether the pattern reads the whole word, reusing scratch buffers.
    pub fn reads_with(&self, word: &str, sc: &mut Scratch) -> bool {
        sc.now.prepare(self.0.len());
        sc.next.prepare(self.0.len());
        self.enter(0, &mut sc.now, &mut sc.open);
        for c in word.chars() {
            sc.next.clear();
            for &s in &sc.now.list {
                let ok = match &self.0[s] {
                    Step::Any => true,
                    Step::Class(ranges, not) => {
                        ranges.iter().any(|&(a, b)| a <= c && c <= b) != *not
                    }
                    _ => false,
                };
                if ok {
                    self.enter(s + 1, &mut sc.next, &mut sc.open);
                }
            }
            std::mem::swap(&mut sc.now, &mut sc.next);
            if sc.now.list.is_empty() {
                return false;
            }
        }
        sc.now.list.iter().any(|&s| matches!(self.0[s], Step::Done))
    }

    fn enter(&self, from: usize, set: &mut Set, open: &mut Vec<usize>) {
        open.clear();
        open.push(from);
        while let Some(s) = open.pop() {
            if set.has[s] {
                continue;
            }
            set.has[s] = true;
            match self.0[s] {
                Step::Fork(a, b) => open.extend([a, b]),
                Step::Go(a) => open.push(a),
                _ => {}
            }
            set.list.push(s);
        }
    }
}

#[derive(Default)]
struct Set {
    list: Vec<usize>,
    has: Vec<bool>,
}

impl Set {
    fn prepare(&mut self, len: usize) {
        self.clear();
        if self.has.len() < len {
            self.has.resize(len, false);
        }
    }

    fn clear(&mut self) {
        for s in self.list.drain(..) {
            self.has[s] = false;
        }
    }
}

fn write(node: &Node, out: &mut Vec<Step>) -> Result<(), String> {
    if out.len() > MOST_STEPS {
        return Err("too long".into());
    }
    match node {
        Node::Empty => {}
        Node::Step(s) => out.push(s.clone()),
        Node::Row(all) => {
            for n in all {
                write(n, out)?;
            }
        }
        Node::Either(all) => {
            let mut leave = Vec::new();
            for (i, n) in all.iter().enumerate() {
                if i + 1 < all.len() {
                    let fork = out.len();
                    out.push(Step::Go(0));
                    write(n, out)?;
                    leave.push(out.len());
                    out.push(Step::Go(0));
                    out[fork] = Step::Fork(fork + 1, out.len());
                } else {
                    write(n, out)?;
                }
            }
            for l in leave {
                out[l] = Step::Go(out.len());
            }
        }
        Node::Repeat(n, least, most) => {
            for _ in 0..*least {
                write(n, out)?;
            }
            if let Some(most) = most {
                let mut forks = Vec::new();
                for _ in *least..*most {
                    forks.push(out.len());
                    out.push(Step::Go(0));
                    write(n, out)?;
                }
                for f in forks {
                    out[f] = Step::Fork(f + 1, out.len());
                }
            } else {
                let fork = out.len();
                out.push(Step::Go(0));
                write(n, out)?;
                out.push(Step::Go(fork));
                out[fork] = Step::Fork(fork + 1, out.len());
            }
        }
    }
    Ok(())
}

fn either(c: &[char], at: &mut usize, depth: u32) -> Result<Node, String> {
    if depth > 20 {
        return Err("too deep".into());
    }
    let mut all = Vec::new();
    loop {
        let mut row = Vec::new();
        while let Some(&ch) = c.get(*at) {
            if matches!(ch, '|' | ')') {
                break;
            }
            *at += 1;
            let one = match ch {
                '.' => Node::Step(Step::Any),
                '(' => {
                    if c.get(*at) == Some(&'?') {
                        if c.get(*at + 1) != Some(&':') {
                            return Err("look-around".into());
                        }
                        *at += 2;
                    }
                    let n = either(c, at, depth + 1)?;
                    if c.get(*at) != Some(&')') {
                        return Err("no )".into());
                    }
                    *at += 1;
                    n
                }
                '[' => class(c, at)?,
                '\\' => {
                    let mut ranges = Vec::new();
                    let not = escape(c, at, &mut ranges)?;
                    Node::Step(Step::Class(ranges, not))
                }
                '*' | '+' | '?' | '{' | '^' | '$' => return Err(format!("odd {ch}")),
                ch => Node::Step(Step::Class(vec![(ch, ch)], false)),
            };
            let (least, most) = match c.get(*at) {
                Some('*') => (0, None),
                Some('+') => (1, None),
                Some('?') => (0, Some(1)),
                Some('{') => {
                    let close = c[*at..].iter().position(|&x| x == '}').ok_or("no }")? + *at;
                    let inside: String = c[*at + 1..close].iter().collect();
                    let (a, b) = inside.split_once(',').unwrap_or((&inside, &inside));
                    *at = close;
                    let number = |s: &str| {
                        s.trim()
                            .parse::<u32>()
                            .ok()
                            .filter(|n| *n <= 200)
                            .ok_or("odd {}")
                    };
                    (
                        number(a)?,
                        if b.is_empty() { None } else { Some(number(b)?) },
                    )
                }
                _ => {
                    row.push(one);
                    continue;
                }
            };
            *at += 1;
            if matches!(c.get(*at), Some('?' | '+')) {
                *at += 1; // Lazy or not is the same for a whole word.
            }
            row.push(Node::Repeat(Box::new(one), least, most));
        }
        all.push(if row.is_empty() {
            Node::Empty
        } else {
            Node::Row(row)
        });
        if c.get(*at) != Some(&'|') {
            break;
        }
        *at += 1;
    }
    Ok(if all.len() == 1 {
        all.pop().unwrap()
    } else {
        Node::Either(all)
    })
}

const LETTERS: [(char, char); 8] = [
    ('a', 'z'),
    ('A', 'Z'),
    ('\u{aa}', '\u{aa}'),
    ('\u{b5}', '\u{b5}'),
    ('\u{ba}', '\u{ba}'),
    ('\u{c0}', '\u{d6}'),
    ('\u{d8}', '\u{f6}'),
    ('\u{f8}', '\u{1fff}'),
];

/// Reads what follows a backslash. Returns whether the ranges are meant the other way round.
fn escape(c: &[char], at: &mut usize, ranges: &mut Vec<(char, char)>) -> Result<bool, String> {
    let ch = *c.get(*at).ok_or("ends in \\")?;
    *at += 1;
    match ch {
        'd' | 'D' => ranges.push(('0', '9')),
        'w' | 'W' => ranges.extend([('a', 'z'), ('A', 'Z'), ('0', '9'), ('_', '_')]),
        's' | 'S' => ranges.extend([
            (' ', ' '),
            ('\t', '\r'),
            ('\u{a0}', '\u{a0}'),
            ('\u{202f}', '\u{202f}'),
        ]),
        'p' | 'P' => {
            let close = c[*at..].iter().position(|&x| x == '}').ok_or("no }")? + *at;
            let name: String = c[*at + 1..close].iter().collect();
            *at = close + 1;
            match name.as_str() {
                "L" | "IsL" | "IsAlphabetic" => {
                    ranges.extend(LETTERS);
                    ranges.push(('\u{2c00}', '\u{d7ff}'));
                }
                "Lu" if ch == 'p' => return Err("Lu".into()),
                "N" | "Nd" | "Digit" => ranges.push(('0', '9')),
                "P" | "Punct" => ranges.extend([
                    ('!', '/'),
                    (':', '@'),
                    ('[', '`'),
                    ('{', '~'),
                    ('\u{2010}', '\u{2027}'),
                ]),
                _ => return Err(format!("\\p{{{name}}}")),
            }
        }
        'u' => {
            let hex: String = c.get(*at..*at + 4).ok_or("\\u")?.iter().collect();
            *at += 4;
            let ch = u32::from_str_radix(&hex, 16)
                .ok()
                .and_then(char::from_u32)
                .ok_or("\\u")?;
            ranges.push((ch, ch));
        }
        'n' => ranges.push(('\n', '\n')),
        't' => ranges.push(('\t', '\t')),
        c if c.is_ascii_alphanumeric() => return Err(format!("\\{c}")),
        c => ranges.push((c, c)),
    }
    Ok(matches!(ch, 'D' | 'W' | 'S' | 'P'))
}

fn class(c: &[char], at: &mut usize) -> Result<Node, String> {
    let not = c.get(*at) == Some(&'^');
    if not {
        *at += 1;
    }
    let mut ranges = Vec::new();
    loop {
        let ch = *c.get(*at).ok_or("no ]")?;
        *at += 1;
        match ch {
            ']' => break,
            '[' | '&' => return Err("class in a class".into()),
            '\\' => {
                if escape(c, at, &mut ranges)? {
                    return Err("not in a class".into());
                }
            }
            ch if c.get(*at) == Some(&'-')
                && c.get(*at + 1).is_some_and(|e| !matches!(e, ']' | '\\')) =>
            {
                ranges.push((ch, c[*at + 1]));
                *at += 2;
            }
            ch => ranges.push((ch, ch)),
        }
    }
    Ok(Node::Step(Step::Class(ranges, not)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_whole_words() {
        let yes = |p: &str, w: &str| Regex::new(p).unwrap().reads(w);
        assert!(yes("colou?r(s|ed)?", "colored") && yes("colou?r(s|ed)?", "colour"));
        assert!(!yes("colou?r", "colours"));
        assert!(yes("[a-cx]+\\d{2,3}", "abx123") && !yes("[a-cx]+\\d{2,3}", "ab1"));
        assert!(yes("(?:ab|c)*", "") && yes("(?:ab|c)*", "abcab") && !yes("[^a]", "a"));
        assert!(yes(".*ing", "going") && yes("\\p{L}+", "Übung") && yes("a|", ""));
        for bad in [
            "(",
            "a)",
            "(?=a)",
            "[a",
            "*",
            "a{9999}",
            "\\",
            "(a{200}){200}",
        ] {
            assert!(Regex::new(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn long_words_take_linear_time() {
        let r = Regex::new("(a*)*(a*)*(a*)*b").unwrap();
        assert!(!r.reads(&"a".repeat(100_000)));
    }
}
