//! The recogniser that comes with Windows, for those who do not want to download a model.

use std::os::windows::process::CommandExt;
use std::path::Path;

use super::vad::WHISPER_SAMPLE_RATE;
use super::{Heard, SttBackend, SttCancelToken, SttConfig, SttError};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub struct WindowsSpeech;

/// Writes 16 kHz mono sound as a 16-bit WAV file.
fn write_wav(path: &Path, pcm: &[f32]) -> Result<(), hound::Error> {
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: WHISPER_SAMPLE_RATE,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut w = hound::WavWriter::create(path, spec)?;
    for s in pcm {
        w.write_sample((s.clamp(-1.0, 1.0) * f32::from(i16::MAX)).round() as i16)?;
    }
    w.finalize()
}

fn script(wav: &str, language: &str) -> String {
    let wav = wav.replace('\'', "''");
    // Only letters reach the script.
    let language: String = language.chars().filter(char::is_ascii_alphabetic).collect();
    format!(
        "$ErrorActionPreference = 'Stop'; \
         [Console]::OutputEncoding = [Text.Encoding]::UTF8; \
         Add-Type -AssemblyName System.Speech; \
         $all = [System.Speech.Recognition.SpeechRecognitionEngine]::InstalledRecognizers(); \
         if ($all.Count -eq 0) {{ [Console]::Error.Write('Windows has no speech recogniser installed'); exit 1 }}; \
         $r = $all | Where-Object {{ $_.Culture.TwoLetterISOLanguageName -eq '{language}' }} | Select-Object -First 1; \
         if (-not $r) {{ $r = $all[0] }}; \
         $e = New-Object System.Speech.Recognition.SpeechRecognitionEngine($r); \
         $e.LoadGrammar((New-Object System.Speech.Recognition.DictationGrammar)); \
         $e.SetInputToWaveFile('{wav}'); \
         $out = @(); \
         while ($true) {{ $x = $e.Recognize(); if ($null -eq $x) {{ break }}; if ($x.Text) {{ $out += $x.Text }} }}; \
         $e.Dispose(); \
         Write-Output ($out -join ' ')"
    )
}

impl SttBackend for WindowsSpeech {
    fn name(&self) -> &str {
        "Windows"
    }

    /// Starting it takes too long to follow along while someone is speaking.
    fn live(&self) -> bool {
        false
    }

    fn transcribe(
        &self,
        pcm: &[f32],
        cfg: &SttConfig,
        cancel: &SttCancelToken,
    ) -> Result<Heard, SttError> {
        if pcm.len() < WHISPER_SAMPLE_RATE as usize / 4 {
            return Ok(Heard::default());
        }
        let failed = |e: &dyn std::fmt::Display| SttError::Backend(e.to_string());
        let dir = tempfile::tempdir().map_err(|e| failed(&e))?;
        let wav = dir.path().join("speech.wav");
        write_wav(&wav, pcm).map_err(|e| failed(&e))?;
        let out = std::process::Command::new(crate::guard::powershell())
            .args(["-NoProfile", "-NonInteractive", "-Command"])
            .arg(script(&wav.to_string_lossy(), &cfg.language))
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .map_err(|e| failed(&e))?;
        if cancel.is_cancelled() {
            return Err(SttError::Cancelled);
        }
        if !out.status.success() {
            let said = String::from_utf8_lossy(&out.stderr);
            let said = said.lines().next().unwrap_or("").trim();
            return Err(SttError::Backend(if said.is_empty() {
                "Windows could not recognise speech".into()
            } else {
                said.to_owned()
            }));
        }
        Ok(Heard {
            text: String::from_utf8_lossy(&out.stdout).trim().to_owned(),
            ..Heard::default()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_wav_and_the_script_are_sound() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.wav");
        write_wav(&path, &[0.0, 0.5, -2.0]).unwrap();
        let mut r = hound::WavReader::open(&path).unwrap();
        assert_eq!(r.spec().sample_rate, 16_000);
        let s: Vec<i16> = r.samples().map(Result::unwrap).collect();
        assert_eq!(s, [0, 16384, -32767]);
        let s = script("C:\\it's.wav", "de'; Remove-Item");
        assert!(s.contains("'C:\\it''s.wav'") && s.contains("-eq 'deRemoveItem'"));
    }
}
