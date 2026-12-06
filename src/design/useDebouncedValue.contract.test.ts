// useDebouncedValue 契约测试（源码级守卫，无需 DOM）
//
// ★ 为什么源码级断言而非渲染测试：同 useLatestAsync.contract.test.ts。
//   本项目 vitest 无 jsdom / @testing-library/react，且契约恰是静态可判定的。
//
// ★ 守的是什么（真实卡顿来源）：
//   搜索框逐字输入时，若 load 直接依赖受控搜索词 kw，每次按键都会触发一轮
//   IPC 查询（list_guides + list_game_updates + guide_stats 三路并行）。
//   本 hook 把"显示用的即时词"与"查询用的防抖词"拆开：输入即时反馈、
//   查询延迟聚合。下方用源码断言锁死「必须走 setTimeout 防抖 + 卸载清理」，
//   否则就退化成逐字打 IPC 的老毛病；再锁死消费方确实用了防抖值。

import { describe, expect, it } from 'vitest';
import HOOK_SRC from './useDebouncedValue.ts?raw';
import GUIDE_SRC from '../features/guide/GuideLibraryPanel.tsx?raw';

describe('useDebouncedValue 的防抖纪律', () => {
  it('用 setTimeout 延迟提交', () => {
    expect(HOOK_SRC).toContain('setTimeout');
  });

  it('effect 清理时 clearTimeout，避免卸载后还设值 / 定时器泄漏', () => {
    expect(HOOK_SRC).toContain('clearTimeout');
  });

  it('初始值立即作为防抖值返回（首屏加载不空窗）', () => {
    // 必须以传入的 value 作为 useState 初值
    expect(HOOK_SRC).toMatch(/useState<[^>]*>\s*\(\s*value\s*\)/);
  });

  it('延迟与值都在依赖里，值变化才重新计时', () => {
    expect(HOOK_SRC).toMatch(/\},\s*\[\s*value\s*,\s*delayMs\s*\]/);
  });
});

describe('GuideLibraryPanel 必须走防抖后的搜索词', () => {
  it('已引入 useDebouncedValue', () => {
    expect(GUIDE_SRC).toContain("from '../../design/useDebouncedValue'");
  });

  it('load 的 keyword 使用防抖值而非原始 kw', () => {
    expect(GUIDE_SRC).toContain('keyword: debouncedKw.trim()');
  });

  it('load 的依赖数组用 debouncedKw 而非 kw（否则每键一发 IPC）', () => {
    expect(GUIDE_SRC).toContain('debouncedKw, run');
  });
});
