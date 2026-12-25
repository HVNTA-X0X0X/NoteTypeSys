//! FSRS v5 Spaced-Repetition Scheduler & Anki-Compatible Deck Export/Import.
//!
//! Implements the 19-parameter Free Spaced Repetition Scheduler (FSRS v5) directly on
//! [`crate::model::library::Flashcard`] plus Anki TSV/ZIP package export & import (carrying
//! LaTeX and question/answer text cleanly with zero external SQLite bloat).

use std::fmt::Write as _;
use std::io::Write as _;

use chrono::{Duration, Utc};

use crate::model::library::{Flashcard, FlashcardDeck};

/// Default FSRS v5 global weights (`w[0..19]`).
pub const FSRS_V5_W: [f64; 19] = [
    0.40255, 1.18385, 3.173, 15.69105, 7.1949, 0.5345, 1.4604, 0.0046, 1.54575, 0.1192, 1.01925,
    1.9395, 0.11, 0.29605, 2.2698, 0.2315, 2.9898, 0.51655, 0.6621,
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FsrsRating {
    Again = 1,
    Hard = 2,
    Good = 3,
    Easy = 4,
}

impl FsrsRating {
    pub const ALL: [Self; 4] = [Self::Again, Self::Hard, Self::Good, Self::Easy];
    pub const fn label(self) -> &'static str {
        match self {
            Self::Again => "Again",
            Self::Hard => "Hard",
            Self::Good => "Good",
            Self::Easy => "Easy",
        }
    }
}

/// Retrievability `R(t, S) = (1 + (19/81) * t / S)^(-0.5)` (FSRS power forgetting curve).
#[inline]
pub fn fsrs_retrievability(elapsed_days: f64, stability: f64) -> f64 {
    if stability <= 1e-6 {
        return 0.0;
    }
    let factor = 19.0 / 81.0;
    (1.0 + factor * (elapsed_days.max(0.0) / stability)).powf(-0.5)
}

/// Optimal next interval in days for `desired_retention` (default `0.90`).
#[inline]
pub fn fsrs_interval_days(stability: f64, desired_retention: f64) -> f64 {
    let r = desired_retention.clamp(0.70, 0.99);
    let factor = 19.0 / 81.0;
    (stability / factor * (r.powf(-2.0) - 1.0)).clamp(1.0, 36_500.0)
}

/// Schedule a [`Flashcard`] in-place using FSRS v5 and return the newly scheduled interval (days).
pub fn review_card_fsrs_v5(
    card: &mut Flashcard,
    rating: FsrsRating,
    desired_retention: f64,
) -> f32 {
    let w = &FSRS_V5_W;
    let g = rating as i32 as f64;
    let now = Utc::now();

    // Cards that were learnt with the older schedule of the app start from their interval.
    if card.stability <= 0.0 && card.interval_days > 0.0 {
        card.stability = card.interval_days;
        card.difficulty = 5.0;
    }
    let (new_s, new_d) = if card.stability <= 0.0 {
        let s0 = w[(rating as usize - 1).min(3)].max(0.1);
        let d0 = (w[4] - ((g - 1.0) * w[5]).exp() + 1.0).clamp(1.0, 10.0);
        (s0, d0)
    } else {
        let elapsed = card
            .last_reviewed_at
            .map(|t| ((now - t).num_seconds().max(0) as f64) / 86_400.0)
            .unwrap_or(card.interval_days as f64);
        let s = (card.stability as f64).max(0.1);
        let d = (card.difficulty as f64).clamp(1.0, 10.0);
        let r = fsrs_retrievability(elapsed, s);
        // Twice on one day teaches less than twice on two days.
        let same_day = elapsed < 1.0 && rating != FsrsRating::Again;

        let d_init = (w[4] - (3.0 - 1.0) * w[5]).clamp(1.0, 10.0);
        let delta_d = -w[6] * (g - 3.0);
        let d_next =
            (w[7] * d_init + (1.0 - w[7]) * (d + delta_d * (10.0 - d) / 9.0)).clamp(1.0, 10.0);

        let s_next = if same_day {
            let grown = (w[17] * (g - 3.0 + w[18])).exp();
            s * if g >= 3.0 { grown.max(1.0) } else { grown }
        } else if rating == FsrsRating::Again {
            card.lapses = card.lapses.saturating_add(1);
            (w[11] * d.powf(-w[12]) * ((s + 1.0).powf(w[13]) - 1.0) * ((1.0 - r) * w[14]).exp())
                .clamp(0.1, s)
        } else {
            let hard_pen = if rating == FsrsRating::Hard {
                w[15]
            } else {
                1.0
            };
            let easy_bon = if rating == FsrsRating::Easy {
                w[16]
            } else {
                1.0
            };
            let gain = 1.0
                + w[8].exp()
                    * (11.0 - d)
                    * s.powf(-w[9])
                    * (((1.0 - r) * w[10]).exp() - 1.0)
                    * hard_pen
                    * easy_bon;
            (s * gain).max(s + 0.1)
        };
        (s_next, d_next)
    };

    let again = rating == FsrsRating::Again;
    let ivl_days = if again {
        0.0
    } else {
        fsrs_interval_days(new_s, desired_retention).round()
    };

    card.stability = new_s as f32;
    card.difficulty = new_d as f32;
    card.interval_days = ivl_days as f32;
    card.repetitions = if again {
        0
    } else {
        card.repetitions.saturating_add(1)
    };
    card.last_reviewed_at = Some(now);
    // A card that was forgotten comes back in the same session.
    card.next_review = now
        + if again {
            Duration::minutes(10)
        } else {
            Duration::seconds((ivl_days * 86_400.0) as i64)
        };
    ivl_days as f32
}

