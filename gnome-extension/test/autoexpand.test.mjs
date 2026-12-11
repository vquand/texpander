import {test} from 'node:test';
import assert from 'node:assert/strict';
import {MAX_ERASE, expandMode, isKeyAfter, parseRequest, withSuffix} from '../texpander@vquand.github.io/autoexpand.js';

test('watcher lines become requests, anything else is ignored', () => {
    assert.deepEqual(parseRequest('{"keyword":";sig","erase":5,"suffix":" "}'),
        {keyword: ';sig', erase: 5, suffix: ' ', bamboo: null});
    assert.deepEqual(parseRequest('{"keyword":"omw","erase":3,"suffix":""}'),
        {keyword: 'omw', erase: 3, suffix: '', bamboo: null});
    assert.deepEqual(parseRequest('{"keyword":"omw","erase":3}'), {keyword: 'omw', erase: 3, suffix: '', bamboo: null});
    assert.deepEqual(parseRequest('{"keyword":";sig","erase":5,"suffix":" ","bamboo":{"direct":1,"ime":"sig "}}').bamboo,
        {direct: 1, ime: 'sig '});
    assert.deepEqual(parseRequest('{"keyword":"x","erase":1,"suffix":"too long"}').suffix, '');
    for (const bad of ['', 'nope', 'null', '{}', '{"keyword":"","erase":1}', '{"keyword":"a","erase":0}',
        `{"keyword":"a","erase":${MAX_ERASE + 1}}`, '{"keyword":"a","erase":1.5}', '{"keyword":5,"erase":1}',
        '{"keyword":"a","erase":1,"bamboo":null}', '{"keyword":"a","erase":2,"bamboo":{"direct":0,"ime":"a"}}',
        '{"keyword":"a","erase":1,"bamboo":{"direct":-1,"ime":"aa"}}', '{"keyword":"a","erase":1,"bamboo":{"direct":1}}'])
        assert.equal(parseRequest(bad), null, bad);
});

test('a key pressed after a keyword is told apart from a keyword', () => {
    assert.equal(isKeyAfter('{"typed":true}'), true);
    for (const other of ['{"keyword":";sig","erase":5}', '{"typed":false}', 'null', 'nope', ''])
        assert.equal(isKeyAfter(other), false, other);
    assert.equal(parseRequest('{"typed":true}'), null);
});

test('auto-expand needs a normal desktop, a window, English input or Bamboo, and no exclusion', () => {
    const base = {wmClass: 'firefox', excluded: ['org.keepassxc.KeePassXC'], source: 'en', vietnamese: false, normal: true};
    assert.equal(expandMode(base), 'en');
    assert.equal(expandMode({...base, source: 'bamboo'}), null, 'Bamboo pauses it unless switched on');
    assert.equal(expandMode({...base, source: 'bamboo', vietnamese: true}), 'vi');
    assert.equal(expandMode({...base, source: 'unikey', vietnamese: true}), null, 'only Bamboo is followed');
    assert.equal(expandMode({...base, source: 'fr'}), null, 'only English input');
    assert.equal(expandMode({...base, source: ''}), null);
    assert.equal(expandMode({...base, wmClass: 'ORG.KeePassXC.keepassxc'}), null, 'excluded, any case');
    assert.equal(expandMode({...base, source: 'bamboo', vietnamese: true, wmClass: 'org.keepassxc.KeePassXC'}), null);
    assert.equal(expandMode({...base, wmClass: null}), null, 'no focused window');
    assert.equal(expandMode({...base, wmClass: 'texpander'}), null, 'never in the picker');
    assert.equal(expandMode({...base, normal: false}), null, 'shell dialog, lock screen, overview');
});

test('the typed delimiter goes back after the snippet', () => {
    assert.deepEqual(withSuffix({text: 'Hi', cursorBack: 0, switchTo: null}, ' '),
        {text: 'Hi ', cursorBack: 0, switchTo: null});
    assert.deepEqual(withSuffix({text: 'a()', cursorBack: 1, switchTo: 'vi'}, ','),
        {text: 'a(),', cursorBack: 2, switchTo: 'vi'});
    assert.deepEqual(withSuffix({text: 'x', cursorBack: 0}, ''), {text: 'x', cursorBack: 0});
});
