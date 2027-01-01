#!/usr/bin/env python3
"""Convert LanguageTool grammar.xml files into notesys-grammar pack format.

Upstream: https://github.com/languagetool-org/languagetool (LGPL-2.1-or-later)
Usage: python3 tools/grammar/convert.py <lt_xml_dir> <out_dir>
"""

import os
import re
import sys
import xml.etree.ElementTree as ET
from pathlib import Path

LANGUAGES = ["en", "de", "fr", "es", "it", "pt", "nl", "pl", "ru", "ar", "ta", "ja", "zh"]
UNSPACED = {"ja", "zh"}

# Noisy stylistic or dialect-preference categories skipped for high precision.
SKIP_CAT_TOKENS = (
    "STYLE",
    "PLAIN_ENGLISH",
    "WIKIPEDIA",
    "CREATIVE_WRITING",
    "GENDER_NEUTRAL",
    "GENDER_",
    "AMERICAN_ENGLISH_STYLE",
    "BRITISH_ENGLISH",
    "REDUNDANCY",
    "REPETITIONS_STYLE",
    "READABILITY",
    "CLARITY",
    "ELEGANCE",
    "REGISTER",
    "COLLOQUIAL",
    "REGIONAL",
    "SLANG",
    "SIMPL",
    "WORTWAHL",
    "STIL",
    "UMGANGSSPRACHE",
    "FORMAL",
    "INFORMAL",
    "PROSE",
    "TYPOGRAPHY_STYLE",
    "BRITISH_ENGLISH_WORDS",
    "NONSTANDARD_PHRASES",
    "EN_GB",
    "EN_US",
    "EN_AU",
    "EN_CA",
    "EN_NZ",
    "EN_ZA",
    "DE_AT",
    "DE_CH",
    "PT_BR",
    "PT_PT",
    "PT_AO",
    "PT_MZ",
)

SUPPORTED_P_NAMES = {"L", "IsL", "IsAlphabetic", "N", "Nd", "Digit", "P", "Punct"}
UNSUPPORTED_MATCH_ATTRS = {
    "regexp_match",
    "regexp_replace",
    "postag",
    "postag_regexp",
    "postag_replace",
    "include_skipped",
    "suppress_misspelled",
    "setpos",
    "span",
}
CASE_MAP = {
    "startupper": "U",
    "startlower": "l",
    "allupper": "A",
    "alllower": "a",
}

SIMPLE_ALT_RE = re.compile(
    r"^[^|\\^$.*+?()\[\]{}¦\t\r\n<>]+(\|[^|\\^$.*+?()\[\]{}¦\t\r\n<>]+)*$"
)
PLAIN_WORD_RE = re.compile(r"^[^\s¦\t\r\n<>]+$")
MAX_PATTERNS_PER_LANG = 2500
MAX_PHRASES_PER_LANG = 2500
MAX_MSG_LEN = 180
MAX_STEPS = 2400


