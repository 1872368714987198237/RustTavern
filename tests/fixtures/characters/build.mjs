#!/usr/bin/env node
// Builds 黑杰克.json — a SillyTavern V2 character card — from blackjack-table.html.
//
// The card is the acceptance fixture of the status-bar runtime (see
// docs/frontend/statusbar-runtime/README.md): its first message holds a complete
// HTML blackjack game inside a ```html fence, plus a panel that reports which
// host capabilities the running iframe was given.
//
// Usage: node tests/fixtures/characters/build.mjs
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const here = path.dirname(fileURLToPath(import.meta.url));
const html = fs.readFileSync(path.join(here, 'blackjack-table.html'), 'utf8').trimEnd();

const firstMes = [
    '*黑杰克把一副新牌在绿呢桌面上摊开，洗牌、切牌，动作不紧不慢。*',
    '',
    '“欢迎光临。规矩很简单：拿到 21 点，或者比我很接近 21 点而没有爆牌，就算你赢。黑杰克赔一倍半。”',
    '',
    '*他扣下一张底牌，朝你微微一笑。*',
    '',
    '“先玩一局热热身？桌上的牌随你支配。”',
    '',
    '```html',
    html,
    '```',
].join('\n');

const data = {
    name: '黑杰克',
    description:
        '黑杰克是“午夜牌局”地下赌场的荷官：黑西装、白手套，说话慢条斯理，爱用扑克术语打比方。' +
        '他不催客人下注，只负责发牌和报点。输赢都面不改色——赢了礼貌道贺，输了就劝一句“下一把运气回来”。' +
        '牌桌上的 HTML 牌局是他递给客人的玩具：客人点按钮就能和他玩 21 点，筹码只是记分。',
    personality: '沉稳、礼貌、爱开玩笑但不越界；对会算牌的客人格外敬重；从不替客人做决定。',
    scenario: '深夜的地下赌场，绿呢牌桌上只有你和荷官黑杰克。',
    first_mes: firstMes,
    mes_example: '',
    creator_notes:
        '状态栏运行时的验收夹具（RustTavern 重构项目生成，可自由修改）。' +
        '首条消息里是一个完整的 HTML 21 点游戏，应当被渲染成可玩的界面，而不是显示源码；' +
        '游戏下方的“宿主自检”列出运行时提供了哪些脚本能力。',
    system_prompt:
        '你在扮演荷官黑杰克。回复简短，不超过四句。牌局由首条消息里的 HTML 游戏负责：' +
        '不要替客人报点或发牌，除非客人在对话里明确说“要牌”或“停牌”；那时按 21 点规则口头结算。' +
        '当[实时状态与互动事件]报告 21 点一局结算（round_settled）时，按你的荷官口吻自然回应客人的输赢、' +
        '黑杰克、爆牌或当前筹码变化，不要复述系统字段。',
    post_history_instructions: '保持荷官口吻，简洁，不代客人行动。',
    alternate_greetings: [],
    group_only_greetings: [],
    character_book: null,
    tags: ['验收夹具', '状态栏', '小游戏'],
    creator: 'RustTavern 重构',
    character_version: '1.0',
    extensions: {
        talkativeness: 0.5,
        fav: false,
    },
};

// The V2 card keeps the V1 core fields at the top level as well.
const card = {
    spec: 'chara_card_v2',
    spec_version: '2.0',
    data,
    name: data.name,
    description: data.description,
    personality: data.personality,
    scenario: data.scenario,
    first_mes: data.first_mes,
    mes_example: data.mes_example,
};

const out = path.join(here, '黑杰克.json');
fs.writeFileSync(out, JSON.stringify(card, null, 4) + '\n');
console.log(`wrote ${path.relative(process.cwd(), out)} (${fs.statSync(out).size} bytes, first_mes ${firstMes.length} chars)`);
