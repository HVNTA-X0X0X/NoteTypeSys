//! FSRS 6 Spaced-Repetition Scheduler & Anki-Compatible Deck Export/Import.
//!
//! Implements the 21-parameter Free Spaced Repetition Scheduler (FSRS 6) directly on
//! [`crate::model::library::Flashcard`] plus Anki text export & import (carrying
//! LaTeX and question/answer text cleanly with zero external SQLite bloat).

use std::fmt::Write as _;

use chrono::{Duration, Utc};

use crate::model::library::{Flashcard, FlashcardDeck};

/// The weights that FSRS 6 starts with, learnt from several hundred million reviews.
const W: [f64; 21] = [
    0.212, 1.2931, 2.3065, 8.2956, 6.4133, 0.8334, 3.0194, 0.001, 1.8722, 0.1666, 0.796, 1.4835,
    0.0614, 0.2629, 1.6483, 0.6014, 1.8729, 0.5425, 0.0912, 0.0658, 0.1542,
];
const STABILITY_MIN: f64 = 0.001;

/// The curve is made so that after `stability` days nine of ten cards are still known.
fn curve() -> f64 {
    0.9_f64.powf(-1.0 / W[20]) - 1.0
}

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

/// How likely a card is still known after `elapsed_days`.
#[inline]
pub fn fsrs_retrievability(elapsed_days: f64, stability: f64) -> f64 {
    if stability <= 1e-6 {
        return 0.0;
    }
    (1.0 + curve() * (elapsed_days.max(0.0) / stability)).powf(-W[20])
}

/// Optimal next interval in days for `desired_retention` (default `0.90`).
#[inline]
pub fn fsrs_interval_days(stability: f64, desired_retention: f64) -> f64 {
    let r = desired_retention.clamp(0.70, 0.99);
    (stability / curve() * (r.powf(-1.0 / W[20]) - 1.0)).clamp(1.0, 36_500.0)
}

fn first_difficulty(g: f64) -> f64 {
    W[4] - (W[5] * (g - 1.0)).exp() + 1.0
}

/// Stability and difficulty after the first review of a card.
fn first_memory(rating: FsrsRating) -> (f64, f64) {
    let g = rating as i32 as f64;
    (W[rating as usize - 1], first_difficulty(g).clamp(1.0, 10.0))
}

/// Stability and difficulty after a review `elapsed` days after the last one.
fn next_memory(s: f64, d: f64, elapsed: f64, rating: FsrsRating) -> (f64, f64) {
    let g = rating as i32 as f64;
    let again = rating == FsrsRating::Again;
    let s_next = if elapsed < 1.0 {
        // Twice on one day teaches less than twice on two days.
        let grown = (W[17] * (g - 3.0 + W[18])).exp() * s.powf(-W[19]);
        s * if again { grown } else { grown.max(1.0) }
    } else {
        let forgotten = 1.0 - fsrs_retrievability(elapsed, s);
        if again {
            let left =
                W[11] * d.powf(-W[12]) * ((s + 1.0).powf(W[13]) - 1.0) * (forgotten * W[14]).exp();
            left.min(s / (W[17] * W[18]).exp())
        } else {
            let how_well = match rating {
                FsrsRating::Hard => W[15],
                FsrsRating::Easy => W[16],
                _ => 1.0,
            };
            s * (1.0
                + W[8].exp()
                    * (11.0 - d)
                    * s.powf(-W[9])
                    * ((forgotten * W[10]).exp() - 1.0)
                    * how_well)
        }
    };
    let moved = d - W[6] * (g - 3.0) * (10.0 - d) / 9.0;
    let d_next = W[7] * first_difficulty(4.0) + (1.0 - W[7]) * moved;
    (s_next.max(STABILITY_MIN), d_next.clamp(1.0, 10.0))
}

