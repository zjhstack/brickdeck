// 角色名录
//
// ★ 为什么要有这一页：
//    characters 表早就建好，18 个诛仙角色也已入库，
//    但前端**没有任何一处展示它**——用户提供了名单却看不到。
//    「数据存在」不等于「用户能看见」，入库的数据必须有展示入口。
//
//    同时这里也是补录入口：等级、战力、职业目前为空，由用户在使用中填。

import { memo, useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { toast } from '../../design/toast';
import { Icon } from '../../design/Icon';
import { useLatestAsync } from '../../design/useLatestAsync';
// ★ v4.74.8：全应用统一的拖拽排序引擎（鼠标 / 触屏 / 笔；禁滚动穿透；占位与吸附）
import { useSortable } from '../../design/useSortable';

/** ★ 账号/角色的增删改都会影响顶栏账号下拉的选择态与「N 个」计数 ——
 *  操作成功后广播，由 App 顶栏监听刷新（本组件只发事件，不改 App）。 */
const fireAccountsChanged = () => {
  window.dispatchEvent(new CustomEvent('brickdeck:accounts-changed'));
};

interface CharRow {
  id: number;
  account_id: number;
  account_label: string;
  server_name: string | null;
  name: string;
  level: number | null;
  power: number | null;
  profession: string | null;
  is_main: boolean;
  status: string;
}

interface ImportLine { pass_id: string; server: string; characters: string[]; all_servers: string[]; }
interface ImportPreview {
  account_count: number; character_count: number; lines: ImportLine[]; skipped: string[];
}
interface CommitResult {
  accounts_created: number; chars_created: number; chars_existing: number; skipped: string[];
}

/**
 * ★ v4.73.4：单个角色卡片，抽出来并 memo。
 *
 * 为什么：角色名录在 100+ 角色时，原来每个卡片直接 inline 在 `.map` 里渲染，
 * 且 `sel`/`dragId`/`overId` 这些交互状态一变就整页重渲染所有卡片
 * （勾选一个、拖拽经过一个，其余几十个卡片跟着白重绘）。
 *
 * 现在把卡片抽成 CharCard：所有交互回调经 useCallback 稳成稳定引用
 * （见 CharacterPanel 内 onToggleSel / handleDrag* / toggleMain / del / moveWithinGroup），
 * 卡片只接收「原始值 + 布尔标记（selected/isDragging/isOver）+ 稳定回调」，
 * 于是勾选/拖拽只让**被触及的那一张**重渲染，其余 props 不变直接跳过。
 */
const CharCard = memo(function CharCard({
  c,
  ci,
  groupLen,
  selected,
  sortMode,
  isDragging,
  isOver,
  showIcons,
  selMode,
  orderBusy,
  onToggleSel,
  onToggleMain,
  onRename,
  onDelete,
  onMove,
  onStart,
}: {
  c: CharRow;
  ci: number;
  groupLen: number;
  selected: boolean;
  sortMode: boolean;
  isDragging: boolean;
  isOver: boolean;
  showIcons: boolean;
  selMode: boolean;
  orderBusy: boolean;
  onToggleSel: (id: number, checked: boolean) => void;
  onToggleMain: (c: CharRow) => void;
  onRename: (id: number, curName: string) => void;
  onDelete: (id: number) => void;
  onMove: (id: number, dir: -1 | 1) => void;
  /** ★ v4.74.8：统一拖拽引擎的起手（稳定引用；卡片只报自己的下标） */
  onStart: (ci: number, e: React.PointerEvent) => void;
}) {
  const className =
    (selected ? 'hb-m sel' : 'hb-m') +
    (sortMode ? ' sortable' : '') +
    (isDragging ? ' dragging' : '') +
    (isOver && !isDragging ? ' dragover' : '');
  return (
    <div
      className={className}
      onPointerDown={sortMode ? (e) => onStart(ci, e) : undefined}
    >
      {selMode && (
        <input
          type="checkbox"
          checked={selected}
          onChange={(e) => onToggleSel(c.id, e.target.checked)}
          style={{ position: 'absolute', top: 6, right: 7, width: 15, height: 15 }}
        />
      )}
      <span className="hb-mv" style={{ fontSize: 15 }}>
        {sortMode && <span className="hb-sort-grip srt-handle" title="拖动排序（也支持触屏）">⋮⋮ </span>}
        {c.name}
        {c.is_main && (
          showIcons
            ? <Icon name="main" dir="action" size={14} round title="主角色" fallback="★" />
            : <span title="主角色"> ★</span>
        )}
      </span>
      <span className="hb-ml">
        {c.level ? `Lv.${c.level}` : '等级待补'}
        {c.power ? ` · ${c.power}` : ''}
        {c.profession ? ` · ${c.profession}` : ''}
      </span>
      {/* ★ 排序态让位给 ↑↓，与账号分组的 !sortMode && (...) 同一显隐规则，避免挤在一起 */}
      {!sortMode && (
        <span className="hb-ops">
          <button className="hb-mini" onClick={() => onToggleMain(c)}>
            {c.is_main ? '取消主号' : '设为主号'}
          </button>
          <button className="hb-mini" onClick={() => onRename(c.id, c.name)} title="改正这个角色的名字">改名</button>
          <button className="hb-mini danger" onClick={() => onDelete(c.id)}>删除</button>
        </span>
      )}
      {sortMode && (
        <div className="hb-sort-ops">
          <button
            className="hb-mini move"
            disabled={ci === 0 || orderBusy}
            onClick={() => onMove(c.id, -1)}
            title="上移一位"
            aria-label={`把 ${c.name} 上移`}
          >
            ↑
          </button>
          <button
            className="hb-mini move"
            disabled={ci === groupLen - 1 || orderBusy}
            onClick={() => onMove(c.id, 1)}
            title="下移一位"
            aria-label={`把 ${c.name} 下移`}
          >
            ↓
          </button>
        </div>
      )}
    </div>
  );
});

export function CharacterPanel({
  gameId,
  gameName,
  accountId,
}: {
  gameId: number;
  /** ★ v4.0.0：空态文案按**当前游戏**说 —— 原来写死「诛仙世界的角色应由系统自动带入」，
   *  对 DNF / 梦幻西游 / 冒险岛 / 流放之路 2 / 火炬之光 / 永恒之塔 2 的用户是纯粹的误导 */
  gameName?: string;
  accountId: number;
}) {
  const [rows, setRows] = useState<CharRow[]>([]);
  const [stats, setStats] = useState<[string, number][]>([]);
  // ★ v4.127.0：各游戏角色分布默认收起。28 款游戏拼成一长串会把工具栏挤到卡片上。
  const [statsOpen, setStatsOpen] = useState(false);
  const [loading, setLoading] = useState(true);
  const [err, setErr] = useState<string | null>(null);
  const [scope, setScope] = useState<'all' | 'account'>('all');
  // 图标开关跟主界面一致：关掉就回到纯符号，不留碎图
  const [showIcons] = useState<boolean>(() => {
    try { return JSON.parse(localStorage.getItem('brickdeck.prefs.v1') || '{}')?.showIcons !== false; }
    catch { return true; }
  });

  // 新增表单
  const [adding, setAdding] = useState(false);
  // ★ 边搬边填：连续录入模式。保存后不关闭面板，清空并重新聚焦，
  //   用于「一边刷一边补名字」——100+ 角色逐个填时，关了再开是最大的摩擦。
  const [contMode, setContMode] = useState(true);
  const [addedCount, setAddedCount] = useState(0);
  const nameRef = useRef<HTMLInputElement>(null);
  const [fName, setFName] = useState('');
  const [fLevel, setFLevel] = useState('');
  const [fPower, setFPower] = useState('');
  const [fProf, setFProf] = useState('');

  // ★ 批量导入：106 个角色手填不现实，直接粘游戏里复制的名单
  const [importing, setImporting] = useState(false);
  // ★ 批量编辑：100 多个角色逐个填战力/名望要点 100 次保存。
  //   这里支持勾选一批，一次性设同一个值。
  const [selMode, setSelMode] = useState(false);
  const [sel, setSel] = useState<Set<number>>(new Set());
  const [bulkOpen, setBulkOpen] = useState(false);
  const [bPower, setBPower] = useState('');
  const [bLevel, setBLevel] = useState('');
  const [bProf, setBProf] = useState('');
  const [bOnlyEmpty, setBOnlyEmpty] = useState(true);
  const [bulkBusy, setBulkBusy] = useState(false);
  const [impText, setImpText] = useState('');
  const [impPreview, setImpPreview] = useState<ImportPreview | null>(null);
  const [impResult, setImpResult] = useState<CommitResult | null>(null);
  const [impErr, setImpErr] = useState<string | null>(null);
  const [impBusy, setImpBusy] = useState(false);

  /**
   * ★ v4.73.3：角色手动排序。
   *
   * 为什么需要：原来的顺序是 SQL 里的 `ORDER BY a.label, ch.is_main DESC, ch.name`
   * —— `ch.name` 对中文按 UTF-8 码点排，既不按拼音也没有业务含义，
   * 而且打卡矩阵用的是另一套 `a.label, ch.name`，同一批角色在两个页面
   * 顺序对不上。用户看到的就是「名称排序混乱」。
   *
   * 现在顺序由用户在这里拖拽 / 上移下移决定，写进 characters.sort_order
   * （后端 reorder_characters），两处页面共用同一列 —— 刷新、重启后保持一致。
   */
  const [sortMode, setSortMode] = useState(false);
  // ★ v4.74.8：拖拽态全部收进 useSortable（原来这里是 dragId/overId 两个 state）
  const [orderBusy, setOrderBusy] = useState(false);

  const run = useLatestAsync();

  // ★ v4.73.4：把会随交互变的最新值放 ref，供稳定 useCallback 读取，避免这些回调
  //   因依赖 rows/orderBusy 而每次渲染换引用 → 击穿 CharCard 的 memo。
  //   ★ v4.74.8：dragIdRef 已不需要（拖拽态收进 useSortable），删。
  const rowsRef = useRef(rows); rowsRef.current = rows;
  const orderBusyRef = useRef(orderBusy); orderBusyRef.current = orderBusy;

  const load = useCallback(async () => {
    setLoading(true);
    setErr(null);
    const acc = scope === 'all' ? 0 : accountId;
    const res = await run(
      async () => {
        const r = await invoke<CharRow[]>('list_characters', { accountId: acc });
        const s = await invoke<[string, number][]>('character_stats');
        return [r, s] as const;
      },
      (v: readonly [CharRow[], [string, number][]]) => {
        setRows(v[0]);
        setStats(v[1]);
      },
    );
    if (res === 'stale') return;
    if (res === 'error') { setErr('加载角色失败'); setRows([]); }
    setLoading(false);
  }, [scope, accountId]);

  useEffect(() => { load(); }, [load]);

  // ★ v4.1.0：表单占位符按**当前游戏**切换。
  //   「名望」是 DNF 的术语（而且 DNF 的额度分档就是按名望算的），
  //   对诛仙 / 梦幻 / 冒险岛等游戏直接写「名望（如 85000）」= 用一个别的游戏的术语误导用户，
  //   用户会以为自己填错了地方。战力 / 装备分是这类游戏的常见叫法。
  const powerPlaceholder = useMemo(() => {
    const n = gameName ?? '';
    if (n.includes('DNF') || n.includes('地下城')) return '名望（如 85000）';
    if (n.includes('诛仙')) return '战力·选填';
    if (n.includes('梦幻')) return '评分·选填';
    return '战力/装备分·选填';
  }, [gameName]);

  // ---------- 批量导入 ----------
  // ★ 仅为**格式示例**（展示"通行证 + 区服 角色A/角色B"的形状），不是真实要导入的数据
  const SAMPLE = '1001 白银区   角色甲/ 角色乙 / 角色丙\n8588 青云区   角色庚 / 角色辛 / 角色壬';

  const doPreview = async () => {
    if (!impText.trim()) return;
    setImpBusy(true); setImpErr(null); setImpResult(null);
    try {
      const r = await invoke<ImportPreview>('preview_character_import', {
        gameId, text: impText,
      });
      setImpPreview(r);
    } catch (e) { setImpErr(String(e)); setImpPreview(null); }
    finally { setImpBusy(false); }
  };

  const doCommit = async () => {
    setImpBusy(true); setImpErr(null);
    try {
      const r = await invoke<CommitResult>('commit_character_import', {
        gameId, text: impText,
      });
      setImpResult(r);
      setImpPreview(null);
      load();
    } catch (e) { setImpErr(String(e)); }
    finally { setImpBusy(false); }
  };

  const closeImport = () => {
    setImporting(false); setImpText(''); setImpPreview(null);
    setImpResult(null); setImpErr(null);
  };

  const add = async () => {
    const n = fName.trim();
    if (!n) return;
    try {
      await invoke('upsert_character', {
        req: {
          id: null,
          account_id: accountId,
          name: n,
          level: fLevel ? Number(fLevel) : null,
          power: fPower ? Number(fPower) : null,
          profession: fProf.trim() || null,
          is_main: rows.filter((r) => r.account_id === accountId).length === 0,
        },
      });
      fireAccountsChanged();
      setFName(''); setFLevel(''); setFPower(''); setFProf('');
      setAddedCount((c) => c + 1);
      if (contMode) {
        // 连续录入：不关面板，光标回到名字框，直接打下一个
        toast.ok(`已录入 ${n}（本次 ${addedCount + 1} 个）`, 1600);
        load();
        setTimeout(() => nameRef.current?.focus(), 30);
        return;
      }
      toast.ok(`已录入 ${n}`);
      setAdding(false);
      load();
    } catch (e) { setErr(String(e)); toast.err(String(e)); }
  };

  /**
   * 删除角色（★ v4.74.8：加二次确认）。
   * 为什么必须确认：后端 delete_character 会**连带删除**该角色的
   * task_completions / player_observations / play_sessions —— 打卡历史、
   * 时薪样本一起没，且不可恢复。点一下就没的动作必须拦一道。
   */
  const del = useCallback((id: number) => {
    const c = rowsRef.current.find((r) => r.id === id);
    if (!window.confirm(
      `删除角色「${c?.name ?? id}」？\n\n它的打卡记录、观测样本、计时数据会**一起删除且无法恢复**。\n只是不想看到它的话，可以不删。`,
    )) return;
    void (async () => {
      try { await invoke('delete_character', { id }); toast.ok('已删除'); load(); fireAccountsChanged(); }
      catch (e) { setErr(String(e)); toast.err(String(e)); }
    })();
  }, [load]);

  const toggleMain = useCallback(async (c: CharRow) => {
    try {
      await invoke('upsert_character', {
        req: {
          id: c.id, account_id: c.account_id, name: c.name,
          level: c.level, power: c.power, profession: c.profession,
          is_main: !c.is_main,
        },
      });
      toast.ok(c.is_main ? '已取消主号' : `已设 ${c.name} 为主号`);
      load();
      fireAccountsChanged();
    } catch (e) { setErr(String(e)); toast.err(String(e)); }
  }, [load]);

  /**
   * ★ 角色改名。upsert_character 的 UPDATE 分支是**全量覆盖**
   *   （account_id / level / power / profession / is_main 都用 req 的值重写），
   *   所以从 rowsRef 读回该角色的完整原值、原样带回，只改 name ——
   *   否则等级 / 战力 / 职业 / 主号标记会被抹空（与 renameAccount 同一纪律）。
   */
  const renameCharacter = useCallback((id: number, curName: string) => {
    const c = rowsRef.current.find((r) => r.id === id);
    if (!c) { toast.err('角色信息读取失败，未改名'); return; }
    const name = window.prompt('改正角色名：', curName);
    if (name == null || !name.trim()) return;
    void (async () => {
      try {
        await invoke('upsert_character', {
          req: {
            id: c.id, account_id: c.account_id, name: name.trim(),
            level: c.level, power: c.power, profession: c.profession,
            is_main: c.is_main,
          },
        });
        toast.ok('已改名');
        load();
        fireAccountsChanged();
      } catch (e) { setErr(String(e)); toast.err(String(e)); }
    })();
  }, [load]);

  // ══════════════════════════════════════════════════════════════
  // ★ v4.89.0：账号（分组）的新建 / 改名 / 删除。
  //
  // 为什么必须有：角色名录此前只有**角色**的增删改，账号本身一条通道都没有 ——
  //   想建个分组只能靠「批量导入」曲线救国（导入格式还得写对），
  //   名字写错了更是只能留着错名用到换游戏。
  //
  // ★ 改名为什么先取 list_accounts：`save_account` 的更新分支是**全量 upsert**
  //   （core::account::upsert_account 的 UPDATE 覆盖 game_id/server_id/label/note），
  //   只发一个 label 会把 server_id、note 抹成空。
  //   所以改名先把该账号的 server_id / note 原值读回来、原样带回 ——
  //   list_accounts 自 v4.89.0 起补出这两个字段（见 ipc/task.rs）。
  // ══════════════════════════════════════════════════════════════
  interface AccountMeta {
    id: number; label: string; game_id: number;
    server_id: number | null; note: string | null;
  }

  const addAccount = async () => {
    const label = window.prompt('新账号（分组）名称：');
    if (label == null) return;
    if (!label.trim()) { toast.warn('账号名不能为空'); return; }
    try {
      await invoke('save_account', { req: {
        id: null, game_id: gameId, server_id: null, label: label.trim(), note: null,
      }});
      toast.ok(`已新建账号「${label.trim()}」，在下方给它录入角色`);
      load();
      fireAccountsChanged();
    } catch (e) { setErr(String(e)); toast.err(String(e)); }
  };

  const renameAccount = async (id: number, curLabel: string) => {
    let meta: AccountMeta | null = null;
    try {
      const list = await invoke<AccountMeta[]>('list_accounts');
      meta = list.find((a) => a.id === id) ?? null;
    } catch (e) { setErr(String(e)); toast.err(String(e)); return; }
    if (!meta) { toast.err('账号信息读取失败，未改名'); return; }
    const label = window.prompt('改正账号（分组）名称：', curLabel);
    if (label == null || !label.trim()) return;
    try {
      await invoke('save_account', { req: {
        id: meta.id, game_id: meta.game_id, server_id: meta.server_id,
        label: label.trim(), note: meta.note,
      }});
      toast.ok('已改名');
      load();
      fireAccountsChanged();
    } catch (e) { setErr(String(e)); toast.err(String(e)); }
  };

  const delAccount = async (id: number, label: string, charCount: number) => {
    if (!window.confirm(
      `删除账号「${label}」？\n\n它名下的 ${charCount} 个角色，以及这些角色的打卡记录、`
      + '观测样本、计时数据、星元记录会**一起删除且无法恢复**。\n'
      + '只是不想看到这个分组的话，可以不删。',
    )) return;
    try {
      await invoke('delete_account', { id });
      toast.ok('已删除账号');
      load();
      fireAccountsChanged();
    } catch (e) { setErr(String(e)); toast.err(String(e)); }
  };

  // ── 手动排序（v4.73.3）────────────────────────────────────
  /**
   * 把「新的完整顺序」交给后端落库，然后重新拉一次列表。
   *
   * ★ 为什么传完整顺序而不是「把 A 移到 B 前」：
   *   前端拖拽/上移下移算出来的就是完整新序，再让后端反推一次位移
   *   等于两处各算一遍排序，必然漂移（本项目反复踩过的坑）。
   *   而且同一份顺序重复提交结果一致（幂等），重试不会越推越乱。
   *
   * ★ 落库后一定 `load()`：排序值只有从库里读回来才算真的持久化了，
   *   只看前端 state 的变化等于自己证明自己。
   */
  const persistOrder = useCallback(async (next: CharRow[]) => {
    if (orderBusyRef.current) return;
    setOrderBusy(true);
    try {
      await invoke('reorder_characters', { ids: next.map((r) => r.id) });
      await load();
      toast.ok('顺序已保存', 1400);
    } catch (e) {
      toast.err(`排序保存失败：${e}`);
    } finally {
      setOrderBusy(false);
    }
  }, [load]);

  /** 组内上移/下移：只允许在**同一账号**内换位。
   *  跨账号移动会把角色塞进别的区服分组，那是数据错误，不是排序。 */
  const moveWithinGroup = useCallback((id: number, dir: -1 | 1) => {
    const rows = rowsRef.current;
    const i = rows.findIndex((r) => r.id === id);
    if (i < 0) return;
    const aid = rows[i].account_id;
    let j = i + dir;
    while (j >= 0 && j < rows.length && rows[j].account_id !== aid) j += dir;
    if (j < 0 || j >= rows.length || rows[j].account_id !== aid) return; // 已到本组边缘
    const next = [...rows];
    const tmp = next[i];
    next[i] = next[j];
    next[j] = tmp;
    void persistOrder(next);
  }, [persistOrder]);

  // ★ v4.73.4：以下交互回调全部 useCallback 稳住，供 CharCard 的 memo 使用 ——
  //   否则每次面板重渲染（sel/drag 状态切换）传新函数引用，100+ 角色卡片全部跟着重渲染。
  const onToggleSel = useCallback((id: number, checked: boolean) => {
    setSel((prev) => {
      const n = new Set(prev);
      if (checked) n.add(id); else n.delete(id);
      return n;
    });
  }, []);

  /**
   * ★ v4.74.8：拖拽迁到全应用统一的 Pointer Events 引擎 useSortable。
   * 鼠标 / 触屏 / 触控笔一套代码；拖拽中禁滚动穿透；跨账号由 canMove 拒绝。
   * 提交仍走 persistOrder（完整顺序 → reorder_characters 落库 → load 回读）。
   */
  const charSrt = useSortable({
    items: rows,
    enabled: sortMode && rows.length >= 2,
    canMove: (a, b) => rows[a].account_id === rows[b].account_id,
    onMove: (a, b) => {
      if (a === b) return;
      if (rows[a].account_id !== rows[b].account_id) {
        toast.warn('只能在同一账号（区服）内拖动排序');
        return;
      }
      const next = [...rows];
      const [moved] = next.splice(a, 1);
      next.splice(b, 0, moved);
      void persistOrder(next);
    },
  });
  const onCardStart = useCallback((ci: number, e: React.PointerEvent) => charSrt.start(ci, e), [charSrt.start]);

  /** 角色 id → rows 下标（分组渲染时要拿 rows 全局下标给引擎用） */
  const charIdx = useMemo(() => {
    const m = new Map<number, number>();
    rows.forEach((r, i) => m.set(r.id, i));
    return m;
  }, [rows]);

  /** ★ v4.74.8：一键恢复默认顺序（按 id 升序 = 没手动排过时的顺序） */
  const restoreDefault = useCallback(() => {
    if (rows.length < 2) { toast.info('角色太少，没有可恢复的顺序'); return; }
    void persistOrder([...rows].sort((a, b) => a.id - b.id));
  }, [rows, persistOrder]);

  // ★ v4.73.4：分组结果 memo —— 只在 rows 变化时重算，不必每次渲染（含每次
  //   sel/drag 状态切换）都重建一遍 100+ 角色的数组。
  // ★ v4.75.0：分组键从 label 改成 **account_id**。
  //   原来按 label 合并，两个账号同名（不同区服）会被并成一组，账号顺序
  //   也无从谈起；按 account_id 分组才是一账号一组，也才能挂 reorder_accounts。
  //   展示仍用各自的 label + server，同名账号会显示成两张卡 —— 那是事实。
  const groups = useMemo(() => {
    const out: { account_id: number; label: string; server: string | null; items: CharRow[] }[] = [];
    for (const r of rows) {
      let g = out.find((x) => x.account_id === r.account_id);
      if (!g) {
        g = { account_id: r.account_id, label: r.account_label, server: r.server_name, items: [] };
        out.push(g);
      }
      g.items.push(r);
    }
    return out;
  }, [rows]);

  // ══════════════════════════════════════════════════════════════
  // ★ v4.75.0：账号（分组）顺序 —— 与角色卡排序同一套引擎、同一套落库纪律。
  //   提交的是**可见分组的完整新序**（scope='account' 时只有一组，自然禁用）；
  //   后端会把没提交的账号接尾补齐（core::account::reorder_accounts）。
  // ══════════════════════════════════════════════════════════════
  const acctBusyRef = useRef(false);
  const groupsRef = useRef(groups); groupsRef.current = groups;

  const reorderAccountGroups = useCallback(
    async (fromAi: number, toAi: number, kind: 'drag' | 'swap') => {
      if (acctBusyRef.current) return;
      if (fromAi === toAi) return;
      const gs = groupsRef.current;
      const fg = gs[fromAi];
      const tg = gs[toAi];
      if (!fg || !tg) return;
      const order = gs.map((g) => g.account_id);
      if (kind === 'swap') {
        const tmp = order[fromAi]; order[fromAi] = order[toAi]; order[toAi] = tmp;
      } else {
        const [moved] = order.splice(fromAi, 1);
        order.splice(toAi, 0, moved);
      }
      // 乐观更新：rows 按新账号分块顺序重排（组内角色不动），
      // 不可见账号的块按原相对顺序接后 —— 与后端补齐口径一致。
      const byAcct = new Map<number, CharRow[]>();
      for (const r of rows) {
        if (!byAcct.has(r.account_id)) byAcct.set(r.account_id, []);
        byAcct.get(r.account_id)!.push(r);
      }
      const visible = new Set(order);
      const next: CharRow[] = [];
      for (const aid of order) next.push(...(byAcct.get(aid) ?? []));
      const tail = new Set<number>();
      for (const r of rows) {
        if (visible.has(r.account_id) || tail.has(r.account_id)) continue;
        tail.add(r.account_id);
        next.push(...(byAcct.get(r.account_id) ?? []));
      }
      acctBusyRef.current = true;
      setRows(next);
      try {
        await invoke('reorder_accounts', { gameId, ids: order });
        await load(); // 回读落库结果 —— 只看前端 state 等于自己证明自己
        toast.ok('账号顺序已保存', 1200);
      } catch (e) {
        toast.err(`账号排序保存失败：${e}`);
        await load(); // 失败：回滚到库里的真顺序
      } finally {
        acctBusyRef.current = false;
      }
    },
    [gameId, rows, load],
  );

  /** ★ v4.76.1 (P1-2)：账号分组恢复默认顺序 —— 走后端全量复位命令
   *   `restore_account_order`，而不是把「可见子集按 id 排序」塞进 `reorder_accounts`
   *   （那样被当前筛选隐藏的账号会残留旧手动序，下次出现位置不对）。
   *   全量复位与可见性无关：隐藏账号也一并回到默认（按 id 升序）。 */
  const restoreAccountOrder = useCallback(async () => {
    const gs = groupsRef.current;
    if (gs.length < 2) { toast.info('账号分组太少，没有可恢复的顺序'); return; }
    if (acctBusyRef.current) return;
    acctBusyRef.current = true;
    try {
      await invoke('restore_account_order', { gameId });
      await load();
      toast.ok('账号顺序已恢复默认', 1200);
    } catch (e) {
      toast.err(`恢复默认顺序失败：${e}`);
    } finally {
      acctBusyRef.current = false;
    }
  }, [gameId, load]);

  /**
   * 账号分组拖拽（★ v4.75.0）。ns='acct'：分组层与角色卡层嵌套，
   * 必须用不同属性名分区，否则拖分组时指针经过角色卡会命中卡的下标。
   * 网格布局下按阅读序（从左到右、从上到下）语义换位。
   */
  const acctSrt = useSortable({
    items: groups,
    enabled: sortMode && groups.length >= 2,
    ns: 'acct',
    canMove: () => true,
    onMove: (a, b) => { void reorderAccountGroups(a, b, 'drag'); },
  });

  if (loading) return <div className="tb-loading" role="status">加载中…</div>;

  const doBulk = async () => {
    const power = bPower.trim() ? Number(bPower) : null;
    const level = bLevel.trim() ? Number(bLevel) : null;
    const prof = bProf.trim() || null;
    if (power === null && level === null && prof === null) {
      toast.warn('至少填一项：战力 / 名望 · 等级 · 职业');
      return;
    }
    if (power !== null && (!Number.isFinite(power) || power < 0)) {
      toast.warn('战力 / 名望要是 ≥ 0 的数字'); return;
    }
    if (level !== null && (!Number.isFinite(level) || level <= 0)) {
      toast.warn('等级要是正数'); return;
    }
    setBulkBusy(true);
    try {
      const n = await invoke<number>('bulk_update_characters', {
        ids: [...sel],
        power, level, profession: prof, onlyEmpty: bOnlyEmpty,
      });
      toast.ok(`已更新 ${n} 个角色${n < sel.size ? `（${sel.size - n} 个已有值被跳过）` : ''}`);
      setBulkOpen(false);
      setSel(new Set());
      setSelMode(false);
      setBPower(''); setBLevel(''); setBProf('');
      load();
    } catch (e) { toast.err(String(e)); }
    setBulkBusy(false);
  };

  // ★ v4.127.0：后端 character_stats 按游戏名排序，直接拼成一行时会变成
  //   「DNF 88 · Dark and Darker 1 · 凡人修仙 1 · ……」这种杂乱长串，折行后
  //   还会压到下方卡片上。改为按角色数降序，且默认收起，展开时用限高标签云。
  const statGroups = stats.filter(([, n]) => n > 0).sort((a, b) => b[1] - a[1]);

  return (
    <div className="hb">
      <div className="hb-bar">
        <div className="hb-sum">
          共 <b>{rows.length}</b> 个角色
          {statGroups.length > 0 && (
            <>
              <span className="hb-a">· 覆盖 {statGroups.length} 款游戏</span>
              <button
                type="button"
                className="hb-f hb-dist-toggle"
                onClick={() => setStatsOpen((v) => !v)}
                title="展开或收起各游戏的角色数量分布。默认收起，避免 28 款游戏的长串把工具栏挤到卡片上。"
              >
                {statsOpen ? '收起分布' : '各游戏分布'}
              </button>
            </>
          )}
        </div>
        <div className="hb-filters">
          <button className={scope === 'all' ? 'hb-f on' : 'hb-f'} onClick={() => setScope('all')}>全部</button>
          <button className={scope === 'account' ? 'hb-f on' : 'hb-f'} onClick={() => setScope('account')}>当前账号</button>
          <button className="hb-f" onClick={() => { setAdding(true); setAddedCount(0); setTimeout(() => nameRef.current?.focus(), 30); }}>+ 新增角色</button>
          {/* ★ v4.89.0：账号（分组）新建入口 —— 此前只能靠批量导入曲线建国 */}
          <button className="hb-f" onClick={() => void addAccount()} title="新建一个账号（分组），再往里录角色">+ 新增账号</button>
          <button className="hb-f primary" onClick={() => setImporting(true)}>批量导入</button>
          {/* ★ v4.73.3：手动排序开关。排序值落库，刷新后保持。
              ★ v4.74.8：拖拽迁到统一引擎（触屏也能拖），并加「恢复默认顺序」。 */}
          <button
            className={sortMode ? 'hb-f on' : 'hb-f'}
            onClick={() => setSortMode((v) => !v)}
            title="拖动角色卡片，或用 ↑ ↓ 调整顺序；顺序会保存下来，打卡矩阵也用同一套顺序"
          >
            {sortMode ? '✓ 排序中' : '排序'}
          </button>
          {sortMode && (
            <button
              className="hb-f"
              onClick={restoreDefault}
              title="把角色顺序恢复成默认（按入库先后）。只动顺序，不动任何数据。"
            >
              ↺ 恢复默认顺序
            </button>
          )}
          {/* ★ v4.75.0：账号（分组）顺序恢复默认 */}
          {sortMode && groups.length >= 2 && (
            <button
              className="hb-f"
              onClick={() => void restoreAccountOrder()}
              title="把账号分组顺序恢复成默认（按入库先后）。只动分组顺序，不动角色顺序与任何数据。"
            >
              ↺ 账号顺序
            </button>
          )}
        </div>
      </div>

      {statsOpen && statGroups.length > 0 && (
        <div className="hb-dist">
          {statGroups.map(([g, n]) => (
            <span className="hb-dist-i" key={g}><b>{g}</b> {n}</span>
          ))}
        </div>
      )}

      {sortMode && (
        <div className="hb-sort-note">
          排序模式：<b>拖动</b>角色卡片，或用 <b>↑ ↓</b> 上下移动（只能在同一账号内调整）。
          顺序立即保存，刷新页面、重启软件后都保持不变，打卡矩阵会用同一套顺序。
          <b>拖动账号名旁的 ⠿</b> 可调整账号（分组）本身的先后，矩阵与顶部切换器跟着变。
          不想排了就点右上角「排序」退出。
        </div>
      )}

      {err && <div className="tb-err">出错了：{err}</div>}

      {adding && (
        <div className="tb-panel">
          <div className="tb-row">
            <input
              ref={nameRef}
              className="tb-in"
              placeholder="角色名（填这个就行）"
              value={fName}
              onChange={(e) => setFName(e.target.value)}
              onKeyDown={(e) => { if (e.key === 'Enter') { e.preventDefault(); add(); } }}
            />
            <input className="tb-in" style={{ width: 90 }} placeholder="等级·选填" value={fLevel} onChange={(e) => setFLevel(e.target.value)} />
            <input className="tb-in" style={{ width: 120 }} placeholder={powerPlaceholder} value={fPower} onChange={(e) => setFPower(e.target.value)} />
            <input className="tb-in" style={{ width: 110 }} placeholder="职业·选填" value={fProf} onChange={(e) => setFProf(e.target.value)} />
            <button className="tb-btn primary" onClick={add}>保存</button>
            <button className="tb-btn" onClick={() => setAdding(false)}>关闭</button>
          </div>
          <div className="tb-row" style={{ marginTop: 6 }}>
            <label className="tb-hint" style={{ display: 'flex', alignItems: 'center', gap: 6, cursor: 'pointer' }}>
              <input type="checkbox" checked={contMode} onChange={(e) => setContMode(e.target.checked)} />
              连续录入（保存后不关闭，光标自动回到名字框）
            </label>
            {addedCount > 0 && <span className="tb-hint">本次已录入 {addedCount} 个</span>}
          </div>
          <div className="tb-hint">
            新增到当前账号（顶部选择器所选）。<b>回车即可保存</b>——
            边搬边填时只填角色名就行，战力 / 名望、等级以后再补也来得及。
          </div>
        </div>
      )}

      {selMode && (
        <div className="tb-panel">
          <div className="tb-row">
            <span className="tb-hint" style={{ fontWeight: 700, color: '#fff' }}>
              已选 {sel.size} 个角色
            </span>
            <button
              className="tb-btn"
              onClick={() => setSel(new Set(rows.map((r) => r.id)))}
            >
              全选当前 {rows.length} 个
            </button>
            <button className="tb-btn" onClick={() => setSel(new Set())}>清空选择</button>
            <button
              className="tb-btn primary"
              onClick={() => setBulkOpen(true)}
              disabled={sel.size === 0}
            >
              批量填战力 / 名望 · 等级 · 职业
            </button>
            <button className="tb-btn" onClick={() => { setSelMode(false); setSel(new Set()); }}>
              退出多选
            </button>
          </div>
        </div>
      )}

      {bulkOpen && (
        <div className="tb-panel">
          <div className="tb-hint" style={{ marginBottom: 8 }}>
            给选中的 <b style={{ color: '#fff' }}>{sel.size}</b> 个角色设同一个值。
            大部分角色的战力/名望差不多时（比如都在 8 万上下），一次填完能省上百次点击。
          </div>
          <div className="tb-row">
            <input className="tb-in" style={{ width: 130 }} placeholder={powerPlaceholder}
              value={bPower} onChange={(e) => setBPower(e.target.value)} inputMode="numeric" />
            <input className="tb-in" style={{ width: 100 }} placeholder="等级·选填"
              value={bLevel} onChange={(e) => setBLevel(e.target.value)} inputMode="numeric" />
            <input className="tb-in" style={{ width: 110 }} placeholder="职业·选填"
              value={bProf} onChange={(e) => setBProf(e.target.value)} />
            <button className="tb-btn primary" onClick={doBulk} disabled={bulkBusy}>
              {bulkBusy ? '写入中…' : '写入'}
            </button>
            <button className="tb-btn" onClick={() => setBulkOpen(false)}>取消</button>
          </div>
          <label className="tb-hint" style={{ display: 'flex', alignItems: 'center', gap: 6, marginTop: 7, cursor: 'pointer' }}>
            <input type="checkbox" checked={bOnlyEmpty} onChange={(e) => setBOnlyEmpty(e.target.checked)} />
            <b>只填空着的</b>（默认开启）—— 不覆盖你已经仔细填过的值
          </label>
        </div>
      )}

      {importing && (
        <div className="tb-panel">
          <div className="tb-hint" style={{ marginBottom: 8 }}>
            直接粘贴游戏里复制的名单，一行一个账号。格式：<br />
            <code className="tb-code">通行证 区服 角色1 / 角色2 / 角色3</code><br />
            支持空格、Tab、全角空格；角色之间可用 / | ，, 、 分隔。<br />
            <b>同一通行证跨区服会自动拆成多条账号</b>，重复导入不会产生重复数据。
          </div>
          <textarea
            className="tb-textarea"
            rows={6}
            placeholder={SAMPLE}
            value={impText}
            onChange={(e) => { setImpText(e.target.value); setImpPreview(null); setImpResult(null); }}
          />
          <div className="tb-row" style={{ marginTop: 8 }}>
            <button className="tb-btn primary" onClick={doPreview} disabled={impBusy || !impText.trim()}>
              预览解析
            </button>
            {impPreview && (
              <button className="tb-btn" onClick={doCommit} disabled={impBusy}>
                确认导入（{impPreview.account_count} 账号 / {impPreview.character_count} 角色）
              </button>
            )}
            <button className="tb-btn" onClick={closeImport}>关闭</button>
          </div>

          {impErr && <div className="tb-err">解析失败：{impErr}</div>}

          {impPreview && (
            <div className="imp-prev">
              <div className="imp-hd">
                解析结果：{impPreview.account_count} 个账号、{impPreview.character_count} 个角色
              </div>
              {impPreview.lines.map((l, i) => (
                <div key={i} className="imp-line">
                  <span className="imp-acc">{l.pass_id} · {l.server}</span>
                  <span className="imp-chars">{l.characters.join(' / ')}</span>
                  {l.all_servers.length > 1 && (
                    <span className="imp-cross">跨区服：{l.all_servers.join('、')}</span>
                  )}
                </div>
              ))}
              {impPreview.skipped.length > 0 && (
                <div className="imp-skip">
                  无法解析 {impPreview.skipped.length} 行：
                  {impPreview.skipped.slice(0, 3).join(' | ')}
                </div>
              )}
            </div>
          )}

          {impResult && (
            <div className="imp-done">
              导入完成：新增 {impResult.accounts_created} 个账号、
              {impResult.chars_created} 个角色
              {impResult.chars_existing > 0 && `，${impResult.chars_existing} 个已存在（跳过）`}
              {impResult.skipped.length > 0 && `，${impResult.skipped.length} 行无法解析`}
            </div>
          )}
        </div>
      )}

      {rows.length === 0 ? (
        <div className="tb-empty">
          <div className="tb-empty-icon">◈</div>
          <div className="tb-empty-title">还没有角色</div>
          <div className="tb-empty-desc">
            {gameName ? `「${gameName}」` : '这款游戏'}还没有录入角色。<br />
            点上方「<b>批量导入</b>」粘贴名单即可 —— 常见格式：
            「角色名 / 等级」每行一个，或「<b>账号 角色1/角色2</b>」一行多个。<br />
            也可以在「导入」区自己调整列，解析结果会先给你预览，确认后才写库。
          </div>
        </div>
      ) : (
        <div className="hb-grid">
          {groups.map((g, gi) => (
            <div
              key={g.account_id}
              className={
                'hb-card' +
                (acctSrt.dragIdx === gi ? ' srt-drag' : '') +
                (acctSrt.overIdx === gi && acctSrt.dragIdx !== gi
                  ? acctSrt.overSide === 'after' ? ' srt-over-after' : ' srt-over-before'
                  : '')
              }
              {...(sortMode ? acctSrt.attrs(gi) : {})}
            >
              <div className="hb-hd">
                {/* ★ v4.75.0：账号分组拖拽手柄（触屏入口） */}
                {sortMode && (
                  <span className="hb-grip srt-handle" title="拖动调整账号分组顺序">⠿</span>
                )}
                <span className="hb-g">{g.server ?? '—'}</span>
                <span className="hb-n">{g.label}</span>
                <span className="bd bd-gray">{g.items.length} 个</span>
                {/* ★ v4.89.0：账号分组改名 / 删除（排序态下让位给 ↑↓，不挤在一起） */}
                {!sortMode && (
                  <span className="hb-acct-ops">
                    <button
                      type="button"
                      className="ck-row-op-b"
                      onClick={() => void renameAccount(g.account_id, g.label)}
                      title="改正这个账号（分组）的名称"
                    >
                      改
                    </button>
                    <button
                      type="button"
                      className="ck-row-op-b"
                      onClick={() => void delAccount(g.account_id, g.label, g.items.length)}
                      title="删除这个账号及其名下全部角色（不可恢复）"
                    >
                      删
                    </button>
                  </span>
                )}
                {/* ★ v4.75.0：账号分组 ↑↓（与手柄同一落库通道） */}
                {sortMode && (
                  <span className="hb-acct-ops">
                    <button
                      type="button"
                      className="ck-row-op-b"
                      disabled={gi === 0 || acctBusyRef.current}
                      onClick={() => void reorderAccountGroups(gi, gi - 1, 'swap')}
                      title="把该账号分组上移一位"
                    >
                      ↑
                    </button>
                    <button
                      type="button"
                      className="ck-row-op-b"
                      disabled={gi === groups.length - 1 || acctBusyRef.current}
                      onClick={() => void reorderAccountGroups(gi, gi + 1, 'swap')}
                      title="把该账号分组下移一位"
                    >
                      ↓
                    </button>
                  </span>
                )}
              </div>
              {/* ★ v2.13.2：去掉内联 minWidth:108 与无效的 flexWrap，
                  宽度交由 .hb-metrics 的自适应网格控制，窄窗口不再溢出。
                  ★ v4.73.4：单卡抽成 CharCard(memo)，交互状态切换只重渲染被触及的那张。 */}
              <div className="hb-metrics">
                {g.items.map((c) => (
                  <CharCard
                    key={c.id}
                    c={c}
                    ci={charIdx.get(c.id) ?? -1}
                    groupLen={g.items.length}
                    selected={sel.has(c.id)}
                    sortMode={sortMode}
                    isDragging={charSrt.dragIdx === (charIdx.get(c.id) ?? -1)}
                    isOver={charSrt.overIdx === (charIdx.get(c.id) ?? -1) && charSrt.dragIdx !== (charIdx.get(c.id) ?? -1)}
                    showIcons={showIcons}
                    selMode={selMode}
                    orderBusy={orderBusy}
                    onToggleSel={onToggleSel}
                    onToggleMain={toggleMain}
                    onRename={renameCharacter}
                    onDelete={del}
                    onMove={moveWithinGroup}
                    onStart={onCardStart}
                  />
                ))}
              </div>
            </div>
          ))}
        </div>
      )}

      <div className="tb-hint" style={{ marginTop: 12 }}>
        ★ = 主角色，用于默认选中与成本分摊基准。等级 / 战力 / 职业为空是正常的，
        请按游戏内实际情况补录——补录后成本摊销与排程会更准。
      </div>
    </div>
  );
}
