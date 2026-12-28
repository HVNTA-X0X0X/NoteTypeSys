use super::*;
use crate::model::document::{CoverStyle, PaperSize, PaperTemplate, PaperTheme};
use crate::model::ink::{StrokeSample, TextBox};

fn notebook() -> Notebook {
    Notebook::new(
        "Shared",
        None,
        CoverStyle::NoCover,
        PaperSize::A4,
        PaperTemplate::Blank,
        PaperTheme::White,
    )
}

fn stroke(x: f32) -> Stroke {
    let mut s = Stroke {
        id: Uuid::new_v4(),
        samples: Arc::new(vec![
            StrokeSample {
                x,
                y: 10.0,
                ..Default::default()
            };
            3
        ]),
        ..Default::default()
    };
    s.recompute_aabb();
    s
}

fn text(t: &str) -> TextBox {
    TextBox {
        id: Uuid::new_v4(),
        text: t.into(),
        ..Default::default()
    }
}

/// What everyone must agree on.
fn content(nb: &mut Notebook) -> String {
    let b = Book::of(nb, None, 0);
    let pages: Vec<_> = b
        .pages
        .iter()
        .map(|p| (p.id, fields(p), serde_json::to_value(&p.strokes).unwrap()))
        .collect();
    serde_json::to_string(&(b.head, b.blocks, pages)).unwrap()
}

/// Patches as the other side gets them.
fn sent(p: &Patch) -> Patch {
    let p: Patch = serde_json::from_slice(&serde_json::to_vec(p).unwrap()).unwrap();
    p.checked().unwrap()
}

#[test]
fn a_patch_turns_the_old_state_into_the_new_one() {
    let mut a = notebook();
    a.pages[0].strokes = (0..5).map(|i| stroke(i as f32)).collect();
    a.pages[0].text_boxes = vec![text("one"), text("two")];
    let mut b = a.clone();
    let before = Book::of(&mut a, None, 0);
    b.title = "New title".into();
    b.pages[0].strokes.remove(1);
    b.pages[0].strokes.swap(0, 2);
    b.pages[0].strokes.push(stroke(9.0));
    b.pages[0].text_boxes[1].text = "changed".into();
    b.pages[0].bookmarked = true;
    let mut extra = b.pages[0].clone();
    extra.id = Uuid::new_v4();
    b.pages.insert(0, extra);
    let after = Book::of(&mut b, None, 0);
    let patch = sent(&before.diff(&after));
    assert!(before.diff(&before).is_empty());
    let mut book = before.clone();
    book.apply(&patch);
    book.show(&before, &mut a);
    assert_eq!(content(&mut a), content(&mut b));
}

#[test]
fn one_more_stroke_is_a_small_message() {
    let mut a = notebook();
    a.pages[0].strokes = (0..2000).map(|i| stroke(i as f32)).collect();
    let before = Book::of(&mut a, None, 0);
    a.pages[0].strokes.push(stroke(1.0));
    let patch = before.diff(&Book::of(&mut a, Some(&before), 0));
    assert!(serde_json::to_vec(&patch).unwrap().len() < 2000);
}

#[test]
fn undo_leaves_what_others_wrote() {
    let mut a = notebook();
    let mut undo = crate::engine::undo::UndoStack::default();
    undo.push(0, a.pages[0].clone());
    a.pages[0].text_boxes.push(text("mine"));
    let mut b = a.clone();
    let mut mine = Shared::new(&mut a, true);
    let mut theirs = Shared::new(&mut b, false);
    b.pages[0].strokes.push(stroke(4.0));
    let patch = sent(&theirs.local(&mut b, 0).unwrap());
    mine.remote(&patch, &mut a);
    undo.follow(&patch);
    let id = a.pages[0].id;
    undo.undo_for_page(&mut a.pages, id);
    assert!(a.pages[0].text_boxes.is_empty());
    assert_eq!(a.pages[0].strokes.len(), 1);
}

#[test]
fn two_people_in_the_same_paragraph_lose_no_text() {
    let run = |gone: &str, new: &str| Run {
        at: 0,
        gone: vec![gone.into()],
        new: vec![new.into()],
    };
    let mut blocks: Vec<Value> = vec!["start".into(), "end".into()];
    run("start", "start by A").apply(&mut blocks);
    run("start", "start by B").apply(&mut blocks);
    assert_eq!(blocks, ["start by B", "start by A", "end"]);
}

