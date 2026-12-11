// Pure helpers for inserting a picked snippet. No GNOME imports here, so they can be tested
// with plain `node --test` (see ../test/).

/**
 * The paste chord for the focused window: Ctrl+Shift+V in a terminal, else Ctrl+V (TEX-8).
 * Matching ignores case.
 * @param {string|null} wmClass
 * @param {string[]} terminals the terminal-wm-classes setting, the one list of terminals
 * @returns {string[]} key names, pressed in order and released in reverse
 */
export function pasteChord(wmClass, terminals) {
    const cls = (wmClass ?? '').toLowerCase();
    const isTerminal = cls !== '' && terminals.some(t => t.toLowerCase() === cls);
    return isTerminal ? ['Control_L', 'Shift_L', 'v'] : ['Control_L', 'v'];
}

/** At most this many Left presses for #{cursor}, so a bad value can't hold the keyboard. */
export const MAX_LEFT = 2000;

/**
 * Read `texpander pick --json` output: `{"text": "...", "cursor_back": n, "switch_to": "vi"}`.
 * `switch_to` (TEX-16) is 'en', 'vi', or absent or null to keep the input source. Anything that
 * is not that JSON is taken as plain text, so an older binary still works.
 * @param {string} stdout
 * @returns {{text: string, cursorBack: number, switchTo: 'en'|'vi'|null}}
 */
export function parsePickOutput(stdout) {
    try {
        const v = JSON.parse(stdout);
        if (v && typeof v.text === 'string') {
            const n = Number.isInteger(v.cursor_back) && v.cursor_back > 0 ? v.cursor_back : 0;
            const switchTo = v.switch_to === 'en' || v.switch_to === 'vi' ? v.switch_to : null;
            return {text: v.text, cursorBack: Math.min(n, MAX_LEFT), switchTo};
        }
    } catch {
        // not JSON: plain text
    }
    return {text: stdout, cursorBack: 0, switchTo: null};
}

/**
 * Largest clipboard, in UTF-8 bytes, handed to the picker in TEXPANDER_CLIPBOARD. Linux refuses
 * an environment string over 128 KiB (MAX_ARG_STRLEN), which would stop the picker from starting.
 */
export const MAX_ENV_CLIPBOARD = 64 * 1024;

/**
 * The value for TEXPANDER_CLIPBOARD, or null to leave it unset so the picker reads the clipboard
 * itself (it is still the user's own then: the snippet goes on it only after the picker exits).
 * @param {string|null} text
 * @returns {string|null}
 */
export function clipboardEnv(text) {
    if (text === null || text === undefined)
        return null;
    return new TextEncoder().encode(text).length <= MAX_ENV_CLIPBOARD ? text : null;
}
