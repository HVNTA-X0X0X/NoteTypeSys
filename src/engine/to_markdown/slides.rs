//! PowerPoint: titles, text, lists, tables, chart values, picture descriptions and speaker notes.

use std::cell::Cell;
use std::sync::Arc;

use super::*;

type Rels = HashMap<String, (String, String)>;

/// The parts of the file, each unpacked once. A small file can name one large part again and again,
/// so every use of a part counts.
struct Parts<'a> {
    zip: Zip<'a>,
    known: HashMap<String, Option<Arc<Vec<u8>>>>,
    left: u64,
}

impl Parts<'_> {
    fn get(&mut self, name: &str) -> Result<Option<Arc<Vec<u8>>>, String> {
        let found = match self.known.get(name) {
            Some(known) => known.clone(),
            None => {
                let new = part(&mut self.zip, name).map(Arc::new);
                self.known.insert(name.to_owned(), new.clone());
                new
            }
        };
        let size = found.as_ref().map_or(0, |f| f.len() as u64);
        self.left = self.left.checked_sub(size).ok_or(FAR_LARGER)?;
        Ok(found)
    }
}

/// Id to kind and path of what a part points at.
fn rels(parts: &mut Parts, of: &str) -> Result<Rels, String> {
    let (dir, file) = of.rsplit_once('/').unwrap_or(("", of));
    let Some(xml) = parts.get(&format!("{dir}/_rels/{file}.rels"))? else {
        return Ok(Rels::new());
    };
    let xml = text(&xml);
    let Ok(doc) = parse_xml(&xml) else {
        return Ok(Rels::new());
    };
    let path = |target: &str| {
        let whole = match target.strip_prefix('/') {
            Some(t) => t.to_owned(),
            None => format!("{dir}/{target}"),
        };
        let mut parts: Vec<&str> = Vec::new();
        for p in whole.split('/') {
            match p {
                "" | "." => {}
                ".." => drop(parts.pop()),
                p => parts.push(p),
            }
        }
        parts.join("/")
    };
    let all = doc
        .root_element()
        .children()
        .filter(|n| n.attribute("TargetMode") != Some("External"))
        .filter_map(|n| {
            let kind = n.attribute("Type")?.rsplit('/').next()?.to_owned();
            let at = path(n.attribute("Target")?);
            Some((n.attribute("Id")?.to_owned(), (kind, at)))
        });
    Ok(all.collect())
}

/// `r:id`, not the plain `id` beside it.
fn rel_id<'a>(n: Node<'a, '_>) -> Option<&'a str> {
    n.attributes()
        .find(|a| a.name() == "id" && a.namespace().is_some())
        .map(|a| a.value())
}

fn down<'a, 'i>(n: Node<'a, 'i>, name: &'static str) -> Option<Node<'a, 'i>> {
    n.descendants().find(move |c| c.tag_name().name() == name)
}

/// What a slide needs from the file.
struct Slide {
    xml: Arc<Vec<u8>>,
    notes: Option<Arc<Vec<u8>>>,
    charts: HashMap<String, Arc<Vec<u8>>>,
}

pub(super) fn read(bytes: &[u8]) -> Result<Converted, String> {
    let mut parts = Parts {
        zip: Zip::new(Cursor::new(bytes)).map_err(|e| e.to_string())?,
        known: HashMap::new(),
        left: MAX_ZIP,
    };
    let main = "ppt/presentation.xml";
    let xml = parts.get(main)?.ok_or("This is not a PowerPoint file")?;
    let xml = text(&xml);
    let doc = parse_xml(&xml).map_err(|e| e.to_string())?;
    let targets = rels(&mut parts, main)?;
    let mut slides = Vec::new();
    for id in doc.descendants().filter(|n| n.tag_name().name() == "sldId") {
        let Some((_, at)) = rel_id(id).and_then(|i| targets.get(i)) else {
            continue;
        };
        let Some(xml) = parts.get(at)? else {
            continue;
        };
        let own = rels(&mut parts, at)?;
        let notes = match own.values().find(|(kind, _)| kind == "notesSlide") {
            Some((_, p)) => parts.get(p)?,
            None => None,
        };
        let mut charts = HashMap::new();
        for (id, (_, p)) in own.iter().filter(|(_, (kind, _))| kind == "chart") {
            if let Some(chart) = parts.get(p)? {
                charts.insert(id.clone(), chart);
            }
        }
        slides.push(Slide { xml, notes, charts });
    }
    let texts: Vec<(String, String)> = slides.par_iter().map(slide).collect();
    let mut out = String::new();
    for (i, (_, t)) in texts.iter().enumerate() {
        out.push_str(&format!("<!-- Slide number: {} -->\n\n{t}\n\n", i + 1));
    }
    Ok(Converted {
        title: texts.into_iter().map(|t| t.0).next().unwrap_or_default(),
        markdown: out,
    })
}

