//! The journal: one page for each day, titled `2026-12-24`, so links such as `[[2026-12-24]]` work.

use std::collections::BTreeSet;

use chrono::{Datelike, NaiveDate, Utc};
use uuid::Uuid;

use super::calendar::{day_key, parse_day};
use super::knowledge_standalone::{KnowledgeNote, KnowledgeSpace, NotionBlock, NotionBlockKind};
use super::knowledge_vault::blocks_from_markdown;

pub const FOLDER: &str = "Journal";
/// A page with this title gives every new day its first blocks.
pub const TEMPLATE: &str = "Daily template";
/// What version 0.6 wrote into the first day by itself.
const OLD_SAMPLE: &str =
    "## Today's Focus\n\n- Capture quick thoughts, lectures, and reflections here.";

impl KnowledgeNote {
    /// The day this page belongs to, when it is a journal page.
    pub fn journal_day(&self) -> Option<NaiveDate> {
        (self.folder == FOLDER)
            .then(|| parse_day(self.title.trim()))
            .flatten()
    }

    fn has_words(&self) -> bool {
        self.blocks.iter().any(|b| {
            !b.text.trim().is_empty()
                || !matches!(
                    b.kind,
                    NotionBlockKind::Paragraph
                        | NotionBlockKind::Todo
                        | NotionBlockKind::BulletList
                        | NotionBlockKind::NumberedList
                        | NotionBlockKind::Heading1
                        | NotionBlockKind::Heading2
                        | NotionBlockKind::Heading3
                )
        })
    }
}

fn template(ks: &KnowledgeSpace) -> Option<&KnowledgeNote> {
    ks.notes
        .iter()
        .find(|n| !n.trashed && n.title.trim().eq_ignore_ascii_case(TEMPLATE))
        .map(|n| &**n)
}

/// Nobody wrote anything here: it is empty or still what the template put there.
fn untouched(ks: &KnowledgeSpace, page: &KnowledgeNote) -> bool {
    if !page.comments.is_empty() || !page.tags.is_empty() {
        return false;
    }
    !page.has_words()
        || template(ks).is_some_and(|t| {
            t.blocks.len() == page.blocks.len()
                && t.blocks
                    .iter()
                    .zip(&page.blocks)
                    .all(|(a, b)| a.kind == b.kind && a.text == b.text && a.checked == b.checked)
        })
}

/// The page of `day`, if there is one.
pub fn page_of(ks: &KnowledgeSpace, day: NaiveDate) -> Option<Uuid> {
    ks.notes
        .iter()
        .find(|n| !n.trashed && n.journal_day() == Some(day))
        .map(|n| n.id)
}

/// The page of `day`; made from the template when there is none.
pub fn open_day(ks: &mut KnowledgeSpace, day: NaiveDate) -> Uuid {
    if let Some(id) = page_of(ks, day) {
        return id;
    }
    let blocks = template(ks)
        .map(|t| {
            t.blocks
                .iter()
                .cloned()
                .map(|mut b| {
                    b.id = Uuid::new_v4();
                    b
                })
                .collect::<Vec<_>>()
        })
        .filter(|b| !b.is_empty())
        .unwrap_or_else(|| vec![NotionBlock::new(NotionBlockKind::Paragraph, "")]);
    add_day(ks, day, blocks)
}

fn add_day(ks: &mut KnowledgeSpace, day: NaiveDate, blocks: Vec<NotionBlock>) -> Uuid {
    let mut page = KnowledgeNote {
        title: day_key(day),
        folder: FOLDER.to_owned(),
        icon: "◷".to_owned(),
        blocks,
        ..KnowledgeNote::default()
    };
    page.sync_body_from_blocks();
    let id = page.id;
    ks.notes.push(page.into());
    id
}

/// Removes the days that were only looked at, except the one on the screen.
pub fn drop_untouched(ks: &mut KnowledgeSpace, keep: Option<Uuid>) {
    let gone: Vec<Uuid> = ks
        .notes
        .iter()
        .filter(|n| Some(n.id) != keep && n.journal_day().is_some() && untouched(ks, n))
        .map(|n| n.id)
        .collect();
    if !gone.is_empty() {
        ks.notes.retain(|n| !gone.contains(&n.id));
        ks.dirty = true;
    }
}

/// The days that have something written on them.
pub fn written_days(ks: &KnowledgeSpace) -> BTreeSet<NaiveDate> {
    ks.notes
        .iter()
        .filter(|n| !n.trashed && n.has_words())
        .filter_map(|n| n.journal_day())
        .collect()
}

