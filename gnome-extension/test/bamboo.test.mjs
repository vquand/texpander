import {test} from 'node:test';
import assert from 'node:assert/strict';
import {ImeTail, findErase, fold, renders} from '../texpander@vquand.github.io/bamboo.js';

test('marks fold away', () => {
    assert.equal([...'ơĐẫà'].map(fold).join(''), 'odaa');
});

test('what Telex makes of the keys', () => {
    for (const [screen, ime] of [['sig ', 'sig '], ['ơm', 'omw'], ['đ', 'dd'], ['tôi', 'tooi'], ['việt', 'vieetj'],
        ['Đi ', 'Ddi '], ['tks', 'tks'], ['x;', 'x;'], ['ỡm', 'omwx'], ['ơm', 'owm']])
        assert.equal(renders(screen, ime), true, `${screen} ${ime}`);
    for (const [screen, ime] of [['tk', 'tks'], ['om', 'omw'], ['i ', 'ddi '], ['xsig ', 'sig '], ['sig', 'sig '],
        ['sig  ', 'sig '], ['sih ', 'sig '], ['ơm', 'omw '], ['s,g', 'sig'], ['', 'a']])
        assert.equal(renders(screen, ime), false, `${screen} ${ime}`);
});

test('the shortest end of the committed text and the preedit', () => {
    assert.deepEqual(findErase('xin chào sig ', '', 'sig '), {committed: 4, preedit: 0});
    assert.deepEqual(findErase('chào ', 'ơm', 'omw'), {committed: 0, preedit: 2});
    assert.deepEqual(findErase('x.', 'ơm', 'x.omw'), {committed: 2, preedit: 2});
    assert.deepEqual(findErase('Đi ', '', 'Ddi '), {committed: 3, preedit: 0});
    assert.deepEqual(findErase('abc', '', ''), {committed: 0, preedit: 0});
    assert.equal(findErase('abc', 'x', ''), null, 'a word is open that the keyword has no part in');
    assert.equal(findErase('sig', '', 'sig '), null, 'Bamboo has not committed the space yet');
    assert.equal(findErase('', 'tơm', 'omw'), null, 'the keyword is part of a longer word');
});

test('the tail follows commits, preedit and the backspace modes', () => {
    const t = new ImeTail();
    t.commit('xin ');
    t.setPreedit('sig', true);
    assert.equal(t.preedit, 'sig');
    t.showPreedit(false);
    assert.equal(t.preedit, '');
    t.commit('sig ');
    assert.equal(t.text, 'xin sig ');
    t.deleteSurrounding(-1, 1);
    assert.equal(t.text, 'xin sig');
    t.forwardKey('BackSpace', false, false);
    t.forwardKey('BackSpace', false, true);
    assert.equal(t.text, 'xin si');
    t.forwardKey('Left', true, false);
    t.forwardKey('Left', true, false);
    t.commit('sì');
    assert.equal(t.text, 'xin sì');
    const v = t.version;
    t.deleteSurrounding(0, 1);
    assert.equal(t.text, '', 'not before the cursor: unknown');
    assert.ok(t.version > v);
    t.commit('a'.repeat(200));
    assert.equal(t.text.length, 128);
    t.deleteSurrounding(-129, 129);
    assert.equal(t.text, '');
    t.commit('ab');
    t.forwardKey('Return', false, false);
    assert.equal(t.text, '');
    t.setPreedit('x', true);
    t.clear();
    assert.equal(t.preedit, '');
});
