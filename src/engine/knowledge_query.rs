//! The search language of Knowledge, shared by query blocks and the quick switcher.
//!
//! `tag:bio in:"Year 1" status:done -draft "exact words" sort:title limit:20` lists pages;
//! adding `task:open`, `task:done` or `task:any` lists their to-dos instead. Pure logic.

use uuid::Uuid;

use super::knowledge_inline::note_tags;
use super::knowledge_standalone::{KnowledgeNote, KnowledgeSpace, NotionBlockKind};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Sort {
    #[default]
    Updated,
    Created,
    Title,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Tasks {
    Open,
    Done,
    Any,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Rule {
    Text(String),
    Tag(String),
    Under(String),
    /// A property's name and the text its value contains; no text means "is set".
    Property(String, String),
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Query {
    /// Each rule, and whether it must not hold.
    rules: Vec<(Rule, bool)>,
    tasks: Option<Tasks>,
    sort: Sort,
    limit: Option<usize>,
}

/// One line of a result.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hit {
    pub page: Uuid,
    /// The to-do, when the query asks for to-dos.
    pub task: Option<Uuid>,
    pub text: String,
    pub done: bool,
}

/// Splits at spaces outside `"…"`. The quotes are dropped.
fn tokens(text: &str) -> Vec<String> {
    let mut out = vec![String::new()];
    let mut quoted = false;
    for c in text.chars() {
        match c {
            '"' => quoted = !quoted,
            c if c.is_whitespace() && !quoted => out.push(String::new()),
            c => out.last_mut().expect("never empty").push(c),
        }
    }
    out.retain(|t| !t.is_empty());
    out
}

impl Query {
    pub fn parse(text: &str) -> Self {
        let mut q = Self::default();
        for token in tokens(text) {
            let (token, not) = match token.strip_prefix('-') {
                Some(t) if !t.is_empty() => (t.to_owned(), true),
                _ => (token, false),
            };
            let rule = if let Some(tag) = token.strip_prefix('#').filter(|t| !t.is_empty()) {
                Rule::Tag(tag.to_lowercase())
            } else if let Some((key, value)) = token.split_once(':')
                && !key.is_empty()
                && !value.starts_with("//")
            {
                let value = value.trim().to_lowercase();
                match key.to_lowercase().as_str() {
                    "tag" => Rule::Tag(value.trim_start_matches('#').to_owned()),
                    "in" | "path" => Rule::Under(value),
                    "task" | "tasks" => {
                        q.tasks = Some(match value.as_str() {
                            "done" | "closed" => Tasks::Done,
                            "any" | "all" | "" => Tasks::Any,
                            _ => Tasks::Open,
                        });
                        continue;
                    }
                    "sort" => {
                        q.sort = match value.as_str() {
                            "title" | "name" => Sort::Title,
                            "created" => Sort::Created,
                            _ => Sort::Updated,
                        };
                        continue;
                    }
                    "limit" => {
                        q.limit = value.parse().ok();
                        continue;
                    }
                    key => Rule::Property(key.to_owned(), value),
                }
            } else {
                Rule::Text(token.to_lowercase())
            };
            q.rules.push((rule, not));
        }
        q
    }

    pub fn is_empty(&self) -> bool {
        self.rules.is_empty() && self.tasks.is_none()
    }

    /// Everything that matches, sorted and cut to the limit. `skip` is the page the query is on.
    pub fn run(&self, ks: &KnowledgeSpace, skip: Option<Uuid>) -> Vec<Hit> {
        if self.is_empty() {
            return Vec::new();
        }
        let mut pages: Vec<&KnowledgeNote> = ks
            .notes
            .iter()
            .filter(|n| !n.trashed && Some(n.id) != skip && self.page_matches(ks, n))
            .map(|n| &**n)
            .collect();
        match self.sort {
            Sort::Updated => pages.sort_by_key(|n| std::cmp::Reverse(n.updated_at)),
            Sort::Created => pages.sort_by_key(|n| std::cmp::Reverse(n.created_at)),
            Sort::Title => pages.sort_by_cached_key(|n| n.title.to_lowercase()),
        }
        let limit = self.limit.unwrap_or(200);
        let Some(tasks) = self.tasks else {
            return pages
                .iter()
                .take(limit)
                .map(|n| Hit {
                    page: n.id,
                    task: None,
                    text: n.title.clone(),
                    done: false,
                })
                .collect();
        };
        pages
            .iter()
            .flat_map(|n| n.blocks.iter().map(move |b| (n, b)))
            .filter(|(n, b)| {
                b.kind == NotionBlockKind::Todo
                    && !b.text.trim().is_empty()
                    && match tasks {
                        Tasks::Open => !b.checked,
                        Tasks::Done => b.checked,
                        Tasks::Any => true,
                    }
                    && self.rules.iter().all(|(r, not)| match r {
                        Rule::Text(t) => {
                            (b.text.to_lowercase().contains(t)
                                || n.title.to_lowercase().contains(t))
                                != *not
                        }
                        _ => true,
                    })
            })
            .take(limit)
            .map(|(n, b)| Hit {
                page: n.id,
                task: Some(b.id),
                text: b.text.clone(),
                done: b.checked,
            })
            .collect()
    }

    fn page_matches(&self, ks: &KnowledgeSpace, n: &KnowledgeNote) -> bool {
        self.rules.iter().all(|(rule, not)| {
            let holds = match rule {
                // For to-dos the words are looked for in the to-do itself.
                Rule::Text(_) if self.tasks.is_some() => return true,
                Rule::Text(t) => {
                    n.title.to_lowercase().contains(t) || n.body.to_lowercase().contains(t)
                }
                Rule::Tag(t) => note_tags(n).iter().any(|own| {
                    let own = own.to_lowercase();
                    own.strip_prefix(t.as_str())
                        .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
                }),
                Rule::Under(t) => ks
                    .note_breadcrumbs(n.id)
                    .iter()
                    .any(|(id, title)| *id != n.id && title.to_lowercase().contains(t)),
                Rule::Property(key, value) => n.properties.iter().any(|(k, v)| {
                    k.to_lowercase() == *key && v.to_lowercase().contains(value.as_str())
                }),
            };
            holds != *not
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::knowledge_vault::add_markdown_page;

    fn space() -> KnowledgeSpace {
        let mut ks = KnowledgeSpace::empty();
        let year = add_markdown_page(&mut ks, "Year 1", "", None);
        for (title, text, parent) in [
            (
                "Cells",
                "---\nstatus: Done\n---\nMembranes #bio/cells\n- [ ] read chapter\n- [x] draw",
                Some(year),
            ),
            ("Rocks", "Granite #geo\n- [ ] read map", Some(year)),
            ("Zebra", "Stripes #bio https://a.b/c", None),
        ] {
            add_markdown_page(&mut ks, title, text, parent);
        }
        ks
    }

    fn found(ks: &KnowledgeSpace, q: &str) -> Vec<String> {
        Query::parse(&format!("{q} sort:title"))
            .run(ks, None)
            .into_iter()
            .map(|h| h.text)
            .collect()
    }

    #[test]
    fn pages_are_found_by_tag_place_property_and_words() {
        let ks = space();
        assert_eq!(found(&ks, "tag:bio"), ["Cells", "Zebra"]);
        assert_eq!(found(&ks, "#bio -stripes"), ["Cells"]);
        assert_eq!(found(&ks, "in:\"year 1\""), ["Cells", "Rocks"]);
        assert_eq!(found(&ks, "status:done"), ["Cells"]);
        assert_eq!(found(&ks, "-status: tag:bio"), ["Zebra"]);
        assert_eq!(found(&ks, "https://a.b"), ["Zebra"]);
        assert_eq!(found(&ks, "tag:bi"), [""; 0], "half a tag is another tag");
        assert_eq!(found(&ks, "limit:1 in:year").len(), 1);
        assert!(Query::parse("  ").run(&ks, None).is_empty());
    }

    #[test]
    fn to_dos_are_found_across_pages() {
        let ks = space();
        assert_eq!(found(&ks, "task:open"), ["read chapter", "read map"]);
        assert_eq!(found(&ks, "task:open map"), ["read map"]);
        assert_eq!(found(&ks, "task:done tag:bio"), ["draw"]);
        assert_eq!(found(&ks, "task:any tag:geo -read"), [""; 0]);
    }
}
