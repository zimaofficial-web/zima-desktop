#!/bin/sh
# Builds the engine's tests, then runs them as an ordinary account: they delete and move real files, and must never have
# an administrator's powers. Run as root (a container), it drops to `nobody` first. Extra arguments go to the tests.
set -e
cd "$(dirname "$0")"
bins=$(cargo test -p zima-files-engine --lib --tests --no-run --message-format=json 2>/dev/null | sed -n 's/.*"executable":"\([^"]*\)".*/\1/p') || true
[ -n "$bins" ] || { cargo test -p zima-files-engine --lib --tests --no-run; exit 1; }
work=$(mktemp -d); chmod 777 "$work"; trap 'rm -rf "$work"' EXIT
bad=0
for b in $bins; do
  if [ "$(id -u)" = 0 ]; then
    cp "$b" "$work/t"; chmod 755 "$work/t"
    (cd "$work" && env -i PATH="$PATH" HOME="$work" TMPDIR="$work" setpriv --reuid 65534 --regid 65534 --clear-groups "$work/t" "$@") || bad=1
  else
    TMPDIR="$work" "$b" "$@" || bad=1
  fi
done
exit $bad
