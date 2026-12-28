//! The models FusionCore reads with: where they are, and how they get there.
//!
//! Every file is pinned to one version and checked against its SHA-256.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Models that are downloaded together.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Pack {
    /// PP-OCRv6 Small: finds lines, reads Latin, Chinese and Japanese. Everything else builds on it.
    Print,
    /// PP-OCRv5: nine packs for other scripts.
    Scripts,
    /// TrOCR small: English handwriting.
    Handwriting,
    /// TexTeller 3: printed and handwritten formulas.
    Formulas,
    /// UVDoc: flattens curved and creased pages in photos.
    Photos,
}

struct File {
    /// Below `https://huggingface.co/`.
    from: &'static str,
    /// Below the models folder.
    to: &'static str,
    bytes: u64,
    sha256: &'static str,
}

const fn file(from: &'static str, to: &'static str, bytes: u64, sha256: &'static str) -> File {
    File {
        from,
        to,
        bytes,
        sha256,
    }
}

impl Pack {
    pub const ALL: [Self; 5] = [
        Self::Print,
        Self::Scripts,
        Self::Handwriting,
        Self::Formulas,
        Self::Photos,
    ];

    #[rustfmt::skip]
    fn files(self) -> &'static [File] {
        match self {
            Self::Print => const { &[
                file("PaddlePaddle/PP-OCRv6_small_det_onnx/resolve/28fe5895c24fd108c19eb3e8479f4ab385fbfc62/inference.onnx", "ppocrv6_det.onnx", 9880512, "d73e0058b7a8086bbd57f3d10b8bcd4ff95363f67e06e2762b5e814fe9c9410e"),
                file("PaddlePaddle/PP-OCRv6_small_rec_onnx/resolve/b8f84f0b80c529de40b4fbb3544b84fa7233a513/inference.onnx", "ppocrv6_rec.onnx", 21159378, "5435fd747c9e0efe15a96d0b378d5bd157e9492ed8fd80edf08f30d02fa24634"),
                file("PaddlePaddle/PP-OCRv6_small_rec_onnx/resolve/b8f84f0b80c529de40b4fbb3544b84fa7233a513/inference.yml", "ppocrv6_dict.txt", 150579, "ab078671bb49f06228eadccd34f1bb501e157f7a047095ffb943ba81512c77d1"),
            ] },
            Self::Scripts => const { &[
                file("PaddlePaddle/korean_PP-OCRv5_mobile_rec_onnx/resolve/5c6f574b8e2230adf4287b33e736d71b9fabd28e/inference.onnx", "languages/1_korean/rec.onnx", 13418787, "92f0b7785e64fc9090106a241cf4c1eb97472824558272751b88a2a4476d3a08"),
                file("PaddlePaddle/korean_PP-OCRv5_mobile_rec_onnx/resolve/5c6f574b8e2230adf4287b33e736d71b9fabd28e/inference.yml", "languages/1_korean/dict.txt", 96039, "f757fa1c40e99edcf27e9cce879b93eb2a51fa46f5ef39095689b8c37dd75998"),
                file("PaddlePaddle/eslav_PP-OCRv5_mobile_rec_onnx/resolve/9a32171fc5718746875e1a261818884517975013/inference.onnx", "languages/2_eslav/rec.onnx", 7887627, "b3018ef2b09a0250b6e0c8e871c927098363e5fd4df890cc68e8358eb0aaf1bd"),
                file("PaddlePaddle/eslav_PP-OCRv5_mobile_rec_onnx/resolve/9a32171fc5718746875e1a261818884517975013/inference.yml", "languages/2_eslav/dict.txt", 4538, "025039bac23eb4a308efcefa4d58eab3af440767815c6ba6938468bf6353ee5a"),
                file("PaddlePaddle/cyrillic_PP-OCRv5_mobile_rec_onnx/resolve/2cef88145434beb8afa9dd82d77d799eb1ad7b29/inference.onnx", "languages/3_cyrillic/rec.onnx", 8048799, "5371ee1ddaa7983cc62d0818d99e982b6804638c85e4f960d59a574094e172e5"),
                file("PaddlePaddle/cyrillic_PP-OCRv5_mobile_rec_onnx/resolve/2cef88145434beb8afa9dd82d77d799eb1ad7b29/inference.yml", "languages/3_cyrillic/dict.txt", 6991, "5c76cc91fa98410178a09f498db10050d0ec1634a660053d3005ab7be581f501"),
                file("PaddlePaddle/arabic_PP-OCRv5_mobile_rec_onnx/resolve/14aaedcd75825982689ecf5cd64ab33ee083215a/inference.onnx", "languages/4_arabic/rec.onnx", 7998947, "799113ebf267fbe742deb99eb36e8d42c9ddc5291ceacf92add41b4d52a59110"),
                file("PaddlePaddle/arabic_PP-OCRv5_mobile_rec_onnx/resolve/14aaedcd75825982689ecf5cd64ab33ee083215a/inference.yml", "languages/4_arabic/dict.txt", 6165, "21368419e6c016c31db55d316d59e11c128e1913e6e6fe10287084710043d3a6"),
                file("PaddlePaddle/devanagari_PP-OCRv5_mobile_rec_onnx/resolve/251aec19e36739540d35e2cc943f6aa7503b98e5/inference.onnx", "languages/5_devanagari/rec.onnx", 7912311, "cb789212ce96c69d3e74728ae4309d179281d68cb3945d0616b67cafab41c986"),
                file("PaddlePaddle/devanagari_PP-OCRv5_mobile_rec_onnx/resolve/251aec19e36739540d35e2cc943f6aa7503b98e5/inference.yml", "languages/5_devanagari/dict.txt", 5027, "9bd172dd26440c8ce94d1cde5d5baea6aefdc7cf3c5c8492e0beedef656d4e54"),
                file("PaddlePaddle/el_PP-OCRv5_mobile_rec_onnx/resolve/8152b89d2ee0e1d4c92decab75fe75e5e3d836b6/inference.onnx", "languages/6_el/rec.onnx", 7808735, "2acf17fcaea2bc81b878e311e6263b8885f48bb03796f75f9f30ed3242bbaa6d"),
                file("PaddlePaddle/el_PP-OCRv5_mobile_rec_onnx/resolve/8152b89d2ee0e1d4c92decab75fe75e5e3d836b6/inference.yml", "languages/6_el/dict.txt", 3317, "17d85b2fe2d2f24cd4ab07bcbc33e0c126859b956ced36e281dc65e2d0c1f0bf"),
                file("PaddlePaddle/th_PP-OCRv5_mobile_rec_onnx/resolve/1d4adbbafb1034a2fd6618498575b81ea7b69f69/inference.onnx", "languages/7_th/rec.onnx", 7891015, "27618be66018f8598ac0a526a593f9f1cebf794e7eded93428e8fb016e537f5f"),
                file("PaddlePaddle/th_PP-OCRv5_mobile_rec_onnx/resolve/1d4adbbafb1034a2fd6618498575b81ea7b69f69/inference.yml", "languages/7_th/dict.txt", 4667, "f6ba7fefc38ca1ff398ddafa75d67d16e0b3757c4e6c833adffee98a981766c9"),
                file("PaddlePaddle/ta_PP-OCRv5_mobile_rec_onnx/resolve/0db89798af0d5218fad9ea7ace0557526e9077f1/inference.onnx", "languages/8_ta/rec.onnx", 7885691, "c6d2b682d2a0ea4cb1fccdba295976f93fd439964d16cdc666cadef531accbee"),
                file("PaddlePaddle/ta_PP-OCRv5_mobile_rec_onnx/resolve/0db89798af0d5218fad9ea7ace0557526e9077f1/inference.yml", "languages/8_ta/dict.txt", 4579, "88a28f5a1bb30cabe38a0985cb5e6619fa4f0c7c78e57a08274674228c5219a6"),
                file("PaddlePaddle/te_PP-OCRv5_mobile_rec_onnx/resolve/f1197c83430241c58c64b0952b3a80366d04eeba/inference.onnx", "languages/9_te/rec.onnx", 7898759, "8238bfc46d4cffe720ed6706e3842802467343497428693ff2bfb4e6b3caa36b"),
                file("PaddlePaddle/te_PP-OCRv5_mobile_rec_onnx/resolve/f1197c83430241c58c64b0952b3a80366d04eeba/inference.yml", "languages/9_te/dict.txt", 4795, "acebbe53f1831bf28ddfed75aedf58225d7aa5d09100c1d5a9140a2a53b137ce"),
            ] },
            Self::Handwriting => const { &[
                file("Xenova/trocr-small-handwritten/resolve/02bea33ca09a70e2e2d91140a7e6e1a729606a5b/onnx/encoder_model.onnx", "handwriting/encoder_model.onnx", 87496990, "f6a2c3ac23a426c85f8557f2763bf39cce7eeacf3004563762e023050ddc1fd9"),
                file("Xenova/trocr-small-handwritten/resolve/02bea33ca09a70e2e2d91140a7e6e1a729606a5b/onnx/decoder_model_merged_quantized.onnx", "handwriting/decoder_model_merged_quantized.onnx", 40527613, "51076aa396ab5939c4668db9de901ad51765094b4c05c4c8c1f8ae2012ba1e08"),
                file("Xenova/trocr-small-handwritten/resolve/02bea33ca09a70e2e2d91140a7e6e1a729606a5b/tokenizer.json", "handwriting/tokenizer.json", 4494727, "68bcb5468c854362a615f3d2ff6a5e4091a85f4c8198993ed9a30afe0b143737"),
                file("Xenova/trocr-small-handwritten/resolve/02bea33ca09a70e2e2d91140a7e6e1a729606a5b/config.json", "handwriting/config.json", 4515, "ab388d889bdead2a554fc77ae4899caabdb279318e660b457afd29394e8ee43d"),
            ] },
            Self::Formulas => const { &[
                file("Ji-Ha/TexTeller3-ONNX-dynamic/resolve/1004f7549431b3974bcdf399cdd22e3e6d93ea78/onnx/encoder_model_int8.onnx", "texteller/encoder_model_quantized.onnx", 88254758, "f6757c000c4cda7f6286a999193446b6618735e97cf2b46b8e0d62e51cfc71a8"),
                file("Ji-Ha/TexTeller3-ONNX-dynamic/resolve/1004f7549431b3974bcdf399cdd22e3e6d93ea78/onnx/decoder_model_merged_int8.onnx", "texteller/decoder_model_merged_quantized.onnx", 229322140, "2590040b23aa50e76af8ad6c211edd34c1ed47439e31fd7b4ff935051b2efcac"),
                file("Ji-Ha/TexTeller3-ONNX-dynamic/resolve/1004f7549431b3974bcdf399cdd22e3e6d93ea78/tokenizer.json", "texteller/tokenizer.json", 1370259, "ec4ca954798a092faf6fefcfa47fb5f85d76cdf6ab170b624ae1a683d53dae14"),
            ] },
            Self::Photos => const { &[
                file("fredcallagan/uvdoc-grid-onnx/resolve/39c8284d324446cfbbba3fd0695c2b3358fefaca/UVDoc_grid.onnx", "uvdoc/UVDoc_grid.onnx", 242890, "044b406398e8accf2b8c896043f22d318221e443bb095c55d184e97f3eb003f7"),
                file("fredcallagan/uvdoc-grid-onnx/resolve/39c8284d324446cfbbba3fd0695c2b3358fefaca/UVDoc_grid.onnx.data", "uvdoc/UVDoc_grid.onnx.data", 31588352, "3a58a04944e59578200d7b0ed02ccb3ade934e9d88efa21454fbb8b53fa40f02"),
            ] },
        }
    }

    pub fn megabytes(self) -> u64 {
        self.files()
            .iter()
            .map(|f| f.bytes)
            .sum::<u64>()
            .div_ceil(1_000_000)
    }

    pub fn is_there(self, dir: &Path) -> bool {
        self.files().iter().all(|f| dir.join(f.to).is_file())
    }

    /// Fetches what is missing. Runs until it is done, so call it in the background.
    pub fn download(self, dir: &Path) -> Result<(), String> {
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .timeout_connect(Some(Duration::from_secs(20)))
            .timeout_recv_response(Some(Duration::from_secs(30)))
            .build()
            .into();
        self.files()
            .iter()
            .filter(|f| !dir.join(f.to).is_file())
            .try_for_each(|f| f.fetch(&agent, dir))
    }
}

