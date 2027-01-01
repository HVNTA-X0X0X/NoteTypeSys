#!/usr/bin/env python3
"""Download and build compact, pure-script multilingual wordlists for notesys-grammar.

Sources (license-safe only):
- hermitdave/FrequencyWords (MIT): https://github.com/hermitdave/FrequencyWords
- languagetool-org/languagetool (LGPL-2.1-or-later) common_words.txt

Output format in crates/notesys-grammar/data/words/<lang>.txt:
- One lowercase word per line, ordered by descending frequency (most common first).
- A line containing "---" separates high-frequency suggestion candidates (above)
  from extended known-only vocabulary (below).
"""

import os
import re
import sys
import urllib.error
import urllib.request
from pathlib import Path

SCRATCH_SRC = Path(
    "/home/antigravity/.gemini/jetski/brain/v1/default/jetski_remote_agents_3p_devbox"
    "/22964570-1d4e-4ec0-bdc6-a6dd63f85bb3/scratch/wordlists_src"
)
OUT_DIR = Path("crates/notesys-grammar/data/words")

# FrequencyWords repo names (2018 corpus).
FREQ_LANGS = {
    "en": "en/en_50k.txt",
    "de": "de/de_50k.txt",
    "fr": "fr/fr_50k.txt",
    "es": "es/es_50k.txt",
    "it": "it/it_50k.txt",
    "pt": "pt/pt_50k.txt",
    "nl": "nl/nl_50k.txt",
    "pl": "pl/pl_50k.txt",
    "ru": "ru/ru_50k.txt",
    "tr": "tr/tr_50k.txt",
    "af": "af/af_50k.txt",
    "ar": "ar/ar_50k.txt",
    "ur": "ur/ur_full.txt",
    "hi": "hi/hi_full.txt",
    "ta": "ta/ta_full.txt",
    "te": "te/te_full.txt",
    "ko": "ko/ko_50k.txt",
}

LT_COMMON_LANGS = ["en", "de", "fr", "es", "it", "pt", "nl", "pl", "ru", "ar", "ta"]

MAX_CANDIDATES = {
    "en": 15000,
    "de": 16000,
    "fr": 16000,
    "es": 16000,
    "it": 16000,
    "pt": 16000,
    "nl": 16000,
    "pl": 16000,
    "ru": 16000,
    "tr": 15000,
    "af": 12000,
    "ar": 15000,
    "ur": 12000,
    "hi": 12000,
    "ta": 12000,
    "te": 12000,
    "ko": 14000,
}

MAX_KNOWN = {
    "en": 45000,
    "de": 48000,
    "fr": 48000,
    "es": 48000,
    "it": 48000,
    "pt": 48000,
    "nl": 48000,
    "pl": 48000,
    "ru": 48000,
    "tr": 42000,
    "af": 35000,
    "ar": 42000,
    "ur": 35000,
    "hi": 35000,
    "ta": 35000,
    "te": 35000,
    "ko": 35000,
}

# Script validators (strict pure-script lowercase).
SCRIPT_RE = {
    "en": re.compile(r"^[a-z]{2,28}$"),
    "de": re.compile(r"^[a-zäöüß]{2,32}$"),
    "fr": re.compile(r"^[a-zàâäæçéèêëîïôœùûüÿ]{2,30}$"),
    "es": re.compile(r"^[a-záéíóúüñ]{2,30}$"),
    "it": re.compile(r"^[a-zàèéìíîòóùú]{2,30}$"),
    "pt": re.compile(r"^[a-záàâãçéêíóôõú]{2,30}$"),
    "nl": re.compile(r"^[a-zàáâäèéêëìíîïòóôöùúûü]{2,32}$"),
    "pl": re.compile(r"^[a-ząćęłńóśźż]{2,32}$"),
    "ru": re.compile(r"^[а-яё]{2,32}$"),
    "tr": re.compile(r"^[abcçdefgğhıijklmnoöprsştuüvyz]{2,32}$"),
    "af": re.compile(r"^[a-zàáâäèéêëìíîïòóôöùúûüý]{2,32}$"),
    "ar": re.compile(r"^[\u0621-\u064a]{2,28}$"),
    "ur": re.compile(r"^[\u0621-\u06d3]{2,28}$"),
    "hi": re.compile(r"^[\u0900-\u0963\u0972-\u097f]{2,28}$"),
    "ta": re.compile(r"^[\u0b82-\u0bcd]{2,32}$"),
    "te": re.compile(r"^[\u0c01-\u0c4d\u0c60-\u0c61]{2,32}$"),
    "ko": re.compile(r"^[\uac00-\ud7a3]{2,16}$"),
}

