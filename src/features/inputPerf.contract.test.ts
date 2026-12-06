// ★ v4.73.3：输入链路性能的契约守卫（源码级断言，与 honestEmpty 同手法）
//
// 守什么（用户原话：「点击签到后输入数字时的卡顿…连续快速输入时数值实时更新、
// 无明显掉帧」）。这个家族有四条已修的道路，每条都能以纯静态判据钉住：
//
//   P1 受控数字输入的 value 不得是「格式化表达式」
//      CostPanel 的金额框以前是 `value={(amount_cents/100).toFixed(2)}`：
//      存分、显示时每敲一下就 toFixed 重排 → 小数点当场被吃掉、最后一位永远进不去。
//      这不是性能问题，是受控值在跟用户对着干，症状同样被描述成"输入卡/打不进"。
//
//   P2 输入态驱动的 IPC 必须防抖
//      QtyEarningCard 的 preview_qty_earning 以前每敲一个数字发一次
//      Tauri→Rust→SQLite 往返，后到的结果还会覆盖先到的 → 界面比手上慢半拍。
//
//   P3 秒表定时器不得与输入框同组件
//      MiniBar 计时中有个 1 秒 setTick，旧写法把收益输入框和秒表放一起，
//      于是每秒整个底栏重渲染一次（包括正在输入的数字框）。
//
//   P4 弹窗内的多行录入必须逐行 memo
//      CompletionDialog 旧写法 fills.map 整列展开，敲一个数字所有行连带
//      偏离提示一起重渲染；产出项多的任务连续快打就是肉眼可见的掉帧。
//
// ⚠️ 与 qtyEarning.contract.test.ts 同源：读源码 → 剥注释 → 断言**代码结构**。
//    stripComments 会把字符串字面量抹掉，所以命令名这类字面量断言走 RAW。

import { describe, expect, it } from 'vitest';

const SOURCES = import.meta.glob('../../**/*.{ts,tsx}', {
  query: '?raw',
  import: 'default',
  eager: true,
}) as Record<string, string>;

const RAW = SOURCES;

function pick(suffix: string): string {
  const hit = Object.keys(RAW).find((p) => p.endsWith(suffix));
  if (!hit) {
    throw new Error(`守卫找不到源码：${suffix}（glob 键数：${Object.keys(RAW).length}）`);
  }
  return RAW[hit];
}

const CARD = pick('QtyEarningCard.tsx');
const MINI = pick('MiniBar.tsx');
const DIALOG = pick('CompletionDialog.tsx');

describe('P1 受控数字输入的 value 不得是格式化表达式', () => {
  it('任何 type="number" 的 input，其 value 表达式都不得含 toFixed(', () => {
    // 逐个 <input ...> 标签查：只看标签自身那一段，不会误伤别处的 toFixed
    const bad: string[] = [];
    for (const [path, src] of Object.entries(RAW)) {
      const tagRe = /<input\b[^>]*>/g;
      let m: RegExpExecArray | null;
      while ((m = tagRe.exec(src)) !== null) {
        const tag = m[0];
        if (!/type\s*=\s*["'{]\s*number/.test(tag)) continue;
        const valueM = tag.match(/value\s*=\s*\{([^}]*)\}/);
        if (valueM && /\.toFixed\s*\(/.test(valueM[1])) {
          bad.push(`${path} → ${tag.replace(/\s+/g, ' ').slice(0, 90)}`);
        }
      }
    }
    expect(
      bad,
      '数字输入框的 value 是 toFixed(...) 派生值 —— 存的是分/整数，显示时每敲一下就重排一次，\n' +
        '小数点会被当场吃掉、最后一位永远进不去。修法：输入期间用字符串草稿回显，失焦再规范化。',
    ).toEqual([]);
  });
});

describe('P2 输入态驱动的 IPC 必须防抖', () => {
  it('preview_qty_earning 所在的 useEffect 必须带 setTimeout + clearTimeout', () => {
    // 定位到 preview_qty_earning 的调用点，再往外找包裹它的 useEffect 块
    // ⚠️ 注释里不要写出 `invoke('命令名')` 这种形状：src-tauri/src/lib.rs 的调用点守卫
    //    会扫全部 .ts/.tsx，它的注释剥离器不认正则字面量里的引号，会把这类注释误判成真调用。
    const at = CARD.indexOf("preview_qty_earning");
    expect(at, 'QtyEarningCard 必须仍然调用 preview_qty_earning（实时预览是这个卡片的核心价值）').toBeGreaterThan(-1);
    const window = CARD.slice(Math.max(0, at - 1200), at + 1200);
    expect(
      window,
      'preview_qty_earning 包在防抖 effect 里 —— 每敲一个数字发一次 IPC 会让界面比手上慢半拍',
    ).toContain('setTimeout');
    expect(window).toContain('clearTimeout');
    // 单飞：cleanup 里必须把在途请求的结果丢掉，否则旧结果会覆盖新结果
    expect(CARD).toMatch(/alive\s*=\s*false/);
  });
});

describe('P3 秒表定时器不得与输入框同组件', () => {
  it('MiniBar：输入框在 memo 子组件里，setInterval 在外层组件里', () => {
    const memoAt = MINI.indexOf('const MbQuickWrite = memo(');
    const outerAt = MINI.indexOf('export function MiniBar(');
    const inputAt = MINI.indexOf('<input');
    const tickAt = MINI.indexOf('setInterval');
    expect(memoAt, 'MiniBar 必须把录入区抽成 memo 子组件 MbQuickWrite').toBeGreaterThan(-1);
    expect(outerAt, 'MiniBar 必须仍有外层组件').toBeGreaterThan(-1);
    expect(inputAt, 'MiniBar 必须有收益输入框').toBeGreaterThan(-1);
    expect(tickAt, 'MiniBar 必须有秒表定时器').toBeGreaterThan(-1);
    // 子组件定义在外层组件之前 ⇒ 输入框落在 memo 体内、定时器落在外层组件体内
    expect(memoAt, 'memo 子组件必须定义在外层组件之前').toBeLessThan(outerAt);
    expect(
      inputAt > memoAt && inputAt < outerAt,
      '收益输入框必须留在 memo 子组件 MbQuickWrite 里',
    ).toBe(true);
    expect(
      tickAt > outerAt,
      '秒表 setInterval 必须留在外层组件 MiniBar 里 —— 它和输入框同组件时，' +
        '1 秒一次的重渲染就会碰到正在输入的数字框。',
    ).toBe(true);
  });
});

describe('P4 弹窗多行录入必须逐行 memo', () => {
  it('CompletionDialog：产出行是 memo 组件，fills.map 渲染的是 CdRow', () => {
    expect(DIALOG, 'CdRow 必须是 memo 组件').toContain('const CdRow = memo(');
    expect(DIALOG).toMatch(/fills\.map\(\(f\)\s*=>\s*\(\s*<CdRow/);
    // memo 要生效，两个回调必须是稳定引用
    expect(DIALOG).toContain('const patchValue = useCallback(');
    expect(DIALOG).toContain('const checkOne = useCallback(');
  });
});
