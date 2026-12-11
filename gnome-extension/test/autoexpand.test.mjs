import {test} from 'node:test';
import assert from 'node:assert/strict';
import {MAX_ERASE, mayExpand, parseRequest, withSuffix} from '../texpander@vquand.github.io/autoexpand.js';

test('watcher lines become requests, anything else is ignored', () => {
    assert.deepEqual(parseRequest('{"keyword":";sig","erase":5,"suffix":" "}'),
        {keyword: ';sig', erase: 5, suffix: ' '});
    assert.deepEqual(parseRequest('{"keyword":"omw","erase":3,"suffix":""}'), {keyword: 'omw', erase: 3, suffix: ''});
    assert.deepEqual(parseRequest('{"keyword":"omw","erase":3}'), {keyword: 'omw', erase: 3, suffix: ''});
    assert.deepEqual(parseRequest('{"keyword":"x","erase":1,"suffix":"too long"}').suffix, '');
    for (const bad of ['', 'nope', 'null', '{}', '{"keyword":"","erase":1}', '{"keyword":"a","erase":0}',
        `{"keyword":"a","erase":${MAX_ERASE + 1}}`, '{"keyword":"a","erase":1.5}', '{"keyword":5,"erase":1}'])
        assert.equal(parseRequest(bad), null, bad);
});

test('auto-expand needs a normal desktop, a window, English input and no exclusion', () => {
    const base = {wmClass: 'firefox', excluded: ['org.keepassxc.KeePassXC'], source: 'en', normal: true};
    assert.equal(mayExpand(base), true);
    assert.equal(mayExpand({...base, source: 'vi'}), false, 'Bamboo pauses it');
    assert.equal(mayExpand({...base, source: 'fr'}), false, 'only English input');
    assert.equal(mayExpand({...base, source: ''}), false);
    assert.equal(mayExpand({...base, wmClass: 'ORG.KeePassXC.keepassxc'}), false, 'excluded, any case');
    assert.equal(mayExpand({...base, wmClass: null}), false, 'no focused window');
    assert.equal(mayExpand({...base, wmClass: 'texpander'}), false, 'never in the picker');
    assert.equal(mayExpand({...base, normal: false}), false, 'shell dialog, lock screen, overview');
});

test('the typed delimiter goes back after the snippet', () => {
    assert.deepEqual(withSuffix({text: 'Hi', cursorBack: 0, switchTo: null}, ' '),
        {text: 'Hi ', cursorBack: 0, switchTo: null});
    assert.deepEqual(withSuffix({text: 'a()', cursorBack: 1, switchTo: 'vi'}, ','),
        {text: 'a(),', cursorBack: 2, switchTo: 'vi'});
    assert.deepEqual(withSuffix({text: 'x', cursorBack: 0}, ''), {text: 'x', cursorBack: 0});
});
