//! The files of TinyASR, each pinned by size and SHA-256. Written by hand from a script: all of
//! one commit of <https://github.com/dkaraush/tinyasr> (Apache-2.0, the models included), the
//! one whose source is in `vendor/tinyasr`.

use super::models::ModelFile;

const LID: ModelFile = ModelFile {
    name: "tinylid.bin.gz",
    url: "https://raw.githubusercontent.com/dkaraush/tinyasr/c2e03f26442ab2e4b9e14c3919a85eede2f86d84/models/tinylid.bin.gz",
    bytes: 3878012,
    sha256: "3c5a84e8ef21c8245f07a9fe1f3ea2c0bf1366b2a2db7ecc26668d491ecf8e79",
};

const VAD: ModelFile = ModelFile {
    name: "silero_vad.onnx.gz",
    url: "https://raw.githubusercontent.com/dkaraush/tinyasr/c2e03f26442ab2e4b9e14c3919a85eede2f86d84/models/silero_vad.onnx.gz",
    bytes: 1936861,
    sha256: "4f4fd094f7d05a852d037c5c190c91fd2c0b87047f4f788da63ad7322e7fbc13",
};

const PACK_EN_ES_IT_PT: ModelFile = ModelFile {
    name: "en-es-it-pt.tzf.gz",
    url: "https://raw.githubusercontent.com/dkaraush/tinyasr/c2e03f26442ab2e4b9e14c3919a85eede2f86d84/models/en-es-it-pt.tzf.gz",
    bytes: 32201841,
    sha256: "7f2dcfcf16abd076769291aff538afa48ae08697c1ec69b90c7b9896f28b2e20",
};

const PACK_FR_DE: ModelFile = ModelFile {
    name: "fr-de.tzf.gz",
    url: "https://raw.githubusercontent.com/dkaraush/tinyasr/c2e03f26442ab2e4b9e14c3919a85eede2f86d84/models/fr-de.tzf.gz",
    bytes: 32274593,
    sha256: "bad824503ae2250abab9004e36e863746e540209e01200a2294314e185a6b226",
};

const PACK_NL_SV_NO_DA_IS_AF: ModelFile = ModelFile {
    name: "nl-sv-no-da-is-af.tzf.gz",
    url: "https://raw.githubusercontent.com/dkaraush/tinyasr/c2e03f26442ab2e4b9e14c3919a85eede2f86d84/models/nl-sv-no-da-is-af.tzf.gz",
    bytes: 38278216,
    sha256: "f3953e13b986071c11fc333ae6d9ca973fc0a67e9364fb5203e4ac7082e8d234",
};

const PACK_PL_CS_SK: ModelFile = ModelFile {
    name: "pl-cs-sk.tzf.gz",
    url: "https://raw.githubusercontent.com/dkaraush/tinyasr/c2e03f26442ab2e4b9e14c3919a85eede2f86d84/models/pl-cs-sk.tzf.gz",
    bytes: 31813790,
    sha256: "571550b959e5214de3d8426db75cf108eda63bb532795200c32f0838fbb91849",
};

const PACK_ZH: ModelFile = ModelFile {
    name: "zh.tzf.gz",
    url: "https://raw.githubusercontent.com/dkaraush/tinyasr/c2e03f26442ab2e4b9e14c3919a85eede2f86d84/models/zh.tzf.gz",
    bytes: 37248441,
    sha256: "5c381dab6ed388ac485c957835e3fe0d67edaebf00c98163b0666dabab478eea",
};

const PACK_JA: ModelFile = ModelFile {
    name: "ja.tzf.gz",
    url: "https://raw.githubusercontent.com/dkaraush/tinyasr/c2e03f26442ab2e4b9e14c3919a85eede2f86d84/models/ja.tzf.gz",
    bytes: 38764152,
    sha256: "a45ae9ceefd835f445129186d305162ee40a2c7603b2c8bd762e4a51cbb303d7",
};

const PACK_AR: ModelFile = ModelFile {
    name: "ar.tzf.gz",
    url: "https://raw.githubusercontent.com/dkaraush/tinyasr/c2e03f26442ab2e4b9e14c3919a85eede2f86d84/models/ar.tzf.gz",
    bytes: 31288207,
    sha256: "5fe1ead077de58c3ad899b9ca8f25bf64797872ca8f8a380d41a8ed927e8cbb4",
};

const PACK_BG_SR_HR_BS_SL_MK: ModelFile = ModelFile {
    name: "bg-sr-hr-bs-sl-mk.tzf.gz",
    url: "https://raw.githubusercontent.com/dkaraush/tinyasr/c2e03f26442ab2e4b9e14c3919a85eede2f86d84/models/bg-sr-hr-bs-sl-mk.tzf.gz",
    bytes: 36792926,
    sha256: "633afa5ce0d5f8395bf340c40d74135e8c688e9039d7a29b2f3793ceb1fe55a9",
};

