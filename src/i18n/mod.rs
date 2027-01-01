//! NoteTypeSys Internationalization & Localization Engine (twenty languages, with their regional forms).
//!
//! Features:
//! - The language of Windows (registry `LocaleName`), or `NOTESYS_LANG`, with regional fallback.
//! - Official Unicode CLDR cardinal plural categories (`Zero`, `One`, `Two`, `Few`, `Many`, `Other`).
//! - Regional number & date formatting (US `1,000.50` / `MM/DD/YYYY`, UK `DD/MM/YYYY`,
//!   Germany `1.000,50` / `DD.MM.YYYY`, Switzerland `1'000.50` / `DD.MM.YYYY` with zero `ß`,
//!   France `1 000,50`, Japan/China/Korea `YYYY/MM/DD`, etc.).
//! - RTL layout mirroring (`ar`, `ur`), directional navigation chevrons, and tall-script
//!   line-height / wide-glyph fallback triggers.

pub mod catalog;
pub mod when;

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU8, Ordering};

pub use catalog::Key;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Locale {
    EnUs = 0,
    EnGb = 1,
    ZhCn = 2,
    ZhTw = 3,
    ZhHk = 4,
    EsEs = 5,
    EsMx = 6,
    Es419 = 7,
    Ar = 8,
    FrFr = 9,
    FrCa = 10,
    DeDe = 11,
    DeCh = 12,
    Ja = 13,
    PtBr = 14,
    PtPt = 15,
    It = 16,
    Nl = 17,
    Pl = 18,
    Af = 19,
    Ko = 20,
    Ru = 21,
    Tr = 22,
    Hi = 23,
    Te = 24,
    Ta = 25,
    Pa = 26,
    Ur = 27,
}

impl Locale {
    pub const ALL: [Self; 28] = [
        Self::EnUs,
        Self::EnGb,
        Self::ZhCn,
        Self::ZhTw,
        Self::ZhHk,
        Self::EsEs,
        Self::EsMx,
        Self::Es419,
        Self::Ar,
        Self::FrFr,
        Self::FrCa,
        Self::DeDe,
        Self::DeCh,
        Self::Ja,
        Self::PtBr,
        Self::PtPt,
        Self::It,
        Self::Nl,
        Self::Pl,
        Self::Af,
        Self::Ko,
        Self::Ru,
        Self::Tr,
        Self::Hi,
        Self::Te,
        Self::Ta,
        Self::Pa,
        Self::Ur,
    ];

    fn from_index(idx: u8) -> Self {
        Self::ALL
            .get(usize::from(idx))
            .copied()
            .unwrap_or(Self::EnUs)
    }