def expand_entities(raw: str, ent_dir: Path) -> str:
    """Safely expand internal and local .ent DTD entities without touching file:// URLs."""
    m = re.search(r"<!DOCTYPE[^>]*\[(.*?)\]>", raw, re.S)
    if not m:
        return raw
    dtd_body = m.group(1)
    entities: dict[str, str] = {}

    def collect(text: str) -> None:
        # Handle normal entity declarations: <!ENTITY name "value"> or 'value'
        for em in re.finditer(r'<!ENTITY\s+([A-Za-z_][A-Za-z0-9_.-]*)\s+"([^"]*)"\s*>', text):
            entities.setdefault(em.group(1), em.group(2))
        for em in re.finditer(r"<!ENTITY\s+([A-Za-z_][A-Za-z0-9_.-]*)\s+'([^']*)'\s*>", text):
            entities.setdefault(em.group(1), em.group(2))

    # Load local downloaded .ent files only from ent_dir.
    if ent_dir.is_dir():
        for sys_ref in re.findall(r'SYSTEM\s+"([^"]+)"', dtd_body):
            if sys_ref.startswith("file:"):
                continue
            fname = os.path.basename(sys_ref)
            candidate = ent_dir / fname
            if candidate.is_file():
                collect(candidate.read_text(encoding="utf-8", errors="replace"))

    collect(dtd_body)

    # Strip the DOCTYPE block so ET.fromstring never tries to resolve external entities.
    body = raw[: m.start()] + raw[m.end() :]
    # Strip any remaining parameter entity references or external file refs.
    if not entities:
        return body

    # Expand nested entities up to 4 passes.
    std = {"amp", "lt", "gt", "quot", "apos"}
    ent_pat = re.compile(r"&([A-Za-z_][A-Za-z0-9_.-]*);")
    for _ in range(4):
        changed = False

        def repl(match: re.Match[str]) -> str:
            nonlocal changed
            name = match.group(1)
            if name in std or name not in entities:
                return match.group(0)
            changed = True
            return entities[name]

        body = ent_pat.sub(repl, body)
        if not changed:
            break
    # Replace any leftover undefined entity references safely to avoid parse failures.
    # Rules containing the marker token are skipped if unknown.
    def drop_unknown(match: re.Match[str]) -> str:
        name = match.group(1)
        if name in std:
            return match.group(0)
        return "__UNSUPPORTED_ENTITY__"

    body = ent_pat.sub(drop_unknown, body)
    return body


def map_group(cat_id: str, cat_type: str, rule_id: str) -> str:
    combined = f"{cat_id} {cat_type} {rule_id}".upper()
    if any(k in combined for k in ("COMMA", "KOMMA", "VIRGUL", "PRZECIN")):
        return "commas"
    if any(k in combined for k in ("CASING", "CAPITAL", "GROSS_KLEIN", "MAJUSC", "MAYUSC", "WIELK")):
        return "capitals"
    if any(k in combined for k in ("PUNCT", "TYPOGRAPH", "SPACING", "WHITESPACE", "QUOT", "HYPHEN", "APOSTROPH")):
        return "marks"
    if any(k in combined for k in ("AGREEM", "CONCORD", "GENDER", "NUMBER", "VERB", "GRAMMAR", "KONG", "ACCORD", "CASE")):
        return "agreement"
    return "phrases"


def should_skip_category(cat: ET.Element) -> bool:
    if cat.get("default") in ("off", "temp_off"):
        return True
    cat_id = (cat.get("id") or "").upper()
    cat_type = (cat.get("type") or "").upper()
    cat_name = (cat.get("name") or "").upper()
    if cat_type in ("STYLE", "LOCALE-VIOLATION", "REGISTER"):
        return True
    for tok in SKIP_CAT_TOKENS:
        if tok in cat_id or tok in cat_name:
            return True
    return False


