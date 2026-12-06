// 歌单顺序调整的纯函数（v4.116.0）
//
// ★ 为什么要单独抽文件：
//   用户 2026-10-17 的原话是「每个名称项都可被拖动排序（或用上移/下移按钮），
//   **所有板块内的名称都支持顺序调整，交互方式保持一致**」。
//   拖拽引擎（`design/useSortable.ts`）已经是全应用共用的 Pointer Events 实现，
//   但「算新顺序」这段逻辑此前每个板块各写一遍（角色名录在 CharacterPanel 内联）。
//   ★ 本轮刻意**只抽歌单这一处**，不改角色名录 —— 名录那套已经过变异验证，
//   动它风险大于收益；等哪天要加第三个板块再一起收口。

/**
 * 把 `from` 位置的元素挪到 `to` 位置（splice 语义：先摘下，再插到 `to` 之前）。
 *
 * 参数都是**全序下标**（不是可见行下标）—— 这是本文件存在的第二个理由：
 * 歌单会被「只看收藏 / 标签 / 关键词」过滤，过滤后的可见行在全序里并不相邻。
 * 若在可见子集上换位，隔着被滤掉的行会被当成相邻，落库顺序当场错。
 *
 * 越界 / 相同 / 空数组一律返回**原数组的副本**（调用方 `===` 判不出变化，
 * 请用 `sameOrder` 或直接比内容；返回副本是为了让调用方可以无条件 setState）。
 */
export function moveInOrder(ids: readonly string[], from: number, to: number): string[] {
  const n = ids.length;
  if (n === 0) return [];
  if (!Number.isInteger(from) || !Number.isInteger(to)) return [...ids];
  if (from < 0 || from >= n || to < 0 || to >= n) return [...ids];
  if (from === to) return [...ids];
  const next = [...ids];
  const [moved] = next.splice(from, 1);
  next.splice(to, 0, moved);
  return next;
}

/**
 * 在当前**可见子集**里找 `curFull` 的上/下一项，返回它的全序下标。
 * 已经在可见子集的首/尾 → `null`（调用方据此禁用按钮，而不是让按钮点了没反应）。
 *
 * `visibleFullIdx` 必须按全序升序排好（`visible` 本身就是全序过滤出来的，天然有序）。
 */
export function neighborVisible(
  visibleFullIdx: readonly number[],
  curFull: number,
  dir: -1 | 1,
): number | null {
  const i = visibleFullIdx.indexOf(curFull);
  if (i < 0) return null;
  const j = i + dir;
  if (j < 0 || j >= visibleFullIdx.length) return null;
  return visibleFullIdx[j];
}

/** 两份顺序是否完全相同（用于「没变化就别落库」）。按内容比，不按引用。 */
export function sameOrder(a: readonly string[], b: readonly string[]): boolean {
  if (a.length !== b.length) return false;
  for (let i = 0; i < a.length; i++) if (a[i] !== b[i]) return false;
  return true;
}