# Curated core Gurmukhi Punjabi wordlist (no GPL data).
PA_CORE_WORDS = """
ਮੈਂ ਅਸੀਂ ਤੂੰ ਤੁਸੀਂ ਉਹ ਇਹ ਜੋ ਕੌਣ ਕੀ ਕਿੱਥੇ ਕਦੋਂ ਕਿਉਂ ਕਿਵੇਂ ਕਿੰਨਾ ਕਿੰਨੀ ਕਿੰਨੇ ਸਭ ਹਰ ਕੋਈ ਕੁਝ ਮੇਰਾ ਮੇਰੀ ਮੇਰੇ ਸਾਡਾ ਸਾਡੀ ਸਾਡੇ ਤੇਰਾ ਤੇਰੀ ਤੇਰੇ ਤੁਹਾਡਾ ਤੁਹਾਡੀ ਤੁਹਾਡੇ ਉਸਦਾ ਉਸਦੀ ਉਸਦੇ ਉਨ੍ਹਾਂ ਉਹਨਾਂ ਆਪਣਾ ਆਪਣੀ ਆਪਣੇ
ਹਾਂ ਹੈ ਹੈਂ ਹੋ ਹਨ ਸੀ ਸਾਂ ਸਨ ਨਹੀਂ ਨਾ ਜੀ ਵੀ ਤਾਂ ਹੀ ਤੇ ਅਤੇ ਜਾਂ ਪਰ ਕਿ ਜੇਕਰ ਜਦੋਂ ਤਦੋਂ ਹੁਣ ਅੱਜ ਕੱਲ੍ਹ ਪਰਸੋਂ ਸਵੇਰੇ ਸ਼ਾਮ ਰਾਤ ਦਿਨ ਹਫ਼ਤਾ ਮਹੀਨਾ ਸਾਲ ਸਮਾਂ ਵੇਲਾ
ਵਿੱਚ ਵਿਚ ਤੋਂ ਨਾਲ ਲਈ ਕੋਲ ਉੱਤੇ ਹੇਠਾਂ ਅੰਦਰ ਬਾਹਰ ਅੱਗੇ ਪਿੱਛੇ ਨੇੜੇ ਦੂਰ ਵੱਲ ਤੱਕ ਬਿਨਾਂ ਦਾ ਦੀ ਦੇ ਨੂੰ ਨੇ
ਘਰ ਸਕੂਲ ਕਾਲਜ ਕਿਤਾਬ ਕਾਗਜ਼ ਕਲਮ ਮੇਜ਼ ਕੁਰਸੀ ਕਮਰਾ ਦਰਵਾਜ਼ਾ ਖਿੜਕੀ ਸ਼ਹਿਰ ਪਿੰਡ ਦੇਸ਼ ਸੜਕ ਬਾਜ਼ਾਰ ਦੁਕਾਨ ਦਫ਼ਤਰ ਹਸਪਤਾਲ ਸਟੇਸ਼ਨ ਬਾਗ਼ ਪਾਣੀ ਰੋਟੀ ਚਾਹ ਦੁੱਧ ਫ਼ਲ ਸਬਜ਼ੀ ਕੱਪੜੇ ਪੈਸੇ ਕੰਮ ਗੱਲ ਚੀਜ਼ ਨਾਮ ਪਤਾ ਹੱਥ ਪੈਰ ਅੱਖ ਸਿਰ ਦਿਲ ਮਨ ਪਰਿਵਾਰ ਦੋਸਤ ਮਿੱਤਰ ਬੱਚਾ ਬੱਚੇ ਬੱਚੀ ਮੁੰਡਾ ਕੁੜੀ ਆਦਮੀ ਔਰਤ ਮਾਤਾ ਪਿਤਾ ਭਰਾ ਭੈਣ ਅਧਿਆਪਕ ਵਿਦਿਆਰਥੀ
ਚੰਗਾ ਚੰਗੀ ਚੰਗੇ ਮਾੜਾ ਮਾੜੀ ਮਾੜੇ ਵੱਡਾ ਵੱਡੀ ਵੱਡੇ ਛੋਟਾ ਛੋਟੀ ਛੋਟੇ ਨਵਾਂ ਨਵੀਂ ਨਵੇਂ ਪੁਰਾਣਾ ਪੁਰਾਣੀ ਪੁਰਾਣੇ ਸੁੰਦਰ ਸੋਹਣਾ ਸੋਹਣੀ ਸੋਹਣੇ ਖੁਸ਼ ਉਦਾਸ ਗਰਮ ਠੰਡਾ ਸਾਫ਼ ਗੰਦਾ ਸੌਖਾ ਔਖਾ ਤੇਜ਼ ਹੌਲੀ ਸੱਚ ਝੂਠ ਜ਼ਰੂਰੀ ਖਾਸ ਆਮ ਪੂਰਾ ਪੂਰੀ ਪੂਰੇ ਪਹਿਲਾ ਪਹਿਲੀ ਪਹਿਲੇ ਦੂਜਾ ਤੀਜਾ
ਜਾਣਾ ਆਉਣਾ ਕਰਨਾ ਹੋਣਾ ਦੇਣਾ ਲੈਣਾ ਖਾਣਾ ਪੀਣਾ ਪੜ੍ਹਨਾ ਲਿਖਣਾ ਬੋਲਣਾ ਸੁਣਨਾ ਵੇਖਣਾ ਸਮਝਣਾ ਸਿੱਖਣਾ ਖੇਡਣਾ ਸੌਣਾ ਜਾਗਣਾ ਰਹਿਣਾ ਬੈਠਣਾ ਖੜ੍ਹਾ ਚੱਲਣਾ ਭੱਜਣਾ ਮਿਲਣਾ ਭੇਜਣਾ ਖਰੀਦਣਾ ਵੇਚਣਾ ਬਣਾਉਣਾ ਰੱਖਣਾ ਦੱਸਣਾ ਪੁੱਛਣਾ ਮਦਦ ਪਿਆਰ
ਜਾਂਦਾ ਜਾਂਦੀ ਜਾਂਦੇ ਜਾਂਦੀਆਂ ਆਉਂਦਾ ਆਉਂਦੀ ਆਉਂਦੇ ਕਰਦਾ ਕਰਦੀ ਕਰਦੇ ਹੁੰਦਾ ਹੁੰਦੀ ਹੁੰਦੇ ਦਿੰਦਾ ਦਿੰਦੀ ਦਿੰਦੇ ਲੈਂਦਾ ਲੈਂਦੀ ਲੈਂਦੇ ਖਾਂਦਾ ਖਾਂਦੀ ਖਾਂਦੇ ਪੀਂਦਾ ਪੀਂਦੀ ਪੀਂਦੇ ਪੜ੍ਹਦਾ ਪੜ੍ਹਦੀ ਪੜ੍ਹਦੇ ਲਿਖਦਾ ਲਿਖਦੀ ਲਿਖਦੇ ਬੋਲਦਾ ਬੋਲਦੀ ਬੋਲਦੇ ਸੁਣਦਾ ਸੁਣਦੀ ਸੁਣਦੇ ਵੇਖਦਾ ਵੇਖਦੀ ਵੇਖਦੇ ਰਹਿੰਦਾ ਰਹਿੰਦੀ ਰਹਿੰਦੇ
ਗਿਆ ਗਈ ਗਏ ਆਇਆ ਆਈ ਆਏ ਕੀਤਾ ਕੀਤੀ ਕੀਤੇ ਦਿੱਤਾ ਦਿੱਤੀ ਦਿੱਤੇ ਲਿਆ ਲਈ ਲਏ ਖਾਧਾ ਪੀਤਾ ਪੜ੍ਹਿਆ ਲਿਖਿਆ ਬੋਲਿਆ ਸੁਣਿਆ ਵੇਖਿਆ ਸਮਝਿਆ ਸਿੱਖਿਆ ਖੇਡਿਆ ਰਿਹਾ ਰਹੀ ਰਹੇ ਮਿਲਿਆ ਮਿਲੀ ਮਿਲੇ ਭੇਜਿਆ ਬਣਾਇਆ ਰੱਖਿਆ ਦੱਸਿਆ ਪੁੱਛਿਆ
ਰਿਹਾ ਰਹੀ ਰਹੇ ਕਰਕੇ ਕਰ ਰਿਹਾ ਹਾਂ ਹੈ ਹਨ ਬਹੁਤ ਜ਼ਿਆਦਾ ਘੱਟ ਥੋੜ੍ਹਾ ਥੋੜ੍ਹੀ ਥੋੜ੍ਹੇ ਵਧੀਆ ਠੀਕ ਬਿਲਕੁਲ ਜ਼ਰੂਰ ਸ਼ਾਇਦ ਅਸਲ ਅਜੇ ਹਾਲੇ ਦੁਬਾਰਾ ਫਿਰ
ਇੱਕ ਦੋ ਤਿੰਨ ਚਾਰ ਪੰਜ ਛੇ ਸੱਤ ਅੱਠ ਨੌਂ ਦਸ ਵੀਹ ਸੌ ਹਜ਼ਾਰ
ਪੰਜਾਬੀ ਅੰਗਰੇਜ਼ੀ ਹਿੰਦੀ ਉਰਦੂ ਕਿਤਾਬਾਂ ਸਕੂਲਾਂ ਸ਼ਹਿਰਾਂ ਲੋਕ ਲੋਕਾਂ ਦੋਸਤਾਂ ਬੱਚਿਆਂ ਘਰਾਂ ਗੱਲਾਂ ਚੀਜ਼ਾਂ ਦਿਨਾਂ ਰਾਤਾਂ ਸਾਲਾਂ
ਸਕਦਾ ਸਕਦੀ ਸਕਦੇ ਚਾਹੀਦਾ ਚਾਹੀਦੀ ਚਾਹੀਦੇ ਪਿਆ ਪਈ ਪਏ ਲੱਗਾ ਲੱਗੀ ਲੱਗੇ
""".split()