def validate_and_norm_regex(pat: str, case_sensitive: bool) -> str | None:
    """Validate pattern against crates/notesys-grammar/src/regex.rs and normalize it."""
    if not pat or any(c in pat for c in "\t\r\n¦<>"):
        return None
    if "__UNSUPPORTED_ENTITY__" in pat:
        return None
    # Strip pure outer ^ and $ anchors because regex.rs matches whole tokens.
    if pat.startswith("^") and not pat.startswith("^^"):
        pat = pat[1:]
    if pat.endswith("$") and not pat.endswith("\\$"):
        pat = pat[:-1]
    if not pat:
        return None

    # Validate syntax & mirror regex.rs step budget.
    chars = list(pat)
    n = len(chars)
    pos = [0]
    steps = [0]
    out: list[str] = []

    def lower_ch(c: str) -> str:
        if case_sensitive:
            return c
        lc = c.lower()
        return lc if len(lc) == 1 else c

    def parse_escape(in_class: bool) -> bool:
        if pos[0] >= n:
            return False
        ch = chars[pos[0]]
        pos[0] += 1
        if ch in ("D", "W", "S", "P") and in_class:
            return False
        if ch in ("d", "D", "w", "W", "s", "S", "n", "t"):
            out.append("\\" + ch)
            return True
        if ch in ("p", "P"):
            if pos[0] >= n or chars[pos[0]] != "{":
                return False
            close = pat.find("}", pos[0] + 1)
            if close == -1:
                return False
            pname = pat[pos[0] + 1 : close]
            if pname not in SUPPORTED_P_NAMES:
                return False
            out.append(f"\\{ch}{{{pname}}}")
            pos[0] = close + 1
            return True
        if ch == "u":
            if pos[0] + 4 > n:
                return False
            hex_s = "".join(chars[pos[0] : pos[0] + 4])
            try:
                val = int(hex_s, 16)
                chr(val)
            except ValueError:
                return False
            if not case_sensitive:
                uc = chr(val).lower()
                if len(uc) == 1:
                    out.append(f"\\u{ord(uc):04x}")
                else:
                    return False
            else:
                out.append(f"\\u{hex_s}")
            pos[0] += 4
            return True
        if ch.isascii() and ch.isalnum():
            # Reject \b, \B, \1, \x, etc.
            return False
        out.append("\\" + ch)
        return True

    def parse_class() -> bool:
        out.append("[")
        if pos[0] < n and chars[pos[0]] == "^":
            out.append("^")
            pos[0] += 1
        first = True
        while pos[0] < n:
            ch = chars[pos[0]]
            pos[0] += 1
            if ch == "]" and not first:
                out.append("]")
                return True
            first = False
            if ch in ("[", "&"):
                return False
            if ch == "\\":
                if not parse_escape(True):
                    return False
            elif pos[0] + 1 < n and chars[pos[0]] == "-" and chars[pos[0] + 1] not in ("]", "\\"):
                end_ch = chars[pos[0] + 1]
                pos[0] += 2
                la, lb = lower_ch(ch), lower_ch(end_ch)
                if ord(la) > ord(lb):
                    return False
                out.append(f"{la}-{lb}")
            else:
                out.append(lower_ch(ch))
        return False

    def parse_either(depth: int) -> int | None:
        if depth > 18:
            return None
        total = 0
        branch_idx = 0
        while True:
            if branch_idx > 0:
                total += 2
            row_cost = 0
            while pos[0] < n and chars[pos[0]] not in ("|", ")"):
                ch = chars[pos[0]]
                pos[0] += 1
                if ch == ".":
                    out.append(".")
                    cost = 1
                elif ch == "(":
                    if pos[0] < n and chars[pos[0]] == "?":
                        if pos[0] + 1 >= n or chars[pos[0] + 1] != ":":
                            return None
                        out.append("(?:")
                        pos[0] += 2
                    else:
                        out.append("(")
                    sub = parse_either(depth + 1)
                    if sub is None or pos[0] >= n or chars[pos[0]] != ")":
                        return None
                    out.append(")")
                    pos[0] += 1
                    cost = max(sub, 1)
                elif ch == "[":
                    if not parse_class():
                        return None
                    cost = 1
                elif ch == "\\":
                    if not parse_escape(False):
                        return None
                    cost = 1
                elif ch in ("*", "+", "?", "{", "^", "$"):
                    return None
                else:
                    out.append(lower_ch(ch))
                    cost = 1

                if pos[0] < n and chars[pos[0]] in ("*", "+", "?", "{"):
                    q = chars[pos[0]]
                    pos[0] += 1
                    if q == "*":
                        out.append("*")
                        rep_cost = cost + 2
                    elif q == "+":
                        out.append("+")
                        rep_cost = cost * 2 + 2
                    elif q == "?":
                        out.append("?")
                        rep_cost = cost + 1
                    else:
                        close = pat.find("}", pos[0])
                        if close == -1:
                            return None
                        inside = pat[pos[0] : close]
                        pos[0] = close + 1
                        if "," in inside:
                            a_s, b_s = inside.split(",", 1)
                            a_s, b_s = a_s.strip(), b_s.strip()
                            if not a_s.isdigit() or (b_s and not b_s.isdigit()):
                                return None
                            a_n = int(a_s)
                            b_n = int(b_s) if b_s else None
                        else:
                            if not inside.strip().isdigit():
                                return None
                            a_n = b_n = int(inside.strip())
                        if a_n > 200 or (b_n is not None and (b_n > 200 or b_n < a_n)):
                            return None
                        out.append("{" + inside + "}")
                        mult = b_n if b_n is not None else (a_n + 1)
                        rep_cost = cost * max(mult, 1) + (mult - a_n)
                    if pos[0] < n and chars[pos[0]] in ("?", "+"):
                        out.append(chars[pos[0]])
                        pos[0] += 1
                    row_cost += rep_cost
                else:
                    row_cost += cost
                if row_cost > MAX_STEPS:
                    return None
            total += row_cost
            if total > MAX_STEPS:
                return None
            if pos[0] >= n or chars[pos[0]] != "|":
                break
            out.append("|")
            pos[0] += 1
            branch_idx += 1
        return total

    res = parse_either(0)
    if res is None or pos[0] != n:
        return None
    norm = "".join(out)
    # Final sanity guard for rust's regex.rs length limit.
    if res > MAX_STEPS or any(c in norm for c in "\t\r\n¦<>"):
        return None
    return norm


