// Texpander's GNOME Shell side (TEX-3, TEX-7, TEX-8, TEX-14, TEX-16).
//
// It opens the picker (`texpander pick --json`) from its own global shortcut or from the D-Bus
// method io.github.vquand.Texpander.Pick (which the Zalem wheel slice calls), then inserts the
// result by clipboard paste: save the clipboard, put the snippet on it, wait for focus to go back
// to the window that had it, press Ctrl+V (Ctrl+Shift+V in terminals) on a Clutter virtual
// keyboard, press Left to reach #{cursor}, and put the old clipboard back.
//
// Pasted text skips the input method, so ibus-bamboo cannot garble it. Only texpander's own
// pick ever sends a paste; the user's own Ctrl+V never triggers anything.
//
// It also writes the active input source ("en", "vi" or the source's short name) to
// $XDG_RUNTIME_DIR/texpander/input-source for the picker to show, and after a snippet that asks
// for it, switches to the English or Vietnamese input source.

import Clutter from 'gi://Clutter';
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import Meta from 'gi://Meta';
import Shell from 'gi://Shell';
import St from 'gi://St';

import * as Keyboard from 'resource:///org/gnome/shell/ui/status/keyboard.js';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';

import {clipboardEnv, pasteChord, parsePickOutput} from './insert.js';
import {findSource, sourceLabel} from './inputsource.js';

const BUS_NAME = 'io.github.vquand.Texpander';
const OBJECT_PATH = '/io/github/vquand/Texpander';
const IFACE = `<node>
  <interface name="${BUS_NAME}">
    <method name="Pick"/>
  </interface>
</node>`;

const FOCUS_WAIT_MS = 1000;
const FOCUS_POLL_MS = 20;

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
        this._sources.connectObject('current-source-changed', () => this._writeSource(), this);
        this._writeSource();
    }

    disable() {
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
            const out = await this._runPicker(saved);
            if (out === null)
                return; // cancelled
            const {text, cursorBack, switchTo} = parsePickOutput(out);
            if (text === '')
                return;

            setClipboardText(text);
            await this._waitForFocus(target);
            await sleep(this._settings.get_int('paste-delay-ms'));
            const wmClass = global.display.focus_window?.get_wm_class() ?? null;
            this._chord(pasteChord(wmClass, this._settings.get_strv('terminal-wm-classes')));
            if (cursorBack > 0 || switchTo) {
                // Apps paste asynchronously (they fetch the clipboard after the key event), so
                // Left presses sent at once can land before the text and put the cursor early.
                // Switching the input source is held back the same way, so the paste is not
                // still on its way through the input method when the engine changes.
                await sleep(this._settings.get_int('cursor-delay-ms'));
                for (let i = 0; i < cursorBack; i++)
                    this._chord(['Left']);
            }
            if (switchTo)
                this._switchSource(switchTo);

            // The app reads the clipboard after the key event; restoring too soon would paste the
            // old text. Only text is restored: an image on the clipboard is lost (see README).
            await sleep(this._settings.get_int('restore-delay-ms'));
            if (saved !== null)
                setClipboardText(saved);
        } finally {
            this._busy = false;
        }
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

    /** Run `texpander pick --json`; its stdout, or null when the user cancelled. */
    async _runPicker(clipboard) {
        const launcher = new Gio.SubprocessLauncher({
            flags: Gio.SubprocessFlags.STDOUT_PIPE | Gio.SubprocessFlags.STDERR_PIPE,
        });
        // Small clipboards go in the environment; a large one would overflow it (E2BIG) and the
        // picker would not start, so then the picker reads the clipboard itself.
        const env = clipboardEnv(clipboard);
        if (env === null)
            launcher.unsetenv('TEXPANDER_CLIPBOARD');
        else
            launcher.setenv('TEXPANDER_CLIPBOARD', env, true);
        const proc = launcher.spawnv([this._settings.get_string('texpander-path'), 'pick', '--json']);
        const [stdout, stderr] = await new Promise((resolve, reject) => {
            proc.communicate_utf8_async(null, null, (p, res) => {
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
            console.warn(`texpander: picker failed: ${stderr.trim()}`);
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
