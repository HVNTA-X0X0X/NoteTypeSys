//! `Microsoft.Windows.AI.Imaging.TextRecognizer` adapter: the reader built into Copilot+ PCs.
//!
//! It needs a neural processor, an app with package identity and the `systemAIModels` capability.
//! Everywhere else [`WindowsAiTextRecognizer::discover`] says why it is missing. Written from
//! Microsoft's metadata; reading itself has not been run yet for lack of such a computer.
use fusion_ocr_core::{ImageBuffer, OcrError, Result, SourceEngine};
use windows::Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap};

use crate::script_engine::{Script, ScriptEngine};
use crate::winai_bindings::Microsoft::Graphics::Imaging::ImageBuffer as AiImage;
use crate::winai_bindings::Microsoft::Windows::AI::AIFeatureReadyState as State;
use crate::winai_bindings::Microsoft::Windows::AI::Imaging::TextRecognizer;
use crate::winocr::{line_bitmap, position};
use crate::{CharSpan, RecognitionOutput};

/// Why the recognizer cannot be used.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Missing {
    /// The Windows App SDK is not part of this app, or the app has no package identity.
    NotInstalled,
    /// Windows would have to download the model first, which is for the user to decide.
    NotDownloaded,
    Hardware,
    DisabledByUser,
    /// The app does not declare `systemAIModels`.
    Capability,
    WindowsTooOld,
}

fn state_error(state: State) -> Option<Missing> {
    match state {
        State::Ready => None,
        State::NotReady => Some(Missing::NotDownloaded),
        State::DisabledByUser => Some(Missing::DisabledByUser),
        State::CapabilityMissing => Some(Missing::Capability),
        State::OSUpdateNeeded => Some(Missing::WindowsTooOld),
        _ => Some(Missing::Hardware),
    }
}

pub struct WindowsAiTextRecognizer {
    recognizer: TextRecognizer,
}

impl WindowsAiTextRecognizer {
    /// Open the recognizer if this computer has it ready. Nothing is downloaded.
    pub fn discover() -> std::result::Result<Self, Missing> {
        let state = TextRecognizer::GetReadyState().map_err(|_| Missing::NotInstalled)?;
        if let Some(missing) = state_error(state) {
            return Err(missing);
        }
        let opened = TextRecognizer::CreateAsync().and_then(|wait| wait.get());
        opened
            .map(|recognizer| Self { recognizer })
            .map_err(|_| Missing::NotInstalled)
    }

    fn recognize(&self, crop: &ImageBuffer) -> windows::core::Result<RecognitionOutput> {
        let bitmap = SoftwareBitmap::Convert(&line_bitmap(crop)?, BitmapPixelFormat::Bgra8)?;
        let found = self
            .recognizer
            .RecognizeTextFromImage(&AiImage::CreateForSoftwareBitmap(&bitmap)?)?;
        let mut chars: Vec<CharSpan> = Vec::new();
        for line in found.Lines()?.iter().flatten() {
            for word in line.Words()?.iter().flatten() {
                let b = word.BoundingBox()?;
                if !chars.is_empty() {
                    chars.push(CharSpan {
                        text: " ".into(),
                        confidence: 1.0,
                        u0: 0.0,
                        u1: 0.0,
                    });
                }
                chars.push(CharSpan {
                    text: word.Text()?.to_string(),
                    confidence: word.MatchConfidence()?.clamp(0.0, 1.0),
                    u0: position(b.TopLeft.X, crop),
                    u1: position(b.TopRight.X, crop),
                });
            }
        }
        let words = chars.iter().filter(|c| c.text != " ");
        let letters = |c: &CharSpan| c.text.chars().count() as f32;
        let (sum, all) = words.fold((0.0, 0.0), |(s, n), c| {
            (s + c.confidence * letters(c), n + letters(c))
        });
        Ok(RecognitionOutput {
            text: chars.iter().map(|c| c.text.as_str()).collect(),
            confidence: if all > 0.0 { sum / all } else { 0.0 },
            latex: None,
            chars,
        })
    }
}

impl ScriptEngine for WindowsAiTextRecognizer {
    fn source(&self) -> SourceEngine {
        SourceEngine::WindowsAiTextRecognizer
    }

    /// Microsoft does not list the languages, and asking for one is not possible. A reading in the
    /// wrong script is turned down later for not fitting the line.
    fn supports(&self, _script: Script) -> bool {
        true
    }

    fn recognize_lines(
        &self,
        crops: &[&ImageBuffer],
        _script: Script,
    ) -> Result<Vec<RecognitionOutput>> {
        let read = |c: &&ImageBuffer| self.recognize(c);
        crops
            .iter()
            .map(read)
            .collect::<windows::core::Result<_>>()
            .map_err(|e| OcrError::InvalidOperation(format!("Windows AI text recognition: {e}")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_reason_for_absence_is_told_apart() {
        assert_eq!(state_error(State::Ready), None);
        assert_eq!(state_error(State::NotReady), Some(Missing::NotDownloaded));
        assert_eq!(
            state_error(State::CapabilityMissing),
            Some(Missing::Capability)
        );
        assert_eq!(
            state_error(State::NotCompatibleWithSystemHardware),
            Some(Missing::Hardware)
        );
        // States added by later versions count as unusable.
        assert_eq!(state_error(State(99)), Some(Missing::Hardware));
    }

    /// A test program has no package identity, so this holds on every computer.
    #[test]
    fn absence_is_reported_without_failing() {
        assert!(WindowsAiTextRecognizer::discover().is_err());
    }
}
