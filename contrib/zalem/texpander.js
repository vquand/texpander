// Zalem wheel slice for texpander (TEX-9).
//
// Copy this file to gnome-zalem's modules/texpander.js, add it to MODULES in Zalem's extension.js
// and add the matching entry to the Rust FACTORIES list, as for modules/meowphone.js. Written
// against the slice shape in PLAN.md (static meta + activate()); check it against meowphone.js
// when you copy it, since that file is in another repository.
//
// The slice only asks the texpander GNOME Shell extension to open the picker, over D-Bus. The
// extension does the rest (focus, paste, clipboard restore), so a pick from the wheel behaves
// exactly like one from texpander's own shortcut. Needs the texpander extension enabled.

import Gio from 'gi://Gio';

export default class TexpanderSlice {
    static meta = {id: 'texpander', title: 'Snippets', icon: 'edit-paste-symbolic'};

    activate() {
        Gio.DBus.session.call('io.github.vquand.Texpander', '/io/github/vquand/Texpander',
            'io.github.vquand.Texpander', 'Pick', null, null, Gio.DBusCallFlags.NONE, -1, null,
            (bus, res) => {
                try {
                    bus.call_finish(res);
                } catch (e) {
                    console.warn(`texpander slice: is the texpander extension enabled? ${e.message}`);
                }
            });
    }
}
