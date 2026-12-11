// Pure helpers for inserting a picked snippet. No GNOME imports here, so they can be tested
// with plain `node --test` (see ../test/).

/** wm_class values of common terminals, which paste with Ctrl+Shift+V (TEX-8). */
export const DEFAULT_TERMINALS = [
    'gnome-terminal-server',
    'org.gnome.Terminal',
    'org.gnome.Console',
    'kgx',
    'org.gnome.Ptyxis',
    'com.raggesilver.BlackBox',
    'kitty',
    'Alacritty',
    'foot',
    'footclient',
    'org.wezfurlong.wezterm',
    'com.mitchellh.ghostty',
    'com.gexperts.Tilix',
    'Tilix',
    'terminator',
    'org.kde.konsole',
    'konsole',
];

/**
 * The paste chord for the focused window: Ctrl+Shift+V in a terminal, else Ctrl+V.
 * Matching ignores case.
 * @param {string|null} wmClass
 * @param {string[]} terminals
 * @returns {string[]} key names, pressed in order and released in reverse
 */
export function pasteChord(wmClass, terminals = DEFAULT_TERMINALS) {
    const cls = (wmClass ?? '').toLowerCase();
    const isTerminal = cls !== '' && terminals.some(t => t.toLowerCase() === cls);
    return isTerminal ? ['Control_L', 'Shift_L', 'v'] : ['Control_L', 'v'];
}

/** At most this many Left presses for #{cursor}, so a bad value can't hold the keyboard. */
export const MAX_LEFT = 2000;

/**
 * Read `texpander pick --json` output: `{"text": "...", "cursor_back": n}`. Anything that is not
 * that JSON is taken as plain text, so an older binary still works.
 * @param {string} stdout
 * @returns {{text: string, cursorBack: number}}
 */
export function parsePickOutput(stdout) {
    try {
        const v = JSON.parse(stdout);
        if (v && typeof v.text === 'string') {
            const n = Number.isInteger(v.cursor_back) && v.cursor_back > 0 ? v.cursor_back : 0;
            return {text: v.text, cursorBack: Math.min(n, MAX_LEFT)};
        }
    } catch {
        // not JSON: plain text
    }
    return {text: stdout, cursorBack: 0};
}
