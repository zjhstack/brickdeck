// 全应用统一的「拖拽排序」引擎（Pointer Events）。
//
// ★ 为什么要一个共享实现（v4.74.8 之前是四套 HTML5 DnD）：
//   此前模板栏位 / 角色名片 / 分类 chips / 矩阵角色行**各写一套**
//   draggable + onDragStart/onDragOver/onDrop。三个后果：
//     ① **触屏完全不能拖** —— HTML5 DnD 在触屏上根本不派发 drag 事件，
//         手机上拖动排序是"看得见摸不着"；
//     ② 交互细节四处漂移（有的有拖拽高亮、有的没有、有的会劫持点击）；
//     ③ 改一处漏三处，本项目反复踩的「同一件事 N 份定义」坑。
//   Pointer Events 一套实现同时覆盖鼠标 / 触屏 / 触控笔，并顺手解决：
//     · **滚动穿透**：拖拽激活时给 body 加 `srt-active`（touch-action:none），
//       触屏上手指继续滑动页面不会跟着滚；
//     · **占位与吸附**：`overIdx + overSide` 精确到目标行的上/下半，
//       调用方据此画插入线；`overOk=false` 时调用方画"禁止"态（跨账号/跨周期）；
//     · **不劫持点击**：位移没超过阈值就不是拖拽，pointerup 后 click 照常派发
//       （HTML5 DnD 要从按钮上起手还会把点击吞掉，那个坑在这里不存在）。
//
// ★ 触屏的可用性约束（浏览器行为，不是我们能绕的）：
//   触屏上**只有 `touch-action:none` 的元素**能把指针事件交给我们 ——
//   别处起手的触摸会被浏览器拿去滚页面并发 pointercancel（我们随之取消拖拽）。
//   所以竖向列表（矩阵行 / 模板行 / 角色卡）的拖拽入口是**手柄 ⠿**，
//   横向列表（分类 chips）用 `touch-action: pan-y`（横拖归我们、竖滚归浏览器）。
//
// ★ 性能：拖拽状态放在**渲染该列表的组件内部**（不是全局 store），
//   重渲染范围仅限这一块列表；document 级监听按 rAF 节流，松手即摘。

import { useCallback, useEffect, useRef, useState } from 'react';

/** 触发拖拽所需的最小位移（px）：低于它算点击，不算拖拽 */
const DRAG_THRESHOLD = 6;

export interface SortableOpts {
  /** 当前可见顺序（可能被筛选过）—— 下标就是拖拽语义里的位置 */
  items: readonly unknown[];
  /** 关掉（单条、空列表、非排序模式）→ 不起拖拽，也不渲染手柄 */
  enabled: boolean;
  /**
   * ★ v4.75.0：属性命名空间，默认 'sort'（即 data-sort-idx）。
   *
   * 为什么需要：**嵌套列表**（账号分组里再有角色行）若内外层都用同一个
   * data-sort-idx，拖外层时指针经过内层行，`closest` 会先命中内层行的下标 ——
   * 外层引擎拿着一个内层下标去换位，顺序当场错乱。
   * 分组层传 ns='acct'（data-acct-sort-idx），行层保持默认，互不干扰。
   */
  ns?: string;
  /**
   * 两个下标之间允许拖吗？返回 false 时 `overOk=false`，
   * 松手**不会**提交（调用方通常还会画一个红色禁止态）。
   * 典型：跨账号 / 跨周期不许拖。
   */
  canMove?: (from: number, to: number) => boolean;
  /** 提交新顺序：from/to 都是 items 下标。由调用方做全序换算 + 落库。 */
  onMove: (from: number, to: number) => void;
}

export interface Sortable {
  /** 正在被拖的下标；null = 没在拖 */
  dragIdx: number | null;
  /** 悬停的目标下标；null = 没有合法/非法落点 */
  overIdx: number | null;
  /** 落点相对目标行的哪一侧：上半 → before，下半 → after */
  overSide: 'before' | 'after' | null;
  /** 当前落点是否允许（跨账号/跨周期时为 false） */
  overOk: boolean;
  /** 起手：绑到条目（或手柄）的 onPointerDown。引用稳定，可安全传给 memo 子组件。 */
  start: (i: number, e: React.PointerEvent) => void;
  /** 手动取消（卸载 / Esc） */
  cancel: () => void;
  /** 便捷 props：给条目容器挂 data-<ns>-sort-idx + onPointerDown */
  attrs: (i: number) => Record<string, unknown>;
}

