//! Notes from the captions of a video, with every line leading back to its moment.

use chrono::NaiveDate;
use uuid::Uuid;

use super::study::{self, Passage, Place};
use super::transcript::{self, Cue};

/// The id of a YouTube video, from any of the usual forms of its address.
pub fn youtube_id(url: &str) -> Option<&str> {
    let rest = url
        .trim()
        .trim_start_matches("https://")
        .trim_start_matches("http://")
        .trim_start_matches("www.")
        .trim_start_matches("m.");
    let tail = if let Some(t) = rest.strip_prefix("youtu.be/") {
        t
    } else {
        let path = rest.strip_prefix("youtube.com/")?;
        if let Some(q) = path.strip_prefix("watch?") {
            q.split('&').find_map(|p| p.strip_prefix("v="))?
        } else {
            ["shorts/", "live/", "embed/"]
                .iter()
                .find_map(|p| path.strip_prefix(p))?
        }
    };
    let end = tail
        .find(|c: char| !c.is_ascii_alphanumeric() && c != '-' && c != '_')
        .unwrap_or(tail.len());
    (end == 11).then(|| &tail[..end])
}

/// Address of a moment in the video. Other sites have no common way to say that.
fn moment(url: &str, ms: u64) -> String {
    match youtube_id(url) {
        Some(id) => format!("https://youtu.be/{id}?t={}", ms / 1000),
        None => url.trim().to_owned(),
    }
}

fn clock(ms: u64) -> String {
    let s = ms / 1000;
    match s / 3600 {
        0 => format!("{}:{:02}", s / 60, s % 60),
        h => format!("{h}:{:02}:{:02}", s / 60 % 60, s % 60),
    }
}

/// `1:02` or `1:02:03` at the start of a line, and what follows.
fn leading_time(line: &str) -> Option<(u64, &str)> {
    let end = line
        .find(|c: char| !c.is_ascii_digit() && c != ':')
        .unwrap_or(line.len());
    let parts: Vec<&str> = line[..end].split(':').collect();
    if !(2..=3).contains(&parts.len()) || parts[1..].iter().any(|p| p.len() != 2) {
        return None;
    }
    let mut s = 0u64;
    for p in &parts {
        s = s.checked_mul(60)?.checked_add(p.parse::<u64>().ok()?)?;
    }
    Some((s.checked_mul(1000)?, line[end..].trim()))
}

/// Captions from an SRT or WebVTT file, or from the transcript that YouTube shows next to a video,
/// where a time stands in front of or above each line. Text without times is one long caption.
pub fn captions(text: &str) -> Result<Vec<Cue>, String> {
    if text.contains("-->") {
        return transcript::parse(text).map_err(str::to_owned);
    }
    if text.len() as u64 > transcript::MAX_BYTES {
        return Err("Captions must be 2 MiB or smaller.".into());
    }
    let mut cues: Vec<Cue> = Vec::new();
    for line in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
        if let Some((ms, rest)) = leading_time(line) {
            if let Some(last) = cues.last_mut() {
                last.end_ms = ms.max(last.start_ms);
            }
            cues.push(Cue {
                start_ms: ms,
                end_ms: ms + 5000,
                text: rest.to_owned(),
                ..Cue::default()
            });
        } else {
            if cues.is_empty() {
                cues.push(Cue::default());
            }
            if let Some(last) = cues.last_mut() {
                if !last.text.is_empty() {
                    last.text.push(' ');
                }
                last.text.push_str(line);
            }
        }
    }
    cues.retain(|c| !c.text.is_empty());
    if cues.is_empty() {
        return Err("There are no captions in this text".into());
    }
    Ok(cues)
}

