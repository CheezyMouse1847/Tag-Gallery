#!/usr/bin/env python3
"""propozycje-tag — przeglądarka propozycji funkcji Tag Gallery w terminalu.

Dane: plik z pogrupowanymi pomysłami (nagłówki `#THEME <nazwa>`, potem po
jednej funkcji na linię), domyślnie ~/.local/share/propozycje-tag/propozycje.txt.
Decyzje (akceptuj/odrzuć) zapisywane w ~/.local/state/propozycje-tag/decisions.json.

Użycie interaktywne (TUI):  propozycje-tag
Tryby skryptowe:            propozycje-tag --list|--stats|--search TXT|
                            --accept N[,N...]|--reject N|--clear N|--export
"""
import json
import os
import signal
import sys
from pathlib import Path

try:
    signal.signal(signal.SIGPIPE, signal.SIG_DFL)
except Exception:
    pass

THEME_FALLBACK = "INNE"


def data_candidates():
    env = os.environ.get("PROPOZYCJE_TAG_FILE")
    out = []
    if env:
        out.append(Path(env))
    out.append(Path.home() / ".local/share/propozycje-tag/propozycje.txt")
    out.append(Path("propozycje/propozycje-900.txt"))
    out.append(Path("/tmp/opencode/propozycje-900.txt"))
    return out


def load_items():
    path = next((p for p in data_candidates() if p.is_file()), None)
    if path is None:
        print("Brak pliku propozycji. Szukane lokalizacje:", file=sys.stderr)
        for p in data_candidates():
            print(f"  {p}", file=sys.stderr)
        sys.exit(2)
    items = []
    theme = THEME_FALLBACK
    for raw in path.read_text(encoding="utf-8").splitlines():
        line = raw.strip()
        if not line:
            continue
        if line.startswith("#"):
            theme = line.lstrip("# ").strip() or THEME_FALLBACK
            continue
        items.append({"n": len(items) + 1, "theme": theme, "text": line})
    return items


def state_dir() -> Path:
    base = os.environ.get("XDG_STATE_HOME") or str(Path.home() / ".local/state")
    d = Path(base) / "propozycje-tag"
    d.mkdir(parents=True, exist_ok=True)
    return d


def load_decisions() -> dict:
    f = state_dir() / "decisions.json"
    if f.is_file():
        try:
            return {int(k): v for k, v in json.loads(f.read_text()).items()}
        except Exception:
            return {}
    return {}


def save_decisions(dec: dict) -> None:
    (state_dir() / "decisions.json").write_text(
        json.dumps({str(k): v for k, v in sorted(dec.items())}, ensure_ascii=False, indent=1)
    )


def marker(dec, n):
    v = dec.get(n)
    return {"accept": "✓", "reject": "✗"}.get(v, " ")


def filtered(items, dec, theme=None, query=None, status="all"):
    out = []
    q = (query or "").lower()
    for it in items:
        if theme and theme != "WSZYSTKIE" and it["theme"] != theme:
            continue
        if status != "all" and dec.get(it["n"], "pending") != status:
            continue
        if q and q not in it["text"].lower() and q not in it["theme"].lower():
            continue
        out.append(it)
    return out


def stats(items, dec):
    themes = []
    seen = []
    for it in items:
        if it["theme"] not in seen:
            seen.append(it["theme"])
    acc = sum(1 for v in dec.values() if v == "accept")
    rej = sum(1 for v in dec.values() if v == "reject")
    return {
        "total": len(items),
        "accept": acc,
        "reject": rej,
        "pending": len(items) - acc - rej,
        "themes": seen,
    }


def do_export(items, dec, dest_dir=None):
    dest = Path(dest_dir) if dest_dir else Path.home() / "Pobrane"
    dest.mkdir(parents=True, exist_ok=True)
    def dump(name, want):
        rows = [it for it in items if dec.get(it["n"], "pending") == want]
        f = dest / name
        with f.open("w", encoding="utf-8") as fh:
            theme = None
            for it in rows:
                if it["theme"] != theme:
                    theme = it["theme"]
                    fh.write(f"\n# {theme}\n")
                fh.write(f"{it['n']}. {it['text']}\n")
        return f, len(rows)
    fa, na = dump("propozycje-tag-akceptowane.txt", "accept")
    fr, nr = dump("propozycje-tag-odrzucone.txt", "reject")
    fp, np_ = dump("propozycje-tag-oczekujace.txt", "pending")
    return [(fa, na), (fr, nr), (fp, np_)]


