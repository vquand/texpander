// Test only: D-Bus hooks for the headless sandbox in run.sh. It types keys on a virtual keyboard,
// so it must never be installed on a real desktop.

import Clutter from 'gi://Clutter';
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import Shell from 'gi://Shell';
import St from 'gi://St';

import * as Keyboard from 'resource:///org/gnome/shell/ui/status/keyboard.js';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';

const IFACE = `<node>
  <interface name="io.github.vquand.TexpanderSandbox">
    <method name="FocusClass"><arg type="s" direction="out"/></method>
    <method name="Keys"><arg type="as" direction="in"/></method>
    <method name="Type"><arg type="s" direction="in"/></method>
    <method name="SetClipboard"><arg type="s" direction="in"/></method>
    <method name="SetClipboardFromFile"><arg type="s" direction="in"/></method>
    <method name="GetClipboard"><arg type="s" direction="out"/></method>
    <method name="Screenshot"><arg type="s" direction="in"/></method>
    <method name="HideOverview"/>
    <method name="StartedUp"><arg type="b" direction="out"/></method>
    <method name="ActivateModule"><arg type="s" direction="in"/></method>
    <method name="InputSource"><arg type="s" direction="out"/></method>
    <method name="SetInputSource"><arg type="s" direction="in"/></method>
  </interface>
</node>`;

/** The unshifted key of each shifted symbol on a US keyboard. */
const SHIFTED = Object.fromEntries([...'!@#$%^&*()_+{}|:"<>?~'].map((c, i) => [c, "1234567890-=[]\\;',./`"[i]]));

export default class Sandbox {
    enable() {
        this._kb = Clutter.get_default_backend().get_default_seat()
            .create_virtual_device(Clutter.InputDeviceType.KEYBOARD_DEVICE);
        this._dbus = Gio.DBusExportedObject.wrapJSObject(IFACE, this);
        this._dbus.export(Gio.DBus.session, '/io/github/vquand/TexpanderSandbox');
        this._id = Gio.bus_own_name_on_connection(Gio.DBus.session, 'io.github.vquand.TexpanderSandbox',
            Gio.BusNameOwnerFlags.NONE, null, null);
    }

    disable() {
        this._dbus.unexport();
        Gio.bus_unown_name(this._id);
        this._kb.run_dispose();
    }

    FocusClass() {
        return global.display.focus_window?.get_wm_class() ?? '';
    }

    /** Press each chord, like "Control_L+v" or "Return"; keys are Clutter KEY_ names. */
    Keys(chords) {
        let t = GLib.get_monotonic_time();
        for (const chord of chords) {
            const keys = chord.split('+').map(n => Clutter[`KEY_${n}`]);
            for (const k of keys)
                this._kb.notify_keyval(t++, k, Clutter.KeyState.PRESSED);
            for (const k of keys.reverse())
                this._kb.notify_keyval(t++, k, Clutter.KeyState.RELEASED);
        }
    }

    /** Type plain ASCII text. */
    Type(text) {
        let t = GLib.get_monotonic_time();
        for (const ch of text) {
            // Hold Shift by hand for capitals and shifted symbols (US layout): a nested shell does
            // not add it for us.
            const lower = SHIFTED[ch] ?? ch.toLowerCase();
            const shift = lower !== ch && [...lower].length === 1;
            const k = Clutter.unicode_to_keysym((shift ? lower : ch).codePointAt(0));
            if (shift)
                this._kb.notify_keyval(t++, Clutter.KEY_Shift_L, Clutter.KeyState.PRESSED);
            this._kb.notify_keyval(t++, k, Clutter.KeyState.PRESSED);
            this._kb.notify_keyval(t++, k, Clutter.KeyState.RELEASED);
            if (shift)
                this._kb.notify_keyval(t++, Clutter.KEY_Shift_L, Clutter.KeyState.RELEASED);
        }
    }

    SetClipboard(text) {
        St.Clipboard.get_default().set_text(St.ClipboardType.CLIPBOARD, text);
    }

    /** For text too large to pass as a command-line argument. */
    SetClipboardFromFile(path) {
        const [, bytes] = GLib.file_get_contents(path);
        this.SetClipboard(new TextDecoder().decode(bytes));
    }

    GetClipboardAsync(_params, invocation) {
        St.Clipboard.get_default().get_text(St.ClipboardType.CLIPBOARD, (_c, text) =>
            invocation.return_value(new GLib.Variant('(s)', [text ?? ''])));
    }

    ScreenshotAsync([path], invocation) {
        const stream = Gio.File.new_for_path(path).replace(null, false, Gio.FileCreateFlags.NONE, null);
        new Shell.Screenshot().screenshot(false, stream, (shot, res) => {
            try {
                shot.screenshot_finish(res);
                stream.close(null);
                invocation.return_value(null);
            } catch (e) {
                invocation.return_dbus_error('io.github.vquand.TexpanderSandbox.Error', e.message);
            }
        });
    }

    /** Load a Zalem-style slice module from a file and call its activate(), as the wheel does. */
    ActivateModuleAsync([path], invocation) {
        import(`file://${path}`).then(m => {
            new m.default().activate();
            invocation.return_value(null);
        }).catch(e => invocation.return_dbus_error('io.github.vquand.TexpanderSandbox.Error', e.message));
    }

    /** The active input source's id, such as "us" or "vn". */
    InputSource() {
        return Keyboard.getInputSourceManager().currentSource?.id ?? '';
    }

    /** Switch input source by id, as the user would with Super+Space. */
    SetInputSource(id) {
        const sources = Object.values(Keyboard.getInputSourceManager().inputSources);
        const source = sources.find(s => s.id === id);
        if (!source)
            throw new Error(`no input source ${id} (have ${sources.map(s => s.id).join(', ')})`);
        source.activate(true);
    }

    /** Whether the startup animation is over; until then no window gets focus. */
    StartedUp() {
        return !Main.layoutManager._startingUp;
    }

    HideOverview() {
        Main.overview.hide();
    }
}
