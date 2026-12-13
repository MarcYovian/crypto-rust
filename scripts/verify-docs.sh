#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

FAIL=0

echo "[1/4] Checking AGENTS.md budget (<= 150 lines, <= 4096 bytes)..."
LINES=$(wc -l < AGENTS.md)
BYTES=$(wc -c < AGENTS.md)
if [ "$LINES" -gt 150 ] || [ "$BYTES" -gt 4096 ]; then
  echo "[FAIL] AGENTS.md exceeds budget: ${LINES} lines, ${BYTES} bytes (max 150 lines, 4096 bytes)"
  FAIL=1
else
  echo "[OK] AGENTS.md: ${LINES} lines, ${BYTES} bytes"
fi

echo "[2/4] Checking relative Markdown links across README.md, AGENTS.md, and docs/..."
python3 - <<'PY' || FAIL=1
import os, re, sys
from pathlib import Path

root = Path(".").resolve()
md_files = [Path("README.md"), Path("AGENTS.md")] + sorted(Path("docs").rglob("*.md"))
link_re = re.compile(r'\[[^\]]*\]\(([^)]+)\)')
broken = []

for md in md_files:
    text = md.read_text(encoding="utf-8")
    in_code = False
    for lineno, line in enumerate(text.splitlines(), 1):
        if line.strip().startswith("```"):
            in_code = not in_code
            continue
        if in_code:
            continue
        for match in link_re.finditer(line):
            target = match.group(1).strip()
            if target.startswith(("http://", "https://", "mailto:", "#")):
                continue
            target_path = target.split("#", 1)[0].split("?", 1)[0]
            if not target_path:
                continue
            resolved = (md.parent / target_path).resolve()
            if not resolved.exists():
                broken.append(f"{md}:{lineno} -> {target}")

if broken:
    print("[FAIL] Broken relative Markdown links:")
    for item in broken:
        print(f"  - {item}")
    sys.exit(1)
print(f"[OK] All relative Markdown links valid across {len(md_files)} files")
PY

echo "[3/4] Checking OpenAPI YAML syntax & route parity with src/routes/api.rs..."
python3 - <<'PY' || FAIL=1
import re, sys
from pathlib import Path

api_rs = Path("src/routes/api.rs").read_text(encoding="utf-8")
openapi_text = Path("docs/contracts/openapi.yaml").read_text(encoding="utf-8")

try:
    import yaml
    doc = yaml.safe_load(openapi_text)
    assert isinstance(doc, dict) and "paths" in doc, "Missing top-level paths key"
except ImportError:
    pass
except Exception as exc:
    print(f"[FAIL] Invalid YAML in docs/contracts/openapi.yaml: {exc}")
    sys.exit(1)

route_re = re.compile(r'route\.(get|post|put|patch|delete)\(\s*"([^"]+)"')
missing = []
found = 0
for method, path in route_re.findall(api_rs):
    full_path = f"/api{path}" if path == "/version" else f"/api/v1{path}"
    found += 1
    if f"  {full_path}:" not in openapi_text:
        missing.append(f"{method.upper()} {full_path}")

if missing:
    print("[FAIL] Routes in src/routes/api.rs missing from docs/contracts/openapi.yaml:")
    for m in missing:
        print(f"  - {m}")
    sys.exit(1)
print(f"[OK] Valid OpenAPI YAML; all {found} route registrations in src/routes/api.rs are present in docs/contracts/openapi.yaml")
PY

echo "[4/4] Checking zero em-dash/en-dash in core docs..."
python3 - <<'PY' || FAIL=1
import sys
from pathlib import Path

files = [
    Path("AGENTS.md"),
    Path("README.md"),
    Path("docs/INDEX.md"),
    Path("docs/ARCHITECTURE.md"),
    Path("docs/GLOSSARY.md"),
    *sorted(Path("docs/adr").glob("*.md")),
    *sorted(Path("docs/guides").glob("*.md")),
    *sorted(Path("docs/contracts").glob("*.md")),
]
hits = []
for f in files:
    text = f.read_text(encoding="utf-8")
    for lineno, line in enumerate(text.splitlines(), 1):
        if "\u2014" in line or "\u2013" in line:
            hits.append(f"{f}:{lineno}")

if hits:
    print("[FAIL] Found em-dash/en-dash in core docs:")
    for h in hits:
        print(f"  - {h}")
    sys.exit(1)
print(f"[OK] Zero em-dash/en-dash across {len(files)} core doc files")
PY

exit "$FAIL"