/// A page with the main points, the terms and the whole text.
pub fn page(title: &str, url: &str, cues: &[Cue], today: NaiveDate) -> String {
    let link = |ms: u64| {
        if url.trim().is_empty() {
            clock(ms)
        } else {
            format!("[{}]({})", clock(ms), moment(url, ms))
        }
    };
    let mut items = Vec::new();
    study::push_cues(&mut items, Uuid::nil(), cues);
    let notes = study::smart_notes(&items, today);
    let mut md = format!("# {title}\n\n");
    if !url.trim().is_empty() {
        md.push_str(&format!("[Watch the video]({})\n\n", url.trim()));
    }
    let point = |p: &Passage| match p.place {
        Place::Recording { ms, .. } => format!("- {} {}\n", link(ms), p.text.trim()),
        _ => format!("- {}\n", p.text.trim()),
    };
    if !notes.main_points.is_empty() {
        md.push_str("## Main points\n\n");
        md.extend(notes.main_points.iter().map(point));
        md.push('\n');
    }
    if !notes.terms.is_empty() {
        md.push_str("## Terms\n\n");
        for (term, meaning) in &notes.terms {
            md.push_str(&format!("- **{term}**: {meaning}\n"));
        }
        md.push('\n');
    }
    md.push_str("## Transcript\n");
    let mut from = None;
    for c in cues {
        // A new paragraph about every minute.
        if from.is_none_or(|f: u64| c.start_ms >= f + 60_000) {
            md.push_str(&format!("\n{} ", link(c.start_ms)));
            from = Some(c.start_ms);
        } else {
            md.push(' ');
        }
        md.push_str(c.text.trim());
    }
    md.push('\n');
    md
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn video_addresses_are_understood() {
        for u in [
            "https://www.youtube.com/watch?v=dQw4w9WgXcQ&t=3s",
            "youtu.be/dQw4w9WgXcQ?si=abc",
            "https://m.youtube.com/shorts/dQw4w9WgXcQ",
            "https://www.youtube.com/watch?list=x&v=dQw4w9WgXcQ",
        ] {
            assert_eq!(youtube_id(u), Some("dQw4w9WgXcQ"), "{u}");
        }
        assert_eq!(youtube_id("https://example.com/watch?v=dQw4w9WgXcQ"), None);
        assert_eq!(youtube_id("https://youtu.be/short"), None);
        assert_eq!(
            moment("youtu.be/dQw4w9WgXcQ", 65_400),
            "https://youtu.be/dQw4w9WgXcQ?t=65"
        );
    }

    #[test]
    fn a_copied_transcript_has_its_times() {
        let c =
            captions("0:00\nWelcome back\n0:05 Osmosis is easy\n1:02:03\nlast\nline\n").unwrap();
        let got: Vec<_> = c
            .iter()
            .map(|c| (c.start_ms, c.end_ms, c.text.as_str()))
            .collect();
        assert_eq!(
            got,
            [
                (0, 5000, "Welcome back"),
                (5000, 3_723_000, "Osmosis is easy"),
                (3_723_000, 3_728_000, "last line")
            ]
        );
        assert_eq!(
            captions("just text\nmore").unwrap()[0].text,
            "just text more"
        );
        assert_eq!(
            captions("1\n00:00:01,000 --> 00:00:02,000\nHello\n").unwrap()[0].start_ms,
            1000
        );
        assert!(captions(" \n").is_err());
        assert_eq!(leading_time("12:5 no"), None);
        assert_eq!(leading_time("99999999999999999999:00 no"), None);
    }

    #[test]
    fn the_page_links_to_the_moments() {
        let cues = captions(
            "0:00 Osmosis is the movement of water through a membrane.\n0:20 It needs no energy.\n\
             1:10 Diffusion is the movement of particles from high to low concentration.",
        )
        .unwrap();
        let day = NaiveDate::from_ymd_opt(2026, 3, 1).unwrap();
        let md = page("Cells", "https://youtu.be/dQw4w9WgXcQ", &cues, day);
        assert!(
            md.contains("[Watch the video](https://youtu.be/dQw4w9WgXcQ)"),
            "{md}"
        );
        assert!(md.contains("- **Osmosis**: the movement of water"), "{md}");
        let text = md.split("## Transcript").nth(1).unwrap();
        assert!(
            text.contains("[0:00](https://youtu.be/dQw4w9WgXcQ?t=0) Osmosis"),
            "{md}"
        );
        assert!(
            text.contains("membrane. It needs no energy.\n[1:10]("),
            "{md}"
        );
    }
}
