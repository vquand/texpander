// Texpander's GNOME Shell side (TEX-3, TEX-7, TEX-8, TEX-14, TEX-16, TEX-17 to TEX-25).
//
// It opens the picker (`texpander pick --json`) from its own global shortcut or from the D-Bus
// method io.github.vquand.Texpander.Pick (which the Zalem wheel slice calls), then inserts the
// result by clipboard paste: save the clipboard, put the snippet on it, wait for focus to go back
// to the window that had it, press Ctrl+V (Ctrl+Shift+V in terminals) on a Clutter virtual
// keyboard, press Left to reach #{cursor}, and put the old clipboard back. A rich text snippet
// goes on the clipboard as HTML and plain text together (TEX-24). A snippet with #{key:…},
// #{shortcut:…} or #{delay:…} comes as steps, done in order: paste a run of text, press keys,
// wait (TEX-23).
//
// Pasted text skips the input method, so ibus-bamboo cannot garble it. Only texpander's own
// pick ever sends a paste; the user's own Ctrl+V never triggers anything.
//
// It also writes the active input source ("en", "vi" or the source's short name) to
// $XDG_RUNTIME_DIR/texpander/input-source for the picker to show, and after a snippet that asks
// for it, switches to the English or Vietnamese input source.
//
// Typed keywords (opt-in, the auto-expand setting): it runs `texpander watch`, which reads the
// keyboard, tells it whether the focused window may expand (not excluded, English input, no
// shell dialog), and when it reports a keyword, erases it with BackSpace and pastes the snippet
// the same way as a pick. Its own key presses go through the Clutter virtual keyboard, which the
// watcher never sees.
//
// Under Bamboo (opt-in too, the auto-expand-vietnamese setting, TEX-22) keywords are typed with
// their Telex spelling and the screen shows what Bamboo made of them, so the extension follows
// what Bamboo sends to the app (see bamboo.js) to know how much to erase. A word Bamboo is still
// composing is committed first with a Shift tap. When the text can't be matched to the keyword,
// nothing is expanded.
//
// Emoji shortcodes (opt-in, the emoji-shortcodes setting, TEX-25): the watcher also reports a
// typed :name:, and the extension pastes its emoji in place, except in the window classes of
// emoji-excluded-wm-classes.

import Clutter from 'gi://Clutter';
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import IBus from 'gi://IBus';
import Meta from 'gi://Meta';
import Shell from 'gi://Shell';
import St from 'gi://St';

import * as Keyboard from 'resource:///org/gnome/shell/ui/status/keyboard.js';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';

import {emojiAllowed, expandMode, isKeyAfter, parseRequest, withSuffix} from './autoexpand.js';
import {ImeTail, findErase} from './bamboo.js';
import {setRichClipboard, stopRichClipboard} from './clipboard.js';
import {clipboardEnv, pasteChord, parsePickOutput} from './insert.js';
import {findSource, isBamboo, sourceLabel, sourceLang} from './inputsource.js';

const BUS_NAME = 'io.github.vquand.Texpander';
const OBJECT_PATH = '/io/github/vquand/Texpander';
const IFACE = `<node>
  <interface name="${BUS_NAME}">
    <method name="Pick"/>
  </interface>
</node>`;

const FOCUS_WAIT_MS = 1000;
const FOCUS_POLL_MS = 20;
/** Lines of `texpander watch` stderr kept for the log when it stops. */
const WATCH_STDERR_LINES = 20;
/** `texpander watch` exits with this when it can't read /dev/input. */
const WATCH_NO_ACCESS = 2;
/**
 * Under Bamboo, a reported keyword waits for the input method to catch up: at least
 * IME_MIN_WAIT_MS, then until it has sent nothing for IME_QUIET_MS and its text matches the
 * keyword, at most IME_MAX_WAIT_MS.
 */
const IME_MIN_WAIT_MS = 50;
const IME_QUIET_MS = 40;
const IME_MAX_WAIT_MS = 500;
const IME_POLL_MS = 10;

const SOURCE_FILE = GLib.build_filenamev([GLib.get_user_runtime_dir(), 'texpander', 'input-source']);

const sleep = ms => new Promise(resolve => {
    GLib.timeout_add(GLib.PRIORITY_DEFAULT, ms, () => {
        resolve();
        return GLib.SOURCE_REMOVE;
    });
});

