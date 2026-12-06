// 「金价 → 汇率」契约守卫（v4.117.0）
//
// ★ 守的是什么：
//   真库实测（2026-10-28）：`exchange_rates` **0 条**，`account_health_daily` 有 308 行
//   但最近 5 天 `revenue_cents` 全是 0 —— 打卡在发生，只是没有汇率可乘，收益折不出钱。
//   而 DD373 页面上一直挂着真实的 `1元=1.5625万银`。本轮把这段桥接上。
//
// ★ 五条最容易悄悄改坏、改坏且不报错的规则：
//   ① **口径不许美化**：写进库的是 `dd373_market` + `reference`，
//      前端文案也不许写成「成交价」「你的价」——平台挂牌价 ≠ 本人成交价。
//   ② **skip 行不默认勾选**：勾了后端也会拒，但界面上「勾得上却写不进」= 假控件。
//   ③ **前端算的数一律不落库**：提交时原样回传 rows，单价由后端按比例重算，
//      前端若自己改 cents_per_unit 也写不进去（后端单测钉的是这一条，这里钉「不自己造行」）。
//   ④ **写入后必须回读**（重读 preview），不能拿本地乐观值当结果。
//   ⑤ **不点不联网**：进页面不自动采集（没有挂载即 invoke 的 useEffect）。

import { describe, expect, it } from 'vitest';

import { fmtCentsPerUnit, fmtDeltaPct, fmtYuanPerWan } from './GoldRateBridge';

const SOURCES = import.meta.glob('../../**/*.{ts,tsx}', {
  query: '?raw',
  import: 'default',
  eager: true,
}) as Record<string, string>;

function srcOf(name: string): string {
  for (const [path, src] of Object.entries(SOURCES)) {
    if (path.endsWith(name)) return src;
  }
  throw new Error(`找不到 ${name}，契约测试静默匹配到空集等于全空转`);
}

const PANEL = srcOf('GoldRateBridge.tsx');
const HOST = srcOf('GoldSourcePanel.tsx');

describe('fmtCentsPerUnit：认不出就是破折号，绝不显示 0', () => {
  it('正常值按分/单位给足小数（0.0064 分/单位）', () => {
    expect(fmtCentsPerUnit(0.0064)).toBe('0.006400 分/单位');
  });

  it('大于 1 分时收成 4 位小数', () => {
    expect(fmtCentsPerUnit(1.5)).toBe('1.5000 分/单位');
  });

  it('极小值走科学计数，不显示成一串 0', () => {
    expect(fmtCentsPerUnit(1e-9)).toContain('e-');
  });

  it('null / undefined / 0 / 负数 / NaN 一律破折号', () => {
    for (const v of [null, undefined, 0, -1, Number.NaN, Number.POSITIVE_INFINITY]) {
      expect(fmtCentsPerUnit(v as number | null | undefined)).toBe('—');
    }
  });
});

describe('fmtYuanPerWan：用户习惯的「元/万」口径', () => {
  it('0.0064 分/单位 = 1 万单位 0.64 元', () => {
    expect(fmtYuanPerWan(0.0064)).toBe('¥0.64 / 万');
  });

  it('不足 1 元时保留 4 位，不四舍五入成 0', () => {
    expect(fmtYuanPerWan(0.00005)).toBe('¥0.0050 / 万');
  });

  it('极小值不许显示成 ¥0.0000（那等于说不要钱）', () => {
    // 暗黑4 实测：1元=208.3333亿金 → 4.8e-11 元/个 → 4.8e-7 元/万
    const out = fmtYuanPerWan(4.8e-9);
    expect(out).toContain('e-');
    expect(out).not.toBe('¥0.0000 / 万');
  });

  it('无效值破折号', () => {
    expect(fmtYuanPerWan(null)).toBe('—');
    expect(fmtYuanPerWan(0)).toBe('—');
  });
});

describe('fmtDeltaPct：带符号，缺值不补 0', () => {
  it('正数带 +，负数带 -', () => {
    expect(fmtDeltaPct(-9.86)).toBe('-9.86%');
    expect(fmtDeltaPct(3.2)).toBe('+3.20%');
  });

  it('null 是破折号而不是 0.00%', () => {
    expect(fmtDeltaPct(null)).toBe('—');
    expect(fmtDeltaPct(undefined)).toBe('—');
  });
});

describe('面板接线：口径与真假控件', () => {
  it('默认只勾 auto 行，skip 行不进默认勾选集合', () => {
    // ★ 必须钉到 setPicked 那一句：autoRows 里也有一个同名 filter，
    //   只写 filter(...) 会被那个位置"借"过去 —— 变异（默认勾上 skip）就测不出来。
    expect(PANEL).toContain(
      'setPicked(new Set(p.rows.filter((r) => r.status === ' + "'auto'" + ').map((r) => r.game_code)));',
    );
  });

  it('提交时原样回传 rows，不自己拼一条行出来', () => {
    expect(PANEL).toContain('rows: preview.rows');
    expect(PANEL).toContain('picked: Array.from(picked)');
  });

  it('写入后重新读取预览（库里状态才是真状态）', () => {
    // 顺序要求：先 setResult(res)，再 await load()，再 setResult(res) 保留给用户看的明细
    expect(PANEL).toContain('await load()');
    expect(PANEL).toMatch(/setResult\(res\);[\s\S]*await load\(\)/);
  });

  it('失败就地报错并可重试，不落进空态', () => {
    expect(PANEL).toContain('读取行情失败');
    expect(PANEL).toContain('重试');
    // ★ 关键：catch 里必须 setPreview(null) + setErr，而不是把失败当「没有可写行情」
    expect(PANEL).toMatch(/catch[\s\S]{0,200}setErr\(String\(e\)\)[\s\S]{0,200}setPreview\(null\)/);
  });

  it('文案不许把平台挂牌价说成成交价', () => {
    expect(PANEL).toContain('平台参考价');
    expect(PANEL).toContain('不冒充你的成交价');
    // 反向：不许出现「你的成交价已更新」这类美化说法
    expect(PANEL).not.toContain('已更新你的成交价');
  });

  it('页面不自动联网：没有挂载即调用的 useEffect', () => {
    // 组件里出现 useEffect(fn, []) 且直接 load() 就会变成"进页面就发请求"
    expect(PANEL).not.toMatch(/useEffect\(\(\) => \{\s*(void )?load\(\)/);
    expect(PANEL).not.toContain('useEffect(');
  });

  it('一行没勾时给提示而不是静默提交', () => {
    expect(PANEL).toContain('一行都没勾');
  });

  it('被金价面板挂进去了 —— 写好却没入口等于没写', () => {
    expect(HOST).toContain("from './GoldRateBridge'");
    expect(HOST).toContain('<GoldRateBridge />');
  });
});
