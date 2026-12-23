#!/bin/sh
# Takes the window's demo shots off the desktop, as PNGs.
# Usage: tools/shots.sh DIR [NAME...]   only the shots whose names contain a NAME; without one, all.
# The debug build draws them in a headless compositor of its own (mutter, which comes with
# GNOME): no window on the desktop, and runs side by side do not see each other.
set -eu
[ $# -ge 1 ] || { echo "usage: tools/shots.sh DIR [NAME...]" >&2; exit 2; }
mkdir -p "$1"
out=$(realpath "$1")
shift
only=$(IFS=,; echo "$*")

for tool in mutter dbus-run-session magick; do
    command -v "$tool" >/dev/null && continue
    echo "tools/shots.sh needs $tool. The old way, a window on the desktop (slow), PPM files:" >&2
    echo "  JKPULSE_NO_BLUETOOTH=1 JKPULSE_SHOTS=DIR JKPULSE_SHOTS_ONLY=NAME,NAME" \
        "./target/debug/jkpulse" >&2
    exit 1
done

cd "$(dirname "$0")/.."
cargo build
bin=$(realpath "${CARGO_TARGET_DIR:-target}/debug/jkpulse")

# The PPMs and the compositors' sockets, apart from any other run's and from the desktop's.
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
trap 'exit 1' INT TERM
mkdir "$tmp/ppm"

# One compositor with the shots named $2, its own files in $tmp/$1. The time limits are in
# seconds: the program's, then the compositor's, should it hang. mutter's own exit status does
# not tell the program's, so that one goes into a file.
take() {
    mkdir -m 700 "$tmp/$1"
    env -u DISPLAY -u WAYLAND_DISPLAY XDG_RUNTIME_DIR="$tmp/$1" \
        JKPULSE_NO_BLUETOOTH=1 JKPULSE_SHOTS="$tmp/ppm" JKPULSE_SHOTS_ONLY="$2" \
        dbus-run-session -- timeout -k 5 630 \
        mutter --headless --wayland --no-x11 --virtual-monitor 1700x1000 -- \
        sh -c 'timeout -k 5 600 "$1"; echo $? > "$2"' sh "$bin" "$tmp/$1/status" \
        > "$tmp/$1.log" 2>&1 || true
}

# All of them: four at once, by the theme and language every shot's name ends with.
if [ -n "$only" ]; then
    parts=named
    take named "$only"
else
    parts="light-en light-uk dark-en dark-uk"
    for p in $parts; do take "$p" "$p" & done
    wait
fi

n=0
for f in "$tmp"/ppm/*.ppm; do
    [ -e "$f" ] || break
    n=$((n + 1))
done
[ "$n" -eq 0 ] || magick mogrify -format png -path "$out" "$tmp"/ppm/*.ppm
failed=
for p in $parts; do
    status=$(cat "$tmp/$p/status" 2>/dev/null || echo none)
    [ "$status" = 0 ] && continue
    failed="$failed $p: $status"
    tail -n 20 "$tmp/$p.log" >&2
done
if [ -n "$failed" ] || [ "$n" -eq 0 ]; then
    echo "tools/shots.sh: $n pictures in $out; failed:${failed:- no shot by that name}" \
        "(124: time limit)" >&2
    exit 1
fi
echo "$n pictures in $out"
