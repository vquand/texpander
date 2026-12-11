#!/usr/bin/env bash
# End-to-end test of texpander inside its own GNOME Shell.
#
#   gnome-extension/test/sandbox/run.sh [path/to/texpander]
#
# Starts its own D-Bus session, HOME and Wayland display, so it never touches your desktop.
# Needs gnome-shell (45+), python3-gi with GTK 4, and a Vulkan driver for the picker
# (mesa-vulkan-drivers gives the lavapipe software one). With Xvfb installed, GNOME Shell runs
# nested in a private Xvfb display; without it, headless (--headless). On some machines a
# headless shell maps no windows at all, so Xvfb is the safer choice. With Xwayland installed the
# shell gets X11 too, which rich text snippets need (TEX-24); without it, that check is skipped.
# Screenshots go to $OUT
# (default /tmp/texpander-sandbox). Exits non-zero on the first failed check.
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
# No /dev/input here, so `texpander watch` reads a FIFO that feed.py writes key events to, the way
# a keyboard's event device would. The test types each key twice: into the app through the
# shell's virtual keyboard, and as evdev events into the FIFO.
KBD=$SANDBOX/kbd
mkfifo "$KBD"
cat >"$SANDBOX/bin/texpander" <<WRAP
#!/bin/sh
if [ "\$1" = watch ]; then shift; exec "$BIN" watch --device "$KBD" "\$@"; fi
exec "$BIN" "\$@"
WRAP
chmod +x "$SANDBOX/bin/texpander"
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
# Input sources: English, the xkb "vn" layout (Vietnamese for the picker checks), and bamboo.py,
# a Telex IBus engine standing in for ibus-bamboo, which isn't packaged here. "Bamboo" is its
# pre-edit mode (ibus-bamboo's default), "Bamboo::Bs" its surrounding-text mode.
gsettings set org.gnome.desktop.input-sources sources \
    "[('xkb', 'us'), ('xkb', 'vn'), ('ibus', 'Bamboo'), ('ibus', 'Bamboo::Bs')]"

texpander add ";d" 'Today #{date}#{cursor}!' >/dev/null
texpander add ";c" '[#{clipboard}]' >/dev/null
texpander add ";hi" 'Hi #{input:Who}' Greeting >/dev/null
texpander add --switch vi ";xc" 'Xin chào ' 'Lời chào' >/dev/null
texpander add --switch en ";bye" ' Bye' >/dev/null
texpander add ";sig" 'Best regards,' >/dev/null
texpander add --match loose "omw" 'on my way' >/dev/null
texpander add --case insensitive ";Addr" '12 Main St' >/dev/null
texpander add ";dd" 'Đà Nẵng' >/dev/null
texpander add --html ";rich" '<b>Bold</b> &amp; <i>#{clipboard}</i>' >/dev/null
texpander add ";keys" 'abc#{key:Left}#{shortcut:Shift+Left}Z#{delay:200}!' >/dev/null
texpander add ";env" '#{upper:envVar:TEXPANDER_SANDBOX_VAR}' >/dev/null
export TEXPANDER_SANDBOX_VAR=sandbox # the picker inherits gnome-shell's environment
TODAY=$(date +%F)
# The GTK target needs a Python whose version matches the installed python3-gi.
PY=
for p in python3 python3.13 python3.12 python3.11; do
    if command -v "$p" >/dev/null && "$p" -c 'import gi' 2>/dev/null; then PY=$p; break; fi
