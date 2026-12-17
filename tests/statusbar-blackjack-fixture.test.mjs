import test from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import vm from 'node:vm';
import { fileURLToPath } from 'node:url';

// Acceptance fixture of the status-bar runtime: a character whose first message
// is a complete HTML blackjack game in a ```html fence. There is no browser on
// the build machine, so the game is exercised against a minimal fake DOM.

const HERE = path.dirname(fileURLToPath(import.meta.url));
const FIXTURES = path.join(HERE, 'fixtures', 'characters');
const CARD_PATH = path.join(FIXTURES, '黑杰克.json');
const HTML_PATH = path.join(FIXTURES, 'blackjack-table.html');

const PROBE_NAMES = [
    '同源访问 window.parent.document',
    'localStorage 可写',
    'window.parent.TavernHelper',
    '全局 triggerSlash()',
    'window.parent.triggerSlash',
    '全局 getVariables()',
    '全局 eventOn()',
    'getLastMessageId()',
    'SillyTavern.getContext()',
    'toastr',
    '_ (lodash)',
    'YAML',
    'z (zod)',
    'showdown',
    'EjsTemplate',
];

function readCard() {
    return JSON.parse(fs.readFileSync(CARD_PATH, 'utf8'));
}

function section(source, start, end) {
    const from = source.indexOf(start);
    const to = source.indexOf(end);
    assert.ok(from >= 0, `missing "${start}"`);
    assert.ok(to > from, `missing "${end}"`);
    return source.slice(from + start.length, to);
}

function extractScript(html) {
    const open = html.indexOf('<script>');
    const close = html.indexOf('</script>');
    assert.ok(open >= 0 && close > open, 'the game must hold exactly one inline script');
    assert.equal(html.indexOf('<script>', open + 1), -1, 'exactly one script block');
    return html.slice(open + '<script>'.length, close);
}

function loadLogic(script) {
    const source = section(script, '// === LOGIC START ===', '// === LOGIC END ===');
    return vm.runInNewContext(
        `${source}\n;({ createDeck, shuffle, handValue, isBlackjack, dealerShouldHit, settle, payout })`,
    );
}

/** Enough of a DOM for the game: elements by id, children, text, className, disabled, onclick. */
function createFakeDocument(title) {
    class Element {
        constructor(tagName) {
            this.tagName = tagName;
            this.children = [];
            this.ownText = '';
            this.className = '';
            this.disabled = false;
            this.onclick = null;
        }
        set textContent(value) {
            this.ownText = String(value);
            this.children = [];
        }
        get textContent() {
            return this.ownText + this.children.map((child) => child.textContent).join('');
        }
        appendChild(child) {
            this.children.push(child);
            return child;
        }
    }
    const byId = new Map();
    for (const id of [
        'chips',
        'shoe',
        'dealerHand',
        'playerHand',
        'dealerTotal',
        'playerTotal',
        'hit',
        'stand',
        'next',
        'status',
        'checkList',
        'checkTitle',
    ]) {
        byId.set(id, new Element('div'));
    }
    return {
        title,
        getElementById: (id) => byId.get(id) ?? null,
        createElement: (tagName) => new Element(tagName),
    };
}

function mulberry32(seed) {
    let state = seed >>> 0;
    return () => {
        state = (state + 0x6d2b79f5) >>> 0;
        let value = state;
        value = Math.imul(value ^ (value >>> 15), value | 1);
        value ^= value + Math.imul(value ^ (value >>> 7), value | 61);
        return ((value ^ (value >>> 14)) >>> 0) / 4294967296;
    };
}

/**
 * Runs the whole game script the way a host iframe would.
 * env.parent   — what `window.parent` is (defaults to the iframe window itself, as in a plain browser tab)
 * env.globals  — functions/libraries the runtime defined as iframe globals
 * env.host     — capabilities hanging off the host window
 * env.storage  — a localStorage (throws when omitted)
 */
