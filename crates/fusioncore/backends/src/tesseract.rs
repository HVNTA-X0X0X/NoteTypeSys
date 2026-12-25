//! Tesseract LSTM adapter used for scripts PP-OCRv6 cannot read.
//!
//! Runs the installed `tesseract` executable, so nothing is linked. All crops of one script go
//! through a single process (Tesseract accepts a list of image files), because start-up and
//! language-model loading dominate the cost of a line.
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

use fusion_ocr_core::{ImageBuffer, OcrError, Result, SourceEngine};

use crate::script_engine::{Script, ScriptEngine};
use crate::{CharSpan, RecognitionOutput};

pub struct TesseractEngine {
    exe: PathBuf,
    langs: Vec<String>,
}

/// A command that opens no console window of its own.
fn quiet(exe: &std::path::Path) -> Command {
    #[allow(unused_mut)]
    let mut command = Command::new(exe);
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut command, 0x0800_0000);
    command
}

impl TesseractEngine {
    /// Locate `tesseract` and list its languages. `FUSION_OCR_TESSERACT` comes first and rules out
    /// the others, then `PATH`, then the folder of the Windows installer, which does not set `PATH`.
    pub fn discover() -> Option<Self> {
        if let Some(exe) = std::env::var_os("FUSION_OCR_TESSERACT") {
            return Self::at(exe.into());
        }
        Self::at("tesseract".into()).or_else(|| {
            let programs = PathBuf::from(std::env::var_os("ProgramFiles")?);
            Self::at(programs.join("Tesseract-OCR").join("tesseract.exe"))
        })
    }

    fn at(exe: PathBuf) -> Option<Self> {
        let out = quiet(&exe).arg("--list-langs").output().ok()?;
        if !out.status.success() {
            return None;
        }
        // Versions before 5 print the list on stderr.
        let text = [out.stdout, out.stderr].concat();
        let langs: Vec<String> = String::from_utf8_lossy(&text)
            .lines()
            .skip(1)
            .map(|l| l.trim().to_string())
            .filter(|l| !l.is_empty() && !l.contains(' ') && l != "osd")
            .collect();
        (!langs.is_empty()).then_some(Self { exe, langs })
    }

    pub fn languages(&self) -> &[String] {
        &self.langs
    }

    /// `-l` argument for `script`: at most two installed languages, since each adds a full pass.
    fn lang_arg(&self, script: Script) -> Option<String> {
        let wanted: &[&str] = match script {
            Script::Latin => &["eng", "script/Latin"],
            Script::Cjk => &["chi_sim", "jpn"],
            Script::Hangul => &["kor"],
            Script::Cyrillic => &["rus", "ukr", "script/Cyrillic"],
            Script::Greek => &["ell"],
            Script::Arabic => &["ara", "fas"],
            Script::Hebrew => &["heb"],
            Script::Devanagari => &["hin", "mar"],
            Script::Bengali => &["ben"],
            Script::Tamil => &["tam"],
            Script::Telugu => &["tel"],
            Script::Thai => &["tha"],
        };
        let have: Vec<&str> = wanted
            .iter()
            .copied()
            .filter(|w| self.langs.iter().any(|l| l == w))
            .take(2)
            .collect();
        (!have.is_empty()).then(|| have.join("+"))
    }
}

/// Private temp directory removed on drop, including on error paths.
struct TempDir(PathBuf);