/// Export a [`FlashcardDeck`] to an Anki-importable UTF-8 TSV text file (`#separator:tab`, `#html:true`).
pub fn export_deck_anki_tsv(deck: &FlashcardDeck) -> String {
    let mut out = String::with_capacity(deck.cards.len() * 128 + 128);
    out.push_str("#separator:tab\n#html:true\n#tags column:3\n");
    let clean = |s: &str| {
        s.replace('\t', " ")
            .replace("\r\n", "<br>")
            .replace('\n', "<br>")
    };
    let deck_tag = deck.title.replace(' ', "_");
    for c in &deck.cards {
        let _ = writeln!(
            out,
            "{}\t{}\tNoteTypeSys::{deck_tag}",
            clean(&c.question_text),
            clean(&c.answer_text)
        );
    }
    out
}

/// Export a [`FlashcardDeck`] as a zipped Anki exchange package (`.notesys-anki.zip` containing TSV + JSON metadata).
pub fn export_deck_anki_zip(deck: &FlashcardDeck) -> Result<Vec<u8>, String> {
    let mut buf = std::io::Cursor::new(Vec::new());
    {
        let mut zip = zip::ZipWriter::new(&mut buf);
        let opts = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);
        zip.start_file("cards_anki.tsv", opts)
            .map_err(|e| format!("Start Anki TSV entry: {e}"))?;
        zip.write_all(export_deck_anki_tsv(deck).as_bytes())
            .map_err(|e| format!("Write Anki TSV: {e}"))?;
        zip.start_file("deck_fsrs.json", opts)
            .map_err(|e| format!("Start FSRS JSON entry: {e}"))?;
        let json = serde_json::to_vec_pretty(deck).map_err(|e| e.to_string())?;
        zip.write_all(&json)
            .map_err(|e| format!("Write FSRS JSON: {e}"))?;
        zip.finish().map_err(|e| format!("Finish Anki zip: {e}"))?;
    }
    Ok(buf.into_inner())
}

/// Import an Anki-exported TSV/CSV text file (`Front<TAB>Back[<TAB>Tags]`) into a [`FlashcardDeck`].
pub fn import_deck_anki_tsv(name: &str, raw: &str) -> FlashcardDeck {
    let mut deck = FlashcardDeck::new(name.to_owned());
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let mut cols = trimmed.split('\t');
        let Some(front) = cols.next() else { continue };
        let Some(back) = cols.next() else { continue };
        let q = front.replace("<br>", "\n").replace("<br/>", "\n");
        let a = back.replace("<br>", "\n").replace("<br/>", "\n");
        if !q.trim().is_empty() || !a.trim().is_empty() {
            deck.cards.push(Flashcard::new(q, a));
        }
    }
    deck
}

/// Build a 30-day historical review activity heatmap (`[day_29_ago .. today]`) and a 14-day
/// upcoming due-card workload forecast across all decks.
pub fn build_review_heatmap_and_forecast(decks: &[FlashcardDeck]) -> ([u32; 30], [u32; 14]) {
    let today = Utc::now().date_naive();
    let mut heat = [0u32; 30];
    let mut forecast = [0u32; 14];
    for deck in decks {
        for card in &deck.cards {
            if card.suspended {
                continue;
            }
            if let Some(last) = card.last_reviewed_at {
                let ago = (today - last.date_naive()).num_days();
                if (0..30).contains(&ago) {
                    heat[29 - ago as usize] += 1;
                }
            }
            let ahead = (card.next_review.date_naive() - today).num_days();
            if ahead <= 0 {
                forecast[0] += 1;
            } else if ahead < 14 {
                forecast[ahead as usize] += 1;
            }
        }
    }
    (heat, forecast)
}