def clean_word_token(text: str, case_sensitive: bool) -> str | None:
    if not text or "__UNSUPPORTED_ENTITY__" in text:
        return None
    t = text.strip()
    if not t or not PLAIN_WORD_RE.match(t):
        return None
    if not case_sensitive:
        t = t.lower()
    return t


def build_token_spec(elem: ET.Element, is_exc: bool) -> tuple[str, bool, bool, int] | None:
    """Convert a <token> or <exception> into a pack.rs spec string.

    Returns (spec_str, is_positive_word_anchor, is_sent_start, least_count).
    """
    for attr in ("postag_regexp", "chunk", "chunk_re", "inflected"):
        val = elem.get(attr)
        if val is not None and not (attr == "inflected" and val == "no"):
            return None
    if not is_exc:
        for attr in ("spacebefore",):
            pass

    postag = elem.get("postag")
    raw_text = (elem.text or "").strip()
    is_regex = elem.get("regexp") == "yes"
    negate = elem.get("negate") == "yes"
    case_sensitive = elem.get("case_sensitive") == "yes"
    if postag:
        if is_exc or raw_text or is_regex:
            return None
        if postag == "SENT_START":
            if negate:
                return None
            return ("^", False, True, 0)
        if postag == "SENT_END":
            if negate:
                return None
            return ("te:", False, False, 1)
        return None

    flags = []
    if is_exc:
        scope = elem.get("scope", "current")
        if scope == "current":
            flags.append("x")
        elif scope == "previous":
            flags.append("P")
        elif scope == "next":
            flags.append("N")
        else:
            return None

    least = 1
    most = 1
    if not is_exc:
        sb = elem.get("spacebefore")
        if sb == "yes":
            flags.append("a")
        elif sb == "no":
            flags.append("b")
        if elem.get("skip") is not None:
            try:
                sk = int(elem.get("skip", "0"))
            except ValueError:
                return None
            if sk == -1:
                flags.append("k40")
            elif 0 <= sk <= 40:
                if sk > 0:
                    flags.append(f"k{sk}")
            else:
                return None
        if elem.get("min") is not None:
            try:
                mn = int(elem.get("min", "1"))
            except ValueError:
                return None
            if not (0 <= mn <= 5):
                return None
            least = mn
            if mn != 1:
                flags.append(f"m{mn}")
        if elem.get("max") is not None:
            try:
                mx = int(elem.get("max", "1"))
            except ValueError:
                return None
            if not (0 <= mx <= 5):
                return None
            most = mx
            if mx != 1:
                flags.append(f"M{mx}")
        if least > most:
            return None

    if negate:
        flags.append("n")
    if case_sensitive:
        flags.append("c")

    if not raw_text:
        if is_exc:
            return None
        # Empty token matches any token.
        flags.insert(0, "t")
        return ("".join(flags) + ":", False, False, least)

    if is_regex:
        # Promote simple literal alternations like "foo|bar|baz" to w: tokens.
        if SIMPLE_ALT_RE.match(raw_text) and "__UNSUPPORTED_ENTITY__" not in raw_text:
            parts = []
            for p in raw_text.split("|"):
                cw = clean_word_token(p, case_sensitive)
                if cw is None:
                    parts = []
                    break
                parts.append(cw)
            if parts:
                # Deduplicate preserving order.
                dedup = list(dict.fromkeys(parts))
                flags.insert(0, "w")
                anchor = (not is_exc) and (not negate) and (least > 0)
                return ("".join(flags) + ":" + "|".join(dedup), anchor, False, least)
        norm = validate_and_norm_regex(raw_text, case_sensitive)
        if norm is None:
            return None
        flags.insert(0, "r")
        return ("".join(flags) + ":" + norm, False, False, least)

    cw = clean_word_token(raw_text, case_sensitive)
    if cw is None:
        return None
    flags.insert(0, "w")
    anchor = (not is_exc) and (not negate) and (least > 0)
    return ("".join(flags) + ":" + cw, anchor, False, least)