/// The same date in earlier years, newest first: how many years ago, and its page.
pub fn earlier_years(ks: &KnowledgeSpace, day: NaiveDate) -> Vec<(i32, Uuid)> {
    let mut found: Vec<(i32, Uuid)> = ks
        .notes
        .iter()
        .filter(|n| !n.trashed && n.has_words())
        .filter_map(|n| Some((n.journal_day()?, n.id)))
        .filter(|(d, _)| (d.month(), d.day()) == (day.month(), day.day()) && d.year() < day.year())
        .map(|(d, id)| (day.year() - d.year(), id))
        .collect();
    found.sort_unstable();
    found
}

/// Whether a folder of files holds the days of the journal.
pub fn is_folder(dir: &str) -> bool {
    dir.eq_ignore_ascii_case(FOLDER)
}

pub fn parse_title(title: &str) -> Option<NaiveDate> {
    parse_day(title.trim())
}

/// Make a page with a date as its title a day of the journal.
pub fn adopt_page(ks: &mut KnowledgeSpace, page: Uuid) {
    if let Some(n) = ks.notes.iter_mut().find(|n| n.id == page) {
        n.folder = FOLDER.to_owned();
        n.icon = "◷".to_owned();
    }
}

/// Brings journals from version 0.6 (plain text per day) and dated pages of an imported vault
/// into the journal.
pub fn adopt(ks: &mut KnowledgeSpace) {
    for (key, text) in std::mem::take(&mut ks.journal_entries) {
        let text = text.trim();
        let Some(day) = parse_day(&key) else {
            continue;
        };
        if text.is_empty() || text == OLD_SAMPLE {
            continue;
        }
        let mut blocks = blocks_from_markdown(text);
        let id = match page_of(ks, day) {
            Some(id) => id,
            None => add_day(ks, day, Vec::new()),
        };
        if let Some(page) = ks.notes.iter_mut().find(|n| n.id == id) {
            page.blocks.append(&mut blocks);
            page.sync_body_from_blocks();
            page.updated_at = Utc::now();
        }
        ks.dirty = true;
    }
    let mut taken = ks
        .notes
        .iter()
        .filter(|n| !n.trashed)
        .filter_map(|n| n.journal_day())
        .collect::<BTreeSet<_>>();
    for page in ks.notes.iter_mut().filter(|n| !n.trashed) {
        if page.folder != FOLDER
            && let Some(day) = parse_day(page.title.trim())
            && page.title.trim() == day_key(day)
            && taken.insert(day)
        {
            page.folder = FOLDER.to_owned();
            page.parent_id = None;
            ks.dirty = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(s: &str) -> NaiveDate {
        parse_day(s).unwrap()
    }

    #[test]
    fn a_day_has_one_page_and_untouched_days_leave_nothing_behind() {
        let mut ks = KnowledgeSpace::empty();
        let a = open_day(&mut ks, day("2026-12-24"));
        assert_eq!(a, open_day(&mut ks, day("2026-12-24")));
        let b = open_day(&mut ks, day("2026-12-23"));
        ks.notes.iter_mut().find(|n| n.id == b).unwrap().blocks[0].text = "Snow".into();
        drop_untouched(&mut ks, None);
        assert_eq!(page_of(&ks, day("2026-12-24")), None);
        assert_eq!(
            written_days(&ks).into_iter().collect::<Vec<_>>(),
            [day("2026-12-23")]
        );
    }

    #[test]
    fn new_days_start_from_the_template() {
        let mut ks = KnowledgeSpace::empty();
        let mut t = KnowledgeNote {
            title: "daily Template".into(),
            ..KnowledgeNote::default()
        };
        t.blocks = blocks_from_markdown("## Plan\n- [ ] First thing");
        ks.notes.push(t.into());
        let id = open_day(&mut ks, day("2026-12-24"));
        let page = ks.notes.iter().find(|n| n.id == id).unwrap();
        assert_eq!(page.blocks[0].text, "Plan");
        assert_eq!(page.blocks[1].kind, NotionBlockKind::Todo);
        drop_untouched(&mut ks, None);
        assert_eq!(page_of(&ks, day("2026-12-24")), None);
    }

    #[test]
    fn old_entries_and_dated_pages_join_the_journal() {
        let mut ks = KnowledgeSpace::empty();
        ks.journal_entries
            .insert("2026-12-20".into(), "Met [[Ada]]".into());
        ks.journal_entries
            .insert("2026-12-21".into(), OLD_SAMPLE.into());
        ks.notes.push(
            KnowledgeNote {
                title: "2025-12-20".into(),
                blocks: blocks_from_markdown("A year before"),
                ..KnowledgeNote::default()
            }
            .into(),
        );
        adopt(&mut ks);
        assert!(ks.journal_entries.is_empty());
        assert_eq!(
            written_days(&ks).into_iter().collect::<Vec<_>>(),
            [day("2025-12-20"), day("2026-12-20")]
        );
        assert_eq!(earlier_years(&ks, day("2026-12-20"))[0].0, 1);
    }
}
