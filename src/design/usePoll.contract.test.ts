// 中央轮询调度器契约测试（node 环境，直接驱动 registerPoll / __tickOnce）
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import {
  __resetPolls,
  __tickOnce,
  pollShouldFire,
  registerPoll,
} from './usePoll';

beforeEach(() => {
  __resetPolls();
});
afterEach(() => {
  vi.useRealTimers();
  __resetPolls();
});

describe('pollShouldFire 纯函数', () => {
  it('disabled 或 hidden 不触发', () => {
    expect(pollShouldFire({ enabled: false, intervalMs: 1000, lastRun: 0 }, 5000, false)).toBe(false);
    expect(pollShouldFire({ enabled: true, intervalMs: 1000, lastRun: 0 }, 5000, true)).toBe(false);
  });
  it('未到间隔不触发，到间隔才触发', () => {
    expect(pollShouldFire({ enabled: true, intervalMs: 1000, lastRun: 0 }, 500, false)).toBe(false);
    expect(pollShouldFire({ enabled: true, intervalMs: 1000, lastRun: 0 }, 1000, false)).toBe(true);
  });
});

describe('registerPoll 调度行为', () => {
  it('immediate 注册时立即触发一次', () => {
    const fn = vi.fn();
    const un = registerPoll('a', fn, { intervalMs: 30000 });
    expect(fn).toHaveBeenCalledTimes(1);
    un();
  });

  it('enabled=false 时注册不立即触发、轮询也不触发', () => {
    vi.useFakeTimers();
    vi.setSystemTime(new Date(0));
    const fn = vi.fn();
    const un = registerPoll('a', fn, { intervalMs: 1000, immediate: false, enabled: false });
    vi.setSystemTime(new Date(5000));
    __tickOnce();
    expect(fn).not.toHaveBeenCalled();
    un();
  });

  it('未到间隔不触发；到间隔触发一次；in-flight 期间不堆叠', async () => {
    vi.useFakeTimers();
    vi.setSystemTime(new Date(0));
    let resolve!: () => void;
    const fn = vi.fn(
      () =>
        new Promise<void>((r) => {
          resolve = r;
        }),
    );
    const un = registerPoll('a', fn, { intervalMs: 1000, immediate: false });
    // 到点触发第一次
    vi.setSystemTime(new Date(2000));
    __tickOnce();
    expect(fn).toHaveBeenCalledTimes(1);
    // 仍在 in-flight，再次 tick 不堆叠
    __tickOnce();
    expect(fn).toHaveBeenCalledTimes(1);
    // 完成后再到点触发第二次
    resolve();
    await Promise.resolve();
    await Promise.resolve();
    vi.setSystemTime(new Date(4000));
    __tickOnce();
    expect(fn).toHaveBeenCalledTimes(2);
    un();
  });
});