def convert_pattern(pat_elem: ET.Element, require_anchor: bool) -> tuple[str, bool, int] | None:
    """Convert a <pattern> or <antipattern> element.

    Returns (tab_joined_elements, had_sent_start, element_count).
    """
    elements: list[str] = []
    has_sent_start = False
    has_anchor = False
    mark_start: int | None = None
    mark_end: int | None = None

    def add_token(tok: ET.Element, inside_marker: bool) -> bool:
        nonlocal has_sent_start, has_anchor, mark_start, mark_end
        if tok.tag != "token":
            return False
        res = build_token_spec(tok, False)
        if res is None:
            return False
        spec, is_anchor, is_start, _ = res
        if is_start:
            if elements or has_sent_start:
                return False
            # Any exception on SENT_START cannot be represented.
            if list(tok):
                return False
            has_sent_start = True
            return True

        exc_specs: list[str] = []
        for child in tok:
            if child.tag != "exception":
                return False
            er = build_token_spec(child, True)
            if er is None or er[2]:
                return False
            exc_specs.append(er[0])
        if exc_specs:
            spec = spec + "¦" + "¦".join(exc_specs)
        idx = len(elements)
        elements.append(spec)
        if is_anchor:
            has_anchor = True
        if inside_marker:
            if mark_start is None:
                mark_start = idx
            mark_end = idx
        return True

    for child in pat_elem:
        if child.tag == "token":
            if not add_token(child, False):
                return None
        elif child.tag == "marker":
            if list(child) == []:
                return None
            for sub in child:
                if not add_token(sub, True):
                    return None
        else:
            # Reject <or>, <and>, <unify>, <feature>, etc.
            return None

    if not elements:
        return None
    if require_anchor and not has_anchor:
        return None
    if mark_start is not None and mark_end is not None:
        elements[mark_start] = "<" + elements[mark_start]
        elements[mark_end] = elements[mark_end] + ">"
    if has_sent_start:
        return ("^\t" + "\t".join(elements), True, len(elements))
    return ("\t".join(elements), False, len(elements))


