//! Recognize vector ink with the handwriting language pack installed on Windows.
use crate::model::ink::{Aabb, RecognizedInkSpan, Stroke};
use rustc_hash::FxHashMap as HashMap;
use windows::Foundation::{Collections::IIterable, Point};
use windows::UI::Input::Inking::{
    InkRecognitionTarget, InkRecognizerContainer, InkStrokeBuilder, InkStrokeContainer,
};
use windows::Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize};
use windows::core::Result;

/// Our own sign for "no recognizer is installed" (`E_FAIL`).
const NO_LANGUAGE: windows::core::HRESULT = windows::core::HRESULT(-2147467259);

pub fn recognize(strokes: &[Stroke]) -> std::result::Result<Vec<RecognizedInkSpan>, String> {
    recognize_with_language(strokes, "Auto Detect")
}

/// Recognize vector ink, selecting the installed Windows handwriting recognizer matching
/// `language` when available and falling back to the system default otherwise.
pub fn recognize_with_language(
    strokes: &[Stroke],
    language: &str,
) -> std::result::Result<Vec<RecognizedInkSpan>, String> {
    super::com::keep();
    // Called on a fresh worker thread. Balance every successful apartment initialization.
    // SAFETY: WinRT RoInitialize/RoUninitialize paired symmetrically on a dedicated worker thread.
    unsafe { RoInitialize(RO_INIT_MULTITHREADED) }.map_err(|e| e.to_string())?;
    let result = run(strokes, language);
    // SAFETY: WinRT RoInitialize/RoUninitialize paired symmetrically on a dedicated worker thread.
    unsafe { RoUninitialize() };
    result.map_err(|e| {
        // The part of Windows that reads ink is missing (class not registered) or has no language.
        let missing = [NO_LANGUAGE, windows::core::HRESULT(0x8004_0154_u32 as i32)];
        if missing.contains(&e.code()) {
            "Add handwriting for your language in Windows Settings first".into()
        } else {
            format!("The handwriting could not be read: {e}")
        }
    })
}

