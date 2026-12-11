// Pure helpers for typed keywords (TEX-17 to TEX-21). No GNOME imports here, so they can be
// tested with plain `node --test` (see ../test/).
//
// `texpander watch` reads the keyboard and prints one JSON line per typed keyword:
// {"keyword": ";sig", "erase": 5, "suffix": " "}. The extension tells it on stdin whether the
// focused window may expand ("on" / "off") and when focus moves ("reset").

/** At most this many characters are erased, so a bad line can't wipe a document. */
export const MAX_ERASE = 64;

/**
 * Read one line from `texpander watch`; null if it is not a request.
 * @param {string} line
 * @returns {{keyword: string, erase: number, suffix: string}|null}
 */
export function parseRequest(line) {
    let v;
    try {
        v = JSON.parse(line);
    } catch {
        return null;
    }
    if (!v || typeof v.keyword !== 'string' || v.keyword === '')
        return null;
    if (!Number.isInteger(v.erase) || v.erase < 1 || v.erase > MAX_ERASE)
        return null;
    const suffix = typeof v.suffix === 'string' && [...v.suffix].length <= 1 ? v.suffix : '';
    return {keyword: v.keyword, erase: v.erase, suffix};
}

/**
 * Whether typed keywords may expand in the focused window.
 * @param {object} s
 * @param {string|null} s.wmClass the focused window's class; null when no window has focus
 * @param {string[]} s.excluded the auto-expand-excluded-wm-classes setting (TEX-20)
 * @param {string} s.source the input source label: auto-expand works with English input only,
 *   so it pauses while Bamboo or any other source is active (TEX-21)
 * @param {boolean} s.normal whether the desktop is in its normal mode: not locked, no shell
 *   dialog (a password prompt), no overview
 * @returns {boolean}
 */
export function mayExpand({wmClass, excluded, source, normal}) {
    if (!normal || !wmClass || source !== 'en')
        return false;
    const cls = wmClass.toLowerCase();
    // texpander's own windows (the picker, the manager) never expand.
    return cls !== 'texpander' && !excluded.some(e => e.toLowerCase() === cls);
}

/**
 * The picked text with the typed delimiter put back after it, and the Left presses for
 * #{cursor} counted past the delimiter.
 * @param {{text: string, cursorBack: number}} r
 * @param {string} suffix
 */
export function withSuffix(r, suffix) {
    const n = [...suffix].length;
    return {...r, text: r.text + suffix, cursorBack: r.cursorBack > 0 ? r.cursorBack + n : 0};
}
