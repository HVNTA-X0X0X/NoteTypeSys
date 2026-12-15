//! Pen packet types shared by every front end (no UI dependency).

// ---- Win32 pointer flag bits (winuser.h) -------------------------------------------------------

#[cfg_attr(not(windows), allow(dead_code))]
pub const POINTER_FLAG_INRANGE: u32 = 0x0000_0002;
#[cfg_attr(not(windows), allow(dead_code))]
pub const POINTER_FLAG_INCONTACT: u32 = 0x0000_0004;
#[allow(dead_code)]
pub const POINTER_FLAG_FIRSTBUTTON: u32 = 0x0000_0010;
#[cfg_attr(not(windows), allow(dead_code))]
pub const POINTER_FLAG_SECONDBUTTON: u32 = 0x0000_0020;
#[cfg_attr(not(windows), allow(dead_code))]
pub const POINTER_FLAG_THIRDBUTTON: u32 = 0x0000_0040;
/// Windows Precision Touch / digitizer firmware confidence bit (0 => hardware-classified palm).
#[cfg_attr(not(windows), allow(dead_code))]
pub const POINTER_FLAG_CONFIDENCE: u32 = 0x0000_4000;
/// Windows pointer canceled flag (set when digitizer revokes a touch as palm/noise).
#[cfg_attr(not(windows), allow(dead_code))]
pub const POINTER_FLAG_CANCELED: u32 = 0x0000_8000;

/// User writing posture used to orient the directional palm-rejection cone behind the stylus nib.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub enum WritingHand {
    #[default]
    Right,
    Left,
    RightHook,
    LeftHook,
}

impl WritingHand {
    pub const ALL: [Self; 4] = [Self::Right, Self::Left, Self::RightHook, Self::LeftHook];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Right => "Right",
            Self::Left => "Left",
            Self::RightHook => "Right Hook",
            Self::LeftHook => "Left Hook",
        }
    }

    /// Unit vector in screen coordinates pointing from stylus nib toward the resting palm/wrist.
    pub const fn default_palm_dir(self) -> [f32; 2] {
        match self {
            Self::Right => [0.65, 0.76],
            Self::Left => [-0.65, 0.76],
            Self::RightHook => [0.78, -0.62],
            Self::LeftHook => [-0.78, -0.62],
        }
    }
}

/// Native touch contact metrics reported by the digitizer (physical mm + hardware confidence).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TouchContactInfo {
    pub width_mm: f32,
    pub height_mm: f32,
    pub confident: bool,
    pub canceled: bool,
}

impl Default for TouchContactInfo {
    fn default() -> Self {
        Self {
            width_mm: 0.0,
            height_mm: 0.0,
            confident: true,
            canceled: false,
        }
    }
}
#[cfg_attr(not(windows), allow(dead_code))]
pub const PEN_FLAG_BARREL: u32 = 0x0000_0001;
#[cfg_attr(not(windows), allow(dead_code))]
pub const PEN_FLAG_INVERTED: u32 = 0x0000_0002;
#[cfg_attr(not(windows), allow(dead_code))]
pub const PEN_FLAG_ERASER: u32 = 0x0000_0004;

#[cfg(test)]
/// AES 2.0 digitizers report 12-bit pressure.
pub const AES_PRESSURE_LEVELS: u32 = 4096;
/// Pen tilt range reported by Windows, in degrees either side of upright.
pub const MAX_TILT_DEG: f32 = 60.0;

/// What the pen is doing, decoded from the pointer flags.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PenPhysical {
    /// Within hover range of the digitizer (nib not touching).
    pub in_range: bool,
    /// Nib (or eraser end) touching the glass.
    pub in_contact: bool,
    /// `PEN_FLAG_BARREL`: the lower side button on most pens.
    pub barrel: bool,
    /// `PEN_FLAG_ERASER`: the second side button on many AES pens, or the eraser function.
    pub eraser_flag: bool,
    /// `PEN_FLAG_INVERTED`: the pen is flipped and the eraser end is toward the screen.
    pub inverted: bool,
    /// `POINTER_FLAG_SECONDBUTTON` (right-click semantics).
    pub second_button: bool,
    /// `POINTER_FLAG_THIRDBUTTON` (middle-click semantics).
    pub third_button: bool,
}

#[cfg_attr(not(windows), allow(dead_code))]
pub fn parse_pointer_flags(pointer_flags: u32, pen_flags: u32) -> PenPhysical {
    PenPhysical {
        in_range: pointer_flags & POINTER_FLAG_INRANGE != 0,
        in_contact: pointer_flags & POINTER_FLAG_INCONTACT != 0,
        barrel: pen_flags & PEN_FLAG_BARREL != 0,
        eraser_flag: pen_flags & PEN_FLAG_ERASER != 0,
        inverted: pen_flags & PEN_FLAG_INVERTED != 0,
        second_button: pointer_flags & POINTER_FLAG_SECONDBUTTON != 0,
        third_button: pointer_flags & POINTER_FLAG_THIRDBUTTON != 0,
    }
}

/// One report from the digitizer, in client-area physical pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PenPacket {
    pub pointer_id: u32,
    /// Client-area position in physical pixels, sub-pixel when the digitizer provides it.
    pub pos_px: [f32; 2],
    /// Raw pressure as the digitizer reports it (0..=`pressure_max`).
    pub pressure_raw: u32,
    /// Largest raw pressure value of this device (4095 on AES 2.0, 1024 from the Windows fallback).
    pub pressure_max: u32,
    /// Degrees from upright along x and y.
    pub tilt_deg: [f32; 2],
    /// Pen barrel rotation in degrees, 0..360.
    pub rotation_deg: f32,
    /// Hardware timestamp in milliseconds.
    pub time_ms: f64,
    pub physical: PenPhysical,
}

/// Raw pressure as 0..=1.
pub fn pressure_norm(raw: u32, max: u32) -> f32 {
    if max == 0 {
        return 0.0;
    }
    (raw.min(max) as f32 / max as f32).clamp(0.0, 1.0)
}

/// Number of distinct pressure levels a device with this maximum can report.
pub fn pressure_levels(max: u32) -> u32 {
    max.saturating_add(1)
}