def render_suggestion(sug: ET.Element, sent_start: bool, elem_count: int) -> str | None:
    def expand_text(raw: str) -> str | None:
        if any(c in raw for c in "\t\r\n{}") or "__UNSUPPORTED_ENTITY__" in raw:
            return None
        out: list[str] = []
        i = 0
        while i < len(raw):
            ch = raw[i]
            if ch == "\\":
                if i + 1 >= len(raw) or not raw[i + 1].isdigit() or raw[i + 1] == "0":
                    return None
                if i + 2 < len(raw) and raw[i + 2].isdigit():
                    return None
                idx = int(raw[i + 1]) - (1 if sent_start else 0)
                if not (1 <= idx <= elem_count):
                    return None
                out.append(f"{{{idx}}}")
                i += 2
            else:
                out.append(ch)
                i += 1
        return "".join(out)

    parts: list[str] = []
    if sug.text:
        exp = expand_text(sug.text)
        if exp is None:
            return None
        parts.append(exp)
    for child in sug:
        if child.tag != "match":
            return None
        for attr in child.attrib:
            if attr in UNSUPPORTED_MATCH_ATTRS:
                return None
            if attr not in ("no", "case_conversion"):
                return None
        no_s = child.get("no")
        if not no_s or not no_s.isdigit():
            return None
        idx = int(no_s) - (1 if sent_start else 0)
        if not (1 <= idx <= elem_count):
            return None
        cc = child.get("case_conversion")
        if cc:
            code = CASE_MAP.get(cc)
            if not code:
                return None
            parts.append(f"{{{idx}:{code}}}")
        else:
            parts.append(f"{{{idx}}}")
        if child.tail:
            exp = expand_text(child.tail)
            if exp is None:
                return None
            parts.append(exp)
    text = "".join(parts)
    if not text or "\t" in text or "\n" in text:
        return None
    return text


def clean_message(msg: ET.Element) -> str:
    pieces: list[str] = []
    if msg.text:
        pieces.append(msg.text)
    for child in msg:
        if child.tag == "suggestion":
            inner = "".join(child.itertext()).strip()
            if inner:
                pieces.append(f"“{inner}”")
        else:
            pieces.append("".join(child.itertext()))
        if child.tail:
            pieces.append(child.tail)
    out = re.sub(r"\s+", " ", "".join(pieces)).strip()
    out = out.replace("\t", " ").replace("\r", " ").replace("\n", " ")
    out = out.replace("__UNSUPPORTED_ENTITY__", "")
    # Keep UI text clean and plain per AGENTS.md (no exclamation marks in message chrome).
    if len(out) > MAX_MSG_LEN:
        cut = out.rfind(" ", 0, MAX_MSG_LEN - 1)
        out = (out[:cut] if cut > 40 else out[: MAX_MSG_LEN - 1]).rstrip(" ,;:") + "…"
    return out


def extract_suggestions(rule: ET.Element, sent_start: bool, elem_count: int) -> list[str] | None:
    msg = rule.find("message")
    if msg is None:
        return None
    sugs: list[str] = []
    for s in msg.findall("suggestion"):
        r = render_suggestion(s, sent_start, elem_count)
        if r is None:
            return None
        if r not in sugs:
            sugs.append(r)
    for s in rule.findall("suggestion"):
        r = render_suggestion(s, sent_start, elem_count)
        if r is None:
            return None
        if r not in sugs:
            sugs.append(r)
    if not sugs:
        return None
    return sugs[:6]


