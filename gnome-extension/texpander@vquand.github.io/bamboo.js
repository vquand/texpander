// Pure helpers for typed keywords under Bamboo (TEX-22). No GNOME imports here, so they can be
// tested with plain `node --test` (see ../test/).
//
// Under Bamboo the watcher matches keywords on the keys pressed (their Telex spelling), but the
// screen shows what Bamboo made of them: `omw` shows as `ơm`. To know how many characters to
// erase, the extension follows what Bamboo sends to the focused app (ImeTail) and finds there the
// text the keyword's keys turned into (findErase). When it can't be sure, nothing is erased.

/** Committed text kept: enough for the longest keyword. */
const TAIL_MAX = 128;

/** Telex keys that can change a letter typed before them instead of adding one. */
const TELEX_MODIFIERS = new Set('aeowdsfrxjz');

const isLetter = c => /^[a-z]$/i.test(c);

/** A character without its Vietnamese marks, lower case: ơ → o, Đ → d. */
export function fold(c) {
    return c.normalize('NFD').replace(/[̀-ͯ]/g, '').replace(/đ/gi, 'd').toLowerCase();
}

/**
 * Whether `screen` is what Telex can make of the keys `ime`. Each character on screen is one of
 * the keys, in order (marks aside); a key left over must be a Telex modifier after a letter of
 * the same word, and then a mark must show (so `tk` is not taken for `tks` before Bamboo has
 * shown the s). Spaces and punctuation must match exactly.
 * @param {string} screen
 * @param {string} ime
 */
export function renders(screen, ime) {
    const keys = [...ime];
    let i = 0;
    let skipped = false;
    let inWord = false;
    const skip = () => {
        if (!inWord || !isLetter(keys[i]) || !TELEX_MODIFIERS.has(keys[i].toLowerCase()))
            return false;
        i++;
        skipped = true;
        return true;
    };
    for (const ch of screen) {
        const f = fold(ch);
        while (i < keys.length && (isLetter(keys[i]) ? keys[i].toLowerCase() !== f : keys[i] !== ch)) {
            if (!skip())
                return false;
        }
        if (i === keys.length)
            return false;
        inWord = isLetter(keys[i]);
        i++;
    }
    while (i < keys.length) {
        if (!skip())
            return false;
    }
    return !skipped || /[^\x00-\x7f]/.test(screen);
}

/**
 * How many characters to erase for keys `ime` that went through Bamboo: the shortest end of what
 * Bamboo committed (`text`) and is composing (`preedit`) that the keys made. All of the preedit
 * is part of it. Null when no end fits.
 * @returns {{committed: number, preedit: number}|null}
 */
export function findErase(text, preedit, ime) {
    const committed = [...text];
    const open = [...preedit].length;
    if (ime === '')
        return open === 0 ? {committed: 0, preedit: 0} : null;
    for (let n = 0; n <= committed.length; n++) {
        if (renders(committed.slice(committed.length - n).join('') + preedit, ime))
            return {committed: n, preedit: open};
    }
    return null;
}

/**
 * The end of what the input method sent to the focused app: committed text and the open preedit.
 * Fed from the IBus input context's signals. Only keeps TAIL_MAX characters, in memory.
 */
export class ImeTail {
    constructor() {
        this.clear();
    }

    clear() {
        this.text = '';
        this.preedit = '';
        this._preeditText = '';
        this._preeditVisible = false;
        /** Characters a Shift+Left selected, replaced by the next commit. */
        this._selected = 0;
        /** Bumped on every change, so a caller can tell something arrived. */
        this.version = (this.version ?? 0) + 1;
    }

    _changed() {
        this.preedit = this._preeditVisible ? this._preeditText : '';
        this.version++;
    }

    commit(t) {
        if (this._selected > 0) {
            this._drop(this._selected);
            this._selected = 0;
        }
        const all = [...(this.text + t)];
        this.text = all.slice(Math.max(0, all.length - TAIL_MAX)).join('');
        this._changed();
    }

    _drop(n) {
        const all = [...this.text];
        if (n > all.length)
            this.text = ''; // it reached text from before: nothing known
        else
            this.text = all.slice(0, all.length - n).join('');
    }

    /** delete-surrounding-text: only "the n characters before the cursor" is followed. */
    deleteSurrounding(offset, n) {
        if (offset < 0 && offset + n === 0 && this._selected === 0)
            this._drop(n);
        else
            this.text = '';
        this._changed();
    }

    /**
     * forward-key-event, which Bamboo's backspace modes use: BackSpace erases one character,
     * Shift+Left selects one for the next commit to replace. Anything else: nothing known.
     */
    forwardKey(name, shift, release) {
        if (release)
            return;
        if (name === 'BackSpace' && this._selected === 0)
            this._drop(1);
        else if (name === 'Left' && shift)
            this._selected++;
        else
            this.text = '';
        this._changed();
    }

    setPreedit(t, visible) {
        this._preeditText = t ?? '';
        this._preeditVisible = visible;
        this._changed();
    }

    showPreedit(visible) {
        this._preeditVisible = visible;
        this._changed();
    }
}