function runGame(env = {}) {
    const gameDocument = createFakeDocument('21 点 · 黑杰克');
    const hostDocument = createFakeDocument(env.hostDocumentTitle ?? 'RustTavern');
    const iframeWindow = { document: gameDocument };
    const host = env.host === 'sandbox' ? {} : { document: hostDocument, ...(env.host ?? {}) };
    if (env.host === 'sandbox') {
        Object.defineProperty(host, 'document', {
            get() {
                throw new Error('SecurityError: blocked a frame with origin "null" from accessing a cross-origin frame.');
            },
        });
    }
    iframeWindow.parent = env.parent === 'self' ? iframeWindow : host;
    if (env.globals?.SillyTavern) iframeWindow.SillyTavern = env.globals.SillyTavern;
    const storage =
        env.storage ??
        (() => {
            const thrower = () => {
                throw new Error('SecurityError: The operation is insecure.');
            };
            return { setItem: thrower, removeItem: thrower };
        })();

    const sandbox = {
        console,
        document: gameDocument,
        window: iframeWindow,
        localStorage: storage,
        ...Object.fromEntries(Object.entries(env.globals ?? {}).filter(([name]) => name !== 'SillyTavern')),
    };
    const context = vm.createContext(sandbox);
    vm.runInContext(`Math.random = (${mulberry32.toString()})(${env.seed ?? 20241217})`, context);
    vm.runInContext(extractScript(fs.readFileSync(HTML_PATH, 'utf8')), context, { filename: 'blackjack-table.html' });

    return {
        state: iframeWindow.__bj.state,
        click: {
            hit: () => gameDocument.getElementById('hit').onclick(),
            stand: () => gameDocument.getElementById('stand').onclick(),
            next: () => gameDocument.getElementById('next').onclick(),
        },
        element: (id) => gameDocument.getElementById(id),
        probes: () =>
            gameDocument.getElementById('checkList').children.map((row) => ({
                name: row.children[0].textContent,
                value: row.children[1].textContent,
                ok: row.className === 'ok',
            })),
    };
}

test('黑杰克 is a well-formed V2 card and stays in sync with its HTML source', () => {
    const card = readCard();
    assert.equal(card.spec, 'chara_card_v2');
    assert.equal(card.spec_version, '2.0');
    assert.equal(card.data.name, '黑杰克');
    assert.equal(card.name, '黑杰克');
    for (const field of ['description', 'personality', 'scenario', 'first_mes', 'creator_notes']) {
        assert.ok(card.data[field].length > 0, `data.${field} is filled`);
    }
    assert.ok(card.data.first_mes.includes('```html\n<!doctype html>'), 'the first message opens a ```html fence');
    const embedded = card.data.first_mes.split('```html\n')[1].split('\n```')[0];
    assert.equal(embedded, fs.readFileSync(HTML_PATH, 'utf8').trimEnd(), 'embedded HTML equals blackjack-table.html');
});

test('the game script parses and the rules are blackjack', () => {
    const script = extractScript(fs.readFileSync(HTML_PATH, 'utf8'));
    assert.doesNotThrow(() => new vm.Script(script), 'whole script is syntactically valid');
    const logic = loadLogic(script);

    assert.equal(logic.createDeck().length, 52);
    const deck = logic.createDeck();
    const shuffled = logic.shuffle(deck, mulberry32(7));
    assert.equal(deck[0].rank, 'A', 'shuffle leaves its input alone');
    assert.deepEqual([...shuffled].map((c) => c.suit + c.rank).sort(), [...deck].map((c) => c.suit + c.rank).sort());

    const hand = (ranks) => ranks.map((rank) => ({ suit: '♠', rank }));
    // Objects born inside the vm context have another prototype; compare plain copies.
    const value = (ranks) => ({ ...logic.handValue(hand(ranks)) });
    assert.deepEqual(value(['A', 'K']), { total: 21, soft: true });
    assert.deepEqual(value(['A', '6']), { total: 17, soft: true });
    assert.deepEqual(value(['A', '6', '9']), { total: 16, soft: false }, 'ace drops to 1 when needed');
    assert.deepEqual(value(['K', 'Q', '5']), { total: 25, soft: false });
    assert.equal(logic.isBlackjack(hand(['A', 'K'])), true);
    assert.equal(logic.isBlackjack(hand(['7', '7', '7'])), false);

    assert.equal(logic.dealerShouldHit(hand(['K', '6'])), true);
    assert.equal(logic.dealerShouldHit(hand(['K', '7'])), false);
    assert.equal(logic.dealerShouldHit(hand(['A', '6'])), false, 'dealer stands on soft 17');

    assert.equal(logic.settle(hand(['A', 'K']), hand(['K', '9'])), 'blackjack');
    assert.equal(logic.settle(hand(['A', 'K']), hand(['A', 'K'])), 'push');
    assert.equal(logic.settle(hand(['K', '9']), hand(['A', 'K'])), 'lose');
    assert.equal(logic.settle(hand(['K', '9']), hand(['K', '9'])), 'push');
    assert.equal(logic.settle(hand(['K', '9']), hand(['Q', '5', '8'])), 'win', 'dealer busts: player wins');
    assert.equal(logic.settle(hand(['K', '9', '5']), hand(['K', '9'])), 'lose', 'player busts');
    assert.equal(logic.payout('blackjack', 100), 150);
    assert.equal(logic.payout('win', 100), 100);
    assert.equal(logic.payout('push', 100), 0);
    assert.equal(logic.payout('lose', 100), -100);
});