impl File {
    fn fetch(&self, agent: &ureq::Agent, dir: &Path) -> Result<(), String> {
        let dest = dir.join(self.to);
        let part = dest.with_added_extension("part");
        let folder = dest.parent().unwrap_or(dir);
        std::fs::create_dir_all(folder).map_err(|e| format!("No room for the model: {e}"))?;
        let mut last = String::new();
        for attempt in 0..5_u32 {
            if attempt > 0 {
                std::thread::sleep(Duration::from_secs(1 << attempt));
            }
            match self.receive(agent, &part) {
                Ok(()) => {
                    let saved = if self.from.ends_with(".yml") {
                        std::fs::read_to_string(&part)
                            .and_then(|yml| std::fs::write(&dest, dictionary(&yml)))
                            .and_then(|()| std::fs::remove_file(&part))
                    } else {
                        std::fs::rename(&part, &dest)
                    };
                    return saved.map_err(|e| format!("The model could not be saved: {e}"));
                }
                Err(e) => last = e,
            }
        }
        let _ = std::fs::remove_file(&part);
        Err(format!("The model could not be downloaded: {last}"))
    }

    fn receive(&self, agent: &ureq::Agent, part: &Path) -> Result<(), String> {
        use sha2::Digest;
        let url = format!("https://huggingface.co/{}", self.from);
        let mut answer = agent.get(&url).call().map_err(|e| e.to_string())?;
        // Not one byte more than expected.
        let mut body = answer.body_mut().as_reader().take(self.bytes + 1);
        let mut out = std::fs::File::create(part).map_err(|e| e.to_string())?;
        let (mut hash, mut have, mut buffer) = (sha2::Sha256::new(), 0_u64, vec![0; 1 << 16]);
        loop {
            let n = body.read(&mut buffer).map_err(|e| e.to_string())?;
            if n == 0 {
                break;
            }
            hash.update(&buffer[..n]);
            out.write_all(&buffer[..n]).map_err(|e| e.to_string())?;
            have += n as u64;
        }
        let got: String = hash.finalize().iter().map(|b| format!("{b:02x}")).collect();
        match (have == self.bytes, got == self.sha256) {
            (true, true) => Ok(()),
            (false, _) => Err("the connection ended early".into()),
            _ => Err("the file arrived damaged".into()),
        }
    }
}