const getClipboardText = () => new Promise(resolve => {
    St.Clipboard.get_default().get_text(St.ClipboardType.CLIPBOARD, (_clip, text) => resolve(text));
});

const setClipboardText = text => St.Clipboard.get_default().set_text(St.ClipboardType.CLIPBOARD, text);


/** Wait until `ms` milliseconds have gone by since the monotonic time `since` (in µs). */
const sleepSince = async (since, ms) => {
    const left = ms - (GLib.get_monotonic_time() - since) / 1000;
    if (left > 0)
        await sleep(Math.ceil(left));
};

export default class TexpanderExtension extends Extension {
    enable() {
        this._settings = this.getSettings();
        this._busy = false;
        this._keyboard = Clutter.get_default_backend()
            .get_default_seat()
            .create_virtual_device(Clutter.InputDeviceType.KEYBOARD_DEVICE);

        Main.wm.addKeybinding('pick-shortcut', this._settings, Meta.KeyBindingFlags.IGNORE_AUTOREPEAT,
            Shell.ActionMode.NORMAL, () => this.pick().catch(logError));

        this._dbus = Gio.DBusExportedObject.wrapJSObject(IFACE, {
            Pick: () => {
                this.pick().catch(logError);
            },
        });
        this._dbus.export(Gio.DBus.session, OBJECT_PATH);
        this._busId = Gio.bus_own_name_on_connection(Gio.DBus.session, BUS_NAME,
            Gio.BusNameOwnerFlags.NONE, null, null);

        this._sources = Keyboard.getInputSourceManager();
        this._sourceLabel = null;
        this._sources.connectObject('current-source-changed', () => {
            this._writeSource();
            this._sendState();
        }, this);
        this._writeSource();

        this._watch = null;
        this._watchState = null;
        this._stateIdle = 0;
        this._ime = new ImeTail();
        this._imeContext = null;
        /** A key was pressed after the keyword being expanded. */
        this._keyAfterHit = false;
        this._settings.connectObject(
            'changed::auto-expand', () => this._syncWatch(),
            'changed::auto-expand-vietnamese', () => this._sendState(),
            'changed::texpander-path', () => {
                this._stopWatch();
                this._syncWatch();
            },
            'changed::auto-expand-excluded-wm-classes', () => this._sendState(),
            'changed::emoji-shortcodes', () => this._sendEmoji(),
            this);
        global.display.connectObject('notify::focus-window', () => this._focusMoved(), this);
        // A shell dialog, the lock screen or the overview takes the keyboard without moving window
        // focus. Main.actionMode changes just after the key focus does, so look again when idle.
        global.stage.connectObject('notify::key-focus', () => this._focusMoved(), this);
        Main.overview.connectObject('showing', () => this._focusMoved(), 'hidden', () => this._focusMoved(), this);
        Main.sessionMode.connectObject('updated', () => this._focusMoved(), this);
        this._syncWatch();
    }

    disable() {
        stopRichClipboard();
        this._stopWatch();
        this._ime = null;
        this._settings?.disconnectObject(this);
        global.display.disconnectObject(this);
        global.stage.disconnectObject(this);
        Main.overview.disconnectObject(this);
        Main.sessionMode.disconnectObject(this);
        if (this._stateIdle)
            GLib.source_remove(this._stateIdle);
        this._stateIdle = 0;
        this._sources?.disconnectObject(this);
        this._sources = null;
        GLib.unlink(SOURCE_FILE); // the picker then shows no source
        Main.wm.removeKeybinding('pick-shortcut');
        this._dbus?.unexport();
        this._dbus = null;
        if (this._busId)
            Gio.bus_unown_name(this._busId);
        this._busId = 0;
        this._keyboard?.run_dispose();
        this._keyboard = null;
        this._settings = null;
    }

    /** Open the picker and insert what it returns into the window that had focus. */
    async pick() {
        if (this._busy)
            return;
        this._busy = true;
        try {
            const target = global.display.focus_window;
            const saved = await getClipboardText();
            const out = await this._runTexpander(['pick', '--json'], saved);
            if (out !== null)
                await this._insert(target, saved, parsePickOutput(out), 0);
        } finally {
            this._busy = false;
        }
    }