test('the game plays complete rounds and the chip count follows the rules', () => {
    const script = extractScript(fs.readFileSync(HTML_PATH, 'utf8'));
    const logic = loadLogic(script);
    for (const seed of [1, 2, 3, 99, 20241217]) {
        const game = runGame({ seed });
        let expected = 1000;
        for (let round = 0; round < 40; round++) {
            let state = game.state();
            if (state.phase === 'player') {
                assert.match(game.element('dealerTotal').textContent, /^\d+ \+ \?$/, 'the hole card stays hidden while the player decides');
                assert.equal(state.dealer.length, 2);
                assert.equal(state.player.length, 2);
                let guard = 0;
                while (game.state().phase === 'player' && guard++ < 30) {
                    if (logic.handValue(game.state().player).total < 17) game.click.hit();
                    else game.click.stand();
                }
            }
            state = game.state();
            assert.equal(state.phase, 'done', `seed ${seed}, round ${round}: the round ended`);
            assert.ok(!game.element('dealerTotal').textContent.includes('?'), 'both dealer cards are shown at the end');
            assert.ok(state.dealer.length >= 2, 'the dealer keeps at least two cards');
            const dealerStops = logic.handValue(state.dealer).total >= 17 || logic.handValue(state.player).total > 21;
            assert.ok(dealerStops, 'the dealer drew to 17 unless the player busted first');
            expected += logic.payout(logic.settle(state.player, state.dealer), 100);
            assert.equal(state.chips, expected, `seed ${seed}, round ${round}: chips`);
            if (state.chips < 100) expected += 1000;
            game.click.next();
        }
    }
});

test('the self-check reports what a plain browser tab gives: document and storage only', () => {
    const game = runGame({ parent: 'self', storage: { setItem() {}, removeItem() {} } });
    assert.equal(game.element('checkTitle').textContent, '宿主自检 2 / 15');
    const probes = game.probes();
    assert.deepEqual(
        probes.map((probe) => probe.name),
        PROBE_NAMES,
    );
    assert.deepEqual(
        probes.filter((probe) => probe.ok).map((probe) => probe.name),
        ['同源访问 window.parent.document', 'localStorage 可写'],
    );
    assert.equal(probes[0].value, '21 点 · 黑杰克');
});

test('the self-check goes green in a same-origin iframe with the Tavern-Helper API', () => {
    const game = runGame({
        host: {
            TavernHelper: { triggerSlash() {}, getVariables() {}, eventOn() {}, getLastMessageId: () => 7 },
            triggerSlash() {},
        },
        storage: { setItem() {}, removeItem() {} },
        globals: {
            SillyTavern: { getContext: () => ({ chat: [], this_chid: 0 }) },
            triggerSlash() {},
            getVariables() {},
            eventOn() {},
            getLastMessageId: () => 7,
            toastr: {},
            _: {},
            YAML: {},
            z: {},
            showdown: {},
            EjsTemplate: {},
        },
    });
    assert.equal(game.element('checkTitle').textContent, '宿主自检 15 / 15');
    const byName = Object.fromEntries(game.probes().map((probe) => [probe.name, probe]));
    assert.equal(byName['同源访问 window.parent.document'].value, 'RustTavern');
    assert.equal(byName['window.parent.TavernHelper'].value, '4 项');
    assert.equal(byName['getLastMessageId()'].value, '楼层 7');
    assert.equal(byName['SillyTavern.getContext()'].value, '2 项');
    assert.equal(byName['全局 triggerSlash()'].value, '可用');
    assert.equal(byName['window.parent.triggerSlash'].value, '可用');
});

test('the self-check marks a sandboxed iframe as cut off instead of crashing', () => {
    const game = runGame({ host: 'sandbox' });
    assert.equal(game.element('checkTitle').textContent, '宿主自检 0 / 15');
    assert.equal(game.state().phase, 'player', 'the game still deals');
});
