#!/usr/bin/env bash
# Proves that our blueprint strings work in the real, official headless servers of Factorio 2.0 and 2.1 (in parallel).
# Usage: tools/game_test.sh DIR
#   DIR/NAME.txt   a blueprint string or a blueprint book string
#   DIR/NAME.rows  first line = names of the tiles joined by commas, then the whole expected picture
#                  ('.' empty, '#' the first tile, then a to z and A to Z)
# Every pair is imported, its stored tiles are compared with the picture, then it is really built and the ground
# is compared too (tools/game_test/control.lua). Exit code 0 only if everything passes.
# MODS=DIR also turns on the unpacked mods in DIR (each in a folder with the name of the mod).
# SPACE_AGE=1 also turns on the official expansion mods, for their tiles.
# Servers are downloaded once to ~/.cache/factorio-headless.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
[ $# = 1 ] && [ -d "$1" ] || { echo "usage: $0 DIR   (with NAME.txt + NAME.rows pairs)" >&2; exit 2; }
CACHE="$HOME/.cache/factorio-headless"
TMP="$(mktemp -d)"; trap 'rm -rf "$TMP"' EXIT
VERSIONS=("2.0.77" "2.1.28")

python3 - "$1" "$TMP/cases.lua" <<'P'
import json, pathlib, sys
src, out, bad = pathlib.Path(sys.argv[1]), [], []
LETTERS = "#abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ"
q = lambda s: json.dumps(s, ensure_ascii=False)
names = sorted({p.name.rsplit(".", 1)[0] for p in src.iterdir() if p.suffix in (".txt", ".rows")})
for n in names:
    txt, rows = src / (n + ".txt"), src / (n + ".rows")
    if not txt.exists() or not rows.exists():
        bad.append(f"{n}: .txt or .rows is missing"); continue
    tiles, *pic = rows.read_text().split()
    tiles = tiles.split(",")
    if not pic or len({len(r) for r in pic}) != 1 or set("".join(pic)) - set("." + LETTERS[:len(tiles)]) or not set("".join(pic)) - {"."}:
        bad.append(f"{n}.rows: needs tile names, then equally long rows of . and letters of the tiles, at least one tile"); continue
    out.append("{name=%s,tiles={%s},text=%s,rows={%s}}" % (q(n), ",".join(f"[{ord(l)}]={q(t)}" for l, t in zip(LETTERS, tiles)), q("".join(txt.read_text().split())), ",".join(map(q, pic))))
if not names: bad.append("no NAME.txt + NAME.rows pairs in " + str(src))
if bad: sys.exit("FAIL " + "\nFAIL ".join(bad))
pathlib.Path(sys.argv[2]).write_text("return {\n" + ",\n".join(out) + "\n}\n")
P
CASES=$(grep -c '^{name=' "$TMP/cases.lua")

run() { # version
  local v=$1 major=${1%.*} d="$TMP/$1" game="$CACHE/$1" dlc=false m mods=""
  if [ "${SPACE_AGE:-0}" = 1 ]; then dlc=true; fi
  mkdir -p "$d/mods/zz-tile-art-test"
  printf '[path]\nread-data=%s/data\nwrite-data=%s\n' "$game" "$d" > "$d/config.ini"
  cp "$ROOT/tools/game_test/control.lua" "$TMP/cases.lua" "$d/mods/zz-tile-art-test/"
  echo "{\"name\":\"zz-tile-art-test\",\"version\":\"0.0.1\",\"title\":\"t\",\"author\":\"t\",\"factorio_version\":\"$major\",\"dependencies\":[\"base\"]}" > "$d/mods/zz-tile-art-test/info.json"
  for m in space-age quality elevated-rails recycler; do
    if [ -d "$game/data/$m" ]; then mods="$mods{\"name\":\"$m\",\"enabled\":$dlc},"; fi
  done
  for m in ${MODS:+"$MODS"/*/}; do
    m=$(basename "$m"); cp -r "$MODS/$m" "$d/mods/$m"; mods="$mods{\"name\":\"$m\",\"enabled\":true},"
    # the same mod in both versions of the game
    sed -i -E "s/(\"factorio_version\": *)\"[0-9.]+\"/\1\"$major\"/" "$d/mods/$m/info.json"
  done
  echo "{\"mods\":[${mods}{\"name\":\"base\",\"enabled\":true}]}" > "$d/mods/mod-list.json"
  # the whole test runs in on_init, so creating the map is enough
  timeout 60 "$game/bin/x64/factorio" --config "$d/config.ini" --mod-directory "$d/mods" --create "$d/t.zip" > "$d/log" 2>&1 || true
  sed -n 's/^.*TEST \(PASS\|FAIL\|INFO\)/  \1/p' "$d/log" > "$d/result"
  local passed; passed=$(grep -c '^  PASS' "$d/result" || true)
  if grep -q 'TEST END' "$d/log" && ! grep -q '^  FAIL' "$d/result" && [ "$passed" = "$CASES" ]; then
    { echo "OK   $v: $passed of $CASES passed"; cat "$d/result"; } > "$d/report"
  else
    { echo "FAIL $v: $passed of $CASES passed"; cat "$d/result"
      if ! grep -q 'TEST END' "$d/log"; then echo "  the test did not finish:"; grep -E -A6 'Error|error:' "$d/log" | head -12 || tail -5 "$d/log"; fi
    } > "$d/report"
    return 1
  fi
}

for v in "${VERSIONS[@]}"; do
  if [ ! -x "$CACHE/$v/bin/x64/factorio" ]; then
    mkdir -p "$TMP/dl" "$CACHE"
    curl -sfL "https://factorio.com/get-download/$v/headless/linux64" | tar xJ -C "$TMP/dl"
    mv "$TMP/dl/factorio" "$CACHE/$v"
  fi
done
pids=()
for v in "${VERSIONS[@]}"; do run "$v" & pids+=($!); done
rc=0; for p in "${pids[@]}"; do wait "$p" || rc=1; done
for v in "${VERSIONS[@]}"; do cat "$TMP/$v/report" 2>/dev/null || { echo "FAIL $v: no report"; rc=1; }; done
exit $rc