def download(url: str, dest: Path) -> bool:
    if dest.exists() and dest.stat().st_size > 100:
        return True
    dest.parent.mkdir(parents=True, exist_ok=True)
    req = urllib.request.Request(url, headers={"User-Agent": "NoteTypeSys-wordlist-builder/0.7.2"})
    try:
        with urllib.request.urlopen(req, timeout=45) as resp:
            data = resp.read()
        dest.write_bytes(data)
        return True
    except urllib.error.HTTPError as e:
        print(f"  WARN HTTP {e.code} for {url}", file=sys.stderr)
        return False
    except Exception as e:
        print(f"  WARN error {e} for {url}", file=sys.stderr)
        return False


def tr_lower(word: str) -> str:
    return word.replace("I", "ı").replace("İ", "i").lower()


def load_lt_common(lang: str) -> set[str]:
    path = SCRATCH_SRC / f"lt_{lang}_common.txt"
    if not path.is_file():
        return set()
    rx = SCRIPT_RE[lang]
    words: set[str] = set()
    for line in path.read_text(encoding="utf-8", errors="ignore").splitlines():
        line = line.split("#", 1)[0].strip()
        if not line:
            continue
        w = tr_lower(line) if lang == "tr" else line.lower()
        if rx.match(w):
            words.add(w)
    return words


