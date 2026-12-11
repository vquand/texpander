// Pure helpers for input sources (TEX-14, TEX-16). No GNOME imports here, so they can be tested
// with plain `node --test` (see ../test/). A source is what GNOME Shell's InputSourceManager
// lists: {type: 'xkb' | 'ibus', id, shortName, index}.

/** xkb layouts (the part of the id before '+') that count as English. */
const ENGLISH_LAYOUTS = new Set(['us', 'gb', 'au', 'nz', 'ie', 'za']);

/** ibus engines that type Vietnamese: ibus-bamboo, ibus-unikey, m17n's Vietnamese ones. */
const VIETNAMESE_ENGINE = /^(bamboo|unikey)\b|^m17n:vi:|^xkb:vn:/i;

/**
 * The language of an input source: 'vi' for a Vietnamese input method or layout, 'en' for an
 * English layout, null for anything else.
 * @param {{type: string, id: string}|null} source
 * @returns {'en'|'vi'|null}
 */
export function sourceLang(source) {
    if (!source || typeof source.id !== 'string')
        return null;
    const id = source.id;
    if (source.type === 'ibus') {
        if (VIETNAMESE_ENGINE.test(id))
            return 'vi';
        // ibus's own "xkb:us::eng" style engines just type the layout.
        const m = /^xkb:([^:]*):/.exec(id);
        return m && ENGLISH_LAYOUTS.has(m[1]) ? 'en' : null;
    }
    const layout = id.split('+')[0];
    if (layout === 'vn')
        return 'vi';
    return ENGLISH_LAYOUTS.has(layout) ? 'en' : null;
}

/**
 * Whether a source is an ibus-bamboo engine, whose Telex typing typed keywords can follow (TEX-22).
 * @param {{type: string, id: string}|null} source
 */
export function isBamboo(source) {
    return source?.type === 'ibus' && /^bamboo\b/i.test(source.id ?? '');
}

/**
 * The label the picker shows: 'en' or 'vi', else the source's own short name, else ''.
 * @param {{type: string, id: string, shortName?: string}|null} source
 * @returns {string}
 */
export function sourceLabel(source) {
    return sourceLang(source) ?? (source?.shortName ?? '');
}

/**
 * The first source, in the user's order, that types `lang`; null if they have none.
 * @param {Array<{type: string, id: string, index: number}>} sources
 * @param {'en'|'vi'} lang
 */
export function findSource(sources, lang) {
    return [...sources].sort((a, b) => a.index - b.index).find(s => sourceLang(s) === lang) ?? null;
}
