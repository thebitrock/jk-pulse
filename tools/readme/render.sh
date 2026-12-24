#!/bin/sh
# Renders docs/img/readme/ from the window's demo shots (see README.md here).
# Usage: tools/readme/render.sh [SHOTS]
# SHOTS: the folder of an earlier shot run (tools/shots.sh or JKPULSE_SHOTS); without it the debug
# build takes the shots first, off the desktop.
set -eu
# SHOTS as the caller wrote it, before the cd.
shots=${1:+$(realpath "$1")}
cd "$(dirname "$0")/../.."
out=docs/img/readme
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
if [ -z "$shots" ]; then
    shots=$tmp/shots
    tools/shots.sh "$shots" show-
fi

# A shot ($1, a PNG, or a PPM of the old way) resized to $2's width, its top $2 (W x H) kept, as a
# PNG $3. The window asks for 1280 x 860 pt; a screen may clamp it (here to 16:10), so only the
# width is relied on.
shot() {
    f=$shots/$1.png
    [ -f "$f" ] || f=$shots/$1.ppm
    magick "$f" -filter Lanczos -resize "${2%x*}x" -gravity North \
        -crop "$2+0+0" +repage -strip -define png:compression-level=9 "$3"
}

for l in en uk; do
    mkdir -p "$out/$l"
    # Only the `show-` shots: charging, no fault (`showcase_telemetry` in src/gui/shots.rs).
    # The hero: the Overview (charging, balancing; its cards only) in front of the Cells, dark.
    shot "show-overview-light-$l" 880x400 "$tmp/front.png"
    shot "show-cells-dark-$l" 800x500 "$tmp/back.png"
    sed -e "s|class=\"LANG\"|class=\"$l\"|" -e "s|\"FRONT\"|\"file://$tmp/front.png\"|" \
        -e "s|\"BACK\"|\"file://$tmp/back.png\"|" tools/readme/hero.html > "$tmp/hero.html"
    google-chrome --headless=new --no-first-run --user-data-dir="$tmp/chrome" \
        --allow-file-access-from-files --default-background-color=00000000 \
        --force-device-scale-factor=1 --hide-scrollbars --window-size=1600,870 \
        --screenshot="$tmp/hero.png" "file://$tmp/hero.html" 2>/dev/null
    magick "$tmp/hero.png" -strip -define png:compression-level=9 "$out/hero-$l.png"

    # Light and dark: two pages that fill the window (the Cells page leaves a third empty).
    shot "show-edit-settings-light-$l" 1280x800 "$out/$l/light.png"
    shot "show-device-dark-$l" 1280x800 "$out/$l/dark.png"

    # The pages, 2.5 s each, one palette (as FlatJack's screen.gif). The concat demuxer drops
    # the last entry's duration, so the last file is listed twice.
    : > "$tmp/list.txt"
    n=0
    for s in overview cells status edit-settings device svc-right-service charts two-devices; do
        n=$((n + 1))
        shot "show-$s-light-$l" 1280x800 "$tmp/$n.png"
        printf "file '%s'\nduration 2.5\n" "$tmp/$n.png" >> "$tmp/list.txt"
    done
    printf "file '%s'\n" "$tmp/$n.png" >> "$tmp/list.txt"
    ffmpeg -v error -y -f concat -safe 0 -i "$tmp/list.txt" \
        -vf "split[a][b];[a]palettegen=stats_mode=full[p];[b][p]paletteuse=dither=none" \
        -loop 0 "$out/pages-$l.gif"
done
ls -l "$out" "$out/en" "$out/uk"
