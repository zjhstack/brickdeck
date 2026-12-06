// 歌单顺序调整契约守卫（v4.116.0）
//
// ★ 守的是什么：
//   用户 2026-10-17 的原话是「每个名称项都可被拖动排序（或用上移/下移按钮），
//   **所有板块内的名称都支持顺序调整，交互方式保持一致**」。
//   角色名录（v4.73.x）与任务矩阵（v4.74.7）早已支持，**音乐歌单一直只能按加入顺序** ——
//   想换个播放次序只能删了重加。本轮补上，交互与名录完全一致（拖 ⠿ + ↑↓）。
//
// ★ 四条最容易悄悄改坏、且改坏了不报错的规则（各有一组断言钉住）：
//   ① **在全序上换位，不在可见子集上换位** —— 歌单会被「只看收藏/标签/关键词」过滤，
//      过滤后被滤掉的行夹在中间，「可见相邻」≠「全序相邻」。在子集上换位 → 落库顺序错位。
//   ② **落库只有一个通道** `reorder_music_tracks`，且传**完整顺序**；
//      不许逐条 music_update(order_index)（N 次 IPC 之间失败 = 半新半旧的顺序）。
//   ③ **乐观更新 + 回读确认** —— 只看前端 state 等于自己证明自己；失败必须回滚到拖动前。
//   ④ **单行/单首不出手柄** —— 「看起来能拖但顺序不变」的假实现就漏在这条上。

import { describe, expect, it } from 'vitest';

import { moveInOrder, neighborVisible, sameOrder } from './playlistOrder';

const SOURCES = import.meta.glob('../../**/*.{ts,tsx}', {
  query: '?raw',
  import: 'default',
  eager: true,
}) as Record<string, string>;

function srcOf(name: string): string {
  for (const [path, src] of Object.entries(SOURCES)) {
    if (path.endsWith(name)) return src;
  }
  throw new Error(`找不到 ${name}，契约测试静默匹配到空集等于全空转`);
}

const PANEL = srcOf('MusicPlayerPanel.tsx');

describe('moveInOrder：全序换位', () => {
  const IDS = ['a', 'b', 'c', 'd', 'e'];

  it('向后移动 = 摘下再插到目标位置（splice 语义）', () => {
    expect(moveInOrder(IDS, 0, 2)).toEqual(['b', 'c', 'a', 'd', 'e']);
  });

  it('向前移动', () => {
    expect(moveInOrder(IDS, 4, 1)).toEqual(['a', 'e', 'b', 'c', 'd']);
  });

  it('相邻互换', () => {
    expect(moveInOrder(IDS, 1, 2)).toEqual(['a', 'c', 'b', 'd', 'e']);
  });

  it('🔴 过滤态：在全序上换位，隔着被滤掉的行也正确', () => {
    // 场景：只看收藏 → 可见的是 a(0) / c(2) / e(4)，b、d 被滤掉。
    // 把可见第 1 行(c, 全序 2) 拖到可见第 0 行(a, 全序 0) 的位置。
    // 正确：在全序上把 c 移到 0 → [c,a,b,d,e]
    expect(moveInOrder(IDS, 2, 0)).toEqual(['c', 'a', 'b', 'd', 'e']);
    // 反例（错误实现的产物）：先在可见子集 ['a','c','e'] 上换成 ['c','a','e']，
    // 再按「可见位置」写回全序 → 会得到 ['c','b','a','d','e']，b 和 a 的相对位置被搞错。
    // 下面这条断言把那个错误结果钉死，防止有人「优化」成子集换位。
    const wrong = ['c', 'b', 'a', 'd', 'e'];
    expect(moveInOrder(IDS, 2, 0)).not.toEqual(wrong);
  });

  it('越界 / 相同 / 非整数 → 原数组的副本（不改调用方的数组）', () => {
    expect(moveInOrder(IDS, 0, 0)).toEqual(IDS);
    expect(moveInOrder(IDS, -1, 2)).toEqual(IDS);
    expect(moveInOrder(IDS, 2, 9)).toEqual(IDS);
    expect(moveInOrder(IDS, 1.5, 2)).toEqual(IDS);
    expect(moveInOrder([], 0, 0)).toEqual([]);
    // 必须是新数组：调用方会无条件 setState，返回同一引用会导致不重渲染
    expect(moveInOrder(IDS, 0, 0)).not.toBe(IDS);
  });
});

