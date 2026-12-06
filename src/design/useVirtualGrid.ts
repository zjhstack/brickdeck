// 虚拟滚动（★ v4.112.0 · docs/16 C2）
//
// 背景：画廊 200 张（上限）时，网格一次性渲染 200 张卡 ≈ 上千个 DOM 节点，
//   首屏 mount 与每次筛选切换都要跑满 200 个 GalleryCell，滚动发沉。
//   v4.102 已做「图片字节懒取」、v4.109 已做「缩略图」，剩下的是**节点数量本身**。
//
// 设计取舍（都是为了「宁可多渲染也不漏渲染」）：
//   1. 窗口化按**行**算，不按单个格子 —— 网格是等宽的，行是天然单位。
//   2. 行高**实测**（量第一行真实高度 + gap），不写死常数 —— 写死必然与 CSS 漂移，
//      漂移的结果就是滚动到一半出现空白，比不虚拟化还糟。
//   3. 行高没测出来之前按 FIRST_PAINT_ROWS 行渲染（而不是 0 行或全部），
//      保证首屏有内容，且下一帧就会被实测值校正。
//   4. overscan 固定多渲染上下各 2 行，宁可多几个节点，绝不让用户滚出空白。
//   5. **阈值以下不启用**（见 useVirtualGrid 的 threshold）：
//      几十张图虚拟化反而引入测量抖动，得不偿失 —— 小画廊行为与以前完全一致。

import { useEffect, useRef, useState } from 'react';

/** 行高还没测出来时，先渲染这么多行（够铺满一屏又不会太重） */
export const FIRST_PAINT_ROWS = 8;

/**
 * 由容器宽度推列数 —— 与 CSS `repeat(auto-fill, minmax(minCol, 1fr))` 同一公式，
 * 保证虚拟化前后的列数完全一致，切换时不会跳版。
 */
export function gridCols(containerW: number, minCol: number, gap: number): number {
  if (!(containerW > 0) || !(minCol > 0)) return 1;
  return Math.max(1, Math.floor((containerW + gap) / (minCol + gap)));
}

/**
 * 由「容器顶部被卷上去多少像素」推可见**行**区间（闭区间 first..last）。
 *
 * @param scrolledPast 容器顶边相对视口顶边的偏移取负，即 `-boxRect.top`
 * @param rowH         行**节距**（行高 + 行间距），<=0 时视为未知
 */
export function visibleRowRange(args: {
  scrolledPast: number;
  viewH: number;
  rowH: number;
  rows: number;
  overscan: number;
}): { first: number; last: number } {
  const { scrolledPast, viewH, rowH, rows, overscan } = args;
  if (rows <= 0) return { first: 0, last: -1 };
  // 行高未知：只铺首屏，等实测值到位后自然校正（绝不返回全部，否则等于没虚拟化）
  if (!(rowH > 0)) return { first: 0, last: Math.min(rows - 1, FIRST_PAINT_ROWS - 1) };
  // ★ first 也必须夹到 rows-1：否则滚过尾部时 first 会算出远超总行数的行号，
  //   再被下面的 Math.max(first, last) 顶上去，把 last 也带出界（契约测试抓到过）。
  const first = Math.min(rows - 1, Math.max(0, Math.floor(scrolledPast / rowH) - overscan));
  const last = Math.min(rows - 1, Math.ceil((scrolledPast + viewH) / rowH) + overscan);
  return { first, last: Math.max(first, last) };
}

export interface VirtualGridOpts {
  /** 条目总数（筛选后的） */
  count: number;
  /** 单列最小宽度，与真实网格的 minmax 一致 */
  minCol?: number;
  gap?: number;
  /** 视口外多渲染的行数（上下各 N 行） */
  overscan?: number;
  /** 低于该条数不虚拟化 —— 小列表虚拟化只会引入测量抖动 */
  threshold?: number;
}