    /**
     * Expand a typed keyword (TEX-17): its snippet, erasing the keyword the user typed. A snippet
     * with #{input:…} opens the picker to ask, so the keyword is erased only once it is answered.
     * @param {{keyword: string, erase: number, suffix: string,
     *   bamboo: {direct: number, ime: string}|null}} req
     */
    async _expand(req) {
        if (this._busy)
            return;
        // The watcher hears of a new input source a moment late: a keyword it reported for the
        // other one is left alone.
        const mode = this._expandMode();
        if (mode === null || (mode === 'vi') !== (req.bamboo !== null))
            return;
        if (req.emoji !== null && !(this._settings.get_boolean('emoji-shortcodes') &&
            emojiAllowed(global.display.focus_window?.get_wm_class() ?? null,
                this._settings.get_strv('emoji-excluded-wm-classes'))))
            return;
        this._busy = true;
        this._keyAfterHit = false;
        // Under Bamboo the count is taken a little later, after Bamboo has caught up. A key the
        // app gets straight from Bamboo meanwhile is not in what is followed, so the count would
        // erase it in place of the keyword: then the keyword is left as typed.
        const stop = req.bamboo ? () => this._keyAfterHit : () => false;
        try {
            let erase = req.erase;
            if (req.bamboo) {
                erase = await this._eraseUnderBamboo(req.bamboo, stop);
                if (erase === null) {
                    console.warn('texpander: a keyword typed under Bamboo was left as typed: what Bamboo sent did not match it, or a key came after it');
                    return;
                }
            }
            const target = global.display.focus_window;
            const saved = await getClipboardText();
            if (req.emoji !== null) {
                // The emoji is pasted like a snippet; there is nothing for texpander to expand.
                await this._insert(target, saved, parsePickOutput(JSON.stringify({text: req.emoji})), erase);
                return;
            }
            // The clipboard goes on stdin, which has no size limit.
            const out = await this._runTexpander(['expand', '--json', req.keyword], null, saved ?? '');
            if (out !== null)
                await this._insert(target, saved, withSuffix(parsePickOutput(out), req.suffix), erase, stop);
        } finally {
            this._busy = false;
            this._ime?.clear(); // what it held was erased, or is no longer at the cursor
        }
    }

    /**
     * How many characters a keyword typed under Bamboo takes on screen, once Bamboo has caught
     * up (TEX-22); null when what Bamboo sent can't be matched to the keyword. A word Bamboo is
     * still composing is committed first with a Shift tap, which ends a word in Bamboo, so all of
     * the keyword is then erased with BackSpace like typed text.
     * @param {{direct: number, ime: string}} b the keyword's characters that went straight to
     *   the app (a count) and the ones that went through Bamboo
     * @param {() => boolean} stop true once a key was pressed after the keyword
     */
    async _eraseUnderBamboo({direct, ime}, stop) {
        let found = await this._settleIme(() => findErase(this._ime.text, this._ime.preedit, ime));
        if (stop())
            return null;
        if (found?.preedit > 0 && this._keyboard) {
            this._chord(['Shift_L']);
            found = await this._settleIme(() => this._ime.preedit === '' ? findErase(this._ime.text, '', ime) : null);
        }
        return found ? direct + found.committed : null;
    }

    /** Wait for the input method to be quiet a moment and `find` to give an answer; null if not. */
    async _settleIme(find) {
        const start = GLib.get_monotonic_time();
        let quietSince = start;
        let version = this._ime.version;
        for (;;) {
            await sleep(IME_POLL_MS);
            if (!this._ime)
                return null; // disabled meanwhile
            const now = GLib.get_monotonic_time();
            if (this._ime.version !== version) {
                version = this._ime.version;
                quietSince = now;
            }
            if (now - start >= IME_MIN_WAIT_MS * 1000 && now - quietSince >= IME_QUIET_MS * 1000) {
                const found = find();
                if (found)
                    return found;
            }
            if (now - start >= IME_MAX_WAIT_MS * 1000)
                return null;
        }
    }

