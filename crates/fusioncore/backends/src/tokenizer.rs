use std::collections::HashMap;
use std::fs;
use std::path::Path;

use fusion_ocr_core::{OcrError, Result};
use serde_json::Value;

/// Lightweight tokenizer supporting HuggingFace `tokenizer.json` (`model.vocab` +
/// `added_tokens`) and flat ID-to-token vocab lists for TrOCR / TexTeller / PP-FormulaNet.
#[derive(Debug, Clone)]
pub struct VocabTokenizer {
    id_to_token: HashMap<u32, String>,
    special_ids: Vec<u32>,
    /// Tokens spell out UTF-8 bytes with GPT-2's printable stand-ins (RoBERTa vocabularies).
    byte_level: bool,
}

/// Byte that a character stands for in GPT-2's byte-level vocabulary.
fn gpt2_byte(c: char) -> Option<u8> {
    let direct = |b: u32| matches!(b, 0x21..=0x7E | 0xA1..=0xAC | 0xAE..=0xFF);
    let code = c as u32;
    if direct(code) {
        return Some(code as u8);
    }
    // The other 68 bytes map to U+0100 onwards in ascending order.
    let nth = code.checked_sub(0x100)? as usize;
    (0u32..256)
        .filter(|&b| !direct(b))
        .nth(nth)
        .map(|b| b as u8)
}

impl VocabTokenizer {
    pub fn from_pairs(
        pairs: impl IntoIterator<Item = (u32, String)>,
        special_ids: Vec<u32>,
    ) -> Self {
        Self {
            id_to_token: pairs.into_iter().collect(),
            special_ids,
            byte_level: false,
        }
    }

    /// Load a HuggingFace `tokenizer.json` file.
    pub fn from_hf_json_file(path: impl AsRef<Path>) -> Result<Self> {
        let raw = fs::read_to_string(path)?;
        Self::from_hf_json_str(&raw)
    }

    /// Parse HuggingFace `tokenizer.json` content.
    pub fn from_hf_json_str(raw: &str) -> Result<Self> {
        let v: Value = serde_json::from_str(raw)
            .map_err(|e| OcrError::ResourceCorrupted(format!("invalid tokenizer.json: {e}")))?;
        let mut id_to_token = HashMap::new();
        let mut special_ids = Vec::new();

        if let Some(vocab) = v.pointer("/model/vocab") {
            match vocab {
                Value::Object(map) => {
                    for (tok, id_val) in map {
                        if let Some(id) = id_val.as_u64() {
                            let id_u32 = id as u32;
                            if is_special_token(tok) {
                                special_ids.push(id_u32);
                            }
                            id_to_token.insert(id_u32, tok.clone());
                        }
                    }
                }
                Value::Array(arr) => {
                    for (idx, item) in arr.iter().enumerate() {
                        let tok_opt = item
                            .as_array()
                            .and_then(|p| p.first())
                            .and_then(|x| x.as_str())
                            .or_else(|| item.get("content").and_then(|x| x.as_str()));
                        if let Some(tok) = tok_opt {
                            let id_u32 = idx as u32;
                            if is_special_token(tok) {
                                special_ids.push(id_u32);
                            }
                            id_to_token.insert(id_u32, tok.to_string());
                        }
                    }
                }
                _ => {}
            }
        }

        if let Some(added) = v.get("added_tokens").and_then(|x| x.as_array()) {
            for item in added {
                if let (Some(id), Some(content)) = (
                    item.get("id").and_then(|x| x.as_u64()),
                    item.get("content").and_then(|x| x.as_str()),
                ) {
                    let id_u32 = id as u32;
                    let is_special = item
                        .get("special")
                        .and_then(|x| x.as_bool())
                        .unwrap_or_else(|| is_special_token(content));
                    if is_special && !special_ids.contains(&id_u32) {
                        special_ids.push(id_u32);
                    }
                    id_to_token.insert(id_u32, content.to_string());
                }
            }
        }

        let is_byte_level = |part: &str| {
            v.pointer(part).is_some_and(|d| {
                d["type"] == "ByteLevel"
                    || d["decoders"]
                        .as_array()
                        .is_some_and(|a| a.iter().any(|x| x["type"] == "ByteLevel"))
            })
        };
        Ok(Self {
            id_to_token,
            special_ids,
            byte_level: is_byte_level("/decoder"),
        })
    }

    /// Decode token IDs into clean Unicode text, skipping special tokens and
    /// normalizing GPT-2 BPE `Ġ` and SentencePiece `▁` leading-space markers.
    pub fn decode(&self, ids: &[u32]) -> String {
        let mut out = String::new();
        let mut bytes = Vec::new();
        for &id in ids {
            if self.special_ids.contains(&id) {
                continue;
            }
            if let Some(tok) = self.id_to_token.get(&id) {
                if is_special_token(tok) {
                    continue;
                }
                if self.byte_level {
                    // A character can be split over several tokens, so join bytes first.
                    bytes.extend(tok.chars().filter_map(gpt2_byte));
                    continue;
                }
                let cleaned = tok.replace(['Ġ', '▁'], " ");
                out.push_str(&cleaned);
            }
        }
        if self.byte_level {
            out = String::from_utf8_lossy(&bytes).into_owned();
        }
        out.trim().to_string()
    }

    pub fn len(&self) -> usize {
        self.id_to_token.len()
    }

    pub fn is_empty(&self) -> bool {
        self.id_to_token.is_empty()
    }
}

fn is_special_token(tok: &str) -> bool {
    matches!(
        tok,
        "<s>" | "</s>" | "<pad>" | "<bos>" | "<eos>" | "<unk>" | "[CLS]" | "[SEP]" | "[PAD]"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn byte_level_tokens_join_into_utf8() {
        // "é" is C3 A9, split over two tokens; the space is written as U+0120.
        let json =
            r#"{"model":{"vocab":{"caf":0,"Ã":1,"©":2,"Ġau":3}},"decoder":{"type":"ByteLevel"}}"#;
        let tok = VocabTokenizer::from_hf_json_str(json).unwrap();
        assert_eq!(tok.decode(&[0, 1, 2, 3]), "café au");
    }

    #[test]
    fn decodes_hf_tokenizer_json_and_strips_specials() {
        let json = r#"{
            "model": {
                "vocab": {
                    "<s>": 0,
                    "</s>": 1,
                    "Hello": 2,
                    "Ġworld": 3,
                    "▁!": 4
                }
            },
            "added_tokens": [
                { "id": 5, "content": "<pad>", "special": true }
            ]
        }"#;
        let tok = VocabTokenizer::from_hf_json_str(json).unwrap();
        assert_eq!(tok.decode(&[0, 2, 3, 4, 5, 1]), "Hello world !");
    }
}
