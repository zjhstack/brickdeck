// 诚实空态契约守卫（源码级断言，无需 DOM / jsdom）
//
// ★ 守什么（T-REAL-01「真机空态核查」的数据红线部分）：
//   这些界面**绝不允许**用「看起来有数」来骗用户 —— 无数据必须留空/显示「—」，
//   未知状态必须灰标而非假绿，空值必须是 null 而非 0。
//   下列每条都对应一次真实事故或一次被点名的验收项：
//
//   - D1（数据体检 · 健康分）：空库时旧版把 health_score=100 渲染成绿色大号「100 数据健康分」，
//       像"数据都核实过了"。现在由 `scored === false` 决定显示「—」。
//   - ROI 页（RoiPanel）：base_cents<=0 时 ROI / 回本 / 整体 ROI 必须显示「—」而非 0 或假绿；
//       BreakEvenBar 在 base<=0 时显示「未设投入」而非一条 0 长度的蓝条。
//   - 账号健康（HealthBoard）：`yiToRaw` 空串必须返回 null（"不改动"≠"清零"）；
//       认不出的 status 必须兜底成灰色「未知状态」，绝不许静默成绿色「正常」（假绿）。
//   - 任务看板（TaskBoard · T4）：时长无数据时显示「耗时未知」而非 0。
//
// ★ 为什么是源码级断言：本项目的 vitest 没装 jsdom 与 @testing-library/react
//   （见 uiContract.contract.test.ts 的说明）。而这几条规则恰好是纯静态可判定的
//   —— 只要源码里还留着这些分支，门禁就保证它们不会悄悄被改回"假绿 / 假 0"。
//
// ★ 与 uiContract.contract.test.ts 同源手法：读全部源码 → 剥注释 → 断言**代码结构**
//   （标识符 / 运算符 / 三元）。注意 stripComments 会把字符串字面量内容抹成空格，
//   所以本文件绝不依赖字符串内容（如 '—' / '耗时未知'），只守代码分支本身。

import { describe, expect, it } from 'vitest';

const SOURCES = import.meta.glob('../../**/*.{ts,tsx}', {
  query: '?raw',
  import: 'default',
  eager: true,
}) as Record<string, string>;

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
      while (i < n && src[i] !== '\n') { blank(i); i++; }
      continue;
    }
    if (c === '/' && d === '*') {
      blank(i); blank(i + 1); i += 2;
      while (i < n && !(src[i] === '*' && src[i + 1] === '/')) { blank(i); i++; }
      blank(i); blank(i + 1); i = Math.min(i + 2, n);
      continue;
    }
    if (c === '"' || c === "'" || c === '`') {
      const q = c;
      blank(i); i++;
      while (i < n) {
        if (src[i] === '\\') { blank(i); blank(i + 1); i += 2; continue; }
        const ch = src[i];
        blank(i); i++;
        if (ch === q) break;
      }
      continue;
    }
    i++;
  }
  return out.join('');
}

/** 只保留代码（注释与字符串字面量已抹掉） */
const CODE = Object.fromEntries(
  Object.entries(SOURCES).map(([p, s]) => [p, stripComments(s)]),
) as Record<string, string>;

/** 按路径后缀取一份源码 */
function find(suffix: string): string {
  const hit = Object.entries(CODE).find(([p]) => p.endsWith(suffix));
  if (!hit) {
    throw new Error(`守卫找不到源码：${suffix}（glob 键：${Object.keys(CODE).join(', ')}）`);
  }
  return hit[1];
}

const STALE = find('StalenessBoard.tsx');
const ROI = find('RoiPanel.tsx');
const HEALTH = find('HealthBoard.tsx');
const TASK = find('TaskBoard.tsx');
const GOLD = find('GoldSourcePanel.tsx');

// ── D1：空库健康分不得假绿 ────────────────────────────────────────────
describe('D1 数据体检·健康分：无数据时不假绿', () => {
  it('noData 必须定义为 scored === false（区分「没数据」与「都有效」）', () => {
    expect(STALE).toMatch(/const noData = res\.scored === false/);
  });
  it('健康分只在 noData 为假时取 res.health_score（无数据走另一支，不渲染分数）', () => {
    // 真分支不含 res.health_score（即显示「—」），假分支才是分数 —— 结构锁死
    expect(STALE).toMatch(/noData \?[^:]*: res\.health_score/);
  });
});

// ── ROI 页：分母缺失不显示 0 ───────────────────────────────────────────
describe('ROI 页：分母缺失不显示 0', () => {
  it('单账号 ROI 与回本都以前置 base_cents > 0，否则为 null', () => {
    expect(ROI).toContain('roi = r.base_cents > 0 ?');
    expect(ROI).toContain('payback = r.base_cents > 0 ?');
  });
  it('整体 ROI 同样前置 totalBase > 0', () => {
    expect(ROI).toContain('overallRoi = totalBase > 0 ?');
  });
  it('null 分支才渲染「—」（roi / payback / overallRoi 三处都有 null 守卫）', () => {
    expect(ROI).toContain('roi != null ?');
    expect(ROI).toContain('payback != null ?');
    expect(ROI).toContain('overallRoi != null ?');
  });
  it('BreakEvenBar 在 base <= 0 时提前返回（显示「未设投入」而非 0 长度蓝条）', () => {
    // 字符串内容被 stripComments 抹掉，这里只守代码分支：base<=0 即 return
    expect(ROI).toMatch(/if\s*\(base\s*<=\s*0\)\s*return/);
  });
});

// ── 账号健康：空值 null 非 0；未知状态灰标非假绿 ────────────────────────
describe('账号健康：空值= null、未知状态=灰', () => {
  it('yiToRaw 空串返回 null（"不改动"≠"清零"，别改成 ?? 0）', () => {
    // '' 被抹成空格，只守 `t === ) return null`
    expect(HEALTH).toMatch(/if\s*\(t\s*===\s*\)\s*return null/);
  });
  it('认不出的 status 兜底成 UNKNOWN_STATUS（灰标），不静默成 ok 假绿', () => {
    expect(HEALTH).toContain('STATUS[a.status] ?? UNKNOWN_STATUS');
    expect(HEALTH).toContain('UNKNOWN_STATUS');
  });
  it('额度条仅在 quota_rate 非 null 时渲染', () => {
    expect(HEALTH).toContain('a.quota_rate !== null');
  });
});

// ── 任务看板 T4：无数据项显示留空，不显示 0 ───────────────────────────
describe('任务看板 T4：时长无数据不显示 0', () => {
  it('duration_estimate_min 为 null 时走另一支（显示「耗时未知」而非 0 分钟）', () => {
    expect(TASK).toMatch(/duration_estimate_min\s*\?/);
  });
});

// ── 金价页首访引导（v4.81.0 P2-3）：无快照才引导，采到即消失 ──────────
describe('金价页首访引导：0 快照守卫 + 真采集按钮', () => {
  it('引导卡显示条件钉死 stats.rows === 0（采到第一条必须自动消失，不常驻）', () => {
    // 字符串字面量被 stripComments 抹掉，这里守的是**代码里的比较**本身
    expect(GOLD).toMatch(/stats\.rows === 0/);
  });
  it('引导卡按钮调 refreshAndRecord（真实采集），不是直插数据的假按钮', () => {
    expect(GOLD).toMatch(/onClick=\{\(\) => void refreshAndRecord\(\)\}/);
  });
  it('引导卡不得伪造点数：曲线只许来自 gold_price_trend，不许 setTrend 直插数组', () => {
    expect(GOLD).not.toMatch(/setTrend\(\s*\[/);
  });
});
