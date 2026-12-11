#!/usr/bin/env bash
# End-to-end test of texpander inside a headless GNOME Shell (mutter --headless).
#
#   gnome-extension/test/sandbox/run.sh [path/to/texpander]
#
# Starts its own D-Bus session, HOME and Wayland display, so it never touches your desktop.
# Needs gnome-shell (45+), python3-gi with GTK 4, and a Vulkan driver for the picker
# (mesa-vulkan-drivers gives the lavapipe software one). Screenshots go to $OUT (default
# /tmp/texpander-sandbox). Exits non-zero on the first failed check.
set -euo pipefail

HERE=$(cd "$(dirname "$0")" && pwd)
REPO=$(cd "$HERE/../../.." && pwd)
BIN=$(realpath "${1:-$REPO/target/debug/texpander}")
OUT=${OUT:-/tmp/texpander-sandbox}

if [[ -z "${TEXPANDER_SANDBOX_INNER:-}" ]]; then
    mkdir -p "$OUT"
    rm -f "$OUT"/*.log "$OUT"/*.png
    export TEXPANDER_SANDBOX_INNER=1
    exec dbus-run-session -- "$0" "$BIN"
fi

SANDBOX=$(mktemp -d)
export HOME=$SANDBOX/home XDG_RUNTIME_DIR=$SANDBOX/run
export XDG_CONFIG_HOME=$HOME/.config XDG_DATA_HOME=$HOME/.local/share XDG_CACHE_HOME=$HOME/.cache
mkdir -p "$XDG_RUNTIME_DIR" "$XDG_DATA_HOME/gnome-shell/extensions" "$SANDBOX/bin"
chmod 700 "$XDG_RUNTIME_DIR"
ln -s "$BIN" "$SANDBOX/bin/texpander"
export PATH=$SANDBOX/bin:$PATH
unset DISPLAY WAYLAND_DISPLAY
# dconf-service is started by the bus, so it must see the sandbox HOME, or settings land in the real one.
dbus-update-activation-environment HOME XDG_RUNTIME_DIR XDG_CONFIG_HOME XDG_DATA_HOME XDG_CACHE_HOME PATH

# A private bus stands in for the system bus, which gnome-shell needs at startup (logind, accounts).
SYSBUS=$(dbus-daemon --session --fork --print-address=1 --print-pid=1 --address="unix:path=$XDG_RUNTIME_DIR/system_bus")
export DBUS_SYSTEM_BUS_ADDRESS=$(echo "$SYSBUS" | head -1)
SYSBUS_PID=$(echo "$SYSBUS" | tail -1)

EXT=$XDG_DATA_HOME/gnome-shell/extensions
cp -r "$REPO/gnome-extension/texpander@vquand.github.io" "$HERE/sandbox@texpander.test" "$EXT/"
glib-compile-schemas "$EXT/texpander@vquand.github.io/schemas"
gsettings set org.gnome.shell enabled-extensions "['texpander@vquand.github.io', 'sandbox@texpander.test']"
gsettings set org.gnome.shell welcome-dialog-last-shown-version '999'

texpander add ";d" 'Today #{date}#{cursor}!' >/dev/null
texpander add ";c" '[#{clipboard}]' >/dev/null
texpander add ";hi" 'Hi #{input:Who}' Greeting >/dev/null
TODAY=$(date +%F)
# The GTK target needs a Python whose version matches the installed python3-gi.
PY=
for p in python3 python3.13 python3.12 python3.11; do
    if command -v "$p" >/dev/null && "$p" -c 'import gi' 2>/dev/null; then PY=$p; break; fi
done
[[ -n "$PY" ]] || { echo "FAIL: no python3 with gi (python3-gi) found" >&2; exit 1; }

PIDS=()
cleanup() {
    kill "${PIDS[@]}" "$SYSBUS_PID" 2>/dev/null || true
    wait 2>/dev/null || true
    rm -rf "$SANDBOX"
}
trap cleanup EXIT

gnome-shell --headless --wayland --no-x11 --virtual-monitor 1280x800 --wayland-display texpander-test \
    >"$OUT/gnome-shell.log" 2>&1 &
PIDS+=($!)
export WAYLAND_DISPLAY=texpander-test GDK_BACKEND=wayland GTK_A11Y=none

sb() { gdbus call --session -d io.github.vquand.TexpanderSandbox -o /io/github/vquand/TexpanderSandbox \
    -m "io.github.vquand.TexpanderSandbox.$1" "${@:2}" >/dev/null; }
sbs() { gdbus call --session -d io.github.vquand.TexpanderSandbox -o /io/github/vquand/TexpanderSandbox \
    -m "io.github.vquand.TexpanderSandbox.$1" | sed -E "s/^\('(.*)',\)$/\1/"; }
pick() { gdbus call --session -d io.github.vquand.Texpander -o /io/github/vquand/Texpander \
    -m io.github.vquand.Texpander.Pick >/dev/null; }
fail() { echo "FAIL: $*" >&2; sb Screenshot "$OUT/fail.png" || true; exit 1; }
ok() { echo "ok - $*"; }
wait_for() { # wait_for <seconds> <command...>
    local end=$((SECONDS + $1)); shift
    until "$@"; do ((SECONDS < end)) || return 1; sleep 0.2; done
}
focus_is() { [[ "$(sbs FocusClass)" == "$1" ]]; }
field() { python3 -c "import json,sys; print(json.load(open(sys.argv[1]))[sys.argv[2]])" "$1" "$2"; }

wait_for 60 gdbus call --session -d io.github.vquand.TexpanderSandbox -o /io/github/vquand/TexpanderSandbox \
    -m io.github.vquand.TexpanderSandbox.FocusClass >/dev/null 2>&1 || fail "sandbox extension not on the bus"
wait_for 10 gdbus introspect --session -d io.github.vquand.Texpander -o /io/github/vquand/Texpander >/dev/null 2>&1 \
    || fail "texpander extension not on the bus"
ok "gnome-shell $(gnome-shell --version | cut -d' ' -f3) headless, both extensions enabled"
sb HideOverview

start_target() { # start_target <app-id> <state-file>
    "$PY" "$HERE/target.py" "$1" "$2" >>"$OUT/target.log" 2>&1 &
    PIDS+=($!)
    wait_for 20 focus_is "$1" || fail "target $1 did not get focus"
}

# Picker opens from D-Bus, keyword search, #{date}, #{cursor}, clipboard restored.
S1=$SANDBOX/target1.json
start_target org.texpander.Target "$S1"
sb SetClipboard "OLD"
pick
wait_for 20 focus_is texpander || fail "picker window did not open"
sleep 0.5
sb Type ";d"
sleep 0.5
sb Screenshot "$OUT/picker.png"
sb Keys "['Return']"
wait_for 5 grep -q "Today $TODAY!" "$S1" || fail "date snippet not pasted: $(cat "$S1")"
ok "picked ;d, pasted 'Today $TODAY!' into a GTK 4 window"
cursor_is() { [[ "$(field "$1" cursor)" == "$2" ]]; }
wait_for 3 cursor_is "$S1" $((${#TODAY} + 6)) || fail "cursor at $(field "$S1" cursor), not before '!': $(cat "$S1")"
ok "#{cursor}: cursor left before '!'"
grep -q '"ctrl+v"' "$S1" || fail "no Ctrl+V seen by the app: $(cat "$S1")"
ok "paste sent as Ctrl+V"
clip_is() { [[ "$(sbs GetClipboard)" == "$1" ]]; }
# A pick ends when the old clipboard is back; a Pick call before that is ignored as a repeat.
wait_for 3 clip_is OLD || fail "clipboard not restored: $(sbs GetClipboard)"
ok "clipboard restored to 'OLD'"

# #{clipboard} gets the clipboard as it was before the pick.
pick
wait_for 20 focus_is texpander || fail "picker did not open a second time"
sleep 0.5
sb Type ";c"
sleep 0.3
sb Keys "['Return']"
wait_for 5 grep -q "Today $TODAY\[OLD\]!" "$S1" || fail "clipboard snippet wrong: $(cat "$S1")"
ok "#{clipboard} inserted '[OLD]' at the cursor"
wait_for 3 clip_is OLD || fail "clipboard not restored after ;c"

# #{input:…} asks in the picker.
pick
wait_for 20 focus_is texpander || fail "picker did not open a third time"
sleep 0.5
sb Type ";hi"
sleep 0.3
sb Keys "['Return']"
sleep 0.5
sb Type "An"
sleep 0.3
sb Screenshot "$OUT/prompt.png"
sb Keys "['Return']"
wait_for 5 grep -q "Hi An" "$S1" || fail "input prompt not filled: $(cat "$S1")"
ok "#{input:Who} asked in the picker, answer pasted"
wait_for 3 clip_is OLD || fail "clipboard not restored after ;hi"

# Esc cancels: nothing pasted, clipboard untouched.
BEFORE=$(field "$S1" text)
pick
wait_for 20 focus_is texpander || fail "picker did not open a fourth time"
sleep 0.5
sb Keys "['Escape']"
wait_for 5 focus_is org.texpander.Target || fail "focus did not come back after Esc"
sleep 1
[[ "$(field "$S1" text)" == "$BEFORE" ]] || fail "Esc pasted something: $(cat "$S1")"
[[ "$(sbs GetClipboard)" == "OLD" ]] || fail "Esc changed the clipboard"
ok "Esc cancels without pasting"

# Terminals get Ctrl+Shift+V (TEX-8): a window whose wm_class is org.gnome.Console.
S2=$SANDBOX/target2.json
start_target org.gnome.Console "$S2"
pick
wait_for 20 focus_is texpander || fail "picker did not open over the terminal-class window"
sleep 0.5
sb Type ";d"
sleep 0.3
sb Keys "['Return']"
wait_for 5 grep -qiE '"ctrl\+shift\+v"' "$S2" || fail "no Ctrl+Shift+V seen: $(cat "$S2")"
ok "terminal wm_class gets Ctrl+Shift+V"
wait_for 3 clip_is OLD || fail "clipboard not restored after the terminal paste"

# A clipboard too large for the environment (over 128 KiB) still opens the picker, and
# #{clipboard} still gets it: the picker reads the clipboard itself then.
S3=$SANDBOX/target3.json
BIG=$SANDBOX/big.txt
head -c 200000 /dev/zero | tr '\0' 'x' >"$BIG"
start_target org.texpander.Big "$S3"
sb SetClipboardFromFile "$BIG"
pick
wait_for 20 focus_is texpander || fail "picker did not open with a 200 KB clipboard"
sleep 0.5
sb Type ";c"
sleep 0.3
sb Keys "['Return']"
# A GtkEntry keeps only about 64 K characters, so the check is that much arrived, not all 200 KB.
big_pasted() { python3 -c 'import json,sys; t=json.load(open(sys.argv[1]))["text"]; sys.exit(not (t.startswith("[xxxx") and len(t) >= 65000))' "$S3"; }
wait_for 10 big_pasted || fail "200 KB clipboard not inserted by #{clipboard}: $(python3 -c 'import json,sys; t=json.load(open(sys.argv[1]))["text"]; print(len(t), repr(t[:5]), repr(t[-5:]))' "$S3")"
ok "a 200 KB clipboard opens the picker and #{clipboard} inserts it (the GTK entry keeps the first 64 K)"

sleep 1 # the pick ends once the 200 KB clipboard is back; a Pick before that is ignored

# The Zalem wheel slice (TEX-9) opens the same picker over D-Bus.
start_target org.texpander.Zalem "$SANDBOX/target4.json"
sb ActivateModule "$REPO/contrib/zalem/texpander.js"
wait_for 20 focus_is texpander || fail "the Zalem slice did not open the picker"
sleep 0.5
sb Type ";d"
sleep 0.3
sb Keys "['Return']"
wait_for 5 grep -q "Today $TODAY!" "$SANDBOX/target4.json" || fail "slice pick not pasted"
ok "Zalem slice activate() opens the picker and the pick is pasted"

echo "all sandbox checks passed; screenshots in $OUT"
