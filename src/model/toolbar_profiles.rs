//! Named Toolbar Profiles, Multi-Preset Tool Slots, Nested Tool Groups & JSON Export/Import.

use serde::{Deserialize, Serialize};

use crate::model::ink::RgbaColor;

pub const MAX_PROFILE_JSON_BYTES: usize = 1_000_000;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ToolPresetSlot {
    pub id: String,
    pub tool_id: String,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<RgbaColor>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width_mm: Option<f32>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ToolbarProfile {
    pub version: u32,
    pub name: String,
    pub tools: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub groups: Vec<Vec<String>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub custom_presets: Vec<ToolPresetSlot>,
}

impl ToolbarProfile {
    pub fn study_default() -> Self {
        Self {
            version: 1,
            name: "Study".to_owned(),
            tools: vec![
                "pen".into(),
                "highlighter".into(),
                "eraser".into(),
                "lasso".into(),
                "shapes".into(),
                "text".into(),
                "tape".into(),
                "sticky".into(),
            ],
            groups: vec![vec!["lasso".into(), "text_select".into()]],
            custom_presets: vec![
                ToolPresetSlot {
                    id: "pen_blue".into(),
                    tool_id: "pen".into(),
                    label: "Blue Ink".into(),
                    color: Some(RgbaColor::rgb(22, 104, 214)),
                    width_mm: Some(0.55),
                },
                ToolPresetSlot {
                    id: "pen_red".into(),
                    tool_id: "pen".into(),
                    label: "Red Grading".into(),
                    color: Some(RgbaColor::rgb(218, 48, 54)),
                    width_mm: Some(0.45),
                },
            ],
        }
    }

    pub fn reading_default() -> Self {
        Self {
            version: 1,
            name: "Reading".to_owned(),
            tools: vec![
                "pan".into(),
                "highlighter".into(),
                "sticky".into(),
                "lasso".into(),
                "laser".into(),
            ],
            groups: Vec::new(),
            custom_presets: Vec::new(),
        }
    }

    pub fn drawing_default() -> Self {
        Self {
            version: 1,
            name: "Drawing".to_owned(),
            tools: vec![
                "pen".into(),
                "eraser".into(),
                "shapes".into(),
                "lasso".into(),
                "ruler".into(),
                "image".into(),
            ],
            groups: Vec::new(),
            custom_presets: Vec::new(),
        }
    }

    pub fn to_json(&self) -> Result<String, String> {
        serde_json::to_string_pretty(self).map_err(|e| format!("Serialize toolbar profile: {e}"))
    }

    pub fn from_json(raw: &str) -> Result<Self, String> {
        if raw.len() > MAX_PROFILE_JSON_BYTES {
            return Err("Toolbar profile JSON exceeds 1 MB safety limit".to_owned());
        }
        let mut p: Self =
            serde_json::from_str(raw).map_err(|e| format!("Invalid toolbar profile JSON: {e}"))?;
        p.name = p.name.trim().chars().take(60).collect();
        if p.name.is_empty() {
            p.name = "Imported".to_owned();
        }
        if p.tools.is_empty() {
            return Err("Toolbar profile must include at least one tool".to_owned());
        }
        Ok(p)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolbarProfilesStore {
    pub active_index: usize,
    pub profiles: Vec<ToolbarProfile>,
}

impl Default for ToolbarProfilesStore {
    fn default() -> Self {
        Self {
            active_index: 0,
            profiles: vec![
                ToolbarProfile::study_default(),
                ToolbarProfile::reading_default(),
                ToolbarProfile::drawing_default(),
            ],
        }
    }
}

impl ToolbarProfilesStore {
    pub fn active(&self) -> &ToolbarProfile {
        self.profiles
            .get(self.active_index)
            .or_else(|| self.profiles.first())
            .unwrap_or_else(|| {
                static FALLBACK: std::sync::OnceLock<ToolbarProfile> = std::sync::OnceLock::new();
                FALLBACK.get_or_init(ToolbarProfile::study_default)
            })
    }

    pub fn clone_active_as(&mut self, new_name: &str) -> usize {
        let mut copy = self.active().clone();
        let trimmed: String = new_name.trim().chars().take(60).collect();
        copy.name = if trimmed.is_empty() {
            format!("Profile {}", self.profiles.len() + 1)
        } else {
            trimmed
        };
        self.profiles.push(copy);
        self.active_index = self.profiles.len() - 1;
        self.active_index
    }

    pub fn delete_profile(&mut self, idx: usize) -> bool {
        if self.profiles.len() <= 1 || idx >= self.profiles.len() {
            return false;
        }
        self.profiles.remove(idx);
        self.active_index = self.active_index.min(self.profiles.len() - 1);
        true
    }
}