/// Match a NoteTypeSys `recognition_language` label or BCP-47 tag to an index in Windows
/// `InkRecognizer::Name` strings. Returns `None` for `"Auto Detect"`, empty/all-scripts values,
/// or when no installed recognizer matches.
pub(crate) fn match_recognizer_name(
    requested_lang: &str,
    available_names: &[String],
) -> Option<usize> {
    let req = requested_lang.trim().to_lowercase();
    if req.is_empty()
        || req == "auto detect"
        || req == "auto"
        || req.starts_with("all installed")
        || available_names.is_empty()
    {
        return None;
    }

    let (base, preferred): (&str, &[&str]) = match req.as_str() {
        "english (uk)" | "en-gb" | "en_gb" | "en-uk" | "en_uk" => {
            ("english", &["united kingdom", "(uk)", "britain", "en-gb"])
        }
        "english (us)" | "en-us" | "en_us" => ("english", &["(us)", "united states", "en-us"]),
        "portuguese (brazil)" | "português (brasil)" | "portugues (brasil)" | "pt-br" | "pt_br" => {
            ("portuguese", &["brazil", "brasil", "pt-br"])
        }
        "portuguese (portugal)"
        | "português (portugal)"
        | "portugues (portugal)"
        | "pt-pt"
        | "pt_pt" => ("portuguese", &["portugal", "pt-pt"]),
        "traditional chinese"
        | "chinese (traditional)"
        | "zh-hant"
        | "zh_hant"
        | "zh-tw"
        | "zh_tw"
        | "zh-hk"
        | "zh_hk"
        | "zh-mo"
        | "zh_mo"
        | "繁體"
        | "繁体" => ("chinese", &["traditional", "hant", "zh-tw", "zh-hk"]),
        "simplified chinese"
        | "chinese (simplified)"
        | "zh-hans"
        | "zh_hans"
        | "zh-cn"
        | "zh_cn"
        | "zh-sg"
        | "zh_sg"
        | "简体" => ("chinese", &["simplified", "hans", "zh-cn"]),
        "chinese" | "中文 (chinese)" | "中文" | "zh" => ("chinese", &["simplified", "hans"]),
        _ => {
            let tag = req.split(['-', '_']).next().unwrap_or(req.as_str());
            let base = match tag {
                "english" | "en" => "english",
                "german" | "deutsch" | "de" => "german",
                "french" | "français" | "francais" | "fr" => "french",
                "spanish" | "español" | "espanol" | "es" => "spanish",
                "italian" | "italiano" | "it" => "italian",
                "portuguese" | "português" | "portugues" | "pt" => "portuguese",
                "dutch" | "nederlands" | "nl" => "dutch",
                "polish" | "polski" | "pl" => "polish",
                "russian" | "русский" | "ru" => "russian",
                "ukrainian" | "українська" | "uk" => "ukrainian",
                "bulgarian" | "български" | "bg" => "bulgarian",
                "serbian" | "српски" | "sr" => "serbian",
                "greek" | "ελληνικά" | "el" => "greek",
                "turkish" | "türkçe" | "turkce" | "tr" => "turkish",
                "afrikaans" | "af" => "afrikaans",
                "swedish" | "svenska" | "sv" => "swedish",
                "danish" | "dansk" | "da" => "danish",
                "finnish" | "suomi" | "fi" => "finnish",
                "norwegian" | "norsk" | "nb" | "nn" | "no" => "norwegian",
                "czech" | "čeština" | "cestina" | "cs" => "czech",
                "romanian" | "română" | "romana" | "ro" => "romanian",
                "hungarian" | "magyar" | "hu" => "hungarian",
                "vietnamese" | "tiếng việt" | "vi" => "vietnamese",
                "indonesian" | "bahasa indonesia" | "id" => "indonesian",
                "catalan" | "català" | "ca" => "catalan",
                "croatian" | "hrvatski" | "hr" => "croatian",
                "arabic" | "العربية" | "ar" => "arabic",
                "persian" | "farsi" | "فارسی" | "fa" => "persian",
                "urdu" | "اردو" | "ur" => "urdu",
                "hindi" | "हिन्दी" | "hi" => "hindi",
                "marathi" | "मराठी" | "mr" => "marathi",
                "nepali" | "नेपाली" | "ne" => "nepali",
                "sanskrit" | "संस्कृतम्" | "sa" => "sanskrit",
                "punjabi" | "ਪੰਜਾਬੀ" | "pa" => "punjabi",
                "tamil" | "தமிழ்" | "ta" => "tamil",
                "telugu" | "తెలుగు" | "te" => "telugu",
                "thai" | "ไทย" | "th" => "thai",
                "japanese" | "日本語" | "ja" => "japanese",
                "korean" | "한국어" | "ko" => "korean",
                "chinese" | "中文" | "zh" => "chinese",
                _ => match_native_prefix(&req)?,
            };
            (base, &[])
        }
    };

    let lowered: Vec<String> = available_names.iter().map(|n| n.to_lowercase()).collect();
    if !preferred.is_empty()
        && let Some(idx) = lowered
            .iter()
            .position(|n| n.contains(base) && preferred.iter().any(|p| n.contains(p)))
    {
        return Some(idx);
    }
    if base == "persian"
        && let Some(idx) = lowered.iter().position(|n| n.contains("farsi"))
    {
        return Some(idx);
    }
    lowered.iter().position(|n| n.contains(base))
}

fn match_native_prefix(req: &str) -> Option<&'static str> {
    const PREFIXES: &[(&str, &str)] = &[
        ("english", "english"),
        ("portugu", "portuguese"),
        ("tiếng việt", "vietnamese"),
        ("bahasa indonesia", "indonesian"),
        ("catal", "catalan"),
        ("hrvatski", "croatian"),
        ("中文", "chinese"),
        ("日本語", "japanese"),
        ("한국어", "korean"),
        ("русский", "russian"),
        ("українська", "ukrainian"),
        ("български", "bulgarian"),
        ("српски", "serbian"),
        ("ελληνικά", "greek"),
        ("العربية", "arabic"),
        ("فارسی", "persian"),
        ("اردو", "urdu"),
        ("हिन्दी", "hindi"),
        ("मराठी", "marathi"),
        ("नेपाली", "nepali"),
        ("संस्कृतम्", "sanskrit"),
        ("ਪੰਜਾਬੀ", "punjabi"),
        ("தமிழ்", "tamil"),
        ("తెలుగు", "telugu"),
        ("ไทย", "thai"),
    ];
    PREFIXES
        .iter()
        .find(|(prefix, _)| req.starts_with(prefix))
        .map(|(_, base)| *base)
}

