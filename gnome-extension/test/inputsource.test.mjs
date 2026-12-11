import {test} from 'node:test';
import assert from 'node:assert/strict';
import {findSource, isBamboo, sourceLabel, sourceLang} from '../texpander@vquand.github.io/inputsource.js';

const xkb = (id, index = 0, shortName = id) => ({type: 'xkb', id, index, shortName});
const ibus = (id, index = 0, shortName = '') => ({type: 'ibus', id, index, shortName});

test('Vietnamese and English sources are told apart', () => {
    assert.equal(sourceLang(ibus('Bamboo')), 'vi');
    assert.equal(sourceLang(ibus('Unikey')), 'vi');
    assert.equal(sourceLang(ibus('m17n:vi:telex')), 'vi');
    assert.equal(sourceLang(xkb('vn')), 'vi');
    assert.equal(sourceLang(xkb('vn+fr')), 'vi');
    assert.equal(sourceLang(xkb('us')), 'en');
    assert.equal(sourceLang(xkb('us+dvorak')), 'en');
    assert.equal(sourceLang(xkb('gb')), 'en');
    assert.equal(sourceLang(ibus('xkb:us::eng')), 'en');
    assert.equal(sourceLang(xkb('fr')), null);
    assert.equal(sourceLang(ibus('anthy')), null);
    assert.equal(sourceLang(ibus('bamboozle')), null);
    assert.equal(sourceLang(null), null);
});

test('label is en or vi, else the short name', () => {
    assert.equal(sourceLabel(ibus('Bamboo', 0, 'BB')), 'vi');
    assert.equal(sourceLabel(xkb('us', 0, 'en')), 'en');
    assert.equal(sourceLabel(xkb('de', 0, 'de')), 'de');
    assert.equal(sourceLabel(null), '');
});

test('switching picks the first matching source in the user\'s order', () => {
    const sources = [xkb('vn', 2), ibus('Bamboo', 1), xkb('gb', 3), xkb('us', 0)];
    assert.equal(findSource(sources, 'vi').id, 'Bamboo');
    assert.equal(findSource(sources, 'en').id, 'us');
    assert.equal(findSource([xkb('fr', 0)], 'en'), null);
    assert.equal(findSource([], 'vi'), null);
});

test('ibus-bamboo is told apart from other Vietnamese input', () => {
    assert.equal(isBamboo(ibus('Bamboo')), true);
    assert.equal(isBamboo(ibus('Bamboo::Us')), true);
    assert.equal(isBamboo(ibus('Unikey')), false);
    assert.equal(isBamboo(xkb('vn')), false);
    assert.equal(isBamboo(xkb('bamboo')), false);
    assert.equal(isBamboo(null), false);
});