export function useSortable({
  items,
  enabled,
  ns = 'sort',
  canMove,
  onMove,
}: SortableOpts): Sortable {
  const [dragIdx, setDragIdx] = useState<number | null>(null);
  const [overIdx, setOverIdx] = useState<number | null>(null);
  const [overSide, setOverSide] = useState<'before' | 'after' | null>(null);
  const [overOk, setOverOk] = useState(false);

  // 落点属性名（嵌套列表靠它区分层级）：data-<ns>-sort-idx
  const attr = `data-${ns}-sort-idx`;

  // ★ 最新值进 ref：start / 监听器引用才能稳定，否则每次渲染都换函数，
  //    memo 子组件的 memo 会被击穿（CharacterPanel v4.73.4 踩过的坑）。
  const itemsRef = useRef(items); itemsRef.current = items;
  const canMoveRef = useRef(canMove); canMoveRef.current = canMove;
  const onMoveRef = useRef(onMove); onMoveRef.current = onMove;
  const enabledRef = useRef(enabled); enabledRef.current = enabled;

  /** 起手信息：pending = 已按下但还没过阈值；raf = 节流句柄 */
  const pending = useRef<{ i: number; x: number; y: number; pid: number } | null>(null);
  const raf = useRef<number | null>(null);
  const last = useRef<{ x: number; y: number } | null>(null);

  const cleanup = useCallback(() => {
    if (raf.current != null) { cancelAnimationFrame(raf.current); raf.current = null; }
    pending.current = null;
    last.current = null;
    document.body.classList.remove('srt-active');
    setDragIdx(null);
    setOverIdx(null);
    setOverSide(null);
    setOverOk(false);
  }, []);

  /** 从坐标找落点：命中的元素必须带 data-<ns>-sort-idx（同一套列表） */
  const locate = useCallback((x: number, y: number): number | null => {
    const el = document.elementFromPoint(x, y);
    const host = el?.closest(`[${attr}]`) as HTMLElement | null;
    if (!host) return null;
    const i = Number(host.getAttribute(attr));
    return Number.isInteger(i) ? i : null;
  }, [attr]);

  // ★ 激活时的 document 级监听：pointermove / pointerup / pointercancel + Esc。
  //   只在真的开始拖拽后才挂（按下不动 = 零监听开销）。
  useEffect(() => {
    if (dragIdx == null) return;

    const onMoveEv = (e: PointerEvent) => {
      // 拖拽中不允许浏览器把手势拿去做滚动 / 文本选择
      if (e.cancelable) e.preventDefault();
      last.current = { x: e.clientX, y: e.clientY };
      if (raf.current != null) return;
      raf.current = requestAnimationFrame(() => {
        raf.current = null;
        const p = last.current;
        if (!p) return;
        const i = locate(p.x, p.y);
        if (i == null || i === dragIdx) { setOverIdx(null); setOverSide(null); setOverOk(false); return; }
        const host = document.querySelector(`[${attr}="${i}"]`) as HTMLElement | null;
        const ok = canMoveRef.current ? canMoveRef.current(dragIdx, i) : true;
        setOverIdx(i);
        setOverOk(ok);
        setOverSide(host && p.y < host.getBoundingClientRect().top + host.getBoundingClientRect().height / 2 ? 'before' : 'after');
      });
    };

    const finish = (commit: boolean) => {
      if (commit && overIdx != null && overIdx !== dragIdx && overOk) {
        onMoveRef.current(dragIdx, overIdx);
      }
      cleanup();
    };

    const onUp = () => finish(true);
    const onCancel = () => finish(false);
    const onKey = (e: KeyboardEvent) => { if (e.key === 'Escape') finish(false); };

    window.addEventListener('pointermove', onMoveEv, { passive: false });
    window.addEventListener('pointerup', onUp);
    window.addEventListener('pointercancel', onCancel);
    window.addEventListener('keydown', onKey);
    return () => {
      window.removeEventListener('pointermove', onMoveEv);
      window.removeEventListener('pointerup', onUp);
      window.removeEventListener('pointercancel', onCancel);
      window.removeEventListener('keydown', onKey);
    };
  }, [dragIdx, overIdx, overOk, locate, cleanup]);

  // 卸载时兜底摘监听（组件卸载时正拖到一半）
  useEffect(() => cleanup, [cleanup]);

  const start = useCallback((i: number, e: React.PointerEvent) => {
    if (!enabledRef.current) return;
    // 只认主键 / 触摸 / 笔；右键、中键不启拖拽
    if (e.pointerType === 'mouse' && e.button !== 0) return;
    pending.current = { i, x: e.clientX, y: e.clientY, pid: e.pointerId };
    // 阈值判定挂在 window 上：没拖起来之前不占任何事件
    const probe = (ev: PointerEvent) => {
      const p = pending.current;
      if (!p || ev.pointerId !== p.pid) return;
      if (Math.abs(ev.clientX - p.x) < DRAG_THRESHOLD && Math.abs(ev.clientY - p.y) < DRAG_THRESHOLD) return;
      // 过阈值 → 真正开始
      window.removeEventListener('pointermove', probe);
      window.removeEventListener('pointerup', abort);
      document.body.classList.add('srt-active'); // 触屏滚动穿透禁用 + 禁选区 + 抓取光标
      setDragIdx(p.i);
    };
    const abort = () => {
      window.removeEventListener('pointermove', probe);
      window.removeEventListener('pointerup', abort);
      pending.current = null;
    };
    window.addEventListener('pointermove', probe, { passive: true });
    window.addEventListener('pointerup', abort);
  }, []);

  const attrs = useCallback(
    (i: number) => ({
      [attr]: i,
      onPointerDown: (e: React.PointerEvent) => start(i, e),
    }),
    [attr, start],
  );

  return { dragIdx, overIdx, overSide, overOk, start, cancel: cleanup, attrs };
}

/** 供调用方拼类名用的小工具（各表面可继续叠自己的类） */
export function sortableCls(
  s: Pick<Sortable, 'dragIdx' | 'overIdx' | 'overSide' | 'overOk'>,
  i: number,
  base: string,
  overBefore: string,
  overAfter: string,
  overNo: string,
): string {
  if (s.dragIdx === i) return base + ' srt-drag';
  if (s.overIdx === i && s.dragIdx !== i) {
    if (!s.overOk) return base + ' ' + overNo;
    return base + ' ' + (s.overSide === 'after' ? overAfter : overBefore);
  }
  return base;
}
