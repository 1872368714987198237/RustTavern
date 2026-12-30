//! Built-in starter Pi extensions seeded on first access.
//!
//! The starter JavaScript is part of the user-visible built-in contract: keep
//! both programs byte-for-byte stable.

use tt_ports::pi_extension_store::{DEFAULT_PI_EXTENSION_SCOPE, PiExtensionRecord};

pub const BUILTIN_BLACKJACK_ID: &str = "blackjack-dealer-bridge";
pub const BUILTIN_DND_ID: &str = "dnd-quick-helper";
pub const DEFAULT_VERSION: &str = "1.0.0";

pub const STARTER_CODE_BLACKJACK: &str = r#"export default function (pi) {
  const MODES = ['queue', 'auto', 'silent'];
  const DEFAULT_STATE = {
    mode: 'auto',
    streak: 0,
    net_chips: 0,
    rounds: 0,
    last_result: null,
  };

  function chatObject(ctx) {
    const chat = ctx && ctx.chat;
    return chat && typeof chat === 'object' ? chat : null;
  }

  function readState(ctx) {
    const chat = chatObject(ctx);
    if (!chat) return { ...DEFAULT_STATE };
    if (!chat.state || typeof chat.state !== 'object') chat.state = {};
    const saved = chat.state.blackjackDealerBridge;
    return {
      ...DEFAULT_STATE,
      ...(saved && typeof saved === 'object' ? saved : {}),
    };
  }

  function writeState(ctx, state) {
    const chat = chatObject(ctx);
    if (!chat) return;
    if (!chat.state || typeof chat.state !== 'object') chat.state = {};
    chat.state.blackjackDealerBridge = state;
  }

  pi.on('widget_event', (ev, ctx) => {
    if (!ev || typeof ev !== 'object') return;
    const payload = ev.payload && typeof ev.payload === 'object' ? ev.payload : ev;
    const game = payload.game || ev.game;
    if (game && game !== 'blackjack') return;
    const result = payload.result || payload.outcome;
    if (result !== 'win' && result !== 'lose' && result !== 'push') return;

    const state = readState(ctx);
    const delta = Number(payload.delta ?? payload.chips ?? 0);
    state.rounds += 1;
    state.net_chips += Number.isFinite(delta) ? delta : 0;
    if (result === 'win') {
      state.streak = state.streak > 0 ? state.streak + 1 : 1;
    } else if (result === 'lose') {
      state.streak = state.streak < 0 ? state.streak - 1 : -1;
    }
    state.last_result = result;
    writeState(ctx, state);
    return { ok: true, mode: state.mode, state };
  });

  pi.registerCommand({
    name: 'bjmode',
    description: '切换21点荷官回应模式 (queue/auto/silent)',
    execute: async (args, ctx) => {
      const requested = String(args || '').trim().toLowerCase();
      const state = readState(ctx);
      if (!requested) {
        return {
          ok: true,
          mode: state.mode,
          message: `当前 21 点荷官模式: ${state.mode}（连胜 ${state.streak}，净筹码 ${state.net_chips}）`,
        };
      }
      if (!MODES.includes(requested)) {
        return {
          ok: false,
          error: `未知模式 ${requested}，可选: ${MODES.join('/')}`,
        };
      }
      state.mode = requested;
      writeState(ctx, state);
      return {
        ok: true,
        mode: state.mode,
        message: `21 点荷官模式已切换为 ${state.mode}`,
      };
    },
  });
}
"#;

