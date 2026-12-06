// useLatestAsync 契约测试（源码级守卫，无需 DOM）
//
// ★ 为什么用"读源码断言"而不是渲染测试：
//   本项目的 vitest 环境没有安装 jsdom / @testing-library/react，
//   而这条规则恰好是纯静态可判定的。项目里已有同类做法
//   （如 migrate.rs 的 `不再依赖文件系统路径` 用 include_str! 断言源码）。
//
// ★ 守的是什么（v2.13.3 的真实事故）：
//   run 若是"每次 render 都新建的函数"，任何把它放进依赖数组的
//   useCallback/useEffect 都会无限重跑 → 请求风暴 + loading 永远关不掉，
//   界面表现为永久「加载中…」（用户实测挂了半小时）。
//   所以这里锁死：run 必须由 useCallback 包裹。
//
// ★ v2.14.0 修的一处自伤：本文件原先用 node:fs / node:path / __dirname 读源码，
//   而本项目**没有装 @types/node** —— 于是 `tsc --noEmit` 报 3 个 TS2307/TS2304。
//   `npm run build` 的第一步就是 tsc，所以这等于把整个构建卡住
//   （直接跑 vite build 不会暴露，因为那条路径跳过 tsc）。
//   改用 Vite 自带的 `?raw` / `import.meta.glob` 后：不需要任何 Node 类型，
//   测试照样跑，tsc 也干净。改回 fs 会重新踩同一个坑。

import { describe, expect, it } from 'vitest';
import HOOK_SRC from './useLatestAsync.ts?raw';

// ★ 消费方清单：用 Vite 的 glob 在编译期收集，不碰文件系统。
//   eager:true + import:'default' 让我们直接拿到每个文件的源码字符串。
const SOURCES = import.meta.glob('../**/*.tsx', {
  query: '?raw',
  import: 'default',
  eager: true,
}) as Record<string, string>;

const CONSUMERS = Object.entries(SOURCES).filter(([, src]) =>
  src.includes('useLatestAsync()'),
);

describe('useLatestAsync 必须保持 run 引用稳定', () => {
  it('返回的 run 用 useCallback 包裹', () => {
    expect(HOOK_SRC).toContain('useCallback');
  });

  it('不存在「裸返回 async function」的旧写法', () => {
    // 旧 bug 的形态：return async function run(...)
    expect(HOOK_SRC).not.toMatch(/^\s*return\s+async\s+function/m);
  });

  it('useCallback 的依赖数组为空（run 不应依赖 render 期变量）', () => {
    expect(HOOK_SRC).toMatch(/\}\s*,\s*\[\s*\]\s*,?\s*\)/);
  });

  it('消费方仍可把 run 放进依赖数组（稳定引用不算变化）', () => {
    // 反向守卫：确认确实存在"依赖里有 run"的消费方。
    // 如果将来有人把 run 从依赖里删掉，这条会提示——
    // 说明该"稳定引用"约定已无人依赖，可以重新评估设计。
    expect(CONSUMERS.length).toBeGreaterThan(0);

    const withRunInDeps = CONSUMERS.filter(([, src]) => /,\s*run\s*\]/.test(src));
    expect(withRunInDeps.length).toBeGreaterThan(0);
  });
});

// ★ v4.88.0：跨页签数据缓存（stale-while-revalidate）。
// 源码级守卫，确保缓存是按"显式 cacheKey 选择性开启"、且 run 依赖数组仍为空（不破坏竞态修复）。
describe('useLatestAsync 跨页签缓存（可选 cacheKey）', () => {
  it('run 接受可选第三参 cacheKey: string', () => {
    expect(HOOK_SRC).toMatch(
      /function run<T>\(\s*fn: \(\) => Promise<T>,\s*apply: \(v: T\) => void,\s*cacheKey\?: string/m,
    );
  });

  it('存在模块级 CACHE 与 TTL 常量', () => {
    expect(HOOK_SRC).toContain('const CACHE = new Map');
    expect(HOOK_SRC).toContain('DEFAULT_TTL_MS');
  });

  it('命中缓存时先同步回填（apply(hit.value)），不破坏竞态守卫', () => {
    // 必须在 await 之前、且仍判 mounted/mine 之后才回填。
    expect(HOOK_SRC).toContain('apply(hit.value as T)');
    // 竞态守卫（mounted/mine 判 stal）必须仍在，缓存只是叠加，不是替换。
    expect(HOOK_SRC).toContain('if (!mounted.current || mine !== seq.current) return \'stale\';');
  });

  it('仅命中路径写回缓存，且 run 依赖数组仍为空（竞态修复不被破坏）', () => {
    expect(HOOK_SRC).toContain('CACHE.set(cacheKey');
    // 依赖数组必须为空：缓存是模块级，cacheKey 是入参，不该进 deps。
    expect(HOOK_SRC).toMatch(/const run = useCallback\(\s*async function run<T>/);
    expect(HOOK_SRC).toMatch(/\}\s*,\s*\[\s*\]\s*,?\s*\)/);
  });
});
