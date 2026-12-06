// ★ v4.68.0：收益「按数量 × 单价」通道的契约守卫（源码级断言，无需 DOM / jsdom）
//
// 守什么（对应任务二「收益功能补齐」里最容易走形的三条）：
//
//   Q1 单价来源优先级 —— 必须是「界面当场填的单价 → 物价台账最新价 → 编号表默认值」，
//      且**默认值必须挂 warn 说明它不是已核实行情**。
//      为什么守：搬砖现场能直接数出来的是"几个"，金额是派生量。
//      若哪天把默认值当行情用，界面上出现的就是一个"看起来被核实过的价"。
//
//   Q2 折不出钱 = 不落库 —— 有任意一行缺单价或缺汇率，整批不写库，并原样返回原因。
//      为什么守：写一半会让当日收益变成"说不清怎么来的"数字，比不写更难查。
//      （本项目 v2.19.0 曾用 unwrap_or(0.003) 编汇率，是同族事故。）
//
//   Q3 第四路通道独立成列 —— 不得复用 manual_revenue_cents，
//      且必须并进 reconcile_daily_revenue 的求和。
//      为什么守：`update_health` 是整行 upsert（覆盖），
//      复用会让 MiniBar「写入今日收益」静默吞掉这一路的钱。
//
// ★ 与 honestEmpty.contract.test.ts 同源手法：读全部源码 → 剥注释 → 断言**代码结构**。
//   ⚠️ stripComments 会把字符串字面量抹成空格 —— 所以「命令名 / SQL 列名」这类
//   字面量断言走 RAW（未剥注释的原文），结构断言走 CODE。两者分工不能混。

import { describe, expect, it } from 'vitest';

const SOURCES = import.meta.glob('../../**/*.{ts,tsx}', {
  query: '?raw',
  import: 'default',
  eager: true,
}) as Record<string, string>;
const RS = import.meta.glob('../../src-tauri/src/**/*.{rs,sql}', {
  query: '?raw',
  import: 'default',
  eager: true,
}) as Record<string, string>;

const ALL = { ...SOURCES, ...RS };

/** 剥掉注释（保留长度，行号不漂），且识别字符串字面量。 */
function stripComments(src: string): string {
  const out = src.split('');
  const n = src.length;
  const blank = (k: number) => {
    if (k >= 0 && k < n && out[k] !== '\n') out[k] = ' ';
  };
  let i = 0;
  while (i < n) {
    const c = src[i];
    const d = src[i + 1];
    if (c === '/' && d === '/') {
      while (i < n && src[i] !== '\n') {
        blank(i);
        i++;
      }
      continue;
    }
    if (c === '/' && d === '*') {
      blank(i);
      blank(i + 1);
      i += 2;
      while (i < n && !(src[i] === '*' && src[i + 1] === '/')) {
        blank(i);
        i++;
      }
      blank(i);
      blank(i + 1);
      i = Math.min(i + 2, n);
      continue;
    }
    if (c === '"' || c === "'" || c === '`') {
      const q = c;
      blank(i);
      i++;
      while (i < n) {
        if (src[i] === '\\') {
          blank(i);
          blank(i + 1);
          i += 2;
          continue;
        }
        const ch = src[i];
        blank(i);
        i++;
        if (ch === q) break;
      }
      continue;
    }
    i++;
  }
  return out.join('');
}

const CODE: Record<string, string> = Object.fromEntries(
  Object.entries(ALL).map(([p, s]) => [p, stripComments(s)]),
);

const RAW: Record<string, string> = ALL;

function pick(suffix: string): { code: string; raw: string } {
  const hit = Object.keys(ALL).find((p) => p.endsWith(suffix));
  if (!hit) {
    throw new Error(`守卫找不到源码：${suffix}（glob 键数：${Object.keys(ALL).length}）`);
  }
  return { code: CODE[hit], raw: RAW[hit] };
}