/// Promote every Study Tape occlusion strip on `page` into an active-recall FSRS flashcard
/// carrying the underlying strokes/text covered by that strip.
pub fn promote_page_tape_to_flashcards(
    notebook_id: uuid::Uuid,
    notebook_title: &str,
    page_index: usize,
    page: &crate::model::document::Page,
) -> Vec<Flashcard> {
    let mut cards = Vec::new();
    for (ti, strip) in page.tape_strips.iter().enumerate() {
        let aabb = strip.aabb();
        let covered_text: Vec<&str> = page
            .text_boxes
            .iter()
            .filter(|tb| tb.aabb().intersects(&aabb))
            .map(|tb| tb.text.trim())
            .filter(|s| !s.is_empty())
            .chain(
                page.recognized_ink
                    .iter()
                    .filter(|r| r.bounds.intersects(&aabb))
                    .map(|r| r.text.trim())
                    .filter(|s| !s.is_empty()),
            )
            .collect();
        let covered_strokes: Vec<crate::model::ink::Stroke> = page
            .strokes
            .iter()
            .filter(|s| s.aabb.intersects(&aabb))
            .cloned()
            .collect();
        let answer = if !covered_text.is_empty() {
            covered_text.join(" ")
        } else if !covered_strokes.is_empty() {
            // The handwriting itself is the answer.
            String::new()
        } else {
            continue;
        };
        let mut card = Flashcard::new(
            format!(
                "What is under tape {} on page {} of {notebook_title}?",
                ti + 1,
                page_index + 1
            ),
            answer,
        );
        card.source_notebook_id = Some(notebook_id);
        card.source_page = Some(page_index);
        card.answer_strokes = covered_strokes;
        cards.push(card);
    }
    cards
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn intervals_grow_and_a_lapse_brings_a_card_back_today() {
        let later = |c: &mut Flashcard| {
            let days = f64::from(c.interval_days);
            c.last_reviewed_at = Some(Utc::now() - Duration::seconds((days * 86_400.0) as i64));
        };
        let mut c = Flashcard::new("Q", "A");
        assert!(c.next_review <= Utc::now());
        let mut last = 0.0;
        for _ in 0..5 {
            let days = review_card_fsrs_v5(&mut c, FsrsRating::Good, 0.9);
            assert!(days > last, "{days} after {last}");
            assert!(c.next_review > Utc::now());
            last = days;
            later(&mut c);
        }
        let known = c.stability;
        review_card_fsrs_v5(&mut c, FsrsRating::Again, 0.9);
        assert!(c.stability < known && c.stability > 0.0);
        assert_eq!((c.lapses, c.repetitions), (1, 0));
        assert!(c.next_review - Utc::now() <= Duration::minutes(10));
        // Learning it again does not start from nothing.
        let left = c.stability;
        review_card_fsrs_v5(&mut c, FsrsRating::Good, 0.9);
        assert!(c.stability >= left);

        // Cards with the older schedule keep what was learnt.
        let mut c = Flashcard::new("Q", "A");
        c.interval_days = 30.0;
        c.repetitions = 4;
        c.last_reviewed_at = Some(Utc::now() - Duration::days(30));
        assert!(review_card_fsrs_v5(&mut c, FsrsRating::Good, 0.9) > 30.0);
        // Hard, good and easy are in order.
        let next = |r| {
            let mut c = c.clone();
            later(&mut c);
            review_card_fsrs_v5(&mut c, r, 0.9)
        };
        assert!(next(FsrsRating::Hard) < next(FsrsRating::Good));
        assert!(next(FsrsRating::Good) < next(FsrsRating::Easy));
    }

    #[test]
    fn fsrs_v5_schedules_increasing_intervals_and_anki_roundtrips() {
        let mut card = Flashcard::new("What is F=ma?", "Newton's Second Law");
        let i1 = review_card_fsrs_v5(&mut card, FsrsRating::Good, 0.90);
        assert!(i1 >= 1.0 && card.stability > 0.0);
        let mut deck = FlashcardDeck::new("Physics");
        deck.cards.push(card);
        let tsv = export_deck_anki_tsv(&deck);
        let back = import_deck_anki_tsv("Physics", &tsv);
        assert_eq!(back.cards.len(), 1);
        assert_eq!(back.cards[0].question_text, "What is F=ma?");
    }
}