#[test]
fn impossible_pages_and_ink_are_refused() {
    let mut a = notebook();
    let before = Book::of(&mut a, None, 0);
    let mut far = a.clone();
    far.pages[0].strokes.push(stroke(1e30));
    assert!(!before.diff(&Book::of(&mut far, None, 0)).is_sound());
    let mut wide = a.clone();
    wide.pages[0].width_mm = 0.0;
    let mut book = before.clone();
    book.apply(&before.diff(&Book::of(&mut wide, None, 0)));
    assert_eq!(book.pages[0].width_mm, a.pages[0].width_mm);
}

#[test]
fn a_page_is_always_left() {
    let mut a = notebook();
    let mut second = a.pages[0].clone();
    second.id = Uuid::new_v4();
    a.pages.push(second);
    let mut book = Book::of(&mut a, None, 0);
    for keep in [0, 1] {
        let full = Book::of(&mut a, None, 0);
        let mut target = full.clone();
        target.pages.remove(1 - keep);
        book.apply(&sent(&full.diff(&target)));
    }
    assert_eq!(book.pages.len(), 1);
}

/// Three people change things at random while messages are under way for a random time.
#[test]
fn everyone_ends_with_the_same_notebook() {
    for seed in 1..40u64 {
        let mut x = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15);
        let mut random = |n: usize| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            (x >> 11) as usize % n
        };
        let mut first = notebook();
        first.pages[0].strokes = (0..4).map(|i| stroke(i as f32)).collect();
        first.pages[0].text_boxes = (0..3).map(|i| text(&i.to_string())).collect();
        // Number 0 is the host.
        let mut books = [first.clone(), first.clone(), first];
        let mut sides: Vec<Shared> = books
            .iter_mut()
            .enumerate()
            .map(|(i, b)| Shared::new(b, i == 0))
            .collect();
        // `None` confirms.
        let mut to_host: [VecDeque<Patch>; 3] = Default::default();
        let mut to_guest: [VecDeque<Option<Patch>>; 3] = Default::default();
        for step in 0..160 {
            let who = random(3);
            if step < 100 {
                let nb = &mut books[who];
                let pages = nb.pages.len();
                let page = random(pages);
                let p = &mut nb.pages[page];
                p.bump_dirty();
                match random(9) {
                    0 | 1 => p.strokes.push(stroke(step as f32)),
                    2 if !p.strokes.is_empty() => {
                        let i = random(p.strokes.len());
                        p.strokes.remove(i);
                    }
                    3 if !p.strokes.is_empty() => {
                        let i = random(p.strokes.len());
                        p.strokes[i].base_width_mm = step as f32;
                        p.strokes[i].recompute_aabb();
                    }
                    4 if !p.text_boxes.is_empty() => {
                        let i = random(p.text_boxes.len());
                        p.text_boxes[i].text = format!("{who} {step}");
                    }
                    5 => p.text_boxes.reverse(),
                    6 => nb.title = format!("{who} {step}"),
                    7 if pages < 5 => {
                        let mut new = nb.pages[page].clone();
                        new.id = Uuid::new_v4();
                        nb.pages.insert(page, new);
                    }
                    8 if pages > 2 => {
                        nb.pages.remove(page);
                    }
                    _ => {}
                }
            }
            let active = random(books[who].pages.len());
            // Pages that were not active count their changes themselves, and so does this test.
            if let Some(p) = sides[who].local(&mut books[who], active) {
                if who == 0 {
                    for guest in &mut to_guest[1..3] {
                        guest.push_back(Some(sent(&p)));
                    }
                } else {
                    to_host[who].push_back(sent(&p));
                }
            }
            for g in 1..3 {
                while random(3) == 0 || step == 159 {
                    let Some(p) = to_host[g].pop_front() else {
                        break;
                    };
                    if let Some(own) = sides[0].local(&mut books[0], 0) {
                        for guest in &mut to_guest[1..3] {
                            guest.push_back(Some(sent(&own)));
                        }
                    }
                    sides[0].remote(&p, &mut books[0]);
                    to_guest[g].push_back(None);
                    to_guest[3 - g].push_back(Some(p));
                }
            }
        }
        for g in 1..3 {
            while let Some(m) = to_guest[g].pop_front() {
                match m {
                    Some(p) => {
                        assert!(sides[g].local(&mut books[g], 0).is_none());
                        sides[g].remote(&p, &mut books[g]);
                    }
                    None => sides[g].confirmed(),
                }
            }
        }
        let host = content(&mut books[0]);
        assert_eq!(host, content(&mut books[1]), "seed {seed}");
        assert_eq!(host, content(&mut books[2]), "seed {seed}");
    }
}