    /// Canonical BCP-47 tag stored in Preferences and `.notesysnote` manifests.
    pub fn bcp47(self) -> &'static str {
        match self {
            Self::EnUs => "en-US",
            Self::EnGb => "en-GB",
            Self::ZhCn => "zh-CN",
            Self::ZhTw => "zh-TW",
            Self::ZhHk => "zh-HK",
            Self::EsEs => "es-ES",
            Self::EsMx => "es-MX",
            Self::Es419 => "es-419",
            Self::Ar => "ar",
            Self::FrFr => "fr-FR",
            Self::FrCa => "fr-CA",
            Self::DeDe => "de-DE",
            Self::DeCh => "de-CH",
            Self::Ja => "ja",
            Self::PtBr => "pt-BR",
            Self::PtPt => "pt-PT",
            Self::It => "it",
            Self::Nl => "nl",
            Self::Pl => "pl",
            Self::Af => "af",
            Self::Ko => "ko",
            Self::Ru => "ru",
            Self::Tr => "tr",
            Self::Hi => "hi",
            Self::Te => "te",
            Self::Ta => "ta",
            Self::Pa => "pa",
            Self::Ur => "ur",
        }
    }

    /// Native endonym + English disambiguator shown in the Language selector.
    pub fn native_name(self) -> &'static str {
        match self {
            Self::EnUs => "English (United States)",
            Self::EnGb => "English (United Kingdom)",
            Self::ZhCn => "中文（简体） · Chinese (Simplified)",
            Self::ZhTw => "中文（繁體，台灣） · Chinese (Traditional, TW)",
            Self::ZhHk => "中文（繁體，香港） · Chinese (Traditional, HK)",
            Self::EsEs => "Español (España)",
            Self::EsMx => "Español (México)",
            Self::Es419 => "Español (Latinoamérica)",
            Self::Ar => "العربية · Arabic",
            Self::FrFr => "Français (France)",
            Self::FrCa => "Français (Canada)",
            Self::DeDe => "Deutsch (Deutschland)",
            Self::DeCh => "Deutsch (Schweiz)",
            Self::Ja => "日本語 · Japanese",
            Self::PtBr => "Português (Brasil)",
            Self::PtPt => "Português (Portugal)",
            Self::It => "Italiano · Italian",
            Self::Nl => "Nederlands · Dutch",
            Self::Pl => "Polski · Polish",
            Self::Af => "Afrikaans",
            Self::Ko => "한국어 · Korean",
            Self::Ru => "Русский · Russian",
            Self::Tr => "Türkçe · Turkish",
            Self::Hi => "हिन्दी · Hindi",
            Self::Te => "తెలుగు · Telugu",
            Self::Ta => "தமிழ் · Tamil",
            Self::Pa => "ਪੰਜਾਬੀ · Punjabi",
            Self::Ur => "اردو · Urdu",
        }
    }

    /// True for Right-to-Left scripts (Arabic, Hebrew, Urdu, Persian) requiring mirrored UI layout.
    pub fn is_rtl(self) -> bool {
        matches!(self, Self::Ar | Self::Ur)
    }

    /// True when the locale needs extended system fallback fonts beyond Latin Allo.
    pub fn needs_wide_fonts(self) -> bool {
        matches!(
            self,
            Self::ZhCn
                | Self::ZhTw
                | Self::ZhHk
                | Self::Ja
                | Self::Ar
                | Self::Ko
                | Self::Hi
                | Self::Te
                | Self::Ta
                | Self::Pa
                | Self::Ur
        )
    }

    /// Parse any BCP-47 / POSIX tag (`"de_CH.UTF-8"`, `"zh-Hant-HK"`, `"es-AR"`, `"tl-PH"`, `"nb-NO"`)
    /// into the closest supported NoteTypeSys [`Locale`].
    pub fn from_bcp47(raw: &str) -> Option<Self> {
        let trimmed = raw.trim();
        if trimmed.is_empty()
            || trimmed.eq_ignore_ascii_case("C")
            || trimmed.eq_ignore_ascii_case("POSIX")
        {
            return None;
        }
        // Strip POSIX encoding (`.UTF-8`) and modifier (`@euro`), take first item from `LANGUAGE` lists (`de_CH:de:en`).
        let first = trimmed.split(':').next().unwrap_or(trimmed);
        let no_enc = first.split('.').next().unwrap_or(first);
        let no_mod = no_enc.split('@').next().unwrap_or(no_enc);
        let norm = no_mod.replace('_', "-").to_ascii_lowercase();
        let parts: Vec<&str> = norm.split('-').filter(|s| !s.is_empty()).collect();
        let lang = *parts.first()?;
        let sub1 = parts.get(1).copied().unwrap_or("");
        let sub2 = parts.get(2).copied().unwrap_or("");
        let region = if sub2.len() == 2 || sub2 == "419" {
            sub2
        } else {
            sub1
        };

        let matched = match lang {
            "en" => match region {
                "gb" | "uk" | "au" | "nz" | "ie" | "za" | "in" | "sg" => Self::EnGb,
                _ => Self::EnUs,
            },
            "zh" => {
                if region == "hk" || region == "mo" {
                    Self::ZhHk
                } else if region == "tw" || sub1 == "hant" {
                    Self::ZhTw
                } else {
                    Self::ZhCn
                }
            }
            "es" => match region {
                "mx" => Self::EsMx,
                "419" | "ar" | "bo" | "cl" | "co" | "cr" | "cu" | "do" | "ec" | "gt" | "hn"
                | "ni" | "pa" | "pe" | "pr" | "py" | "sv" | "uy" | "ve" | "us" => Self::Es419,
                _ => Self::EsEs,
            },
            "ar" => Self::Ar,
            "fr" => match region {
                "ca" => Self::FrCa,
                _ => Self::FrFr,
            },
            "de" => match region {
                "ch" | "li" => Self::DeCh,
                _ => Self::DeDe,
            },
            "ja" | "jp" => Self::Ja,
            "pt" => match region {
                "pt" | "ao" | "mz" | "cv" | "gw" | "st" | "tl" => Self::PtPt,
                _ => Self::PtBr,
            },
            "it" => Self::It,
            "nl" => Self::Nl,
            "pl" => Self::Pl,
            "af" => Self::Af,
            "ko" => Self::Ko,
            "ru" => Self::Ru,
            "tr" => Self::Tr,
            "hi" => Self::Hi,
            "te" => Self::Te,
            "ta" => Self::Ta,
            "pa" => Self::Pa,
            "ur" => Self::Ur,
            _ => return None,
        };
        Some(matched)
    }

    /// Regional thousands & decimal separators (e.g. `(',', '.')` in US, `('.', ',')` in DE,
    /// `('\'', '.')` in Switzerland `de-CH`, `('\u{202f}', ',')` in France).
    pub fn number_separators(self) -> (char, char) {
        match self {
            Self::DeCh => ('\'', '.'),
            Self::DeDe | Self::EsEs | Self::It | Self::Nl | Self::PtBr | Self::PtPt | Self::Tr => {
                ('.', ',')
            }
            Self::FrFr | Self::FrCa | Self::Pl | Self::Af | Self::Ru => ('\u{00a0}', ','),
            _ => (',', '.'),
        }
    }

    /// Format an integer with authentic regional thousands grouping (e.g. `1'000` in `de-CH`).
    pub fn format_integer(self, value: u64) -> String {
        let (sep, _) = self.number_separators();
        let s = value.to_string();
        if s.len() <= 3 {
            return s;
        }
        let mut out = String::with_capacity(s.len() + s.len() / 3);
        let rem = s.len() % 3;
        if rem > 0 {
            out.push_str(&s[..rem]);
        }
        for chunk in s.as_bytes()[rem..].chunks(3) {
            if !out.is_empty() {
                out.push(sep);
            }
            if let Ok(part) = std::str::from_utf8(chunk) {
                out.push_str(part);
            }
        }
        out
    }

    /// Format a decimal number with `decimals` fractional digits using regional separators.
    pub fn format_decimal(self, value: f64, decimals: usize) -> String {
        let (_, dec) = self.number_separators();
        let neg = value.is_sign_negative() && value != 0.0;
        let abs = value.abs();
        let raw = format!("{abs:.decimals$}");
        let mut out = if neg {
            String::from("-")
        } else {
            String::new()
        };
        if let Some((int_part, frac_part)) = raw.split_once('.') {
            if let Ok(iv) = int_part.parse::<u64>() {
                out.push_str(&self.format_integer(iv));
            } else {
                out.push_str(int_part);
            }
            out.push(dec);
            out.push_str(frac_part);
        } else if let Ok(iv) = raw.parse::<u64>() {
            out.push_str(&self.format_integer(iv));
        } else {
            out.push_str(&raw);
        }
        out
    }

    /// Format a calendar date according to regional convention (never hardcoded US order).
    pub fn format_date_short(self, year: i32, month: u32, day: u32) -> String {
        match self {
            Self::EnUs => format!("{month:02}/{day:02}/{year:04}"),
            Self::DeDe | Self::DeCh | Self::Pl | Self::Ru | Self::Tr => {
                format!("{day:02}.{month:02}.{year:04}")
            }
            Self::ZhCn | Self::ZhTw | Self::ZhHk | Self::Ja => {
                format!("{year:04}/{month:02}/{day:02}")
            }
            Self::Ko => format!("{year:04}.{month:02}.{day:02}"),
            Self::FrCa | Self::Af => format!("{year:04}-{month:02}-{day:02}"),
            _ => format!("{day:02}/{month:02}/{year:04}"),
        }
    }
}

static SYSTEM_LOCALE: OnceLock<Locale> = OnceLock::new();
static ACTIVE_LOCALE: AtomicU8 = AtomicU8::new(u8::MAX);

/// Detect the operating system's current UI language once (cached).
pub fn system_locale() -> Locale {
    *SYSTEM_LOCALE.get_or_init(detect_system_locale)
}