def cli_main(argv):
    items = load_items()
    dec = load_decisions()
    args = argv[1:]
    if not args:
        return None  # -> TUI
    cmd = args[0]
    if cmd == "--list":
        theme = None
        status = "all"
        i = 1
        while i < len(args):
            if args[i] == "--theme" and i + 1 < len(args):
                theme = args[i + 1]; i += 2
            elif args[i] == "--status" and i + 1 < len(args):
                status = args[i + 1]; i += 2
            else:
                i += 1
        for it in filtered(items, dec, theme, None, status):
            print(f"[{marker(dec, it['n'])}] {it['n']:>4}. ({it['theme']}) {it['text']}")
        return 0
    if cmd == "--search":
        q = " ".join(args[1:])
        for it in filtered(items, dec, None, q):
            print(f"[{marker(dec, it['n'])}] {it['n']:>4}. ({it['theme']}) {it['text']}")
        return 0
    if cmd == "--stats":
        st = stats(items, dec)
        print(f"razem={st['total']} zaakceptowane={st['accept']} odrzucone={st['reject']} oczekujace={st['pending']}")
        print("kategorie:", ", ".join(st["themes"]))
        return 0
    if cmd in ("--accept", "--reject", "--clear"):
        want = {"--accept": "accept", "--reject": "reject", "--clear": None}[cmd]
        for tok in " ".join(args[1:]).replace(",", " ").split():
            try:
                n = int(tok)
            except ValueError:
                continue
            if want is None:
                dec.pop(n, None)
            else:
                dec[n] = want
        save_decisions(dec)
        st = stats(items, dec)
        print(f"zapisano. zaakceptowane={st['accept']} odrzucone={st['reject']} oczekujace={st['pending']}")
        return 0
    if cmd == "--export":
        dest = args[1] if len(args) > 1 else None
        for f, n in do_export(items, dec, dest):
            print(f"{f} ({n} pozycji)")
        return 0
    print(__doc__)
    return 2


