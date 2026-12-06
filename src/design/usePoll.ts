// 中央轮询调度器
//
// 把散落在各面板的「后台定时拉取」统一收口到**一个** 1s 心跳定时器，
// 取代原来每个面板各自 `new setInterval` 的做法。收益：
//   1. 单一定时器，减少定时器数量与后台空转；
//   2. 页面切到后台（document.hidden）时整体暂停，不让 WebView 在后台空打 IPC；
//   3. 每个轮询点用 key 去重：同一 key 上一次还没返回就跳过本次 tick，避免请求堆叠。
//
// ★ 与 useLatestAsync 的关系：面板自己的「切页秒显 + 竞态防护」仍走 useLatestAsync；
//   这里只负责「何时触发拉取」，不重复那套逻辑。本调度器的去重是**按 key** 的，
//   比 useLatestAsync 的「按组件实例」更准（跨面板同 key 也不会并发）。
//
// ★ 刻意**不**接管的两类：
//   - 纯 UI 走秒（倒计时 / 时钟 / 视频进度条）：用 1s setInterval 直接 setState，不涉及 IPC，本就不该进调度器；
//   - 用户配置的闹钟式自动刷新（行情/金价面板）：间隔由用户设定、用 setTimeout 递归、页面休眠回来不会连打，
//     与「固定间隔后台轮询」语义不同，强行统一反而破坏用户设定。

import { useEffect, useRef } from 'react';

interface PollJob {
  key: string;
  intervalMs: number;
  enabled: boolean;
  lastRun: number;
  fn: () => void | Promise<void>;
}

const jobs = new Map<string, PollJob>();
const inFlight = new Set<string>();
let timer: ReturnType<typeof setInterval> | null = null;
const TICK_MS = 1000;

/** 纯函数：某次 tick 是否应当触发该 job（供单测）。hidden 由调用方给出，避免依赖 DOM。 */
export function pollShouldFire(
  job: { enabled: boolean; intervalMs: number; lastRun: number },
  now: number,
  hidden: boolean,
): boolean {
  if (!job.enabled || hidden) return false;
  return now - job.lastRun >= job.intervalMs;
}

function fireOnce(job: PollJob): void {
  if (inFlight.has(job.key)) return;
  inFlight.add(job.key);
  job.lastRun = Date.now();
  // 同步调用 job.fn()（它多半是 `async () => {...}` 或 `() => run(...)`，返回 Promise/void）；
  // 用 Promise.resolve 接住返回值，settle 后清 inFlight，避免请求堆叠。
  Promise.resolve(job.fn())
    .catch(() => undefined)
    .finally(() => {
      inFlight.delete(job.key);
    });
}

function tick(): void {
  const now = Date.now();
  const hidden = typeof document !== 'undefined' && document.hidden;
  for (const job of jobs.values()) {
    if (!pollShouldFire(job, now, hidden)) continue;
    fireOnce(job);
  }
}

function ensureTimer(): void {
  if (timer == null) timer = setInterval(tick, TICK_MS);
}
function maybeStopTimer(): void {
  if (timer != null && jobs.size === 0) {
    clearInterval(timer);
    timer = null;
  }
}

export interface RegisterPollOptions {
  intervalMs: number;
  immediate?: boolean; // 注册时立刻跑一次（默认 true）
  enabled?: boolean; // 是否参与轮询（默认 true）
}

/** 注册一个后台轮询点，返回注销函数。usePoll 内部调用，单测也可直接调用。 */
export function registerPoll(
  key: string,
  fn: () => void | Promise<void>,
  opts: RegisterPollOptions,
): () => void {
  const enabled = opts.enabled ?? true;
  const pj: PollJob = {
    key,
    intervalMs: opts.intervalMs,
    enabled,
    lastRun: opts.immediate ?? true ? 0 : Date.now(),
    fn,
  };
  jobs.set(key, pj);
  ensureTimer();
  if ((opts.immediate ?? true) && enabled) fireOnce(pj);
  return () => {
    jobs.delete(key);
    maybeStopTimer();
  };
}

export interface UsePollOptions {
  intervalMs: number;
  immediate?: boolean;
  enabled?: boolean;
}

/**
 * 在组件里声明一个后台轮询点。
 * job 闭包每次 render 取最新（存在 ref 里），但只在 key / intervalMs / immediate / enabled
 * 变化时重注册，避免依赖变化就把整个轮询重启。
 */
export function usePoll(key: string, job: () => void | Promise<void>, opts: UsePollOptions): void {
  const jobRef = useRef(job);
  jobRef.current = job;

  const intervalMs = opts.intervalMs;
  const immediate = opts.immediate ?? true;
  const enabled = opts.enabled ?? true;

  useEffect(() => {
    return registerPoll(key, () => jobRef.current(), {
      intervalMs,
      immediate,
      enabled,
    });
  }, [key, intervalMs, immediate, enabled]);
}

// ── 测试专用（不参与生产逻辑）─────────────────────────
export function __tickOnce(): void {
  tick();
}
export function __resetPolls(): void {
  jobs.clear();
  inFlight.clear();
  if (timer != null) {
    clearInterval(timer);
    timer = null;
  }
}