fn detect_system_locale() -> Locale {
    // 1. Explicit developer / LQA override (`NOTESYS_LANG=de-CH` or `ar` or `ja`).
    if let Ok(override_tag) = std::env::var("NOTESYS_LANG")
        && let Some(loc) = Locale::from_bcp47(&override_tag)
    {
        return loc;
    }

    // 2. Native Windows Registry `HKCU\Control Panel\International\LocaleName` (zero extra deps).
    if let Some(tag) = read_windows_user_locale()
        && let Some(loc) = Locale::from_bcp47(&tag)
    {
        return loc;
    }

    Locale::EnUs
}

#[cfg(windows)]
fn read_windows_user_locale() -> Option<String> {
    use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_SZ, RegGetValueW};
    let subkey: Vec<u16> = "Control Panel\\International\0".encode_utf16().collect();
    let valname: Vec<u16> = "LocaleName\0".encode_utf16().collect();
    let mut buf = [0u16; 96];
    let mut byte_len = (buf.len() * 2) as u32;
    // SAFETY: subkey and valname are NUL-terminated UTF-16; RegGetValueW guarantees NUL termination.
    let rc = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            subkey.as_ptr(),
            valname.as_ptr(),
            RRF_RT_REG_SZ,
            std::ptr::null_mut(),
            buf.as_mut_ptr() as *mut _,
            &mut byte_len,
        )
    };
    if rc != 0 || byte_len < 2 {
        return None;
    }
    let units = (byte_len as usize / 2).min(buf.len());
    let end = buf[..units].iter().position(|&c| c == 0).unwrap_or(units);
    String::from_utf16(&buf[..end]).ok()
}

#[cfg(not(windows))]
fn read_windows_user_locale() -> Option<String> {
    None
}

/// Apply user's language preference (`None` or `"auto"` follows the OS system language automatically).
pub fn set_preference(pref: Option<&str>) {
    let resolved = pref
        .filter(|s| !s.trim().is_empty() && !s.trim().eq_ignore_ascii_case("auto"))
        .and_then(Locale::from_bcp47)
        .unwrap_or_else(system_locale);
    ACTIVE_LOCALE.store(resolved as u8, Ordering::Relaxed);
    let han = match resolved {
        Locale::ZhCn => 1,
        Locale::ZhTw | Locale::ZhHk => 2,
        _ => 0,
    };
    crate::engine::text_outline::HAN_SHAPES.store(han, Ordering::Relaxed);
}

/// Currently active NoteTypeSys UI locale (automatically initialized from OS language on first call).
#[inline]
pub fn active() -> Locale {
    let raw = ACTIVE_LOCALE.load(Ordering::Relaxed);
    if raw == u8::MAX {
        let sys = system_locale();
        ACTIVE_LOCALE.store(sys as u8, Ordering::Relaxed);
        sys
    } else {
        Locale::from_index(raw)
    }
}

/// True when the active UI locale reads Right-to-Left (`ar`, `ur`).
#[inline]
pub fn is_rtl() -> bool {
    active().is_rtl()
}

/// Look up a localized string for the currently active locale.
#[inline]
pub fn t(key: Key) -> &'static str {
    catalog::lookup(active(), key)
}

/// The words of the interface in one language, by their English.
type Words = std::collections::HashMap<&'static str, &'static str>;

/// Everything the interface says in English, a phrase on each line. The same line of the other files
/// is its translation, an empty one is not translated yet. `\\n` stands for a new line.
const ENGLISH: &str = include_str!("phrases/en.txt");

fn phrases(locale: Locale) -> Option<&'static str> {
    Some(match locale {
        Locale::ZhTw | Locale::ZhHk => include_str!("phrases/hant.txt"),
        _ => match locale.bcp47().split('-').next()? {
            "de" => include_str!("phrases/de.txt"),
            "fr" => include_str!("phrases/fr.txt"),
            "es" => include_str!("phrases/es.txt"),
            "it" => include_str!("phrases/it.txt"),
            "pt" => include_str!("phrases/pt.txt"),
            "nl" => include_str!("phrases/nl.txt"),
            "pl" => include_str!("phrases/pl.txt"),
            "zh" => include_str!("phrases/zh.txt"),
            "ja" => include_str!("phrases/ja.txt"),
            "ar" => include_str!("phrases/ar.txt"),
            "af" => include_str!("phrases/af.txt"),
            "ko" => include_str!("phrases/ko.txt"),
            "ru" => include_str!("phrases/ru.txt"),
            "tr" => include_str!("phrases/tr.txt"),
            "hi" => include_str!("phrases/hi.txt"),
            "te" => include_str!("phrases/te.txt"),
            "ta" => include_str!("phrases/ta.txt"),
            "pa" => include_str!("phrases/pa.txt"),
            "ur" => include_str!("phrases/ur.txt"),
            _ => return None,
        },
    })
}

/// How a phrase is written in one country, when it differs from the file.
fn local(locale: Locale, phrase: &str) -> std::borrow::Cow<'_, str> {
    const PORTUGAL: [(&str, &str); 40] = [
        ("Senha", "Palavra-passe"),
        ("senha", "palavra-passe"),
        ("Arquivos", "Ficheiros"),
        ("arquivos", "ficheiros"),
        ("Arquivo", "Ficheiro"),
        ("arquivo", "ficheiro"),
        ("Baixar", "Transferir"),
        ("baixar", "transferir"),
        ("Compartilhar", "Partilhar"),
        ("compartilhar", "partilhar"),
        ("Compartilhado", "Partilhado"),
        ("compartilhado", "partilhado"),
        ("Salvar", "Guardar"),
        ("salvar", "guardar"),
        ("Salvo", "Guardado"),
        ("salvo", "guardado"),
        ("Salva", "Guardada"),
        ("salva", "guardada"),
        ("Excluir", "Eliminar"),
        ("excluir", "eliminar"),
        ("Excluíd", "Eliminad"),
        ("excluíd", "eliminad"),
        ("lixeira", "reciclagem"),
        ("Lixeira", "Reciclagem"),
        ("Renomear", "Mudar o nome"),
        ("Usuário", "Utilizador"),
        ("usuário", "utilizador"),
        ("Gerenciar", "Gerir"),
        ("gerenciar", "gerir"),
        ("Tela", "Ecrã"),
        ("a tela", "o ecrã"),
        ("na tela", "no ecrã"),
        ("da tela", "do ecrã"),
        ("celular", "telemóvel"),
        ("Celular", "Telemóvel"),
        ("mouse", "rato"),
        ("Conectar", "Ligar"),
        ("Desconectar", "Desligar"),
        ("equipe", "equipa"),
        ("Registro", "Registo"),
    ];
    match locale {
        Locale::DeCh => phrase.replace('ß', "ss").into(),
        Locale::PtPt => PORTUGAL
            .iter()
            .fold(phrase.to_owned(), |w, (from, to)| w.replace(from, to))
            .into(),
        _ => phrase.into(),
    }
}

