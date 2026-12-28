//! Every look-and-feel option in one place: colours, density, type, motion, and the splash screen.
//!
//! The values live in one struct so a whole look can be saved under a name, exported to a small file and
//! imported again. The live copy is a global (read by the theme, the motion code and the splash each
//! frame; a revision counter says when to re-apply), and it is saved to `appearance.json` next to the
//! cloud settings (never inside a notebook).

use std::path::{Path, PathBuf};
use std::sync::{OnceLock, RwLock};

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum BarStyle {
    Navy,
    /// A deep tone of the accent colour.
    Accent,
    /// NSM UI tonal chrome following the active light/dark palette (default).
    #[default]
    White,
    Black,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum DarkFlavour {
    /// Pure black surfaces (default; saves power on OLED screens).
    #[default]
    Amoled,
    /// Soft dark grey: easier on the eyes in a lit room.
    Soft,
    /// Dark blue-black.
    Midnight,
    HighContrast,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum Density {
    Compact,
    #[default]
    Comfortable,
    Spacious,
}

impl Density {
    /// Multiplier for spacing and control height.
    pub fn factor(self) -> f32 {
        match self {
            Density::Compact => 0.85,
            Density::Comfortable => 1.0,
            Density::Spacious => 1.18,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum Corners {
    Sharp,
    #[default]
    Soft,
    Pill,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum MotionLevel {
    /// Springs, slides and scales.
    #[default]
    Full,
    /// No slides, scales or bounces; short fades only.
    Reduced,
    /// Everything snaps.
    Off,
}

/// What bars, menus and sheets are made of.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum Material {
    /// Solid, with a soft blur behind menus.
    #[default]
    #[serde(alias = "None", alias = "Blur")]
    Standard,
    /// Liquid Glass.
    Glass,
    /// Liquid Glass that hardly hides what is behind it.
    Clear,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum HomeGridDensity {
    Compact,
    #[default]
    Standard,
    Large,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum SplashStyle {
    /// The card grows into the home screen.
    #[default]
    Morph,
    /// The card fades out where it is.
    Fade,
    /// No splash.
    None,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum SplashTiming {
    Snappy,
    #[default]
    Default,
    Slow,
}

impl SplashTiming {
    /// (hold, morph, tail) in seconds.
    pub fn seconds(self) -> (f32, f32, f32) {
        match self {
            SplashTiming::Snappy => (0.55, 0.6, 0.3),
            SplashTiming::Default => (1.0, 0.9, 0.5),
            SplashTiming::Slow => (1.6, 1.3, 0.7),
        }
    }
}

/// How the launch splash looks.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SplashLook {
    pub style: SplashStyle,
    pub timing: SplashTiming,
    /// Card colour (top). AMOLED black by default.
    pub background: [u8; 3],
    /// A second colour: the card fades from `background` to this at its foot.
    pub background_foot: Option<[u8; 3]>,
    /// Glow, edge, shadow and progress bar: the app accent unless set here.
    pub accent: Option<[u8; 3]>,
    pub title: String,
    pub tagline: String,
    pub title_color: [u8; 3],
    pub show_version: bool,
    pub show_progress: bool,
    pub show_glow: bool,
    /// The icon lands on the title bar's icon (true) or stays in the middle of the screen.
    pub icon_to_title_bar: bool,
    /// Corner radius of the card, in points (0 = square, 90 = circle-ish).
    pub corner: f32,
}

impl Default for SplashLook {
    fn default() -> Self {
        Self {
            style: SplashStyle::Morph,
            timing: SplashTiming::Default,
            background: [0, 0, 0],
            background_foot: None,
            accent: None,
            title: "NoteTypeSys".into(),
            tagline: "Handwriting, study and ideas.".into(),
            title_color: [247, 244, 236],
            show_version: true,
            show_progress: true,
            show_glow: true,
            icon_to_title_bar: true,
            corner: 40.0,
        }
    }
}

impl SplashLook {
    pub fn preset(name: &str) -> Option<SplashLook> {
        let base = SplashLook::default();
        Some(match name {
            "AMOLED" => base,
            "Paper" => SplashLook {
                background: [250, 249, 246],
                background_foot: Some([234, 230, 220]),
                title_color: [30, 30, 34],
                ..base
            },
            "Midnight" => SplashLook {
                background: [8, 12, 30],
                background_foot: Some([14, 24, 56]),
                ..base
            },
            "Minimal" => SplashLook {
                tagline: String::new(),
                show_version: false,
                show_glow: false,
                show_progress: false,
                ..base
            },
            _ => return None,
        })
    }
    pub const PRESETS: [&'static str; 4] = ["AMOLED", "Paper", "Midnight", "Minimal"];
}

/// Independent styling for app menus and Settings sheets. Unset values follow the app look.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct SurfaceLook {
    pub background: Option<[u8; 3]>,
    pub accent: Option<[u8; 3]>,
    pub corners: Option<Corners>,
    pub density: Option<Density>,
}

/// The shape in which the new theme spreads over the window when light and dark are switched.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ThemeReveal {
    #[default]
    Circle,
    Square,
    Diamond,
    Triangle,
    Rectangle,
    Hexagon,
    Star,
}

impl ThemeReveal {
    pub const ALL: [(Self, &'static str); 7] = [
        (Self::Circle, "Circle"),
        (Self::Square, "Square"),
        (Self::Diamond, "Diamond"),
        (Self::Triangle, "Triangle"),
        (Self::Rectangle, "Rectangle"),
        (Self::Hexagon, "Hexagon"),
        (Self::Star, "Star"),
    ];
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Appearance {
    // colour
    pub toolbar: BarStyle,
    pub tab_bar: BarStyle,
    pub dark_flavour: DarkFlavour,
    /// Colour around the page; `None` = the theme's own.
    pub canvas_backdrop: Option<[u8; 3]>,
    /// Optional homescreen background override (`None` = theme default).
    pub home_bg: Option<[u8; 3]>,
    /// Optional sidebar background override (`None` = theme default).
    pub sidebar_bg: Option<[u8; 3]>,
    /// Optional card / sheet surface override (`None` = theme default).
    pub card_bg: Option<[u8; 3]>,
    pub menus: SurfaceLook,
    pub settings: SurfaceLook,
    /// Homescreen notebook grid card sizing.
    pub home_grid: HomeGridDensity,
    /// Homescreen grid column count (`0` = automatic responsive columns, `2..=6` = fixed).
    pub home_columns: u8,
    /// Show the interactive Notebro paper mascot in the homescreen & empty states.
    pub show_notesy_mascot: bool,
    /// Only as a small icon.
    pub notesy_small: bool,
    /// Without speech bubbles.
    pub notesy_quiet: bool,
    /// Show the animated Matrix trail background on the Documents library screen.
    pub show_matrix_bg: bool,
    /// Switch to dark between these hours (24 h clock) when `schedule` is on.
    pub schedule: bool,
    pub dark_from_hour: u8,
    pub dark_to_hour: u8,
    // layout
    pub density: Density,
    pub left_handed: bool,
    // type and icons
    /// Scale of the whole interface (0.85 to 2.0 / 200% accessibility), separate from page zoom.
    pub ui_scale: f32,
    /// Weight of ordinary interface text on the font's own 100 to 900 scale; headings follow it.
    pub text_weight: f32,
    /// Letter shapes from square (0) to fully rounded (100).
    pub letter_roundness: f32,
    /// Letters that are hard to mix up, with much room between them.
    pub easy_reading: bool,
    pub corners: Corners,
    // motion and feedback
    pub motion: MotionLevel,
    /// 0.5 = twice as fast, 1.5 = slower.
    pub motion_time_scale: f32,
    pub theme_reveal: ThemeReveal,
    pub material: Material,
    /// Of glass, from clear (0) to tinted (1).
    pub glass_tint: f32,
    pub save_orb: bool,
    pub check_seconds: f32,
    pub splash: SplashLook,
}

impl Default for Appearance {
    fn default() -> Self {
        Self {
            toolbar: BarStyle::White,
            tab_bar: BarStyle::White,
            dark_flavour: DarkFlavour::Amoled,
            canvas_backdrop: None,
            home_bg: None,
            sidebar_bg: None,
            card_bg: None,
            menus: SurfaceLook::default(),
            settings: SurfaceLook::default(),
            home_grid: HomeGridDensity::Standard,
            home_columns: 0,
            show_notesy_mascot: true,
            notesy_small: false,
            notesy_quiet: false,
            show_matrix_bg: true,
            schedule: false,
            dark_from_hour: 19,
            dark_to_hour: 7,
            density: Density::Comfortable,
            left_handed: false,
            ui_scale: 1.0,
            text_weight: 400.0,
            letter_roundness: 50.0,
            easy_reading: false,
            corners: Corners::Soft,
            motion: MotionLevel::Full,
            motion_time_scale: 1.0,
            theme_reveal: ThemeReveal::Circle,
            material: Material::Standard,
            glass_tint: 0.5,
            save_orb: true,
            check_seconds: 2.2,
            splash: SplashLook::default(),
        }
    }
}

impl Appearance {
    /// Pull values into their valid ranges (a hand-edited file must not break the UI).
    pub fn sanitized(mut self) -> Self {
        self.ui_scale = self.ui_scale.clamp(0.85, 2.0);
        self.text_weight = self.text_weight.clamp(300.0, 600.0);
        self.letter_roundness = self.letter_roundness.clamp(0.0, 100.0);
        self.motion_time_scale = self.motion_time_scale.clamp(0.5, 1.5);
        self.check_seconds = self.check_seconds.clamp(0.5, 6.0);
        self.glass_tint = self.glass_tint.clamp(0.0, 1.0);
        self.dark_from_hour %= 24;
        self.dark_to_hour %= 24;
        self.home_columns = if self.home_columns == 0 {
            0
        } else {
            self.home_columns.clamp(2, 6)
        };
        self.splash.corner = self.splash.corner.clamp(0.0, 90.0);
        if let Some((end, _)) = self.splash.title.char_indices().nth(40) {
            self.splash.title.truncate(end);
        }
        if let Some((end, _)) = self.splash.tagline.char_indices().nth(80) {
            self.splash.tagline.truncate(end);
        }
        self
    }

    /// Whether `hour` (0..24) falls in the dark part of the schedule.
    #[cfg(test)]
    pub fn is_dark_hour(&self, hour: u8) -> bool {
        let (from, to) = (self.dark_from_hour, self.dark_to_hour);
        if from == to {
            false
        } else if from < to {
            hour >= from && hour < to
        } else {
            hour >= from || hour < to
        }
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_default()
    }

    pub fn from_json(text: &str) -> Result<Appearance, String> {
        serde_json::from_str::<Appearance>(text)
            .map(Appearance::sanitized)
            .map_err(|e| format!("not a NoteTypeSys look: {e}"))
    }
}

/// Tests that change the live look take this first (the look is process-wide).
#[cfg(test)]
pub static TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

// ---- the live copy -------------------------------------------------------------------------------

fn cell() -> &'static RwLock<(Appearance, u64)> {
    static CELL: OnceLock<RwLock<(Appearance, u64)>> = OnceLock::new();
    CELL.get_or_init(|| RwLock::new((Appearance::default(), 0)))
}

/// A copy of the current look.
pub fn get() -> Appearance {
    cell().read().map(|g| g.0.clone()).unwrap_or_default()
}

/// Zero-allocation read of the `Copy` surface look (`menus` when `is_menu`, else `settings`).
/// Avoids cloning `Appearance` and its heap `String`s inside `surfaces::frame` / `surfaces::paint`.
#[inline]
pub fn surface_look(is_menu: bool) -> SurfaceLook {
    cell()
        .read()
        .map(|g| if is_menu { g.0.menus } else { g.0.settings })
        .unwrap_or_default()
}

/// Bumps whenever the look changes; callers re-apply when it differs from the one they last saw.
pub fn revision() -> u64 {
    cell().read().map(|g| g.1).unwrap_or(0)
}

// Cheap copies of the values the motion code reads on every animated widget, every frame.
static MOTION: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);
static TIME_SCALE: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0x3F80_0000); // 1.0f32

/// Full / Reduced / Off, without cloning the whole look.
pub fn motion_level() -> MotionLevel {
    match MOTION.load(std::sync::atomic::Ordering::Relaxed) {
        1 => MotionLevel::Reduced,
        2 => MotionLevel::Off,
        _ => MotionLevel::Full,
    }
}

static STYLES: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(2 | (2 << 2));
static BACKDROP: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
/// The material in the lowest byte, then the tint in percent.
static MATERIAL: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(50 << 8);
static HOME_BG: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
static SIDEBAR_BG: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
static CARD_BG: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
static HOME_GRID: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(1);
static HOME_COLS: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);
static SHOW_NOTESY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);
static NOTESY_SMALL: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static SHOW_MATRIX_BG: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);

fn unpack_rgb(v: u32) -> Option<[u8; 3]> {
    (v >> 24 != 0).then_some([(v >> 16) as u8, (v >> 8) as u8, v as u8])
}

fn pack_rgb(c: Option<[u8; 3]>) -> u32 {
    c.map(|c| 0xFF00_0000 | (c[0] as u32) << 16 | (c[1] as u32) << 8 | c[2] as u32)
        .unwrap_or(0)
}

pub fn home_bg() -> Option<[u8; 3]> {
    unpack_rgb(HOME_BG.load(std::sync::atomic::Ordering::Relaxed))
}

pub fn sidebar_bg() -> Option<[u8; 3]> {
    unpack_rgb(SIDEBAR_BG.load(std::sync::atomic::Ordering::Relaxed))
}

pub fn card_bg() -> Option<[u8; 3]> {
    unpack_rgb(CARD_BG.load(std::sync::atomic::Ordering::Relaxed))
}

pub fn home_grid() -> HomeGridDensity {
    match HOME_GRID.load(std::sync::atomic::Ordering::Relaxed) {
        0 => HomeGridDensity::Compact,
        2 => HomeGridDensity::Large,
        _ => HomeGridDensity::Standard,
    }
}

pub fn home_columns() -> u8 {
    HOME_COLS.load(std::sync::atomic::Ordering::Relaxed)
}

pub fn show_notesy_mascot() -> bool {
    SHOW_NOTESY.load(std::sync::atomic::Ordering::Relaxed)
}

pub fn notesy_small() -> bool {
    NOTESY_SMALL.load(std::sync::atomic::Ordering::Relaxed)
}

pub fn show_matrix_bg() -> bool {
    SHOW_MATRIX_BG.load(std::sync::atomic::Ordering::Relaxed)
}

/// (toolbar, tab bar, dark flavour), cheaply.
pub fn styles() -> (BarStyle, BarStyle, DarkFlavour) {
    let v = STYLES.load(std::sync::atomic::Ordering::Relaxed);
    // Glass takes its colour from what is behind it.
    let glass = material().0 != Material::Standard;
    let bar = |n: u32| match n {
        _ if glass => BarStyle::White,
        1 => BarStyle::Accent,
        2 => BarStyle::White,
        3 => BarStyle::Black,
        _ => BarStyle::Navy,
    };
    (
        bar(v & 3),
        bar((v >> 2) & 3),
        match (v >> 4) & 3 {
            1 => DarkFlavour::Soft,
            2 => DarkFlavour::Midnight,
            3 => DarkFlavour::HighContrast,
            _ => DarkFlavour::Amoled,
        },
    )
}
/// The material of bars, menus and sheets, and how tinted glass is.
pub fn material() -> (Material, f32) {
    let v = MATERIAL.load(std::sync::atomic::Ordering::Relaxed);
    let material = match v & 0xff {
        1 => Material::Glass,
        2 => Material::Clear,
        _ => Material::Standard,
    };
    (material, (v >> 8) as f32 / 100.0)
}
/// The canvas backdrop override, if any.
pub fn backdrop() -> Option<[u8; 3]> {
    let v = BACKDROP.load(std::sync::atomic::Ordering::Relaxed);
    (v >> 24 != 0).then_some([(v >> 16) as u8, (v >> 8) as u8, v as u8])
}

/// Animation durations are multiplied by this.
pub fn time_scale() -> f32 {
    f32::from_bits(TIME_SCALE.load(std::sync::atomic::Ordering::Relaxed))
}

/// Replace the look (no-op, and no revision bump, when nothing changed).
pub fn set(a: Appearance) {
    let a = a.sanitized();
    if let Ok(mut g) = cell().write()
        && g.0 != a
    {
        MOTION.store(
            match a.motion {
                MotionLevel::Full => 0,
                MotionLevel::Reduced => 1,
                MotionLevel::Off => 2,
            },
            std::sync::atomic::Ordering::Relaxed,
        );
        TIME_SCALE.store(
            a.motion_time_scale.to_bits(),
            std::sync::atomic::Ordering::Relaxed,
        );
        let bar = |b: BarStyle| match b {
            BarStyle::Navy => 0u32,
            BarStyle::Accent => 1,
            BarStyle::White => 2,
            BarStyle::Black => 3,
        };
        STYLES.store(
            bar(a.toolbar)
                | bar(a.tab_bar) << 2
                | match a.dark_flavour {
                    DarkFlavour::Amoled => 0u32,
                    DarkFlavour::Soft => 1,
                    DarkFlavour::Midnight => 2,
                    DarkFlavour::HighContrast => 3,
                } << 4,
            std::sync::atomic::Ordering::Relaxed,
        );
        BACKDROP.store(
            pack_rgb(a.canvas_backdrop),
            std::sync::atomic::Ordering::Relaxed,
        );
        HOME_BG.store(pack_rgb(a.home_bg), std::sync::atomic::Ordering::Relaxed);
        SIDEBAR_BG.store(pack_rgb(a.sidebar_bg), std::sync::atomic::Ordering::Relaxed);
        CARD_BG.store(pack_rgb(a.card_bg), std::sync::atomic::Ordering::Relaxed);
        HOME_GRID.store(
            match a.home_grid {
                HomeGridDensity::Compact => 0,
                HomeGridDensity::Standard => 1,
                HomeGridDensity::Large => 2,
            },
            std::sync::atomic::Ordering::Relaxed,
        );
        HOME_COLS.store(a.home_columns, std::sync::atomic::Ordering::Relaxed);
        SHOW_NOTESY.store(a.show_notesy_mascot, std::sync::atomic::Ordering::Relaxed);
        NOTESY_SMALL.store(a.notesy_small, std::sync::atomic::Ordering::Relaxed);
        SHOW_MATRIX_BG.store(a.show_matrix_bg, std::sync::atomic::Ordering::Relaxed);
        MATERIAL.store(
            a.material as u32 | ((a.glass_tint * 100.0).round() as u32) << 8,
            std::sync::atomic::Ordering::Relaxed,
        );
        g.0 = a;
        g.1 += 1;
    }
}

/// Changes the look from anywhere. It is saved like a change in Settings.
pub fn update(f: impl FnOnce(&mut Appearance)) {
    let mut a = get();
    f(&mut a);
    set(a);
}

// ---- files -----------------------------------------------------------------------------------------

pub fn file_in(dir: &Path) -> PathBuf {
    dir.join("appearance.json")
}

pub fn load_from(dir: &Path) -> Appearance {
    std::fs::read_to_string(file_in(dir))
        .ok()
        .and_then(|t| Appearance::from_json(&t).ok())
        .unwrap_or_default()
}

pub fn save_to(dir: &Path, a: &Appearance) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let tmp = file_in(dir).with_extension("tmp");
    std::fs::write(&tmp, a.to_json())?;
    std::fs::rename(&tmp, file_in(dir))
}

/// Named looks ("Study", "Meeting", "Drawing", ...), kept in `looks.json` beside the live look.
#[derive(Default, Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Looks {
    pub items: Vec<(String, Appearance)>,
}