/// The characters a Paddle model knows, one a line, out of the `inference.yml` beside it.
fn dictionary(yml: &str) -> String {
    let mut out = String::new();
    for line in yml
        .lines()
        .skip_while(|l| l.trim() != "character_dict:")
        .skip(1)
    {
        let Some(entry) = line.trim_start().strip_prefix("- ") else {
            break;
        };
        out.push_str(&scalar(entry));
        out.push('\n');
    }
    out
}

/// A YAML value on one line: plain, in single or in double quotes.
fn scalar(raw: &str) -> String {
    // Only plain spaces go: some of the characters are spaces of another kind.
    let raw = raw.trim_end_matches(' ');
    let within = |q: char| raw.len() > 1 && raw.starts_with(q) && raw.ends_with(q);
    if within('\'') {
        return raw[1..raw.len() - 1].replace("''", "'");
    }
    if !within('"') {
        return raw.to_owned();
    }
    let mut out = String::new();
    let mut chars = raw[1..raw.len() - 1].chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        let code = |chars: &mut std::str::Chars, n: usize| {
            let hex: String = chars.by_ref().take(n).collect();
            u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32)
        };
        match chars.next() {
            Some('x') => out.extend(code(&mut chars, 2)),
            Some('u') => out.extend(code(&mut chars, 4)),
            Some('U') => out.extend(code(&mut chars, 8)),
            Some('t') => out.push('\t'),
            Some('_') => out.push('\u{a0}'),
            Some('N') => out.push('\u{85}'),
            Some('L') => out.push('\u{2028}'),
            Some('P') => out.push('\u{2029}'),
            Some(c) => out.push(c),
            None => {}
        }
    }
    out
}