def convert_unspaced_rule(rule: ET.Element) -> list[str] | None:
    """Convert literal token sequences in ja/zh into `f before\\twrong\\tafter\\tright...` lines."""
    pat = rule.find("pattern")
    if pat is None:
        return None
    before_s = ""
    wrong_s = ""
    after_s = ""
    phase = 0  # 0=before, 1=wrong (inside marker), 2=after
    saw_marker = False
    for child in pat:
        if child.tag == "token":
            if child.get("postag") or child.get("regexp") == "yes" or child.get("negate") == "yes":
                return None
            if child.get("skip") or child.get("min") or child.get("max") or list(child):
                return None
            t = (child.text or "").strip()
            if not t or any(c in t for c in "\t\r\n!") or "__UNSUPPORTED_ENTITY__" in t:
                return None
            if phase == 0:
                before_s += t
            elif phase == 1:
                phase = 2
                after_s += t
            else:
                after_s += t
        elif child.tag == "marker":
            if saw_marker:
                return None
            saw_marker = True
            phase = 1
            for sub in child:
                if sub.tag != "token" or sub.get("postag") or sub.get("regexp") == "yes" or sub.get("negate") == "yes":
                    return None
                if sub.get("skip") or sub.get("min") or sub.get("max") or list(sub):
                    return None
                t = (sub.text or "").strip()
                if not t or any(c in t for c in "\t\r\n!") or "__UNSUPPORTED_ENTITY__" in t:
                    return None
                wrong_s += t
            phase = 2
        else:
            return None
    if not saw_marker:
        wrong_s = before_s
        before_s = ""
    if not wrong_s or len(before_s + wrong_s + after_s) < 2:
        return None
    msg = rule.find("message")
    if msg is None:
        return None
    sugs: list[str] = []
    for s in list(msg.findall("suggestion")) + list(rule.findall("suggestion")):
        if list(s):
            return None
        val = (s.text or "").strip()
        if not val or any(c in val for c in "\t\r\n!\\") or "__UNSUPPORTED_ENTITY__" in val:
            return None
        if val != wrong_s and val not in sugs:
            sugs.append(val)
    if not sugs:
        return None
    # Skip rules with complex antipatterns.
    if rule.findall("antipattern"):
        return None
    return [f"f {before_s}\t{wrong_s}\t{after_s}\t" + "\t".join(sugs[:6])]


def convert_rule_element(
    rule: ET.Element,
    rule_id: str,
    group_anti: list[str],
    lang: str,
) -> tuple[list[str], str] | None:
    if rule.get("default") in ("off", "temp_off"):
        return None
    if rule.find("regexp") is not None:
        return None
    if lang in UNSPACED:
        lines = convert_unspaced_rule(rule)
        if not lines:
            return None
        msg = rule.find("message")
        say = clean_message(msg) if msg is not None else ""
        return lines, say

    pat = rule.find("pattern")
    if pat is None:
        return None
    # Require that all antipatterns on this rule convert cleanly; else skip rule.
    anti_lines = list(group_anti)
    for ap in rule.findall("antipattern"):
        res = convert_pattern(ap, require_anchor=True)
        if res is None:
            return None
        anti_lines.append("x " + res[0])

    # Avoid <filter> rules (Java disambiguation filters we cannot run).
    if rule.find("filter") is not None:
        return None
    if pat.find("unify") is not None:
        return None
    conv = convert_pattern(pat, require_anchor=True)
    if conv is None:
        return None
    left, sent_start, elem_count = conv
    sugs = extract_suggestions(rule, sent_start, elem_count)
    if not sugs:
        return None
    msg = rule.find("message")
    say = clean_message(msg) if msg is not None else ""
    lines = ["p " + left + "\t=>\t" + "\t".join(sugs)]
    lines.extend(anti_lines)
    return lines, say


