import {test} from 'node:test';
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import {
    clipboardEnv,
    pasteChord,
    parsePickOutput,
    MAX_ENV_CLIPBOARD,
    MAX_LEFT,
} from '../texpander@vquand.github.io/insert.js';

// The terminal list lives only in the settings schema; read its default from there.
const schema = readFileSync(new URL(
    '../texpander@vquand.github.io/schemas/org.gnome.shell.extensions.texpander.gschema.xml',
    import.meta.url), 'utf8');
const terminals = [...schema
    .match(/<key name="terminal-wm-classes"[\s\S]*?<default>([^<]*)<\/default>/)[1]
    .matchAll(/'([^']*)'/g)].map(m => m[1]);

test('terminals paste with Ctrl+Shift+V, other apps with Ctrl+V', () => {
    assert.ok(terminals.length > 10, 'schema default terminal list read');
    assert.deepEqual(pasteChord('org.gnome.Ptyxis', terminals), ['Control_L', 'Shift_L', 'v']);
    assert.deepEqual(pasteChord('KITTY', terminals), ['Control_L', 'Shift_L', 'v']);
    assert.deepEqual(pasteChord('org.gnome.Console', terminals), ['Control_L', 'Shift_L', 'v']);
    assert.deepEqual(pasteChord('firefox', terminals), ['Control_L', 'v']);
    assert.deepEqual(pasteChord(null, terminals), ['Control_L', 'v']);
    assert.deepEqual(pasteChord('my-term', ['My-Term']), ['Control_L', 'Shift_L', 'v']);
    assert.deepEqual(pasteChord('kitty', []), ['Control_L', 'v']);
});

test('pick output: JSON with cursor, or plain text', () => {
    const none = {switchTo: null};
    assert.deepEqual(parsePickOutput('{"text":"a\\nb","cursor_back":3}'), {text: 'a\nb', cursorBack: 3, ...none});
    assert.deepEqual(parsePickOutput('{"text":"x","cursor_back":-1}'), {text: 'x', cursorBack: 0, ...none});
    assert.deepEqual(parsePickOutput('{"text":"x","cursor_back":1e9}'), {text: 'x', cursorBack: MAX_LEFT, ...none});
    assert.deepEqual(parsePickOutput('Best regards,'), {text: 'Best regards,', cursorBack: 0, ...none});
    assert.deepEqual(parsePickOutput('{"other":1}'), {text: '{"other":1}', cursorBack: 0, ...none});
    assert.deepEqual(parsePickOutput('{"text":"x","cursor_back":0,"switch_to":"vi"}'),
        {text: 'x', cursorBack: 0, switchTo: 'vi'});
    assert.deepEqual(parsePickOutput('{"text":"x","switch_to":"en"}'), {text: 'x', cursorBack: 0, switchTo: 'en'});
    assert.deepEqual(parsePickOutput('{"text":"x","switch_to":"fr"}'), {text: 'x', cursorBack: 0, ...none});
    assert.deepEqual(parsePickOutput('{"text":"x","switch_to":null}'), {text: 'x', cursorBack: 0, ...none});
});

test('a large clipboard is not put in the environment', () => {
    assert.equal(clipboardEnv('OLD'), 'OLD');
    assert.equal(clipboardEnv(''), '');
    assert.equal(clipboardEnv(null), null);
    assert.equal(clipboardEnv('x'.repeat(MAX_ENV_CLIPBOARD)), 'x'.repeat(MAX_ENV_CLIPBOARD));
    assert.equal(clipboardEnv('x'.repeat(MAX_ENV_CLIPBOARD + 1)), null);
    // Counted in UTF-8 bytes: "đ" is 2 bytes.
    assert.equal(clipboardEnv('đ'.repeat(MAX_ENV_CLIPBOARD / 2 + 1)), null);
});