    /**
     * Follow what the input method sends to the focused app while it may be needed: auto-expand
     * and auto-expand-vietnamese are on. Returns whether it is followed. The text stays in memory.
     */
    _followIme() {
        const want = this._watch && this._settings?.get_boolean('auto-expand-vietnamese');
        // GNOME Shell's IBus input context; it is replaced when IBus restarts.
        const ctx = want ? Main.inputMethod?._context ?? null : null;
        if (ctx === this._imeContext)
            return ctx !== null;
        this._imeContext?.disconnectObject(this);
        this._imeContext = ctx;
        this._ime?.clear();
        const tail = this._ime;
        ctx?.connectObject(
            'commit-text', (_c, text) => tail.commit(text.get_text()),
            'delete-surrounding-text', (_c, offset, n) => tail.deleteSurrounding(offset, n),
            'update-preedit-text-with-mode', (_c, text, _pos, visible) => tail.setPreedit(text?.get_text() ?? '', visible),
            'show-preedit-text', () => tail.showPreedit(true),
            'hide-preedit-text', () => tail.showPreedit(false),
            'forward-key-event', (_c, keyval, _code, state) => tail.forwardKey(IBus.keyval_name(keyval),
                (state & IBus.ModifierType.SHIFT_MASK) !== 0, (state & IBus.ModifierType.RELEASE_MASK) !== 0),
            'destroy', () => {
                this._imeContext = null;
                tail.clear();
            },
            this);
        return ctx !== null;
    }

    /**
     * Paste the snippet into `target` once it has focus again: erase `erase` characters first,
     * do its steps (paste each run of text, press keys, wait), press Left for #{cursor}, switch the
     * input source if asked, then put the user's clipboard back. When `stop` says so just before
     * erasing, nothing is erased or pasted. Steps stop if focus leaves the window.
     */
    async _insert(target, saved, {text, html, steps, cursorBack, switchTo}, erase, stop = () => false) {
        steps = (steps ?? [{text, html}]).filter(s => s.text !== '');
        if (steps.length === 0)
            return;
        const first = steps[0];
        if (first.text !== undefined)
            await this._setClipboardStep(first);
        await this._waitForFocus(target);
        if (stop()) {
            if (saved !== null && first.text !== undefined)
                setClipboardText(saved); // nothing was pasted, so it can go back at once
            stopRichClipboard();
            return;
        }
        // Erase at once: a key the user types meanwhile would be erased instead of the keyword.
        for (let i = 0; i < erase; i++)
            this._chord(['BackSpace']);
        const window = global.display.focus_window;
        const restoreMs = this._settings.get_int('restore-delay-ms');
        const cursorMs = this._settings.get_int('cursor-delay-ms');
        let lastPaste = null; // when the last paste chord went, in µs
        for (const [i, step] of steps.entries()) {
            if (i > 0 && global.display.focus_window !== window) {
                console.warn('texpander: focus moved while a snippet was being inserted; the rest was left out');
                break;
            }
            if (step.text !== undefined) {
                // The app reads the clipboard after the key event: the text before must be read
                // before the clipboard changes.
                if (lastPaste !== null) {
                    await sleepSince(lastPaste, restoreMs);
                    await this._setClipboardStep(step);
                } else if (i > 0) {
                    await this._setClipboardStep(step);
                }
                await sleep(this._settings.get_int('paste-delay-ms'));
                const wmClass = global.display.focus_window?.get_wm_class() ?? null;
                this._chord(pasteChord(wmClass, this._settings.get_strv('terminal-wm-classes')));
                lastPaste = GLib.get_monotonic_time();
            } else if (step.keys) {
                // Apps paste asynchronously: a key sent at once can land before the text.
                if (lastPaste !== null)
                    await sleepSince(lastPaste, cursorMs);
                for (let n = 0; n < step.times; n++)
                    this._chord(step.keys);
            } else {
                await sleep(step.delay);
            }
        }
        if (cursorBack > 0 || switchTo) {
            // Left presses sent at once can land before the text and put the cursor early.
            // Switching the input source is held back the same way, so the paste is not
            // still on its way through the input method when the engine changes.
            if (lastPaste !== null)
                await sleepSince(lastPaste, cursorMs);
            if (global.display.focus_window === window) {
                for (let i = 0; i < cursorBack; i++)
                    this._chord(['Left']);
            }
        }
        if (switchTo)
            this._switchSource(switchTo);

        // The app reads the clipboard after the key event; restoring too soon would paste the
        // old text. Only text is restored: an image on the clipboard is lost (see README).
        if (lastPaste === null)
            return; // only keys were pressed: the clipboard was never changed
        await sleepSince(lastPaste, restoreMs);
        if (saved !== null)
            setClipboardText(saved);
        stopRichClipboard();
    }