fn run(strokes: &[Stroke], requested_lang: &str) -> Result<Vec<RecognizedInkSpan>> {
    let recognizer = InkRecognizerContainer::new()?;
    let recognizers = recognizer.GetRecognizers()?;
    let count = recognizers.Size()?;
    if count == 0 {
        return Err(NO_LANGUAGE.into());
    }
    let mut names = Vec::with_capacity(count as usize);
    for i in 0..count {
        let name = recognizers
            .GetAt(i)
            .and_then(|r| r.Name())
            .map(|s| s.to_string_lossy())
            .unwrap_or_default();
        names.push(name);
    }
    if let Some(idx) = match_recognizer_name(requested_lang, &names)
        && let Ok(chosen) = recognizers.GetAt(idx as u32)
    {
        let _ = recognizer.SetDefaultRecognizer(&chosen);
    }
    let builder = InkStrokeBuilder::new()?;
    let container = InkStrokeContainer::new()?;
    let mut originals = HashMap::default();
    for stroke in strokes
        .iter()
        .filter(|s| !s.tool.is_highlighter() && !s.samples.is_empty())
    {
        let points: Vec<Point> = stroke
            .samples
            .iter()
            .map(|s| Point {
                X: s.x * 96. / 25.4,
                Y: s.y * 96. / 25.4,
            })
            .collect();
        let points = IIterable::<Point>::try_from(points)?;
        let ink = builder.CreateStroke(&points)?;
        container.AddStroke(&ink)?;
        originals.insert(ink.Id()?, stroke);
    }
    if originals.is_empty() {
        return Ok(Vec::new());
    }
    let matches = recognizer
        .RecognizeAsync(&container, InkRecognitionTarget::All)?
        .get()?;
    let mut spans = Vec::new();
    for i in 0..matches.Size()? {
        let result = matches.GetAt(i)?;
        let candidates = result.GetTextCandidates()?;
        if candidates.Size()? == 0 {
            continue;
        }
        let text = candidates.GetAt(0)?.to_string_lossy();
        let matched = result.GetStrokes()?;
        let mut bounds = Aabb::empty();
        let mut stroke_ids = Vec::new();
        for j in 0..matched.Size()? {
            if let Some(s) = originals.get(&matched.GetAt(j)?.Id()?) {
                bounds = bounds.union(&s.aabb);
                stroke_ids.push(s.id);
            }
        }
        if !stroke_ids.is_empty() {
            let expression = text.replace('×', "*").replace('÷', "/").replace('−', "-");
            let is_math = expression.contains('=')
                || (expression.chars().any(|c| c.is_ascii_digit())
                    && expression.contains(['+', '-', '*', '/', '^'])
                    && expression.chars().all(|c| {
                        c.is_ascii_digit() || c.is_whitespace() || "+-*/^.(),xyz".contains(c)
                    }));
            let math_solution =
                is_math.then(|| super::intelligence::solve_math_local(&expression).answer);
            spans.push(RecognizedInkSpan {
                id: uuid::Uuid::new_v4(),
                stroke_ids,
                bounds,
                text,
                is_math,
                math_solution,
            });
        }
    }
    Ok(spans)
}

#[cfg(test)]
mod tests {
    use super::match_recognizer_name;