describe('neighborVisible：↑↓ 只跳可见行', () => {
  it('可见子集内部的相邻', () => {
    expect(neighborVisible([0, 2, 4], 2, -1)).toBe(0);
    expect(neighborVisible([0, 2, 4], 2, 1)).toBe(4);
  });

  it('🔴 跳过被滤掉的行（不在全序上 ±1）', () => {
    // 全序 0..4，可见 [0,3]。从 3 往上走必须落在 0，而不是全序的 2（那是被滤掉的）。
    expect(neighborVisible([0, 3], 3, -1)).toBe(0);
    expect(neighborVisible([0, 3], 0, 1)).toBe(3);
  });

  it('已在可见首/尾 → null（按钮据此禁用，而不是点了没反应）', () => {
    expect(neighborVisible([0, 2, 4], 0, -1)).toBeNull();
    expect(neighborVisible([0, 2, 4], 4, 1)).toBeNull();
    // 单行可见：两个方向都没有
    expect(neighborVisible([7], 7, -1)).toBeNull();
    expect(neighborVisible([7], 7, 1)).toBeNull();
  });

  it('当前项不在可见子集里 → null（不猜位置）', () => {
    expect(neighborVisible([0, 2, 4], 3, 1)).toBeNull();
  });
});

describe('sameOrder：没变化就别落库', () => {
  it('长度/内容任一不同都为假', () => {
    expect(sameOrder(['a', 'b'], ['a', 'b'])).toBe(true);
    expect(sameOrder(['a', 'b'], ['b', 'a'])).toBe(false);
    expect(sameOrder(['a'], ['a', 'b'])).toBe(false);
    expect(sameOrder([], [])).toBe(true);
  });
});

describe('面板接线：单一落库通道 + 回读 + 失败回滚', () => {
  it('走 reorder_music_tracks，参数是完整 id 顺序', () => {
    expect(PANEL).toContain("'reorder_music_tracks', { ids: want }");
  });

  it('🔴 落库后必须 list_music_tracks 回读比对（不许自证自明）', () => {
    const body = PANEL.slice(PANEL.indexOf('const applyTrackOrder = useCallback('));
    expect(body).toContain("invoke<any[]>('list_music_tracks')");
    expect(body).toContain('if (!sameOrder(got, want))');
    // 不一致要按库里的真实顺序覆盖显示
    expect(body).toContain('setStore((s) => ({ ...s, tracks: rows.map(rowToTrack) }));');
  });

  it('失败回滚到拖动前，并明确报错', () => {
    const body = PANEL.slice(PANEL.indexOf('const applyTrackOrder = useCallback('));
    const catchAt = body.indexOf('} catch (e) {');
    expect(catchAt).toBeGreaterThan(0);
    expect(body.slice(catchAt)).toContain('setStore((s) => ({ ...s, tracks: before }));');
    expect(body.slice(catchAt)).toContain('排序保存失败');
  });

  it('并发保护：落库期间再拖直接忽略（否则两次提交交叉出半新半旧的顺序）', () => {
    expect(PANEL).toContain('if (orderBusyRef.current) return;');
    expect(PANEL).toContain('orderBusyRef.current = true;');
    expect(PANEL).toContain('orderBusyRef.current = false;');
  });

  it('🔴 换位用的是全序下标（visible[a].i / visible[b].i），不是可见下标', () => {
    expect(PANEL).toContain('const fa = visible[a]?.i;');
    expect(PANEL).toContain('const fb = visible[b]?.i;');
    expect(PANEL).toContain('moveInOrder(ids, fa, fb)');
  });

  it('拖拽走全应用统一引擎 useSortable（不另写一套 HTML5 DnD）', () => {
    expect(PANEL).toContain("import { useSortable } from '../../design/useSortable';");
    expect(PANEL).toContain('const srt = useSortable({');
    // 源码里不该再出现拖拽的旧写法（交互漂移就是从「各写一套」开始的）
    expect(PANEL).not.toContain('onDragStart=');
    expect(PANEL).not.toContain('draggable=');
  });

  it('单首/空列表不出排序开关与手柄（避免「看起来能拖但顺序不变」）', () => {
    expect(PANEL).toContain('{visible.length >= 2 && (');
    expect(PANEL).toContain("enabled: sortMode && visible.length >= 2 && !orderBusy");
    expect(PANEL).toContain('{sortMode && (');
  });

  it('↑↓ 在可见首/尾时禁用', () => {
    expect(PANEL).toContain('disabled={vi === 0 || orderBusy}');
    expect(PANEL).toContain('disabled={vi === visible.length - 1 || orderBusy}');
  });

  it('拖拽三态复用全局类，不在本面板重新定义一套', () => {
    expect(PANEL).toContain("' srt-drag'");
    expect(PANEL).toContain("srt.overSide === 'after' ? ' srt-over-after' : ' srt-over-before'");
    expect(PANEL).toContain('className="srt-handle"');
  });
});
