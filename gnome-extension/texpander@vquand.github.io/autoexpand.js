// Pure helpers for typed keywords (TEX-17 to TEX-22). No GNOME imports here, so they can be
// tested with plain `node --test` (see ../test/).
//
// `texpander watch` reads the keyboard and prints one JSON line per typed keyword:
// {"keyword": ";sig", "erase": 5, "suffix": " "}, with "bamboo": {"direct": 1, "ime": "sig "}
// added under Bamboo, "emoji": "😄" for an emoji shortcode such as ":smile:" (TEX-25), and
// {"typed": true} for the first key pressed after a keyword. The
// extension tells it on stdin whether the focused window may expand
// ("on", "vi" under Bamboo, or "off"), when focus moves ("reset"), and whether emoji shortcodes
// are on ("emoji" or "noemoji").

import {escapeHtml} from './insert.js';

/** At most this many characters are erased, so a bad line can't wipe a document. */
export const MAX_ERASE = 64;

/**
 * Read one line from `texpander watch`; null if it is not a request.
 * @param {string} line
 * @returns {{keyword: string, erase: number, suffix: string,
 *   bamboo: {direct: number, ime: string}|null, emoji: string|null}|null}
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
    let bamboo = null;
    if (v.bamboo !== undefined) {
        const b = v.bamboo;
        // Of the characters to erase, how many went straight to the app and which through Bamboo.
        if (!b || !Number.isInteger(b.direct) || b.direct < 0 || typeof b.ime !== 'string' ||
            b.direct + [...b.ime].length !== v.erase)
            return null;
        bamboo = {direct: b.direct, ime: b.ime};
    }
    let emoji = null;
    if (v.emoji !== undefined) {
        // An emoji replaces its whole shortcode, so it has no suffix, and is never typed under Bamboo.
        if (typeof v.emoji !== 'string' || v.emoji === '' || v.emoji.length > 32 || bamboo || suffix !== '' ||
            v.erase !== [...v.keyword].length)
            return null;
        emoji = v.emoji;
    }
    return {keyword: v.keyword, erase: v.erase, suffix, bamboo, emoji};
}

/**
 * Whether an emoji shortcode may expand in a window of class `wmClass` (TEX-25).
 * @param {string|null} wmClass
 * @param {string[]} excluded the emoji-excluded-wm-classes setting
 */
export function emojiAllowed(wmClass, excluded) {
    const cls = (wmClass ?? '').toLowerCase();
    return cls !== '' && !excluded.some(e => e.toLowerCase() === cls);
}

/**
 * Whether a line from `texpander watch` says a key was pressed after the last keyword.
 * @param {string} line
 */
export function isKeyAfter(line) {
    try {
        return JSON.parse(line)?.typed === true;
    } catch {
        return false;
    }
}

/**
 * How typed keywords may expand in the focused window: 'en', 'vi' (under Bamboo, TEX-22) or not
 * at all (null).
 * @param {object} s
 * @param {string|null} s.wmClass the focused window's class; null when no window has focus
 * @param {string[]} s.excluded the auto-expand-excluded-wm-classes setting (TEX-20)
 * @param {string} s.source the input source: 'en' for English input, 'bamboo' for ibus-bamboo,
 *   anything else for other sources, which pause auto-expand (TEX-21)
 * @param {boolean} s.vietnamese the auto-expand-vietnamese setting is on and what the input
 *   method sends can be followed; without it Bamboo pauses auto-expand too (TEX-21)
 * @param {boolean} s.normal whether the desktop is in its normal mode: not locked, no shell
 *   dialog (a password prompt), no overview
 * @returns {'en'|'vi'|null}
 */
export function expandMode({wmClass, excluded, source, vietnamese, normal}) {
    if (!normal || !wmClass)
        return null;
    const cls = wmClass.toLowerCase();
    // texpander's own windows (the picker, the manager) never expand.
    if (cls === 'texpander' || excluded.some(e => e.toLowerCase() === cls))
        return null;
    if (source === 'en')
        return 'en';
    return source === 'bamboo' && vietnamese ? 'vi' : null;
}

/**
 * The picked text with the typed delimiter put back after it (in its HTML and its last step
 * too), and the Left presses for #{cursor} counted past the delimiter.
 * @param {{text: string, cursorBack: number, html?: string|null, steps?: Array|null}} r
 * @param {string} suffix
 */
export function withSuffix(r, suffix) {
    const n = [...suffix].length;
    if (n === 0)
        return r;
    const out = {...r, text: r.text + suffix, cursorBack: r.cursorBack > 0 ? r.cursorBack + n : 0};
    if (typeof r.html === 'string')
        out.html = r.html + escapeHtml(suffix);
    if (Array.isArray(r.steps)) {
        const steps = [...r.steps];
        const last = steps[steps.length - 1];
        if (last && typeof last.text === 'string')
            steps[steps.length - 1] = {text: last.text + suffix, html: last.html === null ? null : last.html + escapeHtml(suffix)};
        else
            steps.push({text: suffix, html: null});
        out.steps = steps;
    }
    return out;
}