    fn sample_recognizers() -> Vec<String> {
        [
            "Microsoft Gesture Recognizer",
            "Microsoft English (US) Handwriting Recognizer",
            "Microsoft English (United Kingdom) Handwriting Recognizer",
            "Microsoft German Handwriting Recognizer",
            "Microsoft French Handwriting Recognizer",
            "Microsoft Spanish Handwriting Recognizer",
            "Microsoft Italian Handwriting Recognizer",
            "Microsoft Portuguese (Brazil) Handwriting Recognizer",
            "Microsoft Portuguese (Portugal) Handwriting Recognizer",
            "Microsoft Dutch Handwriting Recognizer",
            "Microsoft Polish Handwriting Recognizer",
            "Microsoft Russian Handwriting Recognizer",
            "Microsoft Ukrainian Handwriting Recognizer",
            "Microsoft Turkish Handwriting Recognizer",
            "Microsoft Afrikaans Handwriting Recognizer",
            "Microsoft Arabic Handwriting Recognizer",
            "Microsoft Urdu Handwriting Recognizer",
            "Microsoft Hindi Handwriting Recognizer",
            "Microsoft Punjabi Handwriting Recognizer",
            "Microsoft Tamil Handwriting Recognizer",
            "Microsoft Telugu Handwriting Recognizer",
            "Microsoft Japanese Handwriting Recognizer",
            "Microsoft Korean Handwriting Recognizer",
            "Microsoft Chinese (Traditional) Handwriting Recognizer",
            "Microsoft Chinese (Simplified) Handwriting Recognizer",
        ]
        .into_iter()
        .map(str::to_owned)
        .collect()
    }

    #[test]
    fn auto_detect_and_missing_return_none() {
        let avail = sample_recognizers();
        assert_eq!(match_recognizer_name("Auto Detect", &avail), None);
        assert_eq!(match_recognizer_name("", &avail), None);
        assert_eq!(
            match_recognizer_name("All Installed Scripts (Multi-Language)", &avail),
            None
        );
        assert_eq!(match_recognizer_name("Klingon", &avail), None);
        assert_eq!(match_recognizer_name("German", &[]), None);
    }

    #[test]
    fn matches_english_native_and_bcp47_languages() {
        let avail = sample_recognizers();
        let cases = [
            ("English", "English (US)"),
            ("English (US)", "English (US)"),
            ("English (UK)", "English (United Kingdom)"),
            ("en-GB", "English (United Kingdom)"),
            ("German", "German"),
            ("Deutsch", "German"),
            ("de-DE", "German"),
            ("French", "French"),
            ("Français", "French"),
            ("Spanish", "Spanish"),
            ("Español", "Spanish"),
            ("Italian", "Italian"),
            ("Portuguese", "Portuguese (Brazil)"),
            ("Português (Brasil)", "Portuguese (Brazil)"),
            ("Português (Portugal)", "Portuguese (Portugal)"),
            ("pt-PT", "Portuguese (Portugal)"),
            ("Dutch", "Dutch"),
            ("Polish", "Polish"),
            ("Russian", "Russian"),
            ("uk-UA", "Ukrainian"),
            ("Turkish", "Turkish"),
            ("Afrikaans", "Afrikaans"),
            ("Arabic", "Arabic"),
            ("Urdu", "Urdu"),
            ("Hindi", "Hindi"),
            ("Punjabi", "Punjabi"),
            ("Tamil", "Tamil"),
            ("Telugu", "Telugu"),
            ("Japanese", "Japanese"),
            ("日本語 (Japanese)", "Japanese"),
            ("Korean", "Korean"),
            ("한국어 (Korean)", "Korean"),
            ("Chinese", "Chinese (Simplified)"),
            ("中文 (Chinese)", "Chinese (Simplified)"),
            ("Traditional Chinese", "Chinese (Traditional)"),
            ("zh-Hant", "Chinese (Traditional)"),
            ("zh-TW", "Chinese (Traditional)"),
        ];
        for (req, expected) in cases {
            let idx = match_recognizer_name(req, &avail)
                .unwrap_or_else(|| panic!("expected match for {req}"));
            assert!(
                avail[idx].contains(expected),
                "for {req}, expected {expected}, got {}",
                avail[idx]
            );
        }
    }

    #[test]
    fn regional_variant_falls_back_to_base_language() {
        let only_us = vec!["Microsoft English (US) Handwriting Recognizer".to_owned()];
        assert_eq!(match_recognizer_name("English (UK)", &only_us), Some(0));
        let only_trad = vec!["Microsoft Chinese (Traditional) Handwriting Recognizer".to_owned()];
        assert_eq!(match_recognizer_name("Chinese", &only_trad), Some(0));
    }
}