fn words(locale: Locale) -> Option<&'static Words> {
    static ALL: [OnceLock<Option<Words>>; Locale::ALL.len()] =
        [const { OnceLock::new() }; Locale::ALL.len()];
    fn lines(text: std::borrow::Cow<'static, str>) -> &'static str {
        use std::borrow::Cow;
        let text = if text.contains('\\') {
            Cow::Owned(text.replace("\\n", "\u{1}").replace("\\\\", "\\"))
        } else {
            text
        };
        match text {
            Cow::Borrowed(t) => t,
            Cow::Owned(t) => Box::leak(t.into_boxed_str()),
        }
    }
    ALL[locale as usize]
        .get_or_init(|| {
            let own = lines(local(locale, phrases(locale)?));
            let unfold = |l: &'static str| -> &'static str {
                if l.contains('\u{1}') {
                    Box::leak(l.replace('\u{1}', "\n").into_boxed_str())
                } else {
                    l
                }
            };
            Some(
                lines(ENGLISH.into())
                    .lines()
                    .zip(own.lines())
                    .filter(|(_, own)| !own.is_empty())
                    .map(|(english, own)| (unfold(english), unfold(own)))
                    .collect(),
            )
        })
        .as_ref()
}

/// A word of the interface in the language of the app. Unknown words stay as they are.
pub fn say(english: &str) -> &str {
    words(active())
        .and_then(|w| w.get(english))
        .copied()
        .unwrap_or(english)
}

/// A sentence with values in it, in the language of the app: `{}` or `{name}` stand for them. A
/// translation may put them in another order, by name or as `{0}`, `{1}`.
pub fn fill(english: &str, values: &[&dyn std::fmt::Display]) -> String {
    fill_in(english, say(english), values)
}

/// What went wrong, in the language of the app. The engines report in English: a whole phrase, or a
/// phrase with the details after a colon.
pub fn heard(english: &str) -> std::borrow::Cow<'_, str> {
    let own = say(english);
    if own != english {
        return own.into();
    }
    if let Some((what, why)) = english.split_once(": ")
        && let Some(words) = words(active())
        && let Some(own) = words.get(format!("{what}: {{e}}").as_str())
    {
        return own.replace("{e}", &heard(why)).into();
    }
    english.into()
}

/// Languages count in different ways, so a translation may have several forms, with `¦` between
/// them. Polish and Russian: one, a few, many. Arabic: one, two, a few, many. The others: one, more.
fn form(own: &str, n: u64) -> &str {
    let forms: Vec<&str> = own.split('¦').collect();
    let last = forms.len() - 1;
    let few = matches!(n % 10, 2..=4) && !matches!(n % 100, 12..=14);
    let at = match (active(), forms.len()) {
        (Locale::Pl, 3) => usize::from(n != 1) + usize::from(n != 1 && !few),
        // 21 and 31 count as one there, 11 does not.
        (Locale::Ru, 3) if n % 10 == 1 && n % 100 != 11 => 0,
        (Locale::Ru, 3) => 2 - usize::from(few),
        (Locale::Ar, 4) => match n {
            1 => 0,
            2 => 1,
            _ if matches!(n % 100, 3..=10) => 2,
            _ => 3,
        },
        _ => usize::from(n != 1),
    };
    forms[at.min(last)]
}

/// The English phrase a finished message was made from. Messages are told apart by their words, as
/// "saved" or "failed", and that has to work in every language.
pub fn back(message: &str) -> &str {
    let Some(words) = words(active()) else {
        return message;
    };
    let made_from = |own: &str| match own.split_once('{') {
        None => own == message,
        Some((start, rest)) => {
            let end = rest.rsplit_once('}').map_or("", |r| r.1);
            start.len() + end.len() > 5
                && message.len() >= start.len() + end.len()
                && message.starts_with(start)
                && message.ends_with(end)
        }
    };
    words
        .iter()
        .filter(|(_, own)| own.split('¦').any(made_from))
        .max_by_key(|(_, own)| own.len())
        .map_or(message, |(english, _)| english)
}

fn fill_in(english: &str, own: &str, values: &[&dyn std::fmt::Display]) -> String {
    use std::fmt::Write;
    let count = || values.iter().find_map(|v| v.to_string().parse().ok());
    let own = match own.contains('¦').then(count).flatten() {
        Some(n) => form(own, n),
        None => own.split('¦').next_back().unwrap_or(own),
    };
    let holes = |text: &'_ str| -> Vec<String> {
        text.split('{')
            .skip(1)
            .filter_map(|p| Some(p.split_once('}')?.0.to_owned()))
            .collect()
    };
    let names = holes(english);
    let mut out = String::with_capacity(own.len() + 16);
    // The blanks without a name, by their place among all of them.
    let mut bare = names.iter().enumerate().filter(|(_, n)| n.is_empty());
    let mut parts = own.split('{');
    out.push_str(parts.next().unwrap_or_default());
    for part in parts {
        let Some((name, rest)) = part.split_once('}') else {
            out.push('{');
            out.push_str(part);
            continue;
        };
        let at = if name.is_empty() {
            bare.next().map(|(i, _)| i)
        } else {
            name.parse()
                .ok()
                .or_else(|| names.iter().position(|n| n == name))
        };
        if let Some(value) = at.and_then(|i| values.get(i)) {
            if name == "e" {
                out.push_str(&heard(&value.to_string()));
            } else {
                let _ = write!(out, "{value}");
            }
        }
        out.push_str(rest);
    }
    out
}

