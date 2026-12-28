//! Templates, papers, plugins and styles to add with a click.
//!
//! The app brings a set along. More comes from the `gallery` folder of the project, only when the
//! user asks for it; a file is taken only if its SHA-256 is the one in the list.

use serde::Deserialize;

use crate::cloud::http::{HttpRequest, default_client};

const FROM: &str = "https://raw.githubusercontent.com/HVNTA-X0X0X/NoteTypeSys/main/gallery/";
/// No file here is larger.
const MOST: usize = 1 << 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Page,
    Paper,
    Plugin,
    Style,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Item {
    pub kind: Kind,
    pub name: String,
    #[serde(default)]
    pub about: String,
    #[serde(default)]
    pub author: String,
    pub file: String,
    pub sha256: String,
}

const INDEX: &str = include_str!("../../gallery/index.json");
const FILES: &[(&str, &str)] = &[
    ("axes.lua", include_str!("../../gallery/axes.lua")),
    (
        "blueprint.paper.json",
        include_str!("../../gallery/blueprint.paper.json"),
    ),
    ("book.md", include_str!("../../gallery/book.md")),
    ("decision.md", include_str!("../../gallery/decision.md")),
    ("exam.md", include_str!("../../gallery/exam.md")),
    (
        "kraft.paper.json",
        include_str!("../../gallery/kraft.paper.json"),
    ),
    ("lab-report.md", include_str!("../../gallery/lab-report.md")),
    (
        "large-print.css",
        include_str!("../../gallery/large-print.css"),
    ),
    ("newspaper.css", include_str!("../../gallery/newspaper.css")),
    (
        "night.paper.json",
        include_str!("../../gallery/night.paper.json"),
    ),
    (
        "numbered-lines.lua",
        include_str!("../../gallery/numbered-lines.lua"),
    ),
    ("ocean.css", include_str!("../../gallery/ocean.css")),
    (
        "page-numbers.lua",
        include_str!("../../gallery/page-numbers.lua"),
    ),
    ("recipe.md", include_str!("../../gallery/recipe.md")),
    ("source.md", include_str!("../../gallery/source.md")),
    ("thesis.md", include_str!("../../gallery/thesis.md")),
    ("tidy.json", include_str!("../../gallery/tidy.json")),
    ("to-do.json", include_str!("../../gallery/to-do.json")),
    ("trip.md", include_str!("../../gallery/trip.md")),
];

fn hash(text: &str) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(text)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// The list, without anything that has no plain file name.
fn read(json: &str) -> Vec<Item> {
    // One entry of a newer kind does not take the others with it.
    let all: Vec<serde_json::Value> = serde_json::from_str(json).unwrap_or_default();
    all.into_iter()
        .filter_map(|v| serde_json::from_value::<Item>(v).ok())
        .filter(|i| {
            let plain = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '.' | '_');
            let ending = match i.kind {
                Kind::Page => i.file.ends_with(".md"),
                Kind::Paper => i.file.ends_with(".paper.json"),
                Kind::Plugin => i.file.ends_with(".lua") || i.file.ends_with(".json"),
                Kind::Style => i.file.ends_with(".css"),
            };
            ending
                && !i.file.starts_with('.')
                && i.file.chars().all(plain)
                && !i.name.trim().is_empty()
                && i.name.chars().count() < 60
                && !i
                    .name
                    .contains(|c: char| c.is_control() || "\\/:*?\"<>|.".contains(c))
        })
        .collect()
}

/// What the app brings along.
pub fn own() -> Vec<Item> {
    read(INDEX)
}

/// What is in the project's folder now.
pub fn newest() -> Result<Vec<Item>, String> {
    let list = read(&fetch("index.json")?);
    if list.is_empty() {
        return Err("The gallery could not be read".into());
    }
    Ok(list)
}

fn fetch(file: &str) -> Result<String, String> {
    let answer = default_client()
        .send(&HttpRequest::get(format!("{FROM}{file}")))
        .and_then(|r| r.checked())
        .map_err(|e| e.to_string().chars().take(140).collect::<String>())?;
    if answer.body.len() > MOST {
        return Err("The file is too large".into());
    }
    String::from_utf8(answer.body).map_err(|_| "The file is not text".into())
}

/// The file of an item, checked.
pub fn content(item: &Item) -> Result<String, String> {
    if let Some((_, text)) = FILES.iter().find(|f| f.0 == item.file)
        && hash(text) == item.sha256.to_lowercase()
    {
        return Ok((*text).to_owned());
    }
    let text = fetch(&item.file)?;
    if hash(&text) != item.sha256.to_lowercase() {
        return Err("The file is not the one in the list, so it was not added".into());
    }
    Ok(text)
}

/// The two files of a Lua plugin.
pub fn plugin_files(item: &Item, text: &str) -> (String, String) {
    let line = |s: &str| s.replace(['\r', '\n'], " ");
    let ini = format!(
        "[about]\nauthor={}\ndescription={}\nversion=1.0\n\n[plugin]\nmainfile=main.lua\n",
        line(&item.author),
        line(&item.about),
    );
    (ini, text.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everything_in_the_gallery_works() {
        let all = own();
        assert_eq!(all.len(), FILES.len());
        for i in &all {
            let text = FILES.iter().find(|f| f.0 == i.file).unwrap().1;
            assert_eq!(hash(text), i.sha256, "{}", i.file);
            match i.kind {
                Kind::Page => {
                    let mut ks = crate::engine::knowledge_standalone::KnowledgeSpace::empty();
                    crate::engine::knowledge_vault::add_markdown_page(&mut ks, &i.name, text, None);
                    assert!(ks.notes.last().unwrap().blocks.len() > 5, "{}", i.file);
                }
                Kind::Paper => {
                    let p: crate::model::custom_templates::CustomPaperTemplate =
                        serde_json::from_str(text).unwrap();
                    assert_eq!(p.name, i.name);
                }
                Kind::Plugin if i.file.ends_with(".json") => {
                    serde_json::from_str::<crate::engine::macros::TextPlugin>(text).unwrap();
                }
                Kind::Plugin => {
                    let d = tempfile::tempdir().unwrap();
                    let (ini, main) = plugin_files(i, text);
                    std::fs::write(d.path().join("plugin.ini"), ini).unwrap();
                    std::fs::write(d.path().join("main.lua"), main).unwrap();
                    let about = crate::engine::lua_plugins::About::read(d.path()).unwrap();
                    let p = crate::engine::lua_plugins::Plugin::load(about).unwrap();
                    assert_eq!(p.commands.len(), 1, "{}", i.file);
                }
                Kind::Style => {
                    let s = crate::engine::knowledge_style::parse(text);
                    assert_ne!(s, Default::default(), "{}", i.file);
                }
            }
        }
    }

    #[test]
    fn a_foreign_list_cannot_name_other_places() {
        let one = |kind: &str, name: &str, file: &str| {
            let json =
                format!(r#"[{{"kind":"{kind}","name":"{name}","file":"{file}","sha256":""}}]"#);
            read(&json).len()
        };
        assert_eq!(one("page", "Good", "good.md"), 1);
        for bad in ["../a.md", "a/b.md", ".md", "a.exe", "C:a.md", "a.md?x"] {
            assert_eq!(one("page", "Good", bad), 0, "{bad}");
        }
        assert_eq!(one("plugin", "../up", "a.lua"), 0);
        assert_eq!(one("rocket", "New kind", "a.lua"), 0);
    }
}
