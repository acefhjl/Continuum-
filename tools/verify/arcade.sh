#!/usr/bin/env bash
# Radar Scope (row 16): the unit tests of its grid, glow and stars, and its test program held
# against MAME's recorded run. No game's own files are used.
# Usage: arcade.sh OUT.json
set -uo pipefail
root="$(cd "$(dirname "$0")/../.." && pwd)"
out="$1"
log="$(mktemp)"
cd "$root/cores/continuum-arcade"
cargo test --release --lib radar 2>&1 | tee "$log"
status=${PIPESTATUS[0]}
cargo test --release --test dkong_board every_frame 2>&1 | tee -a "$log"
[ "${PIPESTATUS[0]}" = 0 ] || status=1
python3 -I - "$log" "$out" "$status" "$(uname -sm)" <<'PY'
import json, re, sys
log, out, status, machine = sys.argv[1:]
tests = re.findall(r"^test (\S+) \.\.\. (\w+)", open(log).read(), re.M)
passed = [t.split("::")[-1] for t, r in tests if r == "ok"]
failed = [t.split("::")[-1] for t, r in tests if r != "ok"]
row = {"row": "16", "name": "Radar Scope grid, glow and stars", "pass": status == "0" and len(passed) >= 6}
if row["pass"]:
    row["metrics"] = {"tests": len(passed), "names": passed}
else:
    row["why"] = f"{len(passed)} passed, failed: {failed}"
json.dump({"where": machine, "rows": [row]}, open(out, "w"), indent=1)
PY
exit "$status"