/// The folder of the models: `NOTESYS_OCR_MODEL_DIR`, or one in the app's data.
pub fn folder() -> PathBuf {
    std::env::var_os("NOTESYS_OCR_MODEL_DIR")
        .filter(|dir| !dir.is_empty())
        .map_or_else(
            || {
                let place = Path::new("ocr").join("fusioncore");
                // Earlier versions put them among the notes, whose folder may be synchronised.
                let earlier = crate::model::archive::app_data_dir().join(&place);
                match earlier.is_dir() {
                    true => earlier,
                    false => crate::model::storage::cache_dir().join(place),
                }
            },
            PathBuf::from,
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_every_way_to_write_a_character() {
        let yml = "PostProcess:\n  name: CTC\n  character_dict:\n  - '!'\n  - ''''\n  - $\n  - \"\\u3000\"\n  - \"\\\\\"\n  - 中\nEnd: 1\n";
        assert_eq!(dictionary(yml), "!\n'\n$\n\u{3000}\n\\\n中\n");
    }

    /// Against what the engine's own Python tool makes of the same files.
    #[test]
    fn dictionaries_are_what_the_engine_expects() {
        let dir = folder();
        for file in Pack::ALL
            .iter()
            .flat_map(|p| p.files())
            .filter(|f| f.from.ends_with(".yml"))
        {
            let made = dir.join(file.to);
            if let Ok(yml) = std::fs::read_to_string(made.with_added_extension("source.yml")) {
                assert!(
                    dictionary(&yml) == std::fs::read_to_string(&made).unwrap(),
                    "{}",
                    file.to
                );
            }
        }
    }
}
