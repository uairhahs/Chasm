#!/usr/bin/env bash
# Render Chasm's built-in theme (the images compiled into chasm.efi, used for
# whatever a config's theme doesn't provide) from svg/ into png/.
#   ./render.sh                 icons, selections and pointer
#   ./render.sh <Saira.ttf>     also the font strip (png/font.png)
# Sizes are the largest the layout asks for on a HiDPI screen; chasm scales
# down from them. Needs rsvg-convert (re-runs itself in nix shell) and uv.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
if ! command -v rsvg-convert >/dev/null; then
    exec nix shell nixpkgs#librsvg -c "$0" "$@"
fi
for f in "$here"/svg/*.svg; do
    name="$(basename "$f" .svg)"
    case "$name" in
        os_*)            size=256 ;;   # big icon, 2x
        selection_big)   size=288 ;;   # big tile = icon * 9/8
        selection_small) size=128 ;;   # small tile = icon * 4/3
        wordmark)        # emblem and wordmark over the entry row, 2x
            rsvg-convert -h 256 "$f" -o "$here/png/$name.png"; continue ;;
        *)               size=96 ;;    # tools and pointer, 2x
    esac
    rsvg-convert -w "$size" -h "$size" "$f" -o "$here/png/$name.png"
done
if [[ $# -ge 1 ]]; then
    uv run --no-project --with pillow==11.* python -I "$here/font.py" "$1" "$here/png/font.png"
fi
echo "rendered to $here/png"