export interface VirtualGrid {
  /** 挂在网格容器上（量宽度 + 定位） */
  boxRef: React.MutableRefObject<HTMLDivElement | null>;
  /** 挂在**窗口内第一行**上（量行高）。只挂一行即可：所有行结构相同 */
  rowRef: React.MutableRefObject<HTMLDivElement | null>;
  cols: number;
  /** 行节距（行高 + gap）；0 = 尚未测出 */
  rowH: number;
  /** 窗口内首/末行的行号 */
  first: number;
  last: number;
  /** 是否启用虚拟化（false 时调用方应按原样全量渲染） */
  active: boolean;
}

export function useVirtualGrid({
  count,
  minCol = 150,
  gap = 10,
  overscan = 2,
  threshold = 120,
}: VirtualGridOpts): VirtualGrid & { start: number; end: number } {
  const boxRef = useRef<HTMLDivElement | null>(null);
  const rowRef = useRef<HTMLDivElement | null>(null);
  const [cols, setCols] = useState(1);
  const [rowH, setRowH] = useState(0);
  const [{ first, last }, setRange] = useState({ first: 0, last: FIRST_PAINT_ROWS - 1 });

  const rows = cols > 0 ? Math.ceil(count / cols) : 0;
  const active = count >= threshold;

  // ── 列数：容器宽度变化时重算 ────────────────────────────
  useEffect(() => {
    const el = boxRef.current;
    if (!el || !active) return;
    const calc = () => setCols(gridCols(el.clientWidth, minCol, gap));
    calc();
    const ro = new ResizeObserver(calc);
    ro.observe(el);
    return () => ro.disconnect();
  }, [active, minCol, gap]);

  // ── 行高：量窗口内第一行的真实高度（+gap 作为行节距）────────
  //    依赖 first 是必要的：窗口滑动后 rowRef 挂到了新行上，要重新观察。
  useEffect(() => {
    const el = rowRef.current;
    if (!el || !active) return;
    const calc = () => {
      const h = el.getBoundingClientRect().height;
      if (!(h > 0)) return;
      const pitch = h + gap;
      // 只在变化超过 1px 时才 setState —— 否则 ResizeObserver 会自己触发自己，无限循环
      setRowH((prev) => (Math.abs(pitch - prev) > 1 ? pitch : prev));
    };
    calc();
    const ro = new ResizeObserver(calc);
    ro.observe(el);
    return () => ro.disconnect();
  }, [active, gap, first, cols]);

  // ── 滚动 / 缩放 → 重算窗口 ─────────────────────────────
  useEffect(() => {
    if (!active) return;
    let raf = 0;
    const calc = () => {
      raf = 0;
      const el = boxRef.current;
      if (!el) return;
      const rect = el.getBoundingClientRect();
      // 用窗口高度近似视口高度：宁可**高估**（多渲染几行），也不要低估（漏渲染出空白）
      const viewH = typeof window !== 'undefined' ? window.innerHeight || 800 : 800;
      const next = visibleRowRange({ scrolledPast: -rect.top, viewH, rowH, rows, overscan });
      setRange((prev) => (prev.first === next.first && prev.last === next.last ? prev : next));
    };
    const onScroll = () => {
      if (!raf) raf = requestAnimationFrame(calc);
    };
    calc();
    // scroll 事件**不冒泡**，但捕获阶段能收到任意内层滚动容器的滚动 ——
    // 挂 window 上用 capture 才能覆盖"面板内容区自己滚"的情况。
    window.addEventListener('scroll', onScroll, true);
    window.addEventListener('resize', onScroll);
    return () => {
      if (raf) cancelAnimationFrame(raf);
      window.removeEventListener('scroll', onScroll, true);
      window.removeEventListener('resize', onScroll);
    };
  }, [active, rowH, rows, overscan]);

  const start = Math.min(count, first * cols);
  const end = Math.min(count, (last + 1) * cols);
  return { boxRef, rowRef, cols, rowH, first, last, active, start, end };
}