fn slide(s: &Slide) -> (String, String) {
    let xml = text(&s.xml);
    let Ok(doc) = parse_xml(&xml) else {
        return Default::default();
    };
    let mut title = String::new();
    let mut out = String::new();
    if let Some(tree) = down(doc.root(), "spTree") {
        shapes(tree, s, &mut title, &mut out);
    }
    if !title.is_empty() {
        out.insert_str(0, &format!("# {title}\n\n"));
    }
    if let Some(notes) = &s.notes {
        let xml = text(notes);
        if let Ok(doc) = parse_xml(&xml) {
            let body = doc
                .descendants()
                .filter(|n| n.tag_name().name() == "sp")
                .find(|n| down(*n, "ph").and_then(|p| p.attribute("type")) == Some("body"));
            let said = body.map(|b| paragraphs(b, false)).unwrap_or_default();
            if !said.trim().is_empty() {
                out.push_str(&format!("### Notes:\n{}\n", said.trim()));
            }
        }
    }
    (title, out)
}

/// What is in a slide or a group, from top to bottom.
fn shapes(tree: Node, s: &Slide, title: &mut String, out: &mut String) {
    let mut all: Vec<(Option<(i64, i64)>, Node)> = tree
        .children()
        .filter_map(|n| match n.tag_name().name() {
            // The same shape twice, for newer and older programs.
            "AlternateContent" => child(n, "Choice")?.children().find(Node::is_element),
            _ => Some(n),
        })
        .map(|n| {
            let place = ["spPr", "grpSpPr", "xfrm"].iter().find_map(|p| child(n, p));
            let off = place.and_then(|p| down(p, "off"));
            let at = |o: Node, k: &str| o.attribute(k)?.parse().ok();
            (off.and_then(|o| Some((at(o, "y")?, at(o, "x")?))), n)
        })
        .collect();
    all.sort_by_key(|(at, _)| *at);
    for (_, n) in all {
        match n.tag_name().name() {
            "grpSp" => shapes(n, s, title, out),
            "sp" => {
                let ph = down(n, "ph");
                let kind = ph.map(|p| p.attribute("type").unwrap_or("obj"));
                match kind {
                    Some("title" | "ctrTitle") if title.is_empty() => {
                        *title = one_line(&paragraphs(n, false));
                    }
                    Some("sldNum" | "dt" | "ftr") => {}
                    _ => {
                        out.push_str(&paragraphs(n, matches!(kind, Some("obj" | "body"))));
                        out.push('\n');
                    }
                }
            }
            "pic" => {
                let about = down(n, "cNvPr");
                let of = |k: &str| about.and_then(|a| a.attribute(k)).unwrap_or_default();
                let words = Some(of("descr"))
                    .filter(|d| !d.trim().is_empty())
                    .unwrap_or(of("name"));
                let words = one_line(&words.replace(['[', ']'], " "));
                let file: String = of("name").chars().filter(|c| c.is_alphanumeric()).collect();
                out.push_str(&format!("![{words}]({file}.jpg)\n\n"));
            }
            "graphicFrame" => {
                if let Some(t) = down(n, "tbl") {
                    let of = |n: Node, name: &'static str| {
                        n.children()
                            .filter(move |c| c.tag_name().name() == name)
                            .map(|c| c.id())
                            .collect::<Vec<_>>()
                    };
                    let node = |i| n.document().get_node(i);
                    let rows: Vec<Vec<String>> = of(t, "tr")
                        .into_iter()
                        .filter_map(node)
                        .map(|r| {
                            let cells = of(r, "tc").into_iter().filter_map(node);
                            cells.map(|c| paragraphs(c, false)).collect()
                        })
                        .collect();
                    out.push_str(&table(&rows));
                    out.push('\n');
                } else if let Some(c) = down(n, "chart")
                    .and_then(rel_id)
                    .and_then(|i| s.charts.get(i))
                {
                    out.push_str(&chart(&text(c)));
                    out.push('\n');
                }
            }
            _ => {}
        }
    }
}