done
[[ -n "$PY" ]] || { echo "FAIL: no python3 with gi (python3-gi) found" >&2; exit 1; }
IBUS_DAEMON=$(command -v ibus-daemon) || { echo "FAIL: ibus-daemon not found (the ibus package)" >&2; exit 1; }
# gnome-shell starts ibus-daemon itself, which reads its engines from IBUS_COMPONENT_PATH: ibus's
# own (the xkb:us::eng engine GNOME Shell uses for xkb sources) and bamboo.py.
mkdir -p "$SANDBOX/ibus"
cp /usr/share/ibus/component/*.xml "$SANDBOX/ibus/" 2>/dev/null || true
"$PY" "$HERE/bamboo.py" --xml >"$SANDBOX/ibus/texpander-bamboo.xml"
export IBUS_COMPONENT_PATH=$SANDBOX/ibus

PIDS=()
cleanup() {
    kill "${PIDS[@]}" "$SYSBUS_PID" 2>/dev/null || true
    wait 2>/dev/null || true
    rm -rf "$SANDBOX"
}
trap cleanup EXIT

# gnome-shell leaves starting ibus-daemon to systemd when ibus ships a user unit, and there is
# no systemd user session here, so start it on a fixed address that the shell and engines share.
export IBUS_ADDRESS=unix:path=$XDG_RUNTIME_DIR/ibus
"$IBUS_DAEMON" --panel disable --address "$IBUS_ADDRESS" >"$OUT/ibus.log" 2>&1 &
PIDS+=($!)
# When Xwayland starts, gnome-shell runs "ibus-daemon -r --xim" to replace that daemon with one on
# a default address the shell then can't reach, and every IBus source drops out. A no-op
# ibus-daemon ahead on gnome-shell's PATH keeps ours (the targets are Wayland clients, no XIM).
printf '#!/bin/sh\nexit 0\n' >"$SANDBOX/bin/ibus-daemon"
chmod +x "$SANDBOX/bin/ibus-daemon"

X11=--no-x11
command -v Xwayland >/dev/null && X11=
if command -v Xvfb >/dev/null; then
    exec {DFD}<> <(:)
    Xvfb -displayfd "$DFD" -screen 0 1280x800x24 -nolisten tcp >"$OUT/xvfb.log" 2>&1 &
    PIDS+=($!)
    read -r -t 10 XDISPLAY <&"$DFD" || { echo "FAIL: Xvfb did not start: $(cat "$OUT/xvfb.log")" >&2; exit 1; }
    exec {DFD}<&-
    DISPLAY=:$XDISPLAY gnome-shell --nested --wayland $X11 --wayland-display texpander-test \
        >"$OUT/gnome-shell.log" 2>&1 &
    SHELL_KIND=nested
else
    gnome-shell --headless --wayland $X11 --virtual-monitor 1280x800 --wayland-display texpander-test \
        >"$OUT/gnome-shell.log" 2>&1 &
    SHELL_KIND=headless
fi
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
started_up() { [[ "$(sbs StartedUp)" == "(true,)" ]]; }
wait_for 30 started_up || fail "gnome-shell never finished starting up"
ok "gnome-shell $(gnome-shell --version | cut -d' ' -f3) $SHELL_KIND, both extensions enabled"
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

sleep 1

# Rich text (TEX-24): the clipboard offers HTML and plain text; a GTK entry pastes the text.
S9=$SANDBOX/target9.json
start_target org.texpander.Rich "$S9"
sb SetClipboard "OLD"
pick_one() { # pick_one <search>: open the picker, type, press Return
    pick
    wait_for 20 focus_is texpander || fail "picker did not open for $1"
    sleep 0.5
    sb Type "$1"
    sleep 0.3
    sb Keys "['Return']"
}
pick_one ";rich"
wait_for 5 grep -q "Bold & OLD" "$S9" || fail "rich snippet's plain text not pasted: $(cat "$S9")"
rich_offered() { python3 -c '
import json, sys
p = json.load(open(sys.argv[1]))["pastes"][-1]
sys.exit(not ("text/html" in p["types"] and "text/plain;charset=utf-8" in p["types"] and "<b>Bold</b> &amp; <i>OLD</i>" in p.get("html", "")))' "$S9"; }
if [[ -z "$X11" ]]; then
    wait_for 3 rich_offered || fail "clipboard did not offer the HTML: $(cat "$S9")"
    ok "rich text: the paste offered text/html ('<b>Bold</b> &amp; <i>OLD</i>') and plain 'Bold & OLD'"
else
    ok "rich text: no Xwayland here, so plain 'Bold & OLD' was pasted (the HTML check is skipped)"
fi
wait_for 3 clip_is OLD || fail "clipboard not restored after the rich text snippet"

# Keys, shortcuts and waits (TEX-23): paste 'abc', Left, Shift+Left selects 'b', paste 'Z' over
# it, wait 200 ms, paste '!'.
S10=$SANDBOX/target10.json
start_target org.texpander.Keys "$S10"
pick_one ";keys"
text_is() { [[ "$(field "$1" text)" == "$2" ]]; }
wait_for 8 text_is "$S10" "aZ!c" || fail "keys snippet gave '$(field "$S10" text)', not 'aZ!c': $(cat "$S10")"
grep -q '"shift+Left"' "$S10" || fail "no Shift+Left seen by the app: $(cat "$S10")"
ok "#{key:Left} #{shortcut:Shift+Left} #{delay:200} between pastes gave 'aZ!c'"
wait_for 3 clip_is OLD || fail "clipboard not restored after the keys snippet"
pick_one ";env"
wait_for 5 text_is "$S10" "aZ!SANDBOXc" || fail "#{upper:envVar:...} gave '$(field "$S10" text)'"
ok "#{upper:envVar:TEXPANDER_SANDBOX_VAR} gave 'SANDBOX'"
wait_for 3 clip_is OLD || fail "clipboard not restored after ;env"
sleep 1

# The active input source goes to $XDG_RUNTIME_DIR/texpander/input-source for the picker (TEX-14).
SOURCE_FILE=$XDG_RUNTIME_DIR/texpander/input-source
source_is() { [[ "$(cat "$SOURCE_FILE" 2>/dev/null)" == "$1" ]]; }
input_is() { [[ "$(sbs InputSource)" == "$1" ]]; }
wait_for 3 source_is en || fail "input source file says '$(cat "$SOURCE_FILE" 2>/dev/null)', not 'en'"
ok "English input source written as 'en'"
sb SetInputSource "'vn'"
wait_for 3 source_is vi || fail "input source file says '$(cat "$SOURCE_FILE")' after switching to vn, not 'vi'"
ok "Vietnamese input source written as 'vi'"

# The picker shows it, and follows a switch made while it is open.
S5=$SANDBOX/target5.json
start_target org.texpander.Viet "$S5"
sb SetClipboard "OLD"
pick
wait_for 20 focus_is texpander || fail "picker did not open for the input source checks"
sleep 0.8
sb Screenshot "$OUT/source-vi.png"
sb SetInputSource "'us'"
wait_for 3 source_is en || fail "switch to us while the picker was open not written"
sleep 0.8
sb Screenshot "$OUT/source-en.png"
ok "picker open over a source switch (look at source-vi.png and source-en.png for the label)"

# Diacritic-insensitive search (TEX-15): plain "xin chao" finds "Xin chào", and that snippet
# switches to Vietnamese after it is inserted (TEX-16).
sb Type "xin chao"
sleep 0.5
sb Screenshot "$OUT/search-folded.png"
sb Keys "['Return']"
wait_for 5 grep -q "Xin chào " "$S5" || fail "'xin chao' did not find and paste 'Xin chào': $(cat "$S5")"
ok "typed 'xin chao', picked and pasted 'Xin chào '"
wait_for 3 input_is vn || fail "input source is $(sbs InputSource) after ;xc, not vn"
wait_for 3 source_is vi || fail "input source file not 'vi' after ;xc"
ok "snippet with --switch vi switched the input source to Vietnamese"
wait_for 3 clip_is OLD || fail "clipboard not restored after ;xc"

# And a snippet with --switch en switches back.
pick
wait_for 20 focus_is texpander || fail "picker did not open for ;bye"
sleep 0.5
sb Type ";bye"
sleep 0.3
sb Keys "['Return']"
wait_for 5 grep -q "Xin chào  Bye" "$S5" || fail ";bye not pasted: $(cat "$S5")"
wait_for 3 input_is us || fail "input source is $(sbs InputSource) after ;bye, not us"
ok "snippet with --switch en switched back to English"
wait_for 3 clip_is OLD || fail "clipboard not restored after ;bye"

# A snippet without a switch leaves the source alone.
sb SetInputSource "'vn'"
wait_for 3 source_is vi || fail "switch to vn not written"
pick
wait_for 20 focus_is texpander || fail "picker did not open for ;d under vn"
sleep 0.5
sb Type ";d"
sleep 0.3
sb Keys "['Return']"
wait_for 5 grep -q "Today $TODAY!" "$S5" || fail ";d not pasted under vn: $(cat "$S5")"
sleep 0.5
input_is vn || fail "a snippet with no switch changed the input source to $(sbs InputSource)"
ok "a snippet with no switch keeps the input source"
wait_for 3 clip_is OLD || fail "clipboard not restored after ;d under vn"

# ---- Typed keywords (TEX-17 to TEX-21) ----
exec {FEED}<>"$KBD" # held open, so the watcher never sees the FIFO end between feeds
tset() { gsettings --schemadir "$EXT/texpander@vquand.github.io/schemas" set org.gnome.shell.extensions.texpander "$@"; }
feed() { python3 "$HERE/feed.py" "$@" >&"$FEED"; }
typed() { sb Type "$1"; feed text "$1"; }
pressed() { sb Keys "['$1']"; feed keys "$1"; }
watching() { pgrep -f -- "watch --device $KBD" >/dev/null; }
not_watching() { ! watching; }
ends() { python3 -c 'import json,sys; sys.exit(not json.load(open(sys.argv[1]))["text"].endswith(sys.argv[2]))' "$1" "$2"; }
count() { python3 -c 'import json,sys; print(json.load(open(sys.argv[1]))["text"].count(sys.argv[2]))' "$1" "$2"; }
still() { sleep 1; ends "$1" "$2"; } # nothing expanded: the text still ends as typed

sb SetInputSource "'us'"
wait_for 3 source_is en || fail "could not go back to English"
S6=$SANDBOX/target6.json
start_target org.texpander.Typed "$S6"
sb SetClipboard "OLD"

watching && fail "texpander watch runs before auto-expand is switched on"
# Typed into the window only: with no watcher reading it, the FIFO would keep the keys for the next
# one, which a real keyboard device never does.
sb Type ";sig "
still "$S6" ";sig " || fail "';sig ' expanded with auto-expand off: $(cat "$S6")"
ok "auto-expand is off by default: no watcher runs, ';sig ' stays as typed"

tset auto-expand true
wait_for 10 watching || fail "switching auto-expand on did not start texpander watch"
sleep 0.5
typed ";sig "
wait_for 5 ends "$S6" ";sig Best regards, " || fail "strict ;sig + space not expanded: $(cat "$S6")"
ok "strict: ';sig' then a space became 'Best regards, '"
wait_for 3 clip_is OLD || fail "clipboard not restored after a typed keyword"
ok "clipboard restored after the typed keyword"

typed "x;sig "
still "$S6" "x;sig " || fail "'x;sig ' expanded though not a whole word: $(cat "$S6")"
typed ";SIG "
still "$S6" ";SIG " || fail "';SIG ' expanded though ;sig is case-sensitive: $(cat "$S6")"
typed ";ADDR."
wait_for 5 ends "$S6" ";SIG 12 Main St." || fail "case-insensitive ;Addr not expanded with its '.': $(cat "$S6")"
wait_for 3 clip_is OLD
ok "strict needs a whole word; ;sig must match case, ;Addr matches any case and keeps the '.'"

typed " xomw"
wait_for 5 ends "$S6" " xon my way" || fail "loose omw not expanded at once: $(cat "$S6")"
wait_for 3 clip_is OLD
ok "loose: 'omw' expanded at once, inside a word"

typed ";sx"
pressed BackSpace
typed "ig "
wait_for 5 ends "$S6" "wayBest regards, " || fail "Backspace not followed: $(cat "$S6")"
wait_for 3 clip_is OLD
ok "Backspace fixes a typo: ';sx', Backspace, 'ig ' expanded"

# Pasted text never expands (TEX-18), and a paste in the middle of a keyword breaks it.
sb SetClipboard ";sig "
pressed Control_L+v
still "$S6" "regards, ;sig " || fail "pasted ';sig ' expanded: $(cat "$S6")"
sb SetClipboard "i"
typed ";s"
pressed Control_L+v
typed "g "
still "$S6" ";sig ;sig " || fail "a keyword split by a paste expanded: $(cat "$S6")"
sb SetClipboard "OLD"
ok "pasted ';sig ' stays as pasted; ';s' + pasted 'i' + 'g ' does not expand"

typed ";si"
feed click
typed "g "
still "$S6" ";sig ;sig ;sig " || fail "expanded across a click: $(cat "$S6")"
typed ";si"
pressed Left
pressed Right
typed "g "
still "$S6" ";sig ;sig ;sig ;sig " || fail "expanded across arrow keys: $(cat "$S6")"
ok "a click or an arrow key in the middle of a keyword stops it expanding"

# #{cursor} counts past the space put back, #{date} expands.
typed " ;d "
wait_for 5 ends "$S6" "Today $TODAY! " || fail ";d not expanded: $(cat "$S6")"
wait_for 3 cursor_is "$S6" $(( $(python3 -c 'import json,sys; print(len(json.load(open(sys.argv[1]))["text"]))' "$S6") - 2 )) \
    || fail "cursor at $(field "$S6" cursor), not before '! '"
wait_for 3 clip_is OLD
ok "typed ';d ' gave 'Today $TODAY! ' with the cursor before '! '"

# #{input:…} asks in the picker; the keyword is erased once answered.
sb Keys "['End']"
feed keys End
typed " ;hi "
wait_for 20 focus_is texpander || fail "typed ;hi did not open the picker for its prompt"
sleep 0.5
sb Screenshot "$OUT/typed-prompt.png"
typed "Bo"
pressed Return
wait_for 5 ends "$S6" "Today $TODAY!  Hi Bo " || fail ";hi prompt answer not pasted: $(cat "$S6")"
wait_for 3 clip_is OLD
ok "typed ';hi ' opened the picker on its prompt, then 'Hi Bo ' replaced the keyword"

# Excluded window classes never expand (TEX-20).
tset auto-expand-excluded-wm-classes "['org.texpander.Typed']"
sleep 0.5
typed " ;sig "
still "$S6" " ;sig " || fail "expanded in an excluded window: $(cat "$S6")"
tset auto-expand-excluded-wm-classes "['org.keepassxc.KeePassXC']"
sleep 0.5
typed ";sig "
wait_for 5 ends "$S6" ";sig Best regards, " || fail "not expanded once the window was no longer excluded: $(cat "$S6")"
wait_for 3 clip_is OLD
ok "excluded wm_class: no expansion; removed from the list: expands again"

# Emoji shortcodes (TEX-25): off by default, then ':smile:' becomes the emoji.
typed " :smile:"
still "$S6" " :smile:" || fail "':smile:' expanded with emoji-shortcodes off: $(cat "$S6")"
tset emoji-shortcodes true
sleep 0.5
typed " :smile:"
wait_for 5 ends "$S6" " 😄" || fail "':smile:' not replaced by its emoji: $(cat "$S6")"
wait_for 3 clip_is OLD
typed " :nosuchname:"
still "$S6" " :nosuchname:" || fail "an unknown shortcode changed: $(cat "$S6")"
tset emoji-excluded-wm-classes "['org.texpander.Typed']"
sleep 0.5
typed " :smile:"
still "$S6" " :smile:" || fail "':smile:' expanded in a window excluded from emoji: $(cat "$S6")"
tset emoji-excluded-wm-classes "['Slack']"
tset emoji-shortcodes false
sleep 0.5
ok "emoji: off by default; on, ':smile:' became 😄; unknown names and excluded windows left alone"

# Paused while Vietnamese input (Bamboo; the vn layout here) is active (TEX-21).
sb SetInputSource "'vn'"
wait_for 3 source_is vi || fail "switch to vn not written"
N=$(count "$S6" "Best regards,")
typed " ;sig "
sleep 1
[[ "$(count "$S6" "Best regards,")" == "$N" ]] || fail "expanded while the input source was Vietnamese: $(cat "$S6")"
sb SetInputSource "'us'"
wait_for 3 source_is en || fail "switch back to us not written"
sleep 0.5
typed " ;sig "
wait_for 5 ends "$S6" " Best regards, " || fail "not expanded back on English input: $(cat "$S6")"
wait_for 3 clip_is OLD
ok "paused while the input source is Vietnamese, expands again on English"

# Moving focus forgets what was typed.
typed ";si"
S7=$SANDBOX/target7.json
start_target org.texpander.Typed2 "$S7"
sleep 0.5
typed "g "
still "$S7" "g " || fail "a keyword begun in another window expanded: $(cat "$S7")"
ok "focus change: ';si' in one window and 'g ' in another does not expand"

# ---- Typed keywords under Bamboo (TEX-22) ----
# Keys typed into the window go through bamboo.py; the watcher gets the same keys, and keywords
# match their Telex spelling. The screen can differ from the keys: ';dd ' shows as ';đ '.
# Keys go in one at a time, as a person types: sent all at once, a key the engine passes on to
# the app can arrive after the text it commits for the keys after it.
vtyped() {
    local i
    for ((i = 0; i < ${#1}; i++)); do sb Type "${1:i:1}"; sleep 0.05; done
    feed text "$1"
}
S8=$SANDBOX/target8.json
start_target org.texpander.Bamboo "$S8"
sb SetInputSource "'Bamboo'"
wait_for 3 input_is Bamboo || fail "could not switch to the Bamboo stand-in"
sleep 0.5
vtyped "tooi ;sig "
still "$S8" "tôi ;sig " || fail "expanded under Bamboo with auto-expand-vietnamese off (or Bamboo typed: $(cat "$S8"))"
ok "under Bamboo with auto-expand-vietnamese off: paused as before (TEX-21); Bamboo typed 'tôi'"

tset auto-expand-vietnamese true
sleep 0.5
vtyped ";sig "
wait_for 5 ends "$S8" "tôi ;sig Best regards, " || fail "strict ;sig not expanded under Bamboo: $(cat "$S8")"
wait_for 3 clip_is OLD
ok "under Bamboo: ';sig ' became 'Best regards, '"

vtyped "a ;dd "
wait_for 5 ends "$S8" "a Đà Nẵng " || fail "';dd ' (shown as ';đ ') not erased right: $(cat "$S8")"
wait_for 3 clip_is OLD
ok "';dd ', which Bamboo shows as ';đ ', erased as 3 characters and expanded"

vtyped "b omw"
wait_for 5 ends "$S8" "b on my way" || fail "loose omw (pre-edit 'ơm') not expanded: $(cat "$S8")"
wait_for 3 clip_is OLD
ok "loose 'omw', still being composed as 'ơm', committed, erased and expanded"

N=$(count "$S8" "on my way")
vtyped " tomw"
sleep 1
vtyped " "
wait_for 3 ends "$S8" " tơm " || fail "'tomw' not typed as 'tơm': $(cat "$S8")"
[[ "$(count "$S8" "on my way")" == "$N" ]] || fail "omw expanded inside the word tơm: $(cat "$S8")"
ok "'tomw' stays 'tơm': the keyword is inside a word Bamboo is composing"

vtyped "c ;ADDR."
wait_for 5 ends "$S8" "c 12 Main St." || fail "';ADDR.' with capitals not expanded under Bamboo: $(cat "$S8")"
wait_for 3 clip_is OLD
ok "capitals: ';ADDR.' expanded with its '.'"

vtyped "d ;sx"
pressed BackSpace
sleep 0.1
vtyped "ig "
wait_for 5 ends "$S8" "d Best regards, " || fail "Backspace under Bamboo not followed: $(cat "$S8")"
wait_for 3 clip_is OLD
ok "Backspace under Bamboo: ';sx', Backspace, 'ig ' expanded"

# A key that reaches the app before the keyword is erased must not be erased in its place: the
# watcher hears '1' right after the keyword, so the keyword is left as typed.
vtyped "g ;sig 1"
still "$S8" "g ;sig 1" || fail "a key typed right after a keyword under Bamboo was touched: $(cat "$S8")"
ok "a key pressed before the erase: the keyword is left as typed, the key kept"

sb SetInputSource "'Bamboo::Bs'"
wait_for 3 input_is Bamboo::Bs || fail "could not switch to the Bamboo stand-in's surrounding-text mode"
sleep 0.5
vtyped "e ;dd "
wait_for 5 ends "$S8" "e Đà Nẵng " || fail "';dd ' not expanded in Bamboo's surrounding-text mode: $(cat "$S8")"
wait_for 3 clip_is OLD
vtyped "f omw"
wait_for 5 ends "$S8" "f on my way" || fail "omw not expanded in Bamboo's surrounding-text mode: $(cat "$S8")"
wait_for 3 clip_is OLD
ok "Bamboo's surrounding-text mode: ';dd ' and 'omw' expanded"

tset auto-expand-vietnamese false
sleep 0.5
vtyped " ;sig "
still "$S8" " ;sig " || fail "expanded under Bamboo after auto-expand-vietnamese was switched off: $(cat "$S8")"
ok "auto-expand-vietnamese off again: paused under Bamboo"
sb SetInputSource "'us'"
wait_for 3 input_is us || fail "could not go back to us"

tset auto-expand false
wait_for 10 not_watching || fail "texpander watch still runs after auto-expand was switched off"
sb Type " ;sig "
still "$S8" " ;sig " || fail "expanded after auto-expand was switched off"
ok "switching auto-expand off stops texpander watch"

# ---- CLI: #{shell:}, backups, export and restore, stats, espanso import (TEX-23, 26, 27, 28) ----
texpander add ";sh" 'X#{shell:echo hi}Y' >/dev/null
[[ "$(texpander expand ';sh' </dev/null 2>/dev/null)" == 'X#{shell:echo hi}Y' ]] \
    || fail "#{shell:} ran or vanished while the shell setting was off: $(texpander expand ';sh' </dev/null 2>&1)"
texpander settings shell on >/dev/null
[[ "$(texpander expand ';sh' </dev/null)" == 'XhiY' ]] || fail "#{shell:echo hi} did not run once switched on"
texpander settings shell off >/dev/null
ok "#{shell:} is off by default and left as written; 'settings shell on' runs it"

texpander backup >/dev/null
[[ "$(texpander backups | wc -l)" -ge 1 ]] || fail "no backup listed after 'texpander backup'"
texpander export "$SANDBOX/export.json" >/dev/null
texpander rm ";sig"
texpander restore "$SANDBOX/export.json" >/dev/null
[[ "$(texpander expand ';sig' </dev/null)" == "Best regards," ]] || fail ";sig not back after restore"
ok "backup, export, remove ;sig, restore: ;sig is back"

sorted_by_uses() { texpander stats --sort uses | awk 'NR > 1 { if (NR > 2 && $1 > prev) exit 1; prev = $1 }'; }
sorted_by_uses || fail "stats not sorted by uses: $(texpander stats)"
[[ "$(texpander stats | awk 'NR == 2 { print $1 }')" -gt 0 ]] || fail "no use counted: $(texpander stats)"
ok "stats: uses counted and sorted ($(texpander stats | awk 'NR == 2 { print $NF " " $1 }') at the top)"

mkdir -p "$SANDBOX/espanso/match"
cat >"$SANDBOX/espanso/match/base.yml" <<'YML'
matches:
  - trigger: ":esp"
    replace: "from espanso $|$!"
  - regex: 'x(\d+)'
    replace: "skipped"
YML
texpander import espanso "$SANDBOX/espanso" | grep -q "added 1 snippets" || fail "espanso import did not add one snippet"
[[ "$(texpander expand ':esp' </dev/null)" == "from espanso !" ]] || fail "imported :esp expands to '$(texpander expand ':esp' </dev/null)'"
ok "espanso import: ':esp' added in group base, \$|\$ became #{cursor}, the regex match skipped"

echo "all sandbox checks passed; screenshots in $OUT"