const PACK_HU_FI_ET: ModelFile = ModelFile {
    name: "hu-fi-et.tzf.gz",
    url: "https://raw.githubusercontent.com/dkaraush/tinyasr/c2e03f26442ab2e4b9e14c3919a85eede2f86d84/models/hu-fi-et.tzf.gz",
    bytes: 37774766,
    sha256: "1a9748a89206e1dd0d34111d36e9c26e6ce81118da9258287601adcaaebca353",
};

const PACK_RO_SQ: ModelFile = ModelFile {
    name: "ro-sq.tzf.gz",
    url: "https://raw.githubusercontent.com/dkaraush/tinyasr/c2e03f26442ab2e4b9e14c3919a85eede2f86d84/models/ro-sq.tzf.gz",
    bytes: 36809390,
    sha256: "3ded1e7a2330cf38ebabbf1521d90f91ab6f3c32fbf01be009910fc190546d91",
};

const PACK_EL: ModelFile = ModelFile {
    name: "el.tzf.gz",
    url: "https://raw.githubusercontent.com/dkaraush/tinyasr/c2e03f26442ab2e4b9e14c3919a85eede2f86d84/models/el.tzf.gz",
    bytes: 35845004,
    sha256: "d3f8672c1908d2bcc34c92ee33b32ea89deea0c0e94559b923d5b4a7f3cc2361",
};

const PACK_TR_AZ: ModelFile = ModelFile {
    name: "tr-az.tzf.gz",
    url: "https://raw.githubusercontent.com/dkaraush/tinyasr/c2e03f26442ab2e4b9e14c3919a85eede2f86d84/models/tr-az.tzf.gz",
    bytes: 31313514,
    sha256: "84120b4649fa4d0d44888ef149d03cac9e4cdfd895d3dd17739f07cc63c85f67",
};

const PACK_EN_RU_UK: ModelFile = ModelFile {
    name: "en-ru-uk.tzf.gz",
    url: "https://raw.githubusercontent.com/dkaraush/tinyasr/c2e03f26442ab2e4b9e14c3919a85eede2f86d84/models/en-ru-uk.tzf.gz",
    bytes: 33400935,
    sha256: "5215d4e6c90b9c119f1267862d83833ba5b6ea9c28c5df4ebefe4265e26f2f53",
};

/// The pack that knows `lang`, with everything that goes with it. The pack comes last.
pub(super) fn files(lang: &str) -> &'static [ModelFile] {
    static EN_ES_IT_PT: [ModelFile; 3] = [LID, VAD, PACK_EN_ES_IT_PT];
    static FR_DE: [ModelFile; 3] = [LID, VAD, PACK_FR_DE];
    static NL_SV_NO_DA_IS_AF: [ModelFile; 3] = [LID, VAD, PACK_NL_SV_NO_DA_IS_AF];
    static PL_CS_SK: [ModelFile; 3] = [LID, VAD, PACK_PL_CS_SK];
    static ZH: [ModelFile; 3] = [LID, VAD, PACK_ZH];
    static JA: [ModelFile; 3] = [LID, VAD, PACK_JA];
    static AR: [ModelFile; 3] = [LID, VAD, PACK_AR];
    static BG_SR_HR_BS_SL_MK: [ModelFile; 3] = [LID, VAD, PACK_BG_SR_HR_BS_SL_MK];
    static HU_FI_ET: [ModelFile; 3] = [LID, VAD, PACK_HU_FI_ET];
    static RO_SQ: [ModelFile; 3] = [LID, VAD, PACK_RO_SQ];
    static EL: [ModelFile; 3] = [LID, VAD, PACK_EL];
    static TR_AZ: [ModelFile; 3] = [LID, VAD, PACK_TR_AZ];
    static EN_RU_UK: [ModelFile; 3] = [LID, VAD, PACK_EN_RU_UK];
    match lang {
        "fr" | "de" => &FR_DE,
        "nl" | "sv" | "no" | "da" | "af" => &NL_SV_NO_DA_IS_AF,
        "pl" | "cs" | "sk" => &PL_CS_SK,
        "zh" => &ZH,
        "ja" => &JA,
        "ar" => &AR,
        "bg" | "sl" | "hr" => &BG_SR_HR_BS_SL_MK,
        "hu" | "fi" => &HU_FI_ET,
        "ro" => &RO_SQ,
        "el" => &EL,
        "tr" => &TR_AZ,
        "uk" | "ru" => &EN_RU_UK,
        _ => &EN_ES_IT_PT,
    }
}