/// The text of a shape. In the main text of a slide, several paragraphs are its points.
fn paragraphs(n: Node, points: bool) -> String {
    let mut lines = Vec::new();
    for p in n.descendants().filter(|c| c.tag_name().name() == "p") {
        let mut line = String::new();
        for t in p.descendants() {
            match t.tag_name().name() {
                "t" => line.push_str(t.text().unwrap_or_default()),
                "br" => line.push('\n'),
                _ => {}
            }
        }
        if line.trim().is_empty() {
            continue;
        }
        let how = child(p, "pPr");
        let has = |name| how.is_some_and(|h| child(h, name).is_some());
        let level = how
            .and_then(|h| h.attribute("lvl")?.parse::<usize>().ok())
            .unwrap_or(0)
            .min(8);
        let point = !has("buNone") && (points || has("buChar") || has("buAutoNum") || level > 0);
        lines.push((point, level, line));
    }
    let several = lines.len() > 1;
    let mut out = String::new();
    for (point, level, line) in lines {
        if point && several {
            out.push_str(&"  ".repeat(level));
            out.push_str("- ");
            out.push_str(&line.replace('\n', " "));
        } else {
            out.push_str(&line);
        }
        out.push('\n');
    }
    out
}

fn first<'a, 'i>(n: Node<'a, 'i>, names: [&str; 2]) -> Option<Node<'a, 'i>> {
    names.iter().find_map(|k| child(n, k))
}

/// The most empty cells of a chart. A few bytes can name a point far down.
const MAX_GAPS: usize = 200_000;

/// The values behind a chart: a row for each category, a column for each series.
fn chart(xml: &str) -> String {
    let Ok(doc) = parse_xml(xml) else {
        return String::new();
    };
    let gaps_left = Cell::new(MAX_GAPS);
    let values = |n: Option<Node>| {
        let mut out: Vec<String> = Vec::new();
        for p in n.into_iter().flat_map(|n| n.descendants()) {
            if p.tag_name().name() != "pt" {
                continue;
            }
            // Empty cells are left out of the list, so the number of each one counts.
            let at = p.attribute("idx").and_then(|i| i.parse().ok()).unwrap_or(0);
            let gap = usize::saturating_sub(at, out.len());
            if at < 10_000 && gap <= gaps_left.get() {
                gaps_left.set(gaps_left.get() - gap);
                out.resize(out.len().max(at + 1), String::new());
                let v = child(p, "v").and_then(|v| v.text()).unwrap_or_default();
                out[at] = v.to_owned();
            }
        }
        out
    };
    let title = down(doc.root(), "chart").and_then(|c| child(c, "title"));
    let title = title.map(|t| one_line(&paragraphs(t, false)));
    let mut out = match title.filter(|t| !t.is_empty()) {
        Some(t) => format!("### Chart: {t}\n\n"),
        None => "### Chart\n\n".to_owned(),
    };
    let series: Vec<Node> = doc
        .descendants()
        .filter(|n| n.tag_name().name() == "ser")
        .collect();
    let names = series.first().map(|s| values(first(*s, ["cat", "xVal"])));
    let mut columns = vec![names.unwrap_or_default()];
    let mut head = vec!["Category".to_owned()];
    for s in &series {
        head.push(values(child(*s, "tx")).join(" "));
        columns.push(values(first(*s, ["val", "yVal"])));
    }
    let long = columns.iter().map(Vec::len).max().unwrap_or(0);
    let real: usize = columns.iter().map(Vec::len).sum();
    let long = long.min(MAX_GAPS.max(real.saturating_mul(16)) / columns.len());
    let mut rows = vec![head];
    rows.extend((0..long).map(|r| {
        let of = |c: &Vec<String>| c.get(r).cloned().unwrap_or_default();
        columns.iter().map(of).collect()
    }));
    out.push_str(&table(&rows));
    out
}