const CARD = pick('QtyEarningCard.tsx');
const EARN = pick('src-tauri/src/core/earnings.rs');
const HEALTH = pick('src-tauri/src/core/health.rs');
const MIG = pick('0038_qty_earning_channel.sql');
const MIG39 = pick('0039_qty_earning_lines.sql');
const MIGRATE = pick('src-tauri/src/data/migrate.rs');

describe('Q1 单价来源：台账优先，默认值必须自曝', () => {
  it('入参单价优先 —— 命中即不再查台账', () => {
    expect(EARN.code).toMatch(
      /match r\.unit_price \{\s*Some\(p\) if p >= 0 => Some\(\(p, None\)\),/,
    );
  });
  it('台账无记录时才取登记表的 default_unit_price', () => {
    expect(EARN.code).toContain('latest_price_any');
    expect(EARN.code).toContain('entry.as_ref().and_then(|e| e.default_unit_price)');
  });
  it('★ 用到默认值时必然写 u.warn（不许默默把默认值当行情）', () => {
    // 只守结构：default_unit_price 的 Some 分支里第一件事就是写 warn
    expect(EARN.code).toMatch(/Some\(p\) => \{\s*u\.warn = Some\(format!\(/);
  });
  it('default_unit_price 是库里的列，不是前端常量', () => {
    expect(MIG.raw).toContain(
      'ALTER TABLE item_registry ADD COLUMN default_unit_price INTEGER',
    );
  });
});

describe('Q2 折不出钱 = 整批不落库', () => {
  it('存在「任一行为 null → 直接 return，不执行 INSERT」的守卫', () => {
    expect(EARN.code).toContain('let broken = lines.iter().any(|l| l.net_cents.is_none());');
    expect(EARN.code).toMatch(/if broken \{\s*return Ok\(QtyEarningResult \{/);
  });
  it('缺单价 / 缺汇率时返回 reason，金额字段为 None 而不是 0', () => {
    expect(EARN.code).toContain('line.reason = Some(');
    expect(EARN.code).toContain('net_cents: None');
  });
  it('入账列是 qty_revenue_cents，走 ON CONFLICT 累加（不是覆盖）', () => {
    expect(EARN.raw).toContain('qty_revenue_cents = qty_revenue_cents + ?3');
  });
  it('落库后立刻重算唯一真源', () => {
    expect(EARN.code).toContain('reconcile_daily_revenue(conn, account_id, date)?');
  });
});

describe('Q3 第四路通道已并进唯一真源的求和', () => {
  it('reconcile_daily_revenue 读入 qty_revenue_cents', () => {
    expect(HEALTH.raw).toContain('COALESCE(qty_revenue_cents, 0)');
  });
  it('四路相加（手工 + 场次 + 打卡 + 数量）', () => {
    expect(HEALTH.code).toMatch(
      /manual\s*\.saturating_add\(session_sum\)\s*\.saturating_add\(checkin\.total_cents\)\s*\.saturating_add\(qty\)/,
    );
  });
  it('新增列带 NOT NULL DEFAULT 0 —— 老库升级不抹历史 revenue_cents', () => {
    expect(MIG.raw).toContain(
      'ALTER TABLE account_health_daily ADD COLUMN qty_revenue_cents INTEGER NOT NULL DEFAULT 0',
    );
  });
});

describe('前端卡片：口径与空值处理', () => {
  it('★ 金额由后端折算 —— 前端不出现汇率换算（cents_per_unit）', () => {
    expect(CARD.raw).not.toMatch(/cents_per_unit/);
  });
  it('调 preview 拿折算结果，调 post 落库', () => {
    expect(CARD.raw).toContain('preview_qty_earning');
    expect(CARD.raw).toContain('post_qty_earning');
  });
  it('单价预填顺序：台账最新价 → 登记表默认值 → 留空', () => {
    expect(CARD.code).toMatch(/it\?\.latest_price !== null[\s\S]{0,200}default_unit_price/);
  });
  it('★ 只有后端返回了 net_cents 才允许入账（本地不算钱）', () => {
    expect(CARD.code).toMatch(/const canPost = totalCents !== null && totalCents > 0/);
  });
  it('折不出钱的行显示 reason，不显示 0 元', () => {
    expect(CARD.code).toContain('line?.reason');
    expect(CARD.code).toContain('line?.warn');
  });
});

// ────────────────────────── Q4：明细落库 + 按物品统计（v4.72.0） ──────────────────────────
//
// 守什么（用户原话：「天级挖宝材料统计栏在哪里，这也是收益的一个内容」）：
//   v4.67.0 只把折成的钱累加进 qty_revenue_cents、**丢掉了 item_code + 数量**，
//   「一共挖到几个」答不上来。Q4 守四件事：
//     Q4a 明细表由迁移创建并注册（不是运行时建表、不是躺在目录里没跑）；
//     Q4b 明细与金额写进**同一个事务**（不会「钱到了、明细丢了」）；
//     Q4c 清零对称删明细（不会「清零过怎么还有数」的幽灵行）；
//     Q4d 统计从明细表 SUM 出来（不是从金额反推数量——反推不出来）；
//     外加前端诚实提示：统计自 v4.72.0 起，不把查不到的历史显示成 0。

describe('Q4a 明细表由迁移 0039 创建并注册', () => {
  it('建表 SQL 在 0039 里', () => {
    expect(MIG39.raw).toContain('CREATE TABLE IF NOT EXISTS qty_earning_lines (');
  });
  it('两个索引都在（账号+日 / 物品+日）', () => {
    expect(MIG39.raw).toContain('idx_qel_acct_date');
    expect(MIG39.raw).toContain('idx_qel_item_date');
  });
  it('★ 已注册进 MIGRATIONS（本项目踩过「文件在目录里但没注册」的坑）', () => {
    expect(MIGRATE.raw).toContain('migrations/0039_qty_earning_lines.sql');
  });
});

describe('Q4b 明细与金额同事务', () => {
  it('金额 INSERT 之后、commit 之前，有明细 INSERT', () => {
    expect(EARN.raw).toMatch(
      /INSERT INTO account_health_daily[\s\S]*?INSERT INTO qty_earning_lines[\s\S]*?tx\.commit/,
    );
  });
  it('明细 INSERT 的参数直接取自折算行（不是另算一遍）', () => {
    expect(EARN.code).toContain(
      'rusqlite::params![account_id, date, l.item_code, l.qty, unit, cents, created]',
    );
  });
  it('unit_price / net_cents 都是 NOT NULL（走到这里 broken 已排除）', () => {
    expect(MIG39.raw).toContain('unit_price INTEGER NOT NULL');
    expect(MIG39.raw).toContain('net_cents  INTEGER NOT NULL');
  });
});

describe('Q4c 清零对称删明细', () => {
  it('clear_qty_revenue 先删明细再清零金额', () => {
    expect(EARN.raw).toContain('DELETE FROM qty_earning_lines WHERE account_id=?1 AND date=?2');
  });
});

describe('Q4d 统计从明细表 SUM 出来', () => {
  it('按物品分组汇总数量与金额', () => {
    expect(EARN.raw).toContain('FROM qty_earning_lines l');
    expect(EARN.raw).toContain('SUM(l.qty)');
    expect(EARN.raw).toContain('SUM(l.net_cents)');
  });
  it('显示名走 item_registry 联查（编号 → 中文名，不裸奔编号）', () => {
    expect(EARN.raw).toContain('LEFT JOIN item_registry ir');
  });
});

describe('Q4e 前端统计栏与诚实提示', () => {
  it('卡片调 qty_item_stats 与 list_qty_earning_lines', () => {
    expect(CARD.raw).toContain('qty_item_stats');
    expect(CARD.raw).toContain('list_qty_earning_lines');
  });
  it('★ 明说「统计自 v4.72.0 起」—— 不把查不到的历史显示成 0 冒充完整', () => {
    expect(CARD.raw).toContain('统计自 v4.72.0 起');
  });
  it('录入 / 清零后刷新统计与当日明细', () => {
    expect(CARD.code).toContain('void refreshStats();');
    expect(CARD.code).toContain('void refreshDayLines();');
  });
});