    /** Put a text step on the clipboard: as HTML and plain text for rich text, else as text. */
    async _setClipboardStep({text, html}) {
        if (html === null || !await setRichClipboard(this._settings.get_string('texpander-path'), text, html))
            setClipboardText(text);
    }

    /** How typed keywords may expand in the focused window now: 'en', 'vi' or null. */
    _expandMode() {
        const source = this._sources?.currentSource ?? null;
        return expandMode({
            wmClass: global.display.focus_window?.get_wm_class() ?? null,
            excluded: this._settings.get_strv('auto-expand-excluded-wm-classes'),
            source: isBamboo(source) ? 'bamboo' : sourceLang(source) ?? '',
            vietnamese: this._followIme(),
            normal: Main.actionMode === Shell.ActionMode.NORMAL && !Main.sessionMode.isLocked,
        });
    }

    /** Start or stop `texpander watch` to follow the auto-expand setting. */
    _syncWatch() {
        if (this._settings.get_boolean('auto-expand'))
            this._startWatch();
        else
            this._stopWatch();
    }

    _startWatch() {
        if (this._watch)
            return;
        let proc;
        try {
            proc = Gio.Subprocess.new([this._settings.get_string('texpander-path'), 'watch'],
                Gio.SubprocessFlags.STDIN_PIPE | Gio.SubprocessFlags.STDOUT_PIPE | Gio.SubprocessFlags.STDERR_PIPE);
        } catch (e) {
            console.warn(`texpander: could not start auto-expand: ${e.message}`);
            return;
        }
        const cancel = new Gio.Cancellable();
        const stderr = [];
        this._watch = {proc, cancel, stdin: proc.get_stdin_pipe()};
        this._watchState = null;
        this._readLines(proc.get_stdout_pipe(), cancel, line => {
            if (isKeyAfter(line)) {
                this._keyAfterHit = true;
                return;
            }
            const req = parseRequest(line);
            if (req)
                this._expand(req).catch(logError);
        });
        this._readLines(proc.get_stderr_pipe(), cancel, line => {
            stderr.push(line);
            if (stderr.length > WATCH_STDERR_LINES)
                stderr.shift();
        });
        this._sendEmoji();
        proc.wait_async(null, (p, res) => {
            try {
                p.wait_finish(res);
            } catch {}
            if (this._watch?.proc !== p)
                return; // stopped on purpose
            this._watch = null;
            cancel.cancel();
            const status = p.get_if_exited() ? p.get_exit_status() : -1;
            console.warn(`texpander: auto-expand stopped (exit ${status}): ${stderr.join(' ')}`);
            if (status === WATCH_NO_ACCESS) {
                Main.notify('Texpander can\u2019t read the keyboard',
                    'Typed keywords need read access to /dev/input. See "Auto-expand" in the texpander README, then log out and back in.');
            }
        });
        this._sendState();
    }

    _stopWatch() {
        const w = this._watch;
        if (!w)
            return;
        this._watch = null;
        w.cancel.cancel();
        try {
            w.stdin.close(null); // the watcher exits when its stdin closes
        } catch {}
        w.proc.send_signal(15);
        this._followIme();
    }

    /** Call `onLine` for each line `stream` gives, until it ends or `cancel` fires. */
    _readLines(stream, cancel, onLine) {
        const data = new Gio.DataInputStream({base_stream: stream, close_base_stream: true});
        const next = () => data.read_line_async(GLib.PRIORITY_DEFAULT, cancel, (d, res) => {
            let line;
            try {
                [line] = d.read_line_finish_utf8(res);
            } catch {
                return; // cancelled or closed
            }
            if (line === null)
                return;
            onLine(line);
            next();
        });
        next();
    }

    /** Tell the watcher one word: "on", "vi", "off", "reset", "emoji" or "noemoji". */
    _tellWatch(word) {
        if (!this._watch)
            return;
        try {
            this._watch.stdin.write_all(new TextEncoder().encode(`${word}\n`), null);
        } catch (e) {
            console.warn(`texpander: could not reach auto-expand: ${e.message}`);
        }
    }