impl Looks {
    pub fn load(dir: &Path) -> Looks {
        std::fs::read_to_string(dir.join("looks.json"))
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default()
    }
    pub fn save(&self, dir: &Path) -> std::io::Result<()> {
        std::fs::create_dir_all(dir)?;
        std::fs::write(
            dir.join("looks.json"),
            serde_json::to_string_pretty(self).unwrap_or_default(),
        )
    }
    /// Save (or replace) a look under `name`.
    pub fn put(&mut self, name: &str, a: Appearance) {
        let name = name.trim();
        if name.is_empty() {
            return;
        }
        match self.items.iter_mut().find(|(n, _)| n == name) {
            Some(e) => e.1 = a,
            None => self.items.push((name.chars().take(32).collect(), a)),
        }
    }
    pub fn remove(&mut self, name: &str) {
        self.items.retain(|(n, _)| n != name);
    }
    pub fn get(&self, name: &str) -> Option<Appearance> {
        self.items
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, a)| a.clone())
    }
}

/// The folder the look files live in (the cloud settings folder, inside the user's NoteTypeSys folder).
pub fn dir() -> PathBuf {
    crate::model::archive::app_data_dir().join("look")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn menu_and_settings_looks_are_independent_and_backward_compatible() {
        let old = Appearance::from_json(r#"{"density":"Compact"}"#).unwrap();
        assert_eq!(old.menus, SurfaceLook::default());
        assert_eq!(old.settings, SurfaceLook::default());

        let mut look = old;
        look.menus = SurfaceLook {
            background: Some([23, 30, 66]),
            accent: Some([48, 182, 233]),
            corners: Some(Corners::Sharp),
            density: Some(Density::Spacious),
        };
        look.settings.background = Some([243, 231, 206]);
        assert_eq!(Appearance::from_json(&look.to_json()).unwrap(), look);
    }

    #[test]
    fn defaults_survive_a_round_trip_and_unknown_files_fall_back() {
        let a = Appearance::default();
        assert_eq!(Appearance::from_json(&a.to_json()).unwrap(), a);
        assert!(Appearance::from_json("not json").is_err());
        // Missing fields take their defaults, so an old file keeps working after an update.
        let partial = Appearance::from_json(r#"{"density":"Compact"}"#).unwrap();
        assert_eq!(partial.density, Density::Compact);
        assert_eq!(partial.motion, MotionLevel::Full);
    }

    #[test]
    fn hand_edited_values_are_pulled_into_range() {
        let a = Appearance::from_json(
            r#"{"ui_scale":9.0,"motion_time_scale":0.0,"check_seconds":99,"dark_from_hour":30}"#,
        )
        .unwrap();
        assert_eq!(
            (
                a.ui_scale,
                a.motion_time_scale,
                a.check_seconds,
                a.dark_from_hour
            ),
            (2.0, 0.5, 6.0, 6)
        );
        let long = Appearance {
            splash: SplashLook {
                title: "x".repeat(100),
                ..Default::default()
            },
            ..Default::default()
        }
        .sanitized();
        assert_eq!(long.splash.title.len(), 40);
    }

    #[test]
    fn the_dark_schedule_handles_overnight_ranges() {
        let a = Appearance {
            dark_from_hour: 19,
            dark_to_hour: 7,
            ..Default::default()
        };
        assert!(a.is_dark_hour(22) && a.is_dark_hour(3) && a.is_dark_hour(19));
        assert!(!a.is_dark_hour(7) && !a.is_dark_hour(12) && !a.is_dark_hour(18));
        let day = Appearance {
            dark_from_hour: 9,
            dark_to_hour: 17,
            ..Default::default()
        };
        assert!(
            day.is_dark_hour(9)
                && day.is_dark_hour(16)
                && !day.is_dark_hour(17)
                && !day.is_dark_hour(2)
        );
        let same = Appearance {
            dark_from_hour: 5,
            dark_to_hour: 5,
            ..Default::default()
        };
        assert!(!same.is_dark_hour(5), "an empty range is never dark");
    }

    #[test]
    fn the_live_copy_bumps_its_revision_only_on_change() {
        let _l = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let before = revision();
        let cur = get();
        set(cur.clone());
        assert_eq!(revision(), before, "setting the same look is not a change");
        update(|a| {
            a.density = if cur.density == Density::Compact {
                Density::Spacious
            } else {
                Density::Compact
            }
        });
        assert_eq!(revision(), before + 1);
        set(cur);
    }

    #[test]
    fn looks_are_saved_by_name_replaced_and_removed() {
        let dir = tempfile::tempdir().unwrap();
        let mut l = Looks::default();
        l.put(
            "Study",
            Appearance {
                density: Density::Compact,
                ..Default::default()
            },
        );
        l.put(
            "Drawing",
            Appearance {
                left_handed: true,
                ..Default::default()
            },
        );
        l.put(
            "Study",
            Appearance {
                density: Density::Spacious,
                ..Default::default()
            },
        );
        l.put("  ", Appearance::default());
        assert_eq!(l.items.len(), 2);
        assert_eq!(l.get("Study").unwrap().density, Density::Spacious);
        l.save(dir.path()).unwrap();
        let back = Looks::load(dir.path());
        assert_eq!(back, l);
        let mut back = back;
        back.remove("Drawing");
        assert!(back.get("Drawing").is_none());
        let a = Appearance {
            corners: Corners::Pill,
            ..Default::default()
        };
        save_to(dir.path(), &a).unwrap();
        assert_eq!(load_from(dir.path()), a);
    }

    #[test]
    fn splash_presets_exist_and_differ() {
        for n in SplashLook::PRESETS {
            assert!(SplashLook::preset(n).is_some(), "{n}");
        }
        assert_ne!(SplashLook::preset("Paper"), SplashLook::preset("AMOLED"));
        assert!(SplashLook::preset("nope").is_none());
        let (h, m, t) = SplashTiming::Snappy.seconds();
        let (h2, m2, t2) = SplashTiming::Slow.seconds();
        assert!(h + m + t < h2 + m2 + t2);
    }
}
