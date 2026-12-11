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

/** At most this many steps, presses of one chord, and milliseconds of one wait (TEX-23). */
export const MAX_STEPS = 200;
export const MAX_TIMES = 100;
export const MAX_DELAY_MS = 10000;
/** At most this long waiting in all, so a snippet can't hold the keyboard for minutes. */
export const MAX_TOTAL_DELAY_MS = 30000;

/** Key names a step may press: the ones `texpander` writes for #{key:…} and #{shortcut:…}. */
const KEY_NAME = /^(Control_L|Shift_L|Alt_L|Super_L|Return|Tab|Escape|space|BackSpace|Delete|Insert|Home|End|Page_Up|Page_Down|Up|Down|Left|Right|F([1-9]|1[0-9]|2[0-4])|[a-z0-9])$/;

/**
 * Read the `steps` of `texpander pick --json` output (TEX-23): `{"text", "html"?}` to paste,
 * `{"keys": [...], "times": n}` to press, `{"delay": ms}` to wait. null when there are none or
 * any is wrong, and then the text alone is pasted.
 * @param {unknown} steps
 * @returns {Array<{text: string, html: string|null}|{keys: string[], times: number}|{delay: number}>|null}
 */
export function parseSteps(steps) {
    if (!Array.isArray(steps) || steps.length === 0 || steps.length > MAX_STEPS)
        return null;
    const out = [];
    let waited = 0;
    for (const s of steps) {
        if (s && typeof s.text === 'string' && (s.html === undefined || typeof s.html === 'string')) {
            out.push({text: s.text, html: s.html ?? null});
        } else if (s && Array.isArray(s.keys) && s.keys.length > 0 && s.keys.length <= 5 &&
            s.keys.every(k => typeof k === 'string' && KEY_NAME.test(k))) {
            const times = Number.isInteger(s.times) && s.times > 0 ? Math.min(s.times, MAX_TIMES) : 1;
            out.push({keys: [...s.keys], times});
        } else if (s && Number.isInteger(s.delay) && s.delay >= 0) {
            const ms = Math.min(s.delay, MAX_DELAY_MS, MAX_TOTAL_DELAY_MS - waited);
            waited += ms;
            out.push({delay: ms});
        } else {
            return null;
        }
    }
    return out;
}

/**
 * Read `texpander pick --json` output: `{"text": "...", "cursor_back": n, "switch_to": "vi"}`,
 * with `"html"` for a rich text snippet (TEX-24) or `"steps"` when it presses keys or waits
 * (TEX-23). `switch_to` (TEX-16) is 'en', 'vi', or absent or null to keep the input source.
 * Anything that is not that JSON is taken as plain text, so an older binary still works.
 * @param {string} stdout
 * @returns {{text: string, cursorBack: number, switchTo: 'en'|'vi'|null, html: string|null,
 *   steps: ReturnType<typeof parseSteps>}}
 */
export function parsePickOutput(stdout) {
    try {
        const v = JSON.parse(stdout);
        if (v && typeof v.text === 'string') {
            const n = Number.isInteger(v.cursor_back) && v.cursor_back > 0 ? v.cursor_back : 0;
            const switchTo = v.switch_to === 'en' || v.switch_to === 'vi' ? v.switch_to : null;
            const html = typeof v.html === 'string' ? v.html : null;
            return {text: v.text, cursorBack: Math.min(n, MAX_LEFT), switchTo, html, steps: parseSteps(v.steps)};
        }
    } catch {
        // not JSON: plain text
    }
    return {text: stdout, cursorBack: 0, switchTo: null, html: null, steps: null};
}

/** `s` with &, < and > written as HTML entities. */
export function escapeHtml(s) {
    return s.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;');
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