/// Schedule a [`Flashcard`] in-place using FSRS 6 and return the newly scheduled interval (days).
pub fn review_card(card: &mut Flashcard, rating: FsrsRating, desired_retention: f64) -> f32 {
    let now = Utc::now();
    let again = rating == FsrsRating::Again;
    // Cards that were learnt with the older schedule of the app start from their interval.
    if card.stability <= 0.0 && card.interval_days > 0.0 {
        card.stability = card.interval_days;
        card.difficulty = 5.0;
    }
    let (new_s, new_d) = if card.stability <= 0.0 {
        first_memory(rating)
    } else {
        let elapsed = card
            .last_reviewed_at
            .map(|t| ((now - t).num_seconds().max(0) as f64) / 86_400.0)
            .unwrap_or(card.interval_days as f64);
        if again {
            card.lapses = card.lapses.saturating_add(1);
        }
        let s = (card.stability as f64).max(STABILITY_MIN);
        next_memory(
            s,
            (card.difficulty as f64).clamp(1.0, 10.0),
            elapsed,
            rating,
        )
    };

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
    fn the_schedule_is_that_of_the_reference_program() {
        // Rating, days since the last review, then what py-fsrs 6.3.5 says: stability, difficulty
        // and days until the next review.
        type Step = (usize, f64, f64, f64, f64);
        const STEADY: [Step; 5] = [
            (3, 0.0, 2.306500, 2.118104, 2.0),
            (3, 2.0, 10.964332, 2.111214, 11.0),
            (3, 11.0, 46.280217, 2.104331, 46.0),
            (3, 46.0, 162.862202, 2.097455, 163.0),
            (3, 150.0, 477.974989, 2.090586, 478.0),
        ];
        const MIXED: [Step; 8] = [
            (1, 0.0, 0.212000, 6.413300, 1.0),
            (3, 0.01, 0.246689, 6.402115, 1.0),
            (2, 1.0, 1.314047, 7.596785, 1.0),
            (4, 3.0, 8.652191, 6.778970, 9.0),
            (1, 20.0, 1.415116, 8.926498, 1.0),
            (3, 0.02, 1.453306, 8.912800, 1.0),
            (3, 2.0, 3.366043, 8.899115, 3.0),
            (4, 9.0, 14.203349, 8.516479, 14.0),
        ];
        for steps in [&STEADY[..], &MIXED[..]] {
            let mut memory = None;
            for &(rating, elapsed, stability, difficulty, days) in steps {
                let rating = FsrsRating::ALL[rating - 1];
                let (s, d) = memory.map_or_else(
                    || first_memory(rating),
                    |(s, d)| next_memory(s, d, elapsed, rating),
                );
                assert!(
                    (s - stability).abs() < 2e-3 * stability,
                    "{s} is not {stability}"
                );
                assert!((d - difficulty).abs() < 1e-3, "{d} is not {difficulty}");
                assert_eq!(fsrs_interval_days(s, 0.9).round(), days);
                memory = Some((s, d));
            }
        }
    }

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
            let days = review_card(&mut c, FsrsRating::Good, 0.9);
            assert!(days > last, "{days} after {last}");
            assert!(c.next_review > Utc::now());
            last = days;
            later(&mut c);
        }
        let known = c.stability;
        review_card(&mut c, FsrsRating::Again, 0.9);
        assert!(c.stability < known && c.stability > 0.0);
        assert_eq!((c.lapses, c.repetitions), (1, 0));
        assert!(c.next_review - Utc::now() <= Duration::minutes(10));
        // Learning it again does not start from nothing.
        let left = c.stability;
        review_card(&mut c, FsrsRating::Good, 0.9);
        assert!(c.stability >= left);

        // Cards with the older schedule keep what was learnt.
        let mut c = Flashcard::new("Q", "A");
        c.interval_days = 30.0;
        c.repetitions = 4;
        c.last_reviewed_at = Some(Utc::now() - Duration::days(30));
        assert!(review_card(&mut c, FsrsRating::Good, 0.9) > 30.0);
        // Hard, good and easy are in order.
        let next = |r| {
            let mut c = c.clone();
            later(&mut c);
            review_card(&mut c, r, 0.9)
        };
        assert!(next(FsrsRating::Hard) < next(FsrsRating::Good));
        assert!(next(FsrsRating::Good) < next(FsrsRating::Easy));
    }

    #[test]
    fn fsrs_schedules_increasing_intervals_and_anki_roundtrips() {
        let mut card = Flashcard::new("What is F=ma?", "Newton's Second Law");
        let i1 = review_card(&mut card, FsrsRating::Good, 0.90);
        assert!(i1 >= 1.0 && card.stability > 0.0);
        let mut deck = FlashcardDeck::new("Physics");
        deck.cards.push(card);
        let tsv = export_deck_anki_tsv(&deck);
        let back = import_deck_anki_tsv("Physics", &tsv);
        assert_eq!(back.cards.len(), 1);
        assert_eq!(back.cards[0].question_text, "What is F=ma?");
    }
}