def tui(items, dec):
    import curses

    themes = ["WSZYSTKIE"] + stats(items, dec)["themes"]
    view = {"theme": None, "query": "", "status": "all"}

    def cur_list():
        return filtered(items, dec, view["theme"] if view["theme"] != "WSZYSTKIE" else None, view["query"], view["status"])

    def run(stdscr):
        curses.curs_set(0)
        try:
            curses.start_color()
            curses.init_pair(1, curses.COLOR_GREEN, -1)
            curses.init_pair(2, curses.COLOR_RED, -1)
            curses.init_pair(3, curses.COLOR_YELLOW, -1)
        except Exception:
            pass
        lst = cur_list()
        sel = 0
        top = 0
        msg = ""

        def draw():
            h, w = stdscr.getmaxyx()
            lst2 = cur_list()
            nonlocal top, sel
            sel = max(0, min(sel, len(lst2) - 1))
            top = max(top, min(top, sel))
            if sel - top >= h - 4:
                top = sel - (h - 4) + 1
            st = stats(items, dec)
            head = f" propozycje-tag | {st['accept']}✓ {st['reject']}✗ {st['pending']}… | kat: {view['theme'] or 'WSZYSTKIE'} | szukaj: {view['query'] or '-'} | status: {view['status']} "
            stdscr.erase()
            try:
                stdscr.addstr(0, 0, head[: max(0, w - 1)], curses.A_BOLD)
                stdscr.addstr(
                    h - 2, 0,
                    (msg or "spacja=akceptuj  x=odrzuć  u=wyczyść  Enter=szczegóły  /=szukaj  c=kategoria  s=status  e=eksport  q=koniec")[: max(0, w - 1)],
                )
            except curses.error:
                pass
            for row in range(top, min(len(lst2), top + h - 4)):
                it = lst2[row]
                v = dec.get(it["n"], "pending")
                mark = {"accept": "✓", "reject": "✗"}.get(v, " ")
                line = f"[{mark}] {it['n']:>4}. ({it['theme']}) {it['text']}"
                attr = 0
                if v == "accept":
                    attr = curses.color_pair(1)
                elif v == "reject":
                    attr = curses.color_pair(2)
                if row == sel:
                    attr |= curses.A_REVERSE
                try:
                    stdscr.addstr(row - top + 1, 0, line[: max(0, w - 1)], attr)
                except curses.error:
                    pass
            stdscr.refresh()

        def detail(it):
            h, w = stdscr.getmaxyx()
            win = curses.newwin(min(h - 4, 12), max(20, w - 8), 2, 4)
            win.bkgd(" ", curses.A_REVERSE)
            text = f"#{it['n']} ({it['theme']})\n\n{it['text']}\n\n[spacja] akceptuj  [x] odrzuć  [u] wyczyść  [dowolny klawisz] zamknij"
            lines = []
            for part in text.split("\n"):
                while len(part) > w - 12:
                    lines.append(part[: w - 12]); part = part[w - 12:]
                lines.append(part)
            for i, ln in enumerate(lines[:10]):
                try:
                    win.addstr(1 + i, 2, ln)
                except curses.error:
                    pass
            win.refresh()
            win.getch()

        while True:
            draw()
            ch = stdscr.getch()
            lst = cur_list()
            if ch in (ord("q"), 27):
                break
            if ch in (curses.KEY_DOWN, ord("j")) and sel + 1 < len(lst):
                sel += 1
            elif ch in (curses.KEY_UP, ord("k")) and sel > 0:
                sel -= 1
            elif ch == curses.KEY_NPAGE:
                sel = min(len(lst) - 1, sel + 10)
            elif ch == curses.KEY_PPAGE:
                sel = max(0, sel - 10)
            elif ch == ord("g"):
                sel = 0
            elif ch == ord("G"):
                sel = max(0, len(lst) - 1)
            elif lst and ch == ord(" "):
                n = lst[sel]["n"]
                if dec.get(n) == "accept":
                    dec.pop(n, None)
                else:
                    dec[n] = "accept"
                save_decisions(dec)
            elif lst and ch == ord("x"):
                n = lst[sel]["n"]
                if dec.get(n) == "reject":
                    dec.pop(n, None)
                else:
                    dec[n] = "reject"
                save_decisions(dec)
            elif lst and ch == ord("u"):
                dec.pop(lst[sel]["n"], None)
                save_decisions(dec)
            elif lst and ch in (10, 13, curses.KEY_ENTER, curses.KEY_RIGHT):
                detail(lst[sel])
            elif ch == ord("c"):
                idx = themes.index(view["theme"]) if view["theme"] in themes else 0
                view["theme"] = themes[(idx + 1) % len(themes)]
                sel = top = 0
            elif ch == ord("s"):
                order = ["all", "pending", "accept", "reject"]
                view["status"] = order[(order.index(view["status"]) + 1) % len(order)]
                sel = top = 0
            elif ch == ord("/"):
                curses.echo()
                h, w = stdscr.getmaxyx()
                try:
                    stdscr.addstr(h - 1, 0, "szukaj: ")
                    q = stdscr.getstr(h - 1, 8, max(1, w - 10)).decode("utf-8", "ignore").strip()
                except Exception:
                    q = ""
                curses.noecho()
                view["query"] = q
                sel = top = 0
            elif ch == ord("e"):
                paths = do_export(items, dec)
                msg = "wyeksportowano: " + ", ".join(str(p.name) for p, _ in paths)
            elif ch == ord("r"):
                msg = "odświeżono listę"
                sel = top = 0

    curses.wrapper(run)


def main():
    if not sys.stdout.isatty() and len(sys.argv) <= 1:
        items = load_items()
        dec = load_decisions()
        st = stats(items, dec)
        print(f"propozycje-tag: {st['total']} propozycji (zaakceptowane={st['accept']}, odrzucone={st['reject']}). Uruchom w terminalu interaktywnie albo z --help/--stats.")
        return 0
    rc = cli_main(sys.argv)
    if rc is None:
        items = load_items()
        dec = load_decisions()
        try:
            tui(items, dec)
        except ImportError:
            print("Brak curses — używaj trybów --list/--search/--accept/--reject/--stats/--export.")
            return 1
        return 0
    return rc


if __name__ == "__main__":
    sys.exit(main())
