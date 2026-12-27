#!/usr/bin/env python3
"""Generuje web/dict.js (window.TG_DICT + TG_STOPWORDS) z kuratorowanych
słowników Rust: POLISH_ALIASES + ENGLISH_ALIASES (src/tag_data.rs) oraz
CURATED_PL2_ALIASES (src/tag_data_generated.rs). Uruchamiać po zmianach
w słownikach: python3 scripts/gen-web-dict.py
"""
import json
import pathlib
import re

ROOT = pathlib.Path(__file__).resolve().parent.parent
PAIR = re.compile(r'\("((?:[^"\\]|\\.)*)",\s*"((?:[^"\\]|\\.)*)"\)')
SECTION = re.compile(r'pub static (\w+)[^=]*=\s*&\[', re.S)


def unescape(s: str) -> str:
    return (s.replace('\\"', '"').replace('\\n', '\n')
             .replace('\\t', '\t').replace('\\\\', '\\'))


def extract(path: pathlib.Path, wanted: set) -> dict:
    text = path.read_text(encoding='utf-8')
    out = {}
    for m in SECTION.finditer(text):
        name = m.group(1)
        if name not in wanted:
            continue
        start = m.end()
        # pairs until the closing "];" of this static
        end = text.find('];', start)
        for pm in PAIR.finditer(text[start:end]):
            key = unescape(pm.group(1)).strip().lower()
            val = unescape(pm.group(2)).strip()
            if key and val and key not in out:
                out[key] = val
    return out


def main() -> None:
    merged = {}
    merged.update(extract(ROOT / 'src/tag_data.rs', {'POLISH_ALIASES', 'ENGLISH_ALIASES'}))
    for k, v in extract(ROOT / 'src/tag_data_generated.rs', {'CURATED_PL2_ALIASES'}).items():
        merged.setdefault(k, v)
    stopwords = ["z", "ze", "w", "na", "i", "do", "od", "po", "za", "przy", "nad", "pod",
                 "przed", "miedzy", "sie", "nie", "jest", "to", "oraz", "lub", "albo",
                 "the", "a", "an", "in", "on", "at", "of", "with", "by", "and", "or", "is", "are"]
    out = ROOT / 'web/dict.js'
    payload = json.dumps(merged, ensure_ascii=False, sort_keys=True, separators=(',', ':'))
    out.write_text(
        "// Wygenerowane przez scripts/gen-web-dict.py z src/tag_data.rs + CURATED_PL2_ALIASES.\n"
        f"window.TG_DICT={payload};\n"
        f"window.TG_STOPWORDS={json.dumps(stopwords)};\n",
        encoding='utf-8')
    print(f"dict.js: {len(merged)} wpisów, {out.stat().st_size} B")


if __name__ == '__main__':
    main()
