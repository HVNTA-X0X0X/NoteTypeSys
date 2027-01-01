//! Packs the rule files of each language. They are plain text in `data` and are unpacked the first
//! time a language is used.

use std::io::Write;
use std::path::Path;

fn main() {
    println!("cargo:rerun-if-changed=data");
    let out = std::env::var("OUT_DIR").unwrap();
    for lang in [
        "en", "de", "fr", "es", "it", "pt", "nl", "pl", "ru", "tr", "af", "ar", "ur", "hi", "pa",
        "ta", "te", "ja", "ko", "zh",
    ] {
        let mut all = String::new();
        for from in ["own", "languagetool"] {
            let path = format!("data/{from}/{lang}.rules");
            if Path::new(&path).exists() {
                all += &std::fs::read_to_string(&path).unwrap().replace('\r', "");
                all.push('\n');
            }
        }
        let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::best());
        z.write_all(all.as_bytes()).unwrap();
        std::fs::write(format!("{out}/{lang}.z"), z.finish().unwrap()).unwrap();

        let words_path = format!("data/words/{lang}.txt");
        let words = if Path::new(&words_path).exists() {
            std::fs::read_to_string(&words_path)
                .unwrap()
                .replace('\r', "")
        } else {
            String::new()
        };
        let mut wz = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::best());
        wz.write_all(words.as_bytes()).unwrap();
        std::fs::write(format!("{out}/{lang}.words.z"), wz.finish().unwrap()).unwrap();
    }
}