pub const STARTER_CODE_DND: &str = r#"export default function (pi) {
  function rollD20() {
    return Math.floor(Math.random() * 20) + 1;
  }

  function parseModifier(raw) {
    const value = Number(raw);
    return Number.isFinite(value) ? value : 0;
  }

  function normalizeCombatant(entry, index) {
    if (entry && typeof entry === 'object') {
      const name = String(entry.name || `参战者${index + 1}`).trim();
      return { name, modifier: parseModifier(entry.modifier) };
    }
    const name = String(entry || `参战者${index + 1}`).trim();
    return { name, modifier: 0 };
  }

  function rollInitiative(combatants) {
    const list = Array.isArray(combatants) ? combatants : [];
    return list
      .map((entry, index) => {
        const combatant = normalizeCombatant(entry, index);
        const roll = rollD20();
        return {
          name: combatant.name,
          modifier: combatant.modifier,
          roll,
          total: roll + combatant.modifier,
        };
      })
      .sort(
        (a, b) =>
          b.total - a.total ||
          b.roll - a.roll ||
          a.name.localeCompare(b.name),
      );
  }

  function formatOrder(results) {
    return results
      .map((entry, index) => {
        const modifier = entry.modifier >= 0 ? `+${entry.modifier}` : `${entry.modifier}`;
        return `${index + 1}. ${entry.name} (先攻 ${entry.total} = d20 ${entry.roll} ${modifier})`;
      })
      .join('\n');
  }

  function parseCommandArgs(args) {
    return String(args || '')
      .split(/[,，]/)
      .map((part) => part.trim())
      .filter(Boolean)
      .map((part) => {
        const match = part.match(/^(.*?)([+-]\s*\d+)$/);
        if (!match) return { name: part, modifier: 0 };
        return {
          name: match[1].trim() || part,
          modifier: parseModifier(match[2].replace(/\s+/g, '')),
        };
      });
  }

  function buildResult(results) {
    return {
      ok: true,
      results,
      order: results.map((entry) => entry.name),
      text: formatOrder(results),
    };
  }

  pi.registerTool({
    name: 'dnd_initiative',
    description: '为多名参战者一次性掷先攻 (1d20+敏捷修正) 并排序',
    parameters: {
      type: 'object',
      properties: {
        combatants: {
          type: 'array',
          description: '参战者列表，每项包含 name 与 modifier（敏捷修正，可省略）',
          items: {
            type: 'object',
            properties: {
              name: { type: 'string' },
              modifier: { type: 'number' },
            },
            required: ['name'],
          },
        },
      },
      required: ['combatants'],
    },
    execute: async (input) => {
      const results = rollInitiative(input && input.combatants);
      return buildResult(results);
    },
  });

  pi.registerCommand({
    name: 'init',
    description: '快速掷先攻，如 /init 玩家+3,哥布林+1',
    execute: async (args) => {
      const combatants = parseCommandArgs(args);
      if (combatants.length === 0) {
        return { ok: false, error: '用法: /init 玩家+3,哥布林+1' };
      }
      return buildResult(rollInitiative(combatants));
    },
  });
}
"#;

pub fn builtin_code(id: &str) -> Option<&'static str> {
    match id {
        BUILTIN_BLACKJACK_ID => Some(STARTER_CODE_BLACKJACK),
        BUILTIN_DND_ID => Some(STARTER_CODE_DND),
        _ => None,
    }
}

pub fn builtin_records(timestamp: &str) -> Vec<PiExtensionRecord> {
    vec![
        PiExtensionRecord {
            id: BUILTIN_BLACKJACK_ID.to_string(),
            name: "21点荷官联动".to_string(),
            description: "监听 21 点牌桌事件，维护连胜/连败与筹码状态，支持一键切换自动接话"
                .to_string(),
            version: DEFAULT_VERSION.to_string(),
            enabled: true,
            builtin: true,
            scope: DEFAULT_PI_EXTENSION_SCOPE.to_string(),
            updated_at: timestamp.to_string(),
        },
        PiExtensionRecord {
            id: BUILTIN_DND_ID.to_string(),
            name: "D&D 跑团快检".to_string(),
            description: "提供常用 D&D 属性检定与先攻工具，演示单文件 JS 扩展注册自定义工具与斜杠命令"
                .to_string(),
            version: DEFAULT_VERSION.to_string(),
            enabled: true,
            builtin: true,
            scope: DEFAULT_PI_EXTENSION_SCOPE.to_string(),
            updated_at: timestamp.to_string(),
        },
    ]
}
