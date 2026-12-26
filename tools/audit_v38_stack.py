#!/usr/bin/env python3
"""Check NoteTypeSys source, bundled assets, workspace consistency, and single-source release version."""
from pathlib import Path
import re
import sys
import xml.etree.ElementTree as ET

try:
    import tomllib  # Python 3.11+
except ModuleNotFoundError:
    tomllib = None

ROOT = Path(__file__).resolve().parents[1]
errors = []


def read_cargo_version(path: Path) -> str:
    text = path.read_text(encoding="utf-8")
    if tomllib is not None:
        return tomllib.loads(text)["package"]["version"]
    m = re.search(r'(?m)^version\s*=\s*"([^"]+)"', text)
    return m.group(1) if m else ""


def read_workspace_members(path: Path) -> list[str]:
    text = path.read_text(encoding="utf-8")
    if tomllib is not None:
        return list(tomllib.loads(text).get("workspace", {}).get("members", []))
    m = re.search(r'(?ms)^\[workspace\].*?members\s*=\s*\[(.*?)\]', text)
    return re.findall(r'"([^"]+)"', m.group(1)) if m else []


version = read_cargo_version(ROOT / "Cargo.toml")
members = read_workspace_members(ROOT / "Cargo.toml")

readme_text = (ROOT / "README.md").read_text(encoding="utf-8")
short = version.removesuffix(".0")
if f"v{version}" not in readme_text and f"v{short}" not in readme_text:
    errors.append(f"README.md does not mention current version v{version}")

notebro_svgs = sorted((ROOT / "assets/notebro").glob("notebro-*.svg"))
if len(notebro_svgs) != 20:
    errors.append(f"Expected 20 Notebro mood SVGs in assets/notebro, found {len(notebro_svgs)}")

for member in ["."] + members:
    ct = ROOT / member / "Cargo.toml"
    txt = ct.read_text(encoding="utf-8")
    if 'rust-version = "1.95"' not in txt:
        errors.append(f"Missing rust-version = \"1.95\" in {ct.relative_to(ROOT)}")

for required in ("installer/NoteTypeSys.iss", "scripts/build_v38.ps1", "scripts/build.ps1", "scripts/sign_release.ps1", "deny.toml"):
    if not (ROOT / required).is_file():
        errors.append(f"Missing packaging file: {required}")

if errors:
    print("\n".join(errors), file=sys.stderr)
    sys.exit(1)
print(f"NoteTypeSys v{version}: the source is complete.")
