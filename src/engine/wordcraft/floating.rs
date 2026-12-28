//! Text boxes and shapes that lie anywhere on a page. Each is a block of the document, so it
//! moves to another page with the text around it; its place is measured from the paper's corner.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum FloatShape {
    #[default]
    TextBox,
    Rectangle,
    Rounded,
    Ellipse,
    Arrow,
    Line,
}

impl FloatShape {
    pub const ALL: [Self; 6] = [
        Self::TextBox,
        Self::Rectangle,
        Self::Rounded,
        Self::Ellipse,
        Self::Arrow,
        Self::Line,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::TextBox => "Text box",
            Self::Rectangle => "Rectangle",
            Self::Rounded => "Rounded rectangle",
            Self::Ellipse => "Ellipse",
            Self::Arrow => "Arrow",
            Self::Line => "Line",
        }
    }

    /// The name Word has for the outline.
    pub const fn preset(self) -> &'static str {
        match self {
            Self::TextBox | Self::Rectangle => "rect",
            Self::Rounded => "roundRect",
            Self::Ellipse => "ellipse",
            Self::Arrow => "straightConnector1",
            Self::Line => "line",
        }
    }

    pub const fn holds_text(self) -> bool {
        !matches!(self, Self::Arrow | Self::Line)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Floating {
    pub id: u32,
    pub shape: FloatShape,
    pub x_mm: f32,
    pub y_mm: f32,
    pub w_mm: f32,
    pub h_mm: f32,
    pub text: String,
    /// 0 = none, else 0xFF000000 | rgb.
    pub fill: u32,
    pub line: u32,
    /// Behind the words of the page and not in front of them.
    pub behind: bool,
}

impl Default for Floating {
    fn default() -> Self {
        Self::new(0, FloatShape::TextBox)
    }
}

impl Floating {
    pub fn new(id: u32, shape: FloatShape) -> Self {
        let text_box = shape == FloatShape::TextBox;
        Self {
            id,
            shape,
            x_mm: 60.0,
            y_mm: 60.0,
            w_mm: if text_box { 70.0 } else { 45.0 },
            h_mm: match shape {
                FloatShape::TextBox => 25.0,
                FloatShape::Arrow | FloatShape::Line => 0.0,
                _ => 30.0,
            },
            text: String::new(),
            fill: if text_box { 0xFFFF_FFFF } else { 0 },
            line: 0xFF33_3333,
            behind: false,
        }
    }
}
