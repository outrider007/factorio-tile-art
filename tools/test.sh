#!/usr/bin/env bash
# All checks: formatting, lints, tests, the page in a real browser (tools/ui_test.py), then blueprints from the
# program and from the page in the real game (tools/game_test.sh). `FAST=1` leaves the page out.
# Uses examples/ship.png and, when they exist, the private pictures in local/images.
set -euo pipefail
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"
cargo fmt --check
cargo clippy --all-targets --quiet -- -D warnings
cargo test --quiet
python3 tools/licenses.py --check
cargo build --quiet

TMP="$(mktemp -d)"; trap 'rm -rf "$TMP"' EXIT
if [ -z "${FAST:-}" ]; then
  (cd crates/web && trunk build --release --quiet)
  tools/ui_test.py "$TMP/page"
  # colors.txt from the page uses the mod Color Coding, see MODS in tools/game_test.sh
  for e in txt rows; do cp "$TMP/page/game/drawing.$e" "$TMP/page-drawing.$e" 2>/dev/null || true; done
fi
make() { # name, picture, options
  local name=$1 picture=$2; shift 2
  target/debug/tile-art make "$picture" "$@" --out "$TMP/$name.txt" --rows "$TMP/$name.rows" 2>/dev/null
}
make ship examples/ship.png --preset ship
make detail examples/ship.png --preset ship-detail --tile refined-hazard-concrete-right
make book examples/ship.png --preset outline --part 32 --tile stone-path
make landfill examples/ship.png --preset photo --width 90 --tile landfill
for f in local/images/*; do
  [ -f "$f" ] || continue
  n=$(basename "${f%.*}")
  case $n in logo*) preset=logo ;; *) preset=ship-detail ;; esac
  make "own-$n" "$f" --preset $preset
  make "own-$n-book" "$f" --preset $preset --part 50
done
make colors examples/ship.png --preset color-ship
make colors-book examples/ship.png --preset color-photo --part 40
tools/game_test.sh "$TMP"
