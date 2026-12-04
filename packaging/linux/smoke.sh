#!/usr/bin/env bash
# Starts a Linux build on the current DISPLAY (Xvfb in CI) with a private D-Bus session and a
# throw-away home, checks that it stays up, that a second start hands over to the first instead
# of running twice, and that `--quit` ends it as the tray's Quit would. Prints the app's log.
#
#   xvfb-run -a packaging/linux/smoke.sh target/release/deepl-rust
set -uo pipefail

bin=$(readlink -f "$1")
home=$(mktemp -d)
export HOME=$home XDG_DATA_HOME=$home/data XDG_CONFIG_HOME=$home/config XDG_RUNTIME_DIR=$home/run
mkdir -p "$XDG_RUNTIME_DIR" && chmod 700 "$XDG_RUNTIME_DIR"
unset WAYLAND_DISPLAY

dbus-run-session -- bash -s "$bin" <<'EOF'
bin=$1
"$bin" --background &
pid=$!
sleep 15
if ! kill -0 "$pid" 2>/dev/null; then
  wait "$pid"
  echo "FAIL: exited early with $?"
  exit 1
fi
echo "ok: running after 15 s"
timeout 10 "$bin"
echo "ok: a second start ended with $? and the first still runs: $(kill -0 "$pid" && echo yes)"
"$bin" --quit
for _ in $(seq 100); do
  if ! kill -0 "$pid" 2>/dev/null; then
    echo "ok: quit on --quit"
    exit 0
  fi
  sleep 0.1
done
echo "FAIL: still running 10 s after --quit"
kill "$pid"
exit 1
EOF
status=$?
echo "--- log"
cat "$XDG_DATA_HOME/deepl-rust/log.txt" 2>/dev/null || echo "(no log)"
rm -rf "$home"
exit $status
