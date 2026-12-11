import {test} from 'node:test';
import assert from 'node:assert/strict';
import {MAX_ERASE, emojiAllowed, expandMode, isKeyAfter, parseRequest, withSuffix} from '../texpander@vquand.github.io/autoexpand.js';

test('watcher lines become requests, anything else is ignored', () => {
    assert.deepEqual(parseRequest('{"keyword":";sig","erase":5,"suffix":" "}'),
        {keyword: ';sig', erase: 5, suffix: ' ', bamboo: null, emoji: null});
    assert.deepEqual(parseRequest('{"keyword":"omw","erase":3,"suffix":""}'),
        {keyword: 'omw', erase: 3, suffix: '', bamboo: null, emoji: null});
    assert.deepEqual(parseRequest('{"keyword":"omw","erase":3}'), {keyword: 'omw', erase: 3, suffix: '', bamboo: null, emoji: null});
    assert.deepEqual(parseRequest('{"keyword":";sig","erase":5,"suffix":" ","bamboo":{"direct":1,"ime":"sig "}}').bamboo,
        {direct: 1, ime: 'sig '});
    assert.deepEqual(parseRequest('{"keyword":"x","erase":1,"suffix":"too long"}').suffix, '');
    for (const bad of ['', 'nope', 'null', '{}', '{"keyword":"","erase":1}', '{"keyword":"a","erase":0}',
        `{"keyword":"a","erase":${MAX_ERASE + 1}}`, '{"keyword":"a","erase":1.5}', '{"keyword":5,"erase":1}',
        '{"keyword":"a","erase":1,"bamboo":null}', '{"keyword":"a","erase":2,"bamboo":{"direct":0,"ime":"a"}}',
        '{"keyword":"a","erase":1,"bamboo":{"direct":-1,"ime":"aa"}}', '{"keyword":"a","erase":1,"bamboo":{"direct":1}}'])
        assert.equal(parseRequest(bad), null, bad);
});

test('emoji shortcodes from the watcher (TEX-25)', () => {
    assert.deepEqual(parseRequest('{"keyword":":smile:","erase":7,"suffix":"","emoji":"😄"}'),
        {keyword: ':smile:', erase: 7, suffix: '', bamboo: null, emoji: '😄'});
    for (const bad of ['{"keyword":":smile:","erase":7,"suffix":"","emoji":""}',
        '{"keyword":":smile:","erase":7,"suffix":"","emoji":5}',
        '{"keyword":":smile:","erase":8,"suffix":"","emoji":"😄"}',
        '{"keyword":":smile:","erase":7,"suffix":" ","emoji":"😄"}',
        `{"keyword":":x:","erase":3,"suffix":"","emoji":"${'x'.repeat(33)}"}`,
        '{"keyword":":smile:","erase":7,"suffix":"","emoji":"😄","bamboo":{"direct":7,"ime":""}}'])
        assert.equal(parseRequest(bad), null, bad);
    assert.equal(emojiAllowed('firefox', ['Slack']), true);
    assert.equal(emojiAllowed('slack', ['Slack']), false, 'any case');
    assert.equal(emojiAllowed(null, []), false);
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
    // Rich text gets the delimiter in its HTML, escaped; steps get it in their last text.
    assert.deepEqual(withSuffix({text: 'a<b', cursorBack: 0, html: '<b>a&lt;b</b>', steps: null}, '<'),
        {text: 'a<b<', cursorBack: 0, html: '<b>a&lt;b</b>&lt;', steps: null});
    assert.deepEqual(withSuffix({text: 'ab', cursorBack: 0, html: null,
        steps: [{text: 'a', html: null}, {keys: ['Tab'], times: 1}, {text: 'b', html: '<i>b</i>'}]}, ' ').steps,
    [{text: 'a', html: null}, {keys: ['Tab'], times: 1}, {text: 'b ', html: '<i>b</i> '}]);
    assert.deepEqual(withSuffix({text: 'a', cursorBack: 0, html: null,
        steps: [{text: 'a', html: null}, {keys: ['Return'], times: 1}]}, '.').steps,
    [{text: 'a', html: null}, {keys: ['Return'], times: 1}, {text: '.', html: null}]);
});