/// Months in full, months in short, weekdays in full from Monday on, weekdays in short.
struct Names([&'static str; 4]);

/// The names of days and months, and how a day and a month stand together.
fn calendar_words(locale: Locale) -> Option<(Names, &'static [(&'static str, &'static str)])> {
    const EAST: &[(&str, &str)] = &[
        ("%A, %-d %B %Y", "%Y年%-m月%-d日 %A"),
        ("%a %-d %b %Y", "%Y年%-m月%-d日 %a"),
        ("%A, %-d %B", "%-m月%-d日 %A"),
        ("%a, %-d %b", "%-m月%-d日 %a"),
        ("%-d %B %Y", "%Y年%-m月%-d日"),
        ("%-d %b %Y", "%Y年%-m月%-d日"),
        ("%B %Y", "%Y年%-m月"),
        ("%-d %B", "%-m月%-d日"),
        ("%-d %b", "%-m月%-d日"),
        ("%a %-d", "%-d日 %a"),
    ];
    const KOREAN: &[(&str, &str)] = &[
        ("%A, %-d %B %Y", "%Y년 %-m월 %-d일 %A"),
        ("%a %-d %b %Y", "%Y년 %-m월 %-d일 (%a)"),
        ("%A, %-d %B", "%-m월 %-d일 %A"),
        ("%a, %-d %b", "%-m월 %-d일 (%a)"),
        ("%-d %B %Y", "%Y년 %-m월 %-d일"),
        ("%-d %b %Y", "%Y년 %-m월 %-d일"),
        ("%B %Y", "%Y년 %-m월"),
        ("%-d %B", "%-m월 %-d일"),
        ("%-d %b", "%-m월 %-d일"),
        ("%a %-d", "%-d일 (%a)"),
    ];
    // The weekday stands after the date.
    const LAST: &[(&str, &str)] = &[
        ("%A, %-d %B %Y", "%-d %B %Y %A"),
        ("%a %-d %b %Y", "%-d %b %Y %a"),
        ("%A, %-d %B", "%-d %B %A"),
        ("%a, %-d %b", "%-d %b %a"),
        ("%a %-d", "%-d %a"),
    ];
    const OF: &[(&str, &str)] = &[
        ("%-d %B %Y", "%-d de %B de %Y"),
        ("%B %Y", "%B de %Y"),
        ("%-d %B", "%-d de %B"),
    ];
    const POINT: &[(&str, &str)] = &[
        ("%-d %B", "%-d. %B"),
        ("%-d %b", "%-d. %b"),
        ("%a %-d", "%a %-d."),
    ];
    let tag = locale.bcp47();
    Some(match tag.split('-').next()? {
        "de" => (
            Names([
                "Januar Februar März April Mai Juni Juli August September Oktober November Dezember",
                "Jan. Feb. März Apr. Mai Juni Juli Aug. Sept. Okt. Nov. Dez.",
                "Montag Dienstag Mittwoch Donnerstag Freitag Samstag Sonntag",
                "Mo Di Mi Do Fr Sa So",
            ]),
            POINT,
        ),
        "fr" => (
            Names([
                "janvier février mars avril mai juin juillet août septembre octobre novembre décembre",
                "janv. févr. mars avr. mai juin juil. août sept. oct. nov. déc.",
                "lundi mardi mercredi jeudi vendredi samedi dimanche",
                "lun. mar. mer. jeu. ven. sam. dim.",
            ]),
            &[("%A, ", "%A "), ("%a, ", "%a ")],
        ),
        "es" => (
            Names([
                "enero febrero marzo abril mayo junio julio agosto septiembre octubre noviembre diciembre",
                "ene feb mar abr may jun jul ago sept oct nov dic",
                "lunes martes miércoles jueves viernes sábado domingo",
                "lun mar mié jue vie sáb dom",
            ]),
            OF,
        ),
        "it" => (
            Names([
                "gennaio febbraio marzo aprile maggio giugno luglio agosto settembre ottobre novembre dicembre",
                "gen feb mar apr mag giu lug ago set ott nov dic",
                "lunedì martedì mercoledì giovedì venerdì sabato domenica",
                "lun mar mer gio ven sab dom",
            ]),
            &[("%A, ", "%A "), ("%a, ", "%a ")],
        ),
        "pt" => (
            Names([
                "janeiro fevereiro março abril maio junho julho agosto setembro outubro novembro dezembro",
                "jan. fev. mar. abr. mai. jun. jul. ago. set. out. nov. dez.",
                "segunda-feira terça-feira quarta-feira quinta-feira sexta-feira sábado domingo",
                "seg. ter. qua. qui. sex. sáb. dom.",
            ]),
            OF,
        ),
        "nl" => (
            Names([
                "januari februari maart april mei juni juli augustus september oktober november december",
                "jan feb mrt apr mei jun jul aug sep okt nov dec",
                "maandag dinsdag woensdag donderdag vrijdag zaterdag zondag",
                "ma di wo do vr za zo",
            ]),
            &[("%A, ", "%A "), ("%a, ", "%a ")],
        ),
        "pl" => (
            Names([
                "styczeń luty marzec kwiecień maj czerwiec lipiec sierpień wrzesień październik listopad grudzień",
                "sty lut mar kwi maj cze lip sie wrz paź lis gru",
                "poniedziałek wtorek środa czwartek piątek sobota niedziela",
                "pon. wt. śr. czw. pt. sob. niedz.",
            ]),
            &[],
        ),
        "af" => (
            Names([
                "Januarie Februarie Maart April Mei Junie Julie Augustus September Oktober November Desember",
                "Jan. Feb. Mrt. Apr. Mei Jun. Jul. Aug. Sep. Okt. Nov. Des.",
                "Maandag Dinsdag Woensdag Donderdag Vrydag Saterdag Sondag",
                "Ma. Di. Wo. Do. Vr. Sa. So.",
            ]),
            &[],
        ),
        "ar" => (
            Names([
                "يناير فبراير مارس أبريل مايو يونيو يوليو أغسطس سبتمبر أكتوبر نوفمبر ديسمبر",
                "يناير فبراير مارس أبريل مايو يونيو يوليو أغسطس سبتمبر أكتوبر نوفمبر ديسمبر",
                "الاثنين الثلاثاء الأربعاء الخميس الجمعة السبت الأحد",
                "الاثنين الثلاثاء الأربعاء الخميس الجمعة السبت الأحد",
            ]),
            &[("%A, ", "%A، "), ("%a, ", "%a، ")],
        ),
        "zh" => (
            Names([
                "1月 2月 3月 4月 5月 6月 7月 8月 9月 10月 11月 12月",
                "1月 2月 3月 4月 5月 6月 7月 8月 9月 10月 11月 12月",
                "星期一 星期二 星期三 星期四 星期五 星期六 星期日",
                match locale {
                    Locale::ZhCn => "周一 周二 周三 周四 周五 周六 周日",
                    _ => "週一 週二 週三 週四 週五 週六 週日",
                },
            ]),
            EAST,
        ),
        "ja" => (
            Names([
                "1月 2月 3月 4月 5月 6月 7月 8月 9月 10月 11月 12月",
                "1月 2月 3月 4月 5月 6月 7月 8月 9月 10月 11月 12月",
                "月曜日 火曜日 水曜日 木曜日 金曜日 土曜日 日曜日",
                "月 火 水 木 金 土 日",
            ]),
            EAST,
        ),
        "ko" => (
            Names([
                "1월 2월 3월 4월 5월 6월 7월 8월 9월 10월 11월 12월",
                "1월 2월 3월 4월 5월 6월 7월 8월 9월 10월 11월 12월",
                "월요일 화요일 수요일 목요일 금요일 토요일 일요일",
                "월 화 수 목 금 토 일",
            ]),
            KOREAN,
        ),
        "ru" => (
            Names([
                "январь февраль март апрель май июнь июль август сентябрь октябрь ноябрь декабрь",
                "янв. февр. март апр. май июнь июль авг. сент. окт. нояб. дек.",
                "понедельник вторник среда четверг пятница суббота воскресенье",
                "пн вт ср чт пт сб вс",
            ]),
            &[],
        ),
        "tr" => (
            Names([
                "Ocak Şubat Mart Nisan Mayıs Haziran Temmuz Ağustos Eylül Ekim Kasım Aralık",
                "Oca Şub Mar Nis May Haz Tem Ağu Eyl Eki Kas Ara",
                "Pazartesi Salı Çarşamba Perşembe Cuma Cumartesi Pazar",
                "Pzt Sal Çar Per Cum Cmt Paz",
            ]),
            LAST,
        ),
        "hi" => (
            Names([
                "जनवरी फ़रवरी मार्च अप्रैल मई जून जुलाई अगस्त सितंबर अक्टूबर नवंबर दिसंबर",
                "जन॰ फ़र॰ मार्च अप्रैल मई जून जुल॰ अग॰ सित॰ अक्टू॰ नव॰ दिस॰",
                "सोमवार मंगलवार बुधवार गुरुवार शुक्रवार शनिवार रविवार",
                "सोम मंगल बुध गुरु शुक्र शनि रवि",
            ]),
            &[],
        ),
        "te" => (
            Names([
                "జనవరి ఫిబ్రవరి మార్చి ఏప్రిల్ మే జూన్ జులై ఆగస్టు సెప్టెంబర్ అక్టోబర్ నవంబర్ డిసెంబర్",
                "జన ఫిబ్ర మార్చి ఏప్రి మే జూన్ జులై ఆగ సెప్టెం అక్టో నవం డిసెం",
                "సోమవారం మంగళవారం బుధవారం గురువారం శుక్రవారం శనివారం ఆదివారం",
                "సోమ మంగళ బుధ గురు శుక్ర శని ఆది",
            ]),
            &[],
        ),
        "ta" => (
            Names([
                "ஜனவரி பிப்ரவரி மார்ச் ஏப்ரல் மே ஜூன் ஜூலை ஆகஸ்ட் செப்டம்பர் அக்டோபர் நவம்பர் டிசம்பர்",
                "ஜன. பிப். மார். ஏப். மே ஜூன் ஜூலை ஆக. செப். அக். நவ. டிச.",
                "திங்கள் செவ்வாய் புதன் வியாழன் வெள்ளி சனி ஞாயிறு",
                "திங். செவ். புத. வியா. வெள். சனி ஞாயி.",
            ]),
            &[],
        ),
        "pa" => (
            Names([
                "ਜਨਵਰੀ ਫ਼ਰਵਰੀ ਮਾਰਚ ਅਪ੍ਰੈਲ ਮਈ ਜੂਨ ਜੁਲਾਈ ਅਗਸਤ ਸਤੰਬਰ ਅਕਤੂਬਰ ਨਵੰਬਰ ਦਸੰਬਰ",
                "ਜਨ ਫ਼ਰ ਮਾਰਚ ਅਪ੍ਰੈ ਮਈ ਜੂਨ ਜੁਲਾ ਅਗ ਸਤੰ ਅਕਤੂ ਨਵੰ ਦਸੰ",
                "ਸੋਮਵਾਰ ਮੰਗਲਵਾਰ ਬੁੱਧਵਾਰ ਵੀਰਵਾਰ ਸ਼ੁੱਕਰਵਾਰ ਸ਼ਨੀਵਾਰ ਐਤਵਾਰ",
                "ਸੋਮ ਮੰਗਲ ਬੁੱਧ ਵੀਰ ਸ਼ੁੱਕਰ ਸ਼ਨੀ ਐਤ",
            ]),
            &[],
        ),
        "ur" => (
            Names([
                "جنوری فروری مارچ اپریل مئی جون جولائی اگست ستمبر اکتوبر نومبر دسمبر",
                "جنوری فروری مارچ اپریل مئی جون جولائی اگست ستمبر اکتوبر نومبر دسمبر",
                "پیر منگل بدھ جمعرات جمعہ ہفتہ اتوار",
                "پیر منگل بدھ جمعرات جمعہ ہفتہ اتوار",
            ]),
            &[("%A, ", "%A، "), ("%a, ", "%a، ")],
        ),
        _ => return None,
    })
}

/// The pattern of `chrono` for one day in the language of the app, with its names put in.
fn date_pattern(locale: Locale, english: &str, month: u32, weekday: u32) -> String {
    let Some((Names(names), order)) = calendar_words(locale) else {
        return english.to_owned();
    };
    // First the day before the month everywhere, then the order of the language.
    let mut out = english
        .replace("%B %-d, %Y", "%-d %B %Y")
        .replace("%B %d, %Y", "%-d %B %Y")
        .replace("%B %-d", "%-d %B")
        .replace("%b %-d, %Y", "%-d %b %Y")
        .replace("%b %d", "%-d %b")
        .replace("%d %b", "%-d %b");
    if let Some((from, to)) = order.iter().find(|(from, _)| out.contains(from)) {
        out = out.replace(from, to);
        if to.starts_with("%A ") || to.starts_with("%a ") {
            out = out.replace(from, to);
        }
    }
    let nth = |list: &str, at: u32| {
        let word = list.split(' ').nth(at as usize).unwrap_or_default();
        word.replace('%', "%%")
    };
    // Polish and Russian months change their ending after a day.
    let after_a_day = match locale {
        Locale::Pl => {
            "stycznia lutego marca kwietnia maja czerwca lipca sierpnia września października listopada grudnia"
        }
        Locale::Ru => {
            "января февраля марта апреля мая июня июля августа сентября октября ноября декабря"
        }
        _ => names[0],
    };
    let full = if out.contains("%-d %B") {
        nth(after_a_day, month - 1)
    } else {
        nth(names[0], month - 1)
    };
    out.replace("%B", &full)
        .replace("%b", &nth(names[1], month - 1))
        .replace("%A", &nth(names[2], weekday))
        .replace("%a", &nth(names[3], weekday))
}

/// A date or time with the names and the order of the language of the app, in the styles chosen
/// in Settings.
pub trait Said {
    fn said(&self, english: &str) -> String;
}

impl Said for chrono::NaiveDate {
    fn said(&self, english: &str) -> String {
        use chrono::Datelike;
        let day = self.weekday().num_days_from_monday();
        self.format(&when::pattern(
            active(),
            when::chosen(),
            english,
            self.month(),
            day,
        ))
        .to_string()
    }
}

impl Said for chrono::NaiveDateTime {
    fn said(&self, english: &str) -> String {
        use chrono::Datelike;
        let day = self.weekday().num_days_from_monday();
        self.format(&when::pattern(
            active(),
            when::chosen(),
            english,
            self.month(),
            day,
        ))
        .to_string()
    }
}

impl<Tz: chrono::TimeZone> Said for chrono::DateTime<Tz>
where
    Tz::Offset: std::fmt::Display,
{
    fn said(&self, english: &str) -> String {
        use chrono::Datelike;
        let day = self.weekday().num_days_from_monday();
        self.format(&when::pattern(
            active(),
            when::chosen(),
            english,
            self.month(),
            day,
        ))
        .to_string()
    }
}

/// The one or two letters a small calendar names a day with.
pub fn day_letter(date: chrono::NaiveDate) -> String {
    letter_of(active(), &date.said("%a"))
}

fn letter_of(locale: Locale, name: &str) -> String {
    match locale {
        // All start with the same character there: 周一, 周二.
        Locale::ZhCn | Locale::ZhTw | Locale::ZhHk => name.chars().last().into_iter().collect(),
        // The article is left out, and what tells the day stays: ن ث ر خ ج س ح.
        Locale::Ar => match name.trim_start_matches("ال").chars().next() {
            Some('إ' | 'ا') if name.contains('ث') => "ن".to_owned(),
            Some('أ') if name.contains('ر') => "ر".to_owned(),
            Some('أ') => "ح".to_owned(),
            letter => letter.into_iter().collect(),
        },
        // A letter there keeps the signs that are written around it: सो मं बु.
        Locale::Hi | Locale::Te | Locale::Ta | Locale::Pa => {
            let sign = |c: &char| {
                let at = *c as u32;
                (0x0900..0x0d00).contains(&at)
                    && (matches!(at & 0x7f, 0x00..=0x03 | 0x3c | 0x3e..=0x4d)
                        || matches!(at, 0x0a70 | 0x0a71))
            };
            let mut letters = name.chars();
            let first = letters.next();
            first.into_iter().chain(letters.take_while(sign)).collect()
        }
        _ => name.chars().take(1).collect(),
    }
}

/// Direction-aware Back button label (`‹ Back` in LTR, `› رجوع` in RTL).
pub fn back_label() -> String {
    let word = t(Key::Back);
    if is_rtl() {
        format!("› {word}")
    } else {
        format!("‹ {word}")
    }
}

/// Full-sentence localized template with `{count}` placeholder (no string concatenation!).
pub fn fmt_open_tabs(count: usize) -> String {
    t(Key::OpenTabsTemplate).replace("{count}", &active().format_integer(count as u64))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_calendars_tell_the_days_apart() {
        let week = |l| {
            let monday = chrono::NaiveDate::from_ymd_opt(2026, 12, 7).unwrap();
            let days = monday.iter_days().take(7).enumerate();
            days.map(|(i, d)| {
                let name = d.format(&date_pattern(l, "%a", 12, i as u32)).to_string();
                letter_of(l, &name)
            })
            .collect::<String>()
        };
        assert_eq!(week(Locale::EnUs), "MTWTFSS");
        assert_eq!(week(Locale::Ja), "月火水木金土日");
        assert_eq!(week(Locale::ZhCn), "一二三四五六日");
        assert_eq!(week(Locale::Ar), "نثرخجسح");
        assert_eq!(week(Locale::Ko), "월화수목금토일");
        assert_eq!(week(Locale::Ru), "пвсчпсв");
        assert_eq!(week(Locale::Hi), "सोमंबुगुशुशर");
        assert_eq!(week(Locale::Ta), "திசெபுவிவெசஞா");
        assert_eq!(week(Locale::Pa), "ਸੋਮੰਬੁੱਵੀਸ਼ੁੱਸ਼ਐ");
    }

    #[test]
    fn dates_and_sentences_follow_the_language() {
        let day = |l, p| {
            let d = chrono::NaiveDate::from_ymd_opt(2026, 12, 7).unwrap();
            d.format(&date_pattern(l, p, 12, 0)).to_string()
        };
        assert_eq!(day(Locale::DeCh, "%A, %-d %B"), "Montag, 7. Dezember");
        assert_eq!(day(Locale::EnUs, "%A, %-d %B"), "Monday, 7 December");
        assert_eq!(day(Locale::FrFr, "%A, %B %-d"), "lundi 7 décembre");
        assert_eq!(day(Locale::EsEs, "%B %-d, %Y"), "7 de diciembre de 2026");
        assert_eq!(day(Locale::Pl, "%-d %B %Y"), "7 grudnia 2026");
        assert_eq!(day(Locale::Pl, "%B %Y"), "grudzień 2026");
        assert_eq!(day(Locale::ZhCn, "%A, %-d %B"), "12月7日 星期一");
        assert_eq!(day(Locale::Ja, "%a %-d %b %Y"), "2026年12月7日 月");
        assert_eq!(day(Locale::Ru, "%A, %-d %B"), "понедельник, 7 декабря");
        assert_eq!(day(Locale::Ru, "%B %Y"), "декабрь 2026");
        assert_eq!(day(Locale::Tr, "%A, %-d %B %Y"), "7 Aralık 2026 Pazartesi");
        assert_eq!(day(Locale::Ko, "%A, %-d %B"), "12월 7일 월요일");
        assert_eq!(day(Locale::Ur, "%A, %-d %B"), "پیر، 7 دسمبر");
        let own = |own| fill_in("{} moved to {to}", own, &[&"A", &"B"]);
        assert_eq!(own("{} nach {to} verschoben"), "A nach B verschoben");
        assert_eq!(own("{to}に{0}を移動"), "BにAを移動");
        let own = |own| fill_in("Page {at} of {all}, {} words", own, &[&1, &2, &3]);
        assert_eq!(own("Page {at} of {all}, {} words"), "Page 1 of 2, 3 words");
        assert_eq!(
            own("{} Wörter, Seite {at} von {all}"),
            "3 Wörter, Seite 1 von 2"
        );
    }

    #[test]
    fn every_locale_is_complete_and_swiss_german_has_zero_eszett() {
        let keys = [
            Key::Documents,
            Key::Knowledge,
            Key::Favorites,
            Key::Shared,
            Key::Trash,
            Key::StudyDecks,
            Key::Marketplace,
            Key::Search,
            Key::Settings,
            Key::Done,
            Key::Back,
            Key::Appearance,
            Key::DocumentPrivacy,
            Key::StylusPalm,
            Key::DocumentEditing,
            Key::BackupWorkspaces,
            Key::CloudSync,
            Key::AppLanguage,
            Key::DocumentLanguage,
            Key::HandwritingRecognition,
            Key::Troubleshooting,
            Key::Account,
            Key::Automatic,
            Key::Light,
            Key::Dark,
            Key::OpenTabsTemplate,
        ];
        for loc in Locale::ALL {
            assert_eq!(
                Locale::from_bcp47(loc.bcp47()),
                Some(loc),
                "roundtrip {}",
                loc.bcp47()
            );
            for k in keys {
                let s = catalog::lookup(loc, k);
                assert!(!s.trim().is_empty(), "{loc:?} {k:?} is empty");
                if loc == Locale::DeCh {
                    assert!(!s.contains('ß'), "de-CH must never contain ß: {s}");
                }
            }
        }
    }

    #[test]
    fn bcp47_and_posix_system_locale_matching_handles_dialects() {
        assert_eq!(Locale::from_bcp47("de_CH.UTF-8"), Some(Locale::DeCh));
        assert_eq!(Locale::from_bcp47("de-DE"), Some(Locale::DeDe));
        assert_eq!(Locale::from_bcp47("de-AT"), Some(Locale::DeDe));
        assert_eq!(Locale::from_bcp47("en-GB"), Some(Locale::EnGb));
        assert_eq!(Locale::from_bcp47("en-AU"), Some(Locale::EnGb));
        assert_eq!(Locale::from_bcp47("zh-Hant-HK"), Some(Locale::ZhHk));
        assert_eq!(Locale::from_bcp47("zh-Hant-TW"), Some(Locale::ZhTw));
        assert_eq!(Locale::from_bcp47("zh-Hans-CN"), Some(Locale::ZhCn));
        assert_eq!(Locale::from_bcp47("es-MX"), Some(Locale::EsMx));
        assert_eq!(Locale::from_bcp47("es-AR"), Some(Locale::Es419));
        assert_eq!(Locale::from_bcp47("fr_CA.UTF-8"), Some(Locale::FrCa));
        assert_eq!(Locale::from_bcp47("pt-PT"), Some(Locale::PtPt));
        assert_eq!(Locale::from_bcp47("pt-BR"), Some(Locale::PtBr));
        assert_eq!(Locale::from_bcp47("tl-PH"), None);
        assert_eq!(Locale::from_bcp47("no-NO"), None);
        assert_eq!(Locale::from_bcp47("ar-SA"), Some(Locale::Ar));
        assert_eq!(Locale::from_bcp47("C"), None);
    }

    #[test]
    fn cldr_plurals_and_regional_formatting_are_accurate() {
        assert_eq!(Locale::EnUs.format_decimal(1234.5, 2), "1,234.50");
        assert_eq!(Locale::DeDe.format_decimal(1234.5, 2), "1.234,50");
        assert_eq!(Locale::DeCh.format_decimal(1234.5, 2), "1'234.50");
        assert_eq!(Locale::EnUs.format_date_short(2026, 3, 4), "03/04/2026");
        assert_eq!(Locale::EnGb.format_date_short(2026, 3, 4), "04/03/2026");
        assert_eq!(Locale::DeCh.format_date_short(2026, 3, 4), "04.03.2026");
        assert_eq!(Locale::Ja.format_date_short(2026, 3, 4), "2026/03/04");
        assert!(Locale::Ar.is_rtl());
        assert!(!Locale::DeCh.is_rtl());
        assert!(Locale::Ur.is_rtl());
        assert_eq!(Locale::Ru.format_decimal(1234.5, 2), "1\u{a0}234,50");
    }

    #[test]
    fn every_word_has_all_its_translations() {
        let holes = |t: &str| t.matches('{').count();
        let mut seen = std::collections::HashSet::new();
        assert!(
            ENGLISH.lines().all(|l| seen.insert(l)),
            "a phrase is there twice"
        );
        for locale in Locale::ALL.into_iter().filter(|l| phrases(*l).is_some()) {
            let own = phrases(locale).unwrap();
            assert_eq!(own.lines().count(), ENGLISH.lines().count(), "{locale:?}");
            for (english, own) in ENGLISH.lines().zip(own.lines()) {
                assert!(!own.trim().is_empty(), "{locale:?}: {english}");
                // Of several forms, as in "one card¦{n} cards", the last one says how many.
                let last = own.split('¦').next_back().unwrap_or(own);
                let whole = english.split('¦').next_back().unwrap_or(english);
                assert_eq!(holes(whole), holes(last), "{locale:?}: {english}: {own}");
                assert!(own.split('¦').all(|f| holes(f) <= holes(last)), "{own}");
                // What opens a dialog says so in every language.
                let dots = |t: &str| t.trim_end().ends_with("..") || t.trim_end().ends_with('…');
                assert_eq!(dots(english), dots(own), "{locale:?}: {english}: {own}");
            }
        }
        let of = |l, w| words(l).unwrap()[w];
        assert_eq!(of(Locale::DeDe, "Close"), "Schließen");
        assert_eq!(of(Locale::DeCh, "Close"), "Schliessen");
        assert_eq!(of(Locale::PtBr, "Password"), "Senha");
        assert_eq!(of(Locale::PtPt, "Password"), "Palavra-passe");
        assert_eq!(of(Locale::ZhTw, "Open"), "開啟");
        assert!(words(Locale::EnUs).is_none());
    }
}