    /** Tell the watcher whether to report emoji shortcodes (TEX-25). */
    _sendEmoji() {
        this._tellWatch(this._settings.get_boolean('emoji-shortcodes') ? 'emoji' : 'noemoji');
    }

    /** Send "on", "vi" or "off" when how the focused window may expand has changed. */
    _sendState() {
        if (!this._watch)
            return;
        const word = {en: 'on', vi: 'vi'}[this._expandMode()] ?? 'off';
        if (word !== this._watchState) {
            this._watchState = word;
            this._tellWatch(word);
        }
    }

    /** Focus moved, or the shell took or gave back the keyboard: forget what was typed. */
    _focusMoved() {
        this._tellWatch('reset');
        this._ime?.clear();
        if (this._stateIdle)
            return;
        this._stateIdle = GLib.idle_add(GLib.PRIORITY_DEFAULT, () => {
            this._stateIdle = 0;
            this._sendState();
            return GLib.SOURCE_REMOVE;
        });
    }

    /** Write the active input source's label for the picker, if it changed. */
    _writeSource() {
        const label = sourceLabel(this._sources.currentSource);
        if (label === this._sourceLabel)
            return;
        try {
            GLib.mkdir_with_parents(GLib.path_get_dirname(SOURCE_FILE), 0o700);
            GLib.file_set_contents(SOURCE_FILE, `${label}\n`);
            this._sourceLabel = label;
        } catch (e) {
            console.warn(`texpander: could not write ${SOURCE_FILE}: ${e.message}`);
        }
    }

    /** Switch to the user's first English or Vietnamese input source, if they have one. */
    _switchSource(lang) {
        if (!this._sources)
            return; // disabled while the pick was running
        const source = findSource(Object.values(this._sources.inputSources), lang);
        if (!source)
            console.warn(`texpander: no ${lang} input source to switch to`);
        else if (source !== this._sources.currentSource)
            source.activate(true);
    }

    /**
     * Run texpander with `args` (`pick --json` or `expand --json <keyword>`); its stdout, or null
     * when the user cancelled or there was nothing to insert. `stdin`, if given, is written to it.
     */
    async _runTexpander(args, clipboard, stdin = null) {
        const launcher = new Gio.SubprocessLauncher({
            flags: Gio.SubprocessFlags.STDOUT_PIPE | Gio.SubprocessFlags.STDERR_PIPE |
                (stdin === null ? 0 : Gio.SubprocessFlags.STDIN_PIPE),
        });
        // Small clipboards go in the environment; a large one would overflow it (E2BIG) and the
        // picker would not start, so then the picker reads the clipboard itself.
        const env = clipboardEnv(clipboard);
        if (env === null)
            launcher.unsetenv('TEXPANDER_CLIPBOARD');
        else
            launcher.setenv('TEXPANDER_CLIPBOARD', env, true);
        const proc = launcher.spawnv([this._settings.get_string('texpander-path'), ...args]);
        const [stdout, stderr] = await new Promise((resolve, reject) => {
            proc.communicate_utf8_async(stdin, null, (p, res) => {
                try {
                    const [, o, e] = p.communicate_utf8_finish(res);
                    resolve([o, e]);
                } catch (err) {
                    reject(err);
                }
            });
        });
        if (proc.get_successful())
            return stdout;
        if (proc.get_exit_status() !== 1 && stderr)
            console.warn(`texpander: ${args[0]} failed: ${stderr.trim()}`);
        return null;
    }

    /** Wait until `target` has focus again after the picker closes (or a short while if none). */
    async _waitForFocus(target) {
        for (let waited = 0; waited < FOCUS_WAIT_MS; waited += FOCUS_POLL_MS) {
            const focus = global.display.focus_window;
            if (target ? focus === target : focus?.get_wm_class() !== 'texpander')
                return;
            await sleep(FOCUS_POLL_MS);
        }
    }

    /** Press the keys in order, release them in reverse. */
    _chord(names) {
        const keyvals = names.map(n => Clutter[`KEY_${n}`]);
        let t = GLib.get_monotonic_time();
        for (const k of keyvals)
            this._keyboard.notify_keyval(t++, k, Clutter.KeyState.PRESSED);
        for (const k of keyvals.reverse())
            this._keyboard.notify_keyval(t++, k, Clutter.KeyState.RELEASED);
    }
}