def build_lang(lang: str) -> tuple[int, int, int]:
    rx = SCRIPT_RE[lang]
    lt_common = load_lt_common(lang)
    has_lt = len(lt_common) > 0

    freq_path = SCRATCH_SRC / f"fw_{lang}.txt"
    if not freq_path.is_file():
        raise RuntimeError(f"missing {freq_path}")

    seen: set[str] = set()
    candidates: list[str] = []
    known_only: list[str] = []

    max_cand = MAX_CANDIDATES[lang]
    max_known = MAX_KNOWN[lang]
    cand_min_count = 25 if has_lt else 20
    known_min_count = 3 if has_lt else 5

    # Read frequency-ordered list.
    for line in freq_path.read_text(encoding="utf-8", errors="ignore").splitlines():
        parts = line.strip().split()
        if len(parts) < 2:
            continue
        raw_w, raw_c = parts[0], parts[1]
        try:
            count = int(raw_c)
        except ValueError:
            continue
        w = tr_lower(raw_w) if lang == "tr" else raw_w.lower()
        if w in seen or not rx.match(w):
            continue
        if count < known_min_count and w not in lt_common:
            continue

        # Decide candidate vs known-only.
        is_cand = False
        if len(candidates) < max_cand:
            if has_lt:
                # Require LT common_words membership OR very high corpus frequency.
                if w in lt_common or (count >= cand_min_count and len(w) >= 3):
                    is_cand = True
            else:
                if count >= cand_min_count:
                    is_cand = True

        if is_cand:
            candidates.append(w)
            seen.add(w)
        elif len(candidates) + len(known_only) < max_known:
            known_only.append(w)
            seen.add(w)

    # Ensure every script-valid LT common_word is at least known (and never falsely flagged).
    for w in sorted(lt_common):
        if w not in seen:
            known_only.append(w)
            seen.add(w)

    # For German: note de_words.txt uses ss for ß, but real prose has ß too (already in fw_de/lt_de).
    out_path = OUT_DIR / f"{lang}.txt"
    lines = list(candidates)
    lines.append("---")
    lines.extend(known_only)
    out_path.write_text("\n".join(lines) + "\n", encoding="utf-8")
    return len(candidates), len(known_only), out_path.stat().st_size


