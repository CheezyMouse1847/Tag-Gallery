#!/usr/bin/env python3
"""Generuje DictData.swift (statyczny slownik PL->EN) dla natywnej aplikacji
iOS (standalone: tlumaczenie zapytan na telefonie, bez serwera PC).
Zrodlo: web/dict.js (window.TG_DICT) — regenerowac po zmianach w slowniku:
python3 scripts/gen-web-dict.py && python3 scripts/gen-ios-dict.py
"""
import json
import pathlib
import re

ROOT = pathlib.Path(__file__).resolve().parent.parent
dict_js = (ROOT / "web/dict.js").read_text(encoding="utf-8")
m = re.search(r"TG_DICT=(\{.*?\});", dict_js, re.S)
assert m, "brak TG_DICT w web/dict.js"
d = json.loads(m.group(1))

out = ROOT / "ios/TagGalleryiOS/Sources/TagGalleryiOS/DictData.swift"
lines = [
    "// Wygenerowane przez scripts/gen-ios-dict.py z web/dict.js — nie edytowac recznie.",
    "import Foundation",
    "",
    "enum DirectDictionary {",
    "    static let entries: [String: String] = [",
]
for k in sorted(d):
    lines.append(f"        {json.dumps(k, ensure_ascii=False)}: {json.dumps(d[k], ensure_ascii=False)},")
lines += ["    ]", "}", ""]
out.write_text("\n".join(lines), encoding="utf-8")
print(f"DictData.swift: {len(d)} wpisow, {out.stat().st_size} B")
