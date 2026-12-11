// The clipboard for a rich text snippet (TEX-24): one offer with the snippet as HTML and as
// plain text, so an app that takes formatting (a mail editor, a document) pastes it formatted
// and any other app pastes the text.
//
// GNOME Shell 46 can't offer two types from an extension (St.Clipboard takes one, and GJS can't
// implement Meta.SelectionSource's read). So `texpander clip-serve`, an X11 client on GNOME's
// Xwayland, takes the clipboard with both, and GNOME passes them on to Wayland apps. It gives the
// clipboard up when the old one is put back, or after a minute.

import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import Meta from 'gi://Meta';

/** How long GNOME may take to see the new clipboard, in milliseconds. */
const READY_MS = 1500;

let server = null;

/** Stop the last `clip-serve`, if it still runs. */
export function stopRichClipboard() {
    server?.force_exit();
    server = null;
}

/** Stop `proc` and wait until it is gone, so it can't take the clipboard after the caller does. */
const stopAndWait = proc => new Promise(resolve => {
    proc.force_exit();
    proc.wait_async(null, () => resolve());
});

/**
 * Put `text` and its `html` on the clipboard as one offer, through `texpander clip-serve`.
 * @param {string} texpander the texpander binary
 * @returns {Promise<boolean>} false when it could not, so the caller can put plain text there
 */
export async function setRichClipboard(texpander, text, html) {
    stopRichClipboard();
    if (!GLib.getenv('DISPLAY'))
        return false; // no Xwayland
    const selection = global.display.get_selection();
    let proc, done;
    const ready = new Promise(resolve => {
        done = resolve;
    });
    // Done once GNOME has the new owner and it offers HTML.
    const id = selection.connect('owner-changed', (_s, type, source) => {
        if (type === Meta.SelectionType.SELECTION_CLIPBOARD && source?.get_mimetypes().includes('text/html'))
            done(true);
    });
    let timeout = GLib.timeout_add(GLib.PRIORITY_DEFAULT, READY_MS, () => {
        timeout = 0;
        done(false);
        return GLib.SOURCE_REMOVE;
    });
    try {
        proc = Gio.Subprocess.new([texpander, 'clip-serve'],
            Gio.SubprocessFlags.STDIN_PIPE | Gio.SubprocessFlags.STDOUT_SILENCE | Gio.SubprocessFlags.STDERR_PIPE);
        server = proc;
        proc.communicate_utf8_async(JSON.stringify({text, html}), null, (p, res) => {
            try {
                const [, , err] = p.communicate_utf8_finish(res);
                if (!p.get_successful() && err)
                    console.warn(`texpander: clip-serve: ${err.trim()}`);
            } catch {}
            done(false); // it ended: either it never took the clipboard, or someone else has it
        });
        const ok = await ready;
        if (!ok && server === proc) {
            server = null;
            await stopAndWait(proc);
        }
        return ok;
    } catch (e) {
        console.warn(`texpander: could not offer rich text: ${e.message}`);
        return false;
    } finally {
        selection.disconnect(id);
        if (timeout)
            GLib.source_remove(timeout);
    }
}
