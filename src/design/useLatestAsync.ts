// 异步竞态防护
//
// ★ 解决什么问题：
//   用户在 25 个账号 / 106 个角色之间快速切换时，每个切换都会触发一次 IPC 请求。
//   如果旧请求比新请求【返回得晚】，它会用旧数据覆盖新数据 ——
//   界面显示的是上一个账号的内容，但顶部下拉框已经是新账号了。
//
//   用户会以为是软件坏了，而且这种现象**时有时无**（取决于请求耗时），
//   是最难排查的一类 bug。
//
// ★ 原理：每次调用领取一个递增序号，回来时只有序号等于「最新序号」
//   的结果才会被采纳；组件卸载后一律丢弃。
//
// ★ 返回值区分三种结局，调用方据此决定 loading 与报错：
//     ok    = 结果已应用
//     stale = 已被更新的请求取代 / 组件已卸载 → **不要动 loading，交给新请求**
//     error = 真的失败了（且不是被取代的）→ 关 loading 并提示

import { useCallback, useEffect, useRef } from 'react';

export type RunResult = 'ok' | 'stale' | 'error';

// ── 跨页签数据缓存（stale-while-revalidate）──────────────────────
// 面板用 `{tab === 'X' && <P.X/>}` 渲染，切走即卸载、切回即重新挂载并重新 invoke。
// 把「同一命令+参数」的结果按 cacheKey 缓存一小段时间，重挂载时先**同步回填**缓存值
// （秒显、无 loading 闪烁），再后台重新拉取校正。
//
// ★ 设计约束：
//   - 仅当调用方**显式传 cacheKey** 时才生效；不传的既有调用行为完全不变。
//   - cacheKey 由调用方按「命令 + 关键参数」拼，例如 `guide:${gameId}:${kw}`。
//   - TTL 默认 60s：用户切回某页若在上次离开 60s 内，直接秒显旧数据；
//     超过则视为过期，走正常拉取（避免长期展示陈旧数据）。
//   - 缓存只存成功结果；错误结果不缓存（否则会把一次失败永久钉在界面上）。
const DEFAULT_TTL_MS = 60_000;

interface CacheEntry {
  value: unknown;
  ts: number;
}
const CACHE = new Map<string, CacheEntry>();

/**
 * ★ v4.89.4：清空跨页签缓存。
 *
 * 为什么需要：v4.89.4 起「恢复备份」是**热切换连接**、即时生效，不再要求重启。
 * 但 TT L 60s 的模块级缓存里还存着恢复前的数据，用户切到别的页签会在一分钟内
 * 看到**已经不存在了的旧数据**——那是比「请重启」更隐蔽的界面说谎。
 * 数据被整体替换的动作（目前只有恢复）必须调一次这个，让缓存全体失效。
 */
export function clearAsyncCache(): void {
  CACHE.clear();
}

export function useLatestAsync() {
  const seq = useRef(0);
  const mounted = useRef(true);

  useEffect(
    () => () => {
      mounted.current = false;
    },
    [],
  );

  /**
   * ★ v2.13.3 关键修复：必须用 useCallback 固定 run 的引用。
   *
   * 为什么：这个函数原先是在 hook 体内直接 `return async function run(...)`，
   * 于是**每次 render 都会生成一个新的函数对象**。
   * 而各面板是这样用的：
   *     const load = useCallback(..., [gameId, run]);
   *     useEffect(() => { load(); }, [load]);
   * 依赖数组里含 run → 每次 render 依赖都"变了" → effect 重跑 → 发请求
   * → setItems(新数组) → 再 render → 新的 run → effect 又重跑 …… 死循环。
   *
   * 更致命的是它和 `if (res === 'stale') return;` 叠加：
   * 死循环里每次调用都会把 seq 递增，导致**几乎每个返回的请求都是 stale**，
   * 而 stale 分支会 return 掉、**不执行 setLoading(false)**——
   * 于是 loading 永远停在 true，界面表现就是「一直转圈/加载中…」，
   * 同时后台以最快的速度反复请求数据库（挂了半小时也出不来）。
   *
   * 修好后 run 引用恒定，依赖数组含 run 也不会再触发重跑。
   *
   * ★ v4.88.0：新增可选第三参 cacheKey（跨页签数据缓存）。
   *   依赖数组仍为空——cacheKey 是每次调用的入参，不是 render 期闭包变量，
   *   放进依赖没有意义；缓存本身存在模块级 CACHE，与组件生命周期无关。
   */
  const run = useCallback(
    async function run<T>(
      fn: () => Promise<T>,
      apply: (v: T) => void,
      cacheKey?: string,
    ): Promise<RunResult> {
      const mine = ++seq.current;

      // ★ 命中缓存：在 await 之前**同步**回填。本 tick 内调用 apply，
      //   界面立即显示旧值（无 loading 闪烁），随后由下方真实拉取校正。
      if (cacheKey) {
        const hit = CACHE.get(cacheKey);
        if (hit && Date.now() - hit.ts < DEFAULT_TTL_MS) {
          if (mounted.current && mine === seq.current) apply(hit.value as T);
        }
      }

      let value: T;
      try {
        value = await fn();
      } catch {
        // 出错也要先判 stale：用户已经切走了，就别弹旧账号的错误
        return !mounted.current || mine !== seq.current ? 'stale' : 'error';
      }
      if (!mounted.current || mine !== seq.current) return 'stale';

      // ★ 仅命中路径写回缓存（不传 cacheKey 的调用不会污染 CACHE）
      if (cacheKey) CACHE.set(cacheKey, { value, ts: Date.now() });
      apply(value);
      return 'ok';
    },
    [],
  );

  return run;
}