def main() -> None:
    SCRATCH_SRC.mkdir(parents=True, exist_ok=True)
    OUT_DIR.mkdir(parents=True, exist_ok=True)

    print("Downloading FrequencyWords (MIT)...")
    for lang, rel in FREQ_LANGS.items():
        url = f"https://raw.githubusercontent.com/hermitdave/FrequencyWords/master/content/2018/{rel}"
        ok = download(url, SCRATCH_SRC / f"fw_{lang}.txt")
        if not ok and rel.endswith("_50k.txt"):
            alt = rel.replace("_50k.txt", "_full.txt")
            url2 = f"https://raw.githubusercontent.com/hermitdave/FrequencyWords/master/content/2018/{alt}"
            ok = download(url2, SCRATCH_SRC / f"fw_{lang}.txt")
        print(f"  {lang}: {'ok' if ok else 'FAILED'}")

    print("Downloading LanguageTool common_words.txt (LGPL-2.1-or-later)...")
    for lang in LT_COMMON_LANGS:
        url = (
            f"https://raw.githubusercontent.com/languagetool-org/languagetool/master/"
            f"languagetool-language-modules/{lang}/src/main/resources/org/languagetool/"
            f"resource/{lang}/common_words.txt"
        )
        ok = download(url, SCRATCH_SRC / f"lt_{lang}_common.txt")
        print(f"  {lang}: {'ok' if ok else 'missing'}")

    # Also grab zh confusion_sets.txt for reference (not directly bundled verbatim unless converted).
    download(
        "https://raw.githubusercontent.com/languagetool-org/languagetool/master/"
        "languagetool-language-modules/zh/src/main/resources/org/languagetool/"
        "resource/zh/confusion_sets.txt",
        SCRATCH_SRC / "lt_zh_confusion.txt",
    )

    print("Building wordlists...")
    total_raw = 0
    for lang in FREQ_LANGS:
        nc, nk, sz = build_lang(lang)
        total_raw += sz
        print(f"  {lang}: {nc} candidates, {nk} known-only, {sz} bytes")

    # Build curated Punjabi list.
    pa_seen: list[str] = []
    for w in PA_CORE_WORDS:
        if w not in pa_seen:
            pa_seen.append(w)
    pa_path = OUT_DIR / "pa.txt"
    pa_path.write_text("\n".join(pa_seen) + "\n---\n", encoding="utf-8")
    total_raw += pa_path.stat().st_size
    print(f"  pa: {len(pa_seen)} core words, {pa_path.stat().st_size} bytes")
    print(f"Total raw: {total_raw / 1024:.1f} KB")


if __name__ == "__main__":
    main()