def convert_language(xml_path: Path, out_path: Path, lang: str) -> tuple[int, int, int]:
    raw = xml_path.read_text(encoding="utf-8", errors="replace")
    clean = expand_entities(raw, xml_path.parent / "ent")
    root = ET.fromstring(clean)

    emitted_rules: dict[str, list[str]] = {}
    rule_order: list[str] = []
    rule_meta: dict[str, tuple[str, str]] = {}  # id -> (group, say)
    total_patterns = 0
    seen_ids: set[str] = set()
    limit = MAX_PHRASES_PER_LANG if lang in UNSPACED else MAX_PATTERNS_PER_LANG

    def add_rule(base_id: str, grp: str, say: str, lines: list[str]) -> None:
        nonlocal total_patterns
        clean_id = re.sub(r"[^A-Za-z0-9_.-]+", "_", base_id).strip("_") or "rule"
        rid = f"lt.{clean_id}"
        if rid in seen_ids:
            # Append to existing rule only if same group.
            if rid in emitted_rules and rule_meta[rid][0] == grp:
                emitted_rules[rid].extend(lines)
                total_patterns += sum(1 for l in lines if l.startswith(("p ", "f ")))
            return
        seen_ids.add(rid)
        rule_order.append(rid)
        rule_meta[rid] = (grp, say)
        emitted_rules[rid] = lines
        total_patterns += sum(1 for l in lines if l.startswith(("p ", "f ")))

    for cat in root.findall("category"):
        if total_patterns >= limit:
            break
        if should_skip_category(cat):
            continue
        cat_id = cat.get("id") or ""
        cat_type = cat.get("type") or ""
        for node in cat:
            if total_patterns >= limit:
                break
            if node.tag == "rule":
                rid = node.get("id") or f"{cat_id}_r"
                if node.get("default") in ("off", "temp_off"):
                    continue
                res = convert_rule_element(node, rid, [], lang)
                if res:
                    lines, say = res
                    add_rule(rid, map_group(cat_id, cat_type, rid), say, lines)
            elif node.tag == "rulegroup":
                gid = node.get("id") or f"{cat_id}_g"
                if node.get("default") in ("off", "temp_off"):
                    continue
                # If a rulegroup has an antipattern that cannot be converted, skip the whole group.
                group_anti: list[str] = []
                bad_ap = False
                if lang not in UNSPACED:
                    for ap in node.findall("antipattern"):
                        ap_res = convert_pattern(ap, require_anchor=True)
                        if ap_res is None:
                            bad_ap = True
                            break
                        group_anti.append("x " + ap_res[0])
                elif node.findall("antipattern"):
                    bad_ap = True
                if bad_ap:
                    continue
                grp = map_group(cat_id, cat_type, gid)
                for r_idx, r in enumerate(node.findall("rule"), 1):
                    if total_patterns >= limit:
                        break
                    res = convert_rule_element(r, gid, group_anti, lang)
                    if res:
                        lines, say = res
                        sub_id = (
                            f"{gid}.{r_idx}"
                            if any(line.startswith("x ") for line in lines)
                            else gid
                        )
                        add_rule(sub_id, grp, say, lines)

    out_lines = [
        f"# Converted from LanguageTool ({lang}) grammar.xml (LGPL-2.1-or-later).",
        "# Generated by tools/grammar/convert.py — do not edit by hand.",
    ]
    current_group = None
    for rid in rule_order:
        grp, say = rule_meta[rid]
        if grp != current_group:
            out_lines.append(f"group {grp}")
            current_group = grp
        out_lines.append(f"rule {rid}")
        if say:
            out_lines.append(f"say {say}")
        out_lines.extend(emitted_rules[rid])

    out_path.parent.mkdir(parents=True, exist_ok=True)
    content = "\n".join(out_lines) + "\n"
    out_path.write_text(content, encoding="utf-8", newline="\n")
    return len(rule_order), total_patterns, len(content.encode("utf-8"))


def main() -> None:
    if len(sys.argv) != 3:
        print("Usage: convert.py <lt_xml_dir> <out_dir>", file=sys.stderr)
        sys.exit(2)
    xml_dir = Path(sys.argv[1])
    out_dir = Path(sys.argv[2])
    print(f"{'lang':<6} {'rules':>7} {'patterns':>9} {'bytes':>10}")
    total_r = total_p = total_b = 0
    for lang in LANGUAGES:
        p = xml_dir / lang / "grammar.xml"
        if not p.is_file():
            print(f"{lang:<6} MISSING", file=sys.stderr)
            sys.exit(1)
        rules, pats, nbytes = convert_language(p, out_dir / f"{lang}.rules", lang)
        total_r += rules
        total_p += pats
        total_b += nbytes
        print(f"{lang:<6} {rules:>7} {pats:>9} {nbytes:>10}")
    print(f"{'TOTAL':<6} {total_r:>7} {total_p:>9} {total_b:>10}")


if __name__ == "__main__":
    main()