impl TempDir {
    fn new() -> Result<Self> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let p = std::env::temp_dir().join(format!(
            "fusion-ocr-{}-{}-{nanos:x}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        // `create_dir` (not `_all`) fails if the path already exists. Crops are note content, so
        // keep them unreadable to other users.
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            std::fs::DirBuilder::new().mode(0o700).create(&p)?;
        }
        #[cfg(not(unix))]
        std::fs::create_dir(&p)?;
        Ok(Self(p))
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

const MARGIN: usize = 10;
/// Blank width, relative to line height, that separates words in Korean and Thai. Gaps inside words
/// measured up to 0.17 and real spaces from 0.23 in three fonts.
const MIN_SPACE: f32 = 0.20;

/// Write a crop as binary PGM with the white margin Tesseract needs around text.
fn write_pgm(path: &Path, img: &ImageBuffer) -> Result<()> {
    let (w, h) = (
        img.width as usize + 2 * MARGIN,
        img.height as usize + 2 * MARGIN,
    );
    // Use the crop's own paper tone so the margin adds no artificial edge.
    let mut hist = [0usize; 256];
    for y in 0..img.height {
        for x in 0..img.width {
            hist[img.luma_at(x, y) as usize] += 1;
        }
    }
    let paper = (0..256).max_by_key(|&i| hist[i]).unwrap_or(255) as u8;
    let mut data = format!("P5\n{w} {h}\n255\n").into_bytes();
    let off = data.len();
    data.resize(off + w * h, paper);
    for y in 0..img.height {
        for x in 0..img.width {
            data[off + (y as usize + MARGIN) * w + x as usize + MARGIN] = img.luma_at(x, y);
        }
    }
    std::fs::write(path, data)?;
    Ok(())
}

impl ScriptEngine for TesseractEngine {
    fn source(&self) -> SourceEngine {
        SourceEngine::Tesseract
    }

    fn supports(&self, script: Script) -> bool {
        self.lang_arg(script).is_some()
    }

    fn recognize_lines(
        &self,
        crops: &[&ImageBuffer],
        script: Script,
    ) -> Result<Vec<RecognitionOutput>> {
        if crops.is_empty() {
            return Ok(Vec::new());
        }
        let lang = self.lang_arg(script).ok_or_else(|| {
            OcrError::InvalidOperation(format!("no tesseract language data for {script:?}"))
        })?;
        let dir = TempDir::new()?;
        let mut list = String::new();
        for (i, crop) in crops.iter().enumerate() {
            let p = dir.0.join(format!("{i}.pgm"));
            write_pgm(&p, crop)?;
            list.push_str(&p.to_string_lossy());
            list.push('\n');
        }
        let list_path = dir.0.join("list.txt");
        std::fs::write(&list_path, list)?;
        let out = quiet(&self.exe)
            .arg(&list_path)
            .args(["stdout", "-l", &lang, "--psm", "7"])
            // The usual `tsv` argument names a file that is missing from separate language folders;
            // Tesseract then prints plain text and still reports success.
            .args(["-c", "tessedit_create_tsv=1"])
            // Its OpenMP loop is slower than one thread on line-sized images.
            .env("OMP_THREAD_LIMIT", "1")
            .output()?;
        if !out.status.success() {
            return Err(OcrError::InvalidOperation(format!(
                "tesseract failed: {}",
                String::from_utf8_lossy(&out.stderr)
                    .lines()
                    .last()
                    .unwrap_or("")
            )));
        }
        let widths: Vec<f32> = crops.iter().map(|c| c.width as f32).collect();
        let blank = |i: usize, a: f32, b: f32| {
            let at = |x: f32| (x - MARGIN as f32).max(0.0) as u32;
            widest_blank(crops[i], at(a), at(b))
        };
        Ok(parse_tsv(
            &String::from_utf8_lossy(&out.stdout),
            &widths,
            script,
            blank,
        ))
    }
}

/// Widest run of columns without ink in `x0..x1`, as a fraction of the crop height.
fn widest_blank(img: &ImageBuffer, x0: u32, x1: u32) -> f32 {
    let x1 = x1.min(img.width);
    let columns: Vec<(u8, u8)> = (x0..x1)
        .map(|x| {
            // Line crops can include slivers of neighbouring lines at the very top and bottom.
            let ys = img.height / 8..img.height - img.height / 8;
            ys.map(|y| img.luma_at(x, y))
                .fold((255, 0), |(lo, hi), v| (lo.min(v), hi.max(v)))
        })
        .collect();
    // Contrast within a column, so dark mode and shaded paper work alike.
    let range = |c: &(u8, u8)| c.1.saturating_sub(c.0);
    let limit = columns.iter().map(range).max().unwrap_or(0) / 4;
    let (mut run, mut best) = (0u32, 0u32);
    for c in &columns {
        run = if range(c) <= limit { run + 1 } else { 0 };
        best = best.max(run);
    }
    best as f32 / img.height.max(1) as f32
}

/// Parse word rows (`level == 5`) of Tesseract TSV; `page_num` is the 1-based crop index.
fn parse_tsv(
    tsv: &str,
    crop_widths: &[f32],
    script: Script,
    blank_run: impl Fn(usize, f32, f32) -> f32,
) -> Vec<RecognitionOutput> {
    let mut outs = vec![RecognitionOutput::default(); crop_widths.len()];
    let mut weight = vec![0.0f32; crop_widths.len()];
    let mut last = vec![(0.0f32, 0.0f32); crop_widths.len()];
    for line in tsv.lines() {
        let f: Vec<&str> = line.splitn(12, '\t').collect();
        if f.len() < 12 || f[0] != "5" {
            continue;
        }
        let num = |i: usize| f[i].parse::<f32>().ok();
        let (Some(page), Some(left), Some(width), Some(conf)) =
            (f[1].parse::<usize>().ok(), num(6), num(8), num(10))
        else {
            continue;
        };
        // Greek data was trained with the micro sign in place of mu.
        let word = f[11].trim().replace('\u{b5}', "\u{3bc}");
        let Some(idx) = page.checked_sub(1).filter(|&i| i < outs.len()) else {
            continue;
        };
        if word.is_empty() || conf < 0.0 {
            continue;
        }
        let out = &mut outs[idx];
        // Tesseract splits Thai, CJK and Korean into pieces that are not separate words, so there
        // a space is written only where the image shows one.
        let prev = std::mem::replace(&mut last[idx], (left, left + width));
        let spaced = match script {
            Script::Hangul | Script::Thai => {
                blank_run(idx, (prev.0 + prev.1) * 0.5, left + width * 0.5) > MIN_SPACE
            }
            Script::Cjk => false,
            _ => true,
        };
        if !out.text.is_empty() && spaced {
            out.text.push(' ');
            out.chars.push(CharSpan {
                text: " ".into(),
                confidence: 1.0,
                u0: 0.0,
                u1: 0.0,
            });
        }
        let conf = (conf / 100.0).clamp(0.0, 1.0);
        let n = word.chars().count() as f32;
        out.text.push_str(&word);
        out.confidence += conf * n;
        weight[idx] += n;
        let u = |x: f32| ((x - MARGIN as f32) / crop_widths[idx].max(1.0)).clamp(0.0, 1.0);
        out.chars.push(CharSpan {
            text: word,
            confidence: conf,
            u0: u(left),
            u1: u(left + width),
        });
    }
    for (o, w) in outs.iter_mut().zip(weight) {
        o.confidence = if w > 0.0 { o.confidence / w } else { 0.0 };
    }
    outs
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spaces_follow_the_image_for_scripts_without_word_boxes() {
        let row = |l: u32, t: &str| format!("5\t1\t1\t1\t1\t1\t{l}\t5\t10\t20\t90\t{t}\n");
        let tsv = [row(10, "매"), row(22, "일"), row(40, "아침")].concat();
        let blank = |_: usize, a: f32, _: f32| if a > 20.0 { 0.3 } else { 0.05 };
        assert_eq!(
            parse_tsv(&tsv, &[100.0], Script::Hangul, blank)[0].text,
            "매일 아침"
        );

        let mut data = vec![230u8; 60 * 20];
        for y in 5..15 {
            data[y * 60 + 10] = 20;
            data[y * 60 + 30] = 20;
        }
        let img = ImageBuffer::new(60, 20, fusion_ocr_core::PixelFormat::Gray8, data).unwrap();
        assert!((widest_blank(&img, 8, 35) - 19.0 / 20.0).abs() < 1e-6);
    }

    #[test]
    fn parses_multi_page_tsv() {
        let tsv = "level\tpage_num\tblock_num\tpar_num\tline_num\tword_num\tleft\ttop\twidth\theight\tconf\ttext\n\
                   1\t1\t0\t0\t0\t0\t0\t0\t120\t40\t-1\t\n\
                   5\t1\t1\t1\t1\t1\t10\t5\t40\t20\t90\tГлава\n\
                   5\t1\t1\t1\t1\t2\t60\t5\t50\t20\t80\tтри\n\
                   5\t3\t1\t1\t1\t1\t10\t5\t40\t20\t70\tда\n";
        let o = parse_tsv(tsv, &[100.0; 3], Script::Cyrillic, |_, _, _| 0.0);
        assert_eq!(o[0].text, "Глава три");
        assert!((o[0].confidence - 0.8625).abs() < 1e-3);
        assert_eq!((o[0].chars[2].u0, o[0].chars[2].u1), (0.5, 1.0));
        assert_eq!(o[1].text, "");
        assert_eq!(o[2].text, "да");
    }
}
