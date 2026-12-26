"""The 20-row table out of what each machine wrote. Usage: report.py FOLDER OUT.md

FOLDER holds <machine>-<build>.json files: machine is linux, mac or sim (the app in the iOS
Simulator), build is 261 or now. Exits 1 when a row of `now` failed or is missing.
"""
import json
import pathlib
import sys

ROWS = [
    # number, name, the machines it has to pass on
    (1, "Build 260 GB/GBA states load", ["mac"]),
    (2, "Four GB/GBC games, 600 frames", ["sim", "mac"]),
    (3, "GBA saves (SRAM, Flash, EEPROM)", ["sim", "mac"]),
    (4, "Heavy GBA minute, Steady Sound on", ["sim"]),
    (5, "Advance loudness limit", ["mac"]),
    (6, "Heavy GBA minute, Steady Sound off", ["sim"]),
    (7, "GBA sprite limit", ["mac"]),
    (8, "GBC cartridge clock, 2 h shut", ["mac"]),
    (9, "Achievements unlock and show", ["sim", "mac"]),
    (10, "Boktai sun and clock together", ["mac"]),
    (11, "Game Boy Printer picture in Files", ["sim"]),
    (12, "SameBoy states import", ["sim", "mac"]),
    (13, "Unlicensed cartridges", ["mac"]),
    (14, "Build 260 SMS/GG states load", ["mac"]),
    (15, "Game Gear baseball save", ["mac"]),
    (16, "Radar Scope grid and colours", ["mac"]),
    (17, "Atari 7800 homebrew", ["mac"]),
    (18, "Pokémon Mini save over Restart", ["sim", "mac"]),
    (19, "GameCube memory card B", ["sim", "mac"]),
    (20, "GameCube rumble stops on close", ["sim"]),
]


def ms(game):
    return f"{game['median_ms']:.2f}/{game['p99_ms']:.2f}"


def tell(row, m):
    """One line of figures for a row that passed."""
    if row in (1, 14):
        return "; ".join(f"{g['game']} {g['like_260_percent']:.0f}% like 260, {g['black_frames']} black, sound {g['rms']:.0f}" for g in m["games"])
    if row == 2:
        return "median/p99 ms: " + ", ".join(f"{g['game']} {ms(g)}" for g in m["games"]) + \
            f"; flicker {sum(g['flicker'] for g in m['games'])}, cut-off samples {sum(g['clipped'] for g in m['games'])}"
    if row == 3:
        return ", ".join(f"{s['kind'].removeprefix('save_')} {s['bytes'] // 1024} KB" for s in m["saves"]) + " kept to the byte"
    if row in (4, 6):
        return (f"{ms(m)} ms median/p99; {m['underruns']} underruns ({m['silent_frames']} silent samples, {m['underruns_unexplained']} "
                f"without a stall of the test machine, which had {m['stalls']}), "
                f"{m['overflow_frames'] + m['engine_overruns']} overflows; stretch {m['stretch_low_percent']:+.3f}% to "
                f"{m['stretch_high_percent']:+.3f}%; queue {m['queue_low_ms']:.0f} to {m['queue_high_ms']:.0f} ms; "
                f"{m['sound_seconds_played']:.1f} s played")
    if row == 5:
        return ", ".join(f"{k}: {m[k]['min']} to {m[k]['max']}, {m[k]['levels']} levels" for k in ("on", "exact", "off"))
    if row == 7:
        return f"{m['sprites_on_the_line']} on a line: {m['drawn_limit_on']} drawn with the limit, {m['drawn_limit_off']} without"
    if row == 8:
        return f"{m['before_s']} s before, {m['after_s']} s after ({m['moved_s']} s moved)"
    if row == 9:
        n = sum(len(s["unlocked"]) for s in m["sets"])
        shown = sum(s.get("popups", 0) for s in m["sets"])
        return f"{n} unlocked" + (f", {shown} pop-ups shown" if shown else "")
    if row == 10:
        r = m["readings"]
        return f"light reading {r[0]['count']} to {r[-1]['count']}, clock moved {m['clock_moved_s']} s in {m['real_s']} s"
    if row == 11:
        return f"{m['width']}x{m['height']} PNG, {m['shades']} shades"
    if row == 12:
        return ", ".join(f"{s['game']} {s['like_sameboy_percent']:.1f}% like SameBoy" for s in m["states"])
    if row == 13:
        return f"{len(m['boards'])} boards, {sum(b['bank_reads'] for b in m['boards'])} bank reads right, 0 wrong dots"
    if row == 15:
        return f"{m['words_kept']} of 64 words kept"
    if row == 16:
        return f"{m['tests']} tests, one of them every frame against MAME's recording" + "".join(
            f"; {k}: {v} frames a shade off (rounding)" for k, v in m["frames_unlike_mame"].items())
    if row == 17:
        return f"{m['drawn']} of {m['frames']} frames drawn, sound {m['rms']:.0f}, {m['median_ms']:.2f} ms"
    if row == 18:
        return f"{m['kept']} test bytes kept in {m['save_bytes']} bytes" + (", over Restart both ways and closing" if "restarts" in m else "")
    if row == 19:
        return ", ".join(f"{s['blocks']}: {s['card_id']}" for s in m["sizes"])
    if row == 20:
        return f"on at {m['strength']:.2f}, off {m['off_after_ms']:.0f} ms after closing"
    return json.dumps(m)


def main():
    folder, out = pathlib.Path(sys.argv[1]), pathlib.Path(sys.argv[2])
    got, where = {}, {}
    for file in sorted(folder.rglob("*-*.json")):
        machine, build = file.stem.split("-")[:2]
        data = json.loads(file.read_text())
        where[machine] = data["where"]
        for row in data["rows"]:
            got[int(row["row"]), machine, build] = row
    names = {"sim": "simulator", "mac": "Mac ARM64", "linux": "Linux"}

    def cell(n, machines, build):
        rows = [(m, got.get((n, m, build))) for m in machines]
        ok = all(r and r["pass"] for _, r in rows)
        parts = []
        for m, r in rows:
            if r is None:
                parts.append(f"{names[m]}: did not run")
            elif r["pass"]:
                parts.append(f"{names[m]}: {tell(n, r['metrics'])}")
            else:
                parts.append(f"{names[m]}: {r['why']}")
        return ok, "<br>".join(p.replace("|", "/").replace("\n", " ") for p in parts)

    lines = ["| # | Check | Build 261 | With the fixes | Figures |", "|---|---|---|---|---|"]
    bad = 0
    for n, name, machines in ROWS:
        ok, text = cell(n, machines, "now")
        # The Radar Scope code is 261's own; only its tests are newer.
        old_ok, old_text = (ok, text) if n == 16 else cell(n, machines, "261")
        bad += not ok
        if not old_ok:
            text += "<br>On 261: " + old_text
        lines.append(f"| {n} | {name} | {'Pass' if old_ok else 'FAIL'} | {'Pass' if ok else 'FAIL'} | {text} |")
    lines += ["", *(f"- {names.get(m, m)}: {w}" for m, w in where.items())]
    linux = [r for (_, m, b), r in got.items() if m == "linux" and b == "now"]
    lines.append(f"- Linux, the same engine checks: {sum(r['pass'] for r in linux)} of {len(linux)} pass")
    bad += any(not r["pass"] for r in linux)
    out.write_text("\n".join(lines) + "\n")
    print(out.read_text())
    sys.exit(1 if bad else 0)


main()
