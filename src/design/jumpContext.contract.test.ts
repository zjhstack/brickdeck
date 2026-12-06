// jumpContext 契约测试（源码级守卫，无需 DOM）
//
// ★ 为什么用"读源码断言"而不是跑起来：
//   同上——本项目 vitest 环境没有 jsdom / @testing-library/react，
//   而本通道是**模块级内存变量 + 一次性取用**，要真跑就得在 vitest 里
//   再造一套模块实例隔离，成本远超收益。这里锁的是"形态"，不是"运行结果"。
//
// ★ 守的是什么（v4.55.0 的三个坑）：
//   ① StrictMode 下 effect 会跑两次（挂载 → 卸载 → 再挂载）。
//      在 effect 里 take 便签 ⇒ 第一次撕掉、第二次拿到 null ⇒ **预填静默消失**。
//      prod 侥幸能用、tauri dev 里永远不生效，是本项目最讨厌的那一类"完全静默的缺陷"。
//      所以锁死：take 必须发生在 effect **之外**（懒初始化 ref）。
//   ② 上下文里的 game_id 必须跟目标页顶栏选中的 gameId 比对，对不上就**不许预填**。
//      填错币种会静默污染整张汇率台账 —— 比不填糟得多。
//   ③ 字段拼写必须跟后端 `RateMissing` 同构（snake_case）。
//      本项目最贵的缺陷来源就是"两处各写一个名字，悄悄漂移，永不报错"。
//
// ★ 读源码的方式沿用 useLatestAsync.contract.test.ts：
//   Vite 的 `?raw` / `import.meta.glob`，**不用 node:fs**（本项目没装 @types/node）。

import { describe, expect, it } from 'vitest';
import CTX_SRC from './jumpContext.ts?raw';

const SOURCES = import.meta.glob('../**/*.tsx', {
  query: '?raw',
  import: 'default',
  eager: true,
}) as Record<string, string>;

const TS_SOURCES = import.meta.glob('../**/*.ts', {
  query: '?raw',
  import: 'default',
  eager: true,
}) as Record<string, string>;

// ★ 按**路径**定位，不看内容：`import.meta.glob` 的键是相对路径，
//   按内容 match 会先撞上按字母序排在前面的那个文件（finance < task），
//   于是把汇率台账当成打卡页来断言 —— 断言逻辑本身没错，取错了文件。
const srcOf = (name: string): string =>
  Object.entries(SOURCES).find(([p]) => p.endsWith(name))?.[1] ?? '';
const checklist = srcOf('ChecklistPanel.tsx');
const ledger = srcOf('RateLedger.tsx');

/**
 * 剥掉注释，只留代码。
 * ★ 为什么必须剥：本文件顶部用注释**解释**"为什么不落 localStorage"，
 *   直接对全文断言 `not.toContain('localStorage')` 会被自己的注释绊倒 ——
 *   守卫若被注释说服，就等于没守。
 *   `[^:]` 是留给 URL 里的 `//`（本文件没有，但别把这条规则写死）。
 */
const codeOnly = (s: string): string =>
  s.replace(/\/\*[\s\S]*?\*\//g, '').replace(/(^|[^\s:])\/\/.*$/gm, '$1');
const batchResult = Object.entries(TS_SOURCES).find(([, s]) =>
  s.includes('export type RateMissing'))?.[1] ?? '';

describe('jumpContext 通道本身', () => {
  it('take 必须取走即清空（否则一次性上下文会变成常态预填）', () => {
    // 抓整个函数体：函数签名 → 取出 → pending 置空 → 收尾
    expect(CTX_SRC).toMatch(
      /export function takeJumpRateContext\(\)[\s\S]*?pending\s*=\s*null;[\s\S]*?\}/,
    );
  });

  it('不许落 localStorage / 数据库（界面上下文不进备份，也不该跨会话残留）', () => {
    const code = codeOnly(CTX_SRC);
    expect(code).not.toContain('localStorage');
    expect(code).not.toMatch(/\binvoke\b|tauri-apps/);
  });

  it('只暴露 set / take 两个入口（不提供 peek —— 免得出现"看一眼不撕"的半吊子用法）', () => {
    expect(CTX_SRC).toContain('export function setJumpRateContext');
    expect(CTX_SRC).toContain('export function takeJumpRateContext');
    expect(CTX_SRC).not.toContain('export function peekJumpRateContext');
  });
});

describe('字段拼写必须跟后端 RateMissing 同构', () => {
  it('RateMissing 与 JumpRateContext 的字段名完全一致', () => {
    const pick = (src: string, type: string) => {
      const body = src.slice(src.indexOf(`export type ${type}`));
      return (body.match(/^\s{2}(\w+):/gm) ?? []).map((s) => s.trim().replace(':', ''));
    };
    expect(pick(CTX_SRC, 'JumpRateContext')).toEqual(
      expect.arrayContaining(['game_id', 'currency_code', 'currency_name', 'qty']),
    );
    // 漏一个就说明有人单方面改名了 —— 那会让打卡页与汇率台账各说各话
    expect(pick(batchResult, 'RateMissing').length).toBeGreaterThan(0);
    const ctxFields = (CTX_SRC.match(/^\s{2}(\w+):/gm) ?? []).map((s) => s.trim().replace(':', ''));
    const missingFields = (batchResult.match(/^\s{2}(\w+):/gm) ?? [])
      .map((s) => s.trim().replace(':', ''))
      .filter((f) => ctxFields.includes(f));
    expect(missingFields).toContain('game_id');
    expect(missingFields).toContain('currency_code');
    expect(missingFields).toContain('currency_name');
    expect(missingFields).toContain('qty');
  });
});

describe('打卡页：先贴便签，再跳页签', () => {
  it('ChecklistPanel 存在跳转上下文的写入', () => {
    expect(checklist).toContain('setJumpRateContext(');
  });

  it('写入必须发生在 onGo(\'rate\') 之前（顺序反了就永远传不过去）', () => {
    const iWrite = checklist.indexOf('setJumpRateContext(');
    const iGo = checklist.indexOf("onGo('rate')");
    expect(iWrite).toBeGreaterThan(-1);
    expect(iGo).toBeGreaterThan(-1);
    expect(iWrite).toBeLessThan(iGo);
  });
});

describe('汇率台账：严格校验，绝不静默填错币种', () => {
  it('take 必须在 effect 之外（懒初始化 ref）—— StrictMode 双挂载会吃掉 effect 里的取用', () => {
    expect(ledger).not.toBe('');
    const iEffect = ledger.indexOf('useEffect(');
    const prefix = ledger.slice(0, iEffect === -1 ? ledger.length : iEffect);
    expect(prefix).toContain('takeJumpRateContext()');
    expect(prefix).toContain('jumpRef.current === undefined');
  });

  it('必须比对 game_id，对不上时拒绝预填而不是照样填', () => {
    expect(ledger).toMatch(/if\s*\(\s*jump\.game_id\s*!==\s*gameId\s*\)/);
    // 拒绝分支里必须有"明说"，不能只是不填
    expect(ledger).toContain('setCtxReject(');
  });

  it('对得上才预填币种，并给出"为什么是这个币"', () => {
    expect(ledger).toContain('setCode(jump.currency_code)');
    expect(ledger).toContain('setCtxNote(');
  });

  it('用户手动改过币种/数量后必须撤掉说明条（旧说明 + 新值 = 界面在说谎）', () => {
    const iForm = ledger.indexOf('className="cp-form"');
    const form = ledger.slice(iForm, iForm + 2000);
    expect(form).toContain('setCtxNote(null)');
    expect(form).toContain('setCtxReject(null)');
  });
});
