// 防抖值：把「显示用的即时输入」与「触发查询用的防抖值」拆开。
//
// ★ 解决什么问题：
//   搜索框逐字输入时，若下游的 load / useEffect 直接依赖受控搜索词，
//   每按一次键就触发一轮 IPC 查询（Tauri 里 IPC 是跨进程调用，远比纯前端
//   state 更新昂贵），造成：输入跟着卡、渲染反复重算、资源被无意义查询占满。
//   本 hook 让"输入即时反馈、查询停顿后才发"，把多次按键聚合成一次查询。
//
// ★ 用法：
//   const [kw, setKw] = useState('');
//   const debouncedKw = useDebouncedValue(kw, 250);
//   // kw 直接喂输入框（即时反馈），debouncedKw 喂查询（停顿 250ms 后才发）。
//
// ★ 首屏：useState 初值 = 传入 value，所以首次渲染防抖值就等于当前值，
//   挂载时的查询不会因为这个 hook 而空窗 / 漏发。
//
// ★ 资源占用：effect 清理时 clearTimeout，组件卸载或值变化重计时时不会
//   遗留挂起的定时器（避免泄漏 + 避免卸载后对已销毁组件 setState）。

import { useEffect, useState } from 'react';

export function useDebouncedValue<T>(value: T, delayMs: number): T {
  const [debounced, setDebounced] = useState<T>(value);

  useEffect(() => {
    const id = setTimeout(() => setDebounced(value), delayMs);
    return () => clearTimeout(id);
  }, [value, delayMs]);

  return debounced;
}
