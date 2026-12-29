#!/bin/sh
# Dragging, with the real pointer (WebDriver can't take part in a desktop drag):
#   xvfb-run -a dbus-run-session -- sh files/e2e/drag.sh path/to/zima-files      (as an ordinary user; needs xdotool and openbox)
set -u; export LC_ALL=C.UTF-8
[ "$(id -u)" != 0 ] || { echo "Run this as an ordinary user"; exit 1; }
bin=$(realpath "$1"); HOME=$(mktemp -d); export HOME; unset XDG_CONFIG_HOME XDG_DATA_HOME XDG_CACHE_HOME
mkdir -p "$HOME/A" "$HOME/B"; echo 1 > "$HOME/one.txt"; echo 2 > "$HOME/two.txt"; echo 3 > "$HOME/three.txt"
"$bin" "$HOME" > /dev/null 2>&1 & app=$!
w=$(xdotool search --sync --onlyvisible --name "Zima Files" | tail -1); sleep 2.5
eval "$(xdotool getwindowgeometry --shell "$w")"
row() { echo $((X + 330)) $((Y + 134 + 34 * $1)); }                      # A B one three two
drag() { # from to [key]
  xdotool mousemove $(row "$1") mousedown 1; set -- $(row "$1") $(row "$2") "${3:-}"
  for i in 1 2 3 4 5 6 7 8 9 10; do xdotool mousemove $(($1 + ($3 - $1) * i / 10 + i)) $(($2 + ($4 - $2) * i / 10)); sleep .05; [ $i = 3 ] && [ -n "$5" ] && xdotool keydown "$5"; done
  sleep .3; xdotool mouseup 1; [ -n "$5" ] && xdotool keyup "$5"; sleep 1.2
}
bad=0; check() { if eval "$2"; then echo "ok   $1"; else echo "FAIL $1"; bad=1; fi; }
drag 2 0
check "dragging onto a folder moves" '[ -f "$HOME/A/one.txt" ] && [ ! -e "$HOME/one.txt" ]'
drag 3 1 ctrl                                                              # A B three two
check "with Ctrl it copies" '[ -f "$HOME/B/two.txt" ] && [ -f "$HOME/two.txt" ]'
drag 0 0
check "a folder can't go into itself" '[ -d "$HOME/A" ] && [ ! -e "$HOME/A/A" ]'
# Another window knows nothing of the first one's drag: this is what dragging to and from other programs looks like.
echo out > "$HOME/B/out.txt"
"$bin" "$HOME/B" > /dev/null 2>&1; sleep 2
w2=$(xdotool search --onlyvisible --name "^B – Zima Files" | tail -1)
xdotool windowsize "$w" 620 420 windowmove "$w" 0 0 windowsize "$w2" 620 420 windowmove "$w2" 640 0; sleep 1
xdotool mousemove 900 134 mousedown 1                                       # copy, out or two: the first row of B
for i in 1 2 3 4 5 6 7 8 9 10; do xdotool mousemove $((900 - 56 * i)) $((134 + 20 * i)); sleep .06; done
sleep .4; xdotool mouseup 1; sleep 1.5
check "from another window it copies" '[ -f "$HOME/out.txt" ] && [ -f "$HOME/B/out.txt" ]'
# Browsers' "show in folder" asks whoever owns this standard name.
windows() { xdotool search --onlyvisible --name "Zima Files" | wc -l; }
n=$(windows)
gdbus call --session --dest org.freedesktop.FileManager1 --object-path /org/freedesktop/FileManager1 --method org.freedesktop.FileManager1.ShowItems "['file://$HOME/three.txt']" "" > /dev/null; sleep 2
check "another program's \"show in folder\" opens a window" '[ "$(windows)" -eq $((n + 1)) ]'
[ -n "${PICTURES:-}" ] && import -window root "$PICTURES/drag.png"
kill $app; rm -rf "$HOME"; exit $bad
