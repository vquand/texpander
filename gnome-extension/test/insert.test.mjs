import {test} from 'node:test';
import assert from 'node:assert/strict';
import {pasteChord, parsePickOutput, MAX_LEFT} from '../texpander@vquand.github.io/insert.js';

test('terminals paste with Ctrl+Shift+V, other apps with Ctrl+V', () => {
    assert.deepEqual(pasteChord('org.gnome.Ptyxis'), ['Control_L', 'Shift_L', 'v']);
    assert.deepEqual(pasteChord('KITTY'), ['Control_L', 'Shift_L', 'v']);
    assert.deepEqual(pasteChord('firefox'), ['Control_L', 'v']);
    assert.deepEqual(pasteChord(null), ['Control_L', 'v']);
    assert.deepEqual(pasteChord('my-term', ['My-Term']), ['Control_L', 'Shift_L', 'v']);
});

test('pick output: JSON with cursor, or plain text', () => {
    assert.deepEqual(parsePickOutput('{"text":"a\\nb","cursor_back":3}'), {text: 'a\nb', cursorBack: 3});
    assert.deepEqual(parsePickOutput('{"text":"x","cursor_back":-1}'), {text: 'x', cursorBack: 0});
    assert.deepEqual(parsePickOutput('{"text":"x","cursor_back":1e9}'), {text: 'x', cursorBack: MAX_LEFT});
    assert.deepEqual(parsePickOutput('Best regards,'), {text: 'Best regards,', cursorBack: 0});
    assert.deepEqual(parsePickOutput('{"other":1}'), {text: '{"other":1}', cursorBack: 0});
});
