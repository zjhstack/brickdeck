// 任务模板管理 —— 没有攻略的游戏，自己把做过的事记成模板
//
// ★ 为什么需要这个页面：
//   内置模板只覆盖了一部分游戏（源数据见 data/tasks/*.json），其余游戏**一条都没有** ——
//   不是导入失败，是官方没公布完整任务清单、数据没采集。
//   ★ 具体哪几款游戏、各多少条，本文件**不写死**（连注释里也不留旧数字）——
//     写死过一次，v3.3.0 拆分模板之后就全错了，见 scripts/redline_check.cjs 的同名守卫。
//     要数就现算：例见 ChecklistPanel 空状态。空状态只描述**当前这款游戏**。
//
//   对"很多游戏没有攻略、根本无从下手"，真正的解法不是我去编数据，
//   而是**让你自己把做过的事记成模板**：你在游戏里发现"这个日常值得刷"，
//   就在这里建一条，以后排班和打卡都会带上它。
//
// ★ 一个刻意的设计：新建模板的 confidence 固定为 'unconfirmed'，
//   且不预填任何收益数字。自建模板的价值来源是**你自己的历史观测**，
//   不是某个攻略给的数字。完成几次之后，系统会用你自己的滚动均值来填。
//
// ★ 另一个：只做"归档"，不做"删除"。
//   模板被 task_completions 外键引用，硬删会让历史完成记录失去归属，
//   滚动均值的样本跟着失效。归档后不在列表出现，但历史仍然完整。
//
// ⚠️ 本页只做台账，不读游戏进程、不读内存（红线 R1/R3）。

import { useCallback, useEffect, useMemo, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { Btn, Card, Empty, Modal, Note, SectionTitle, Stat, Tag } from '../../design/ui';
import { C, fmt } from '../../design/tokens';
import { toast } from '../../design/toast';
// ★ v4.74.8：全应用统一的拖拽排序引擎（鼠标 / 触屏 / 笔；禁滚动穿透；占位与吸附）
import { useSortable } from '../../design/useSortable';
// ★ v4.74.6：分栏与打卡页共用同一份配置 —— 打卡页新建的栏目在这里必须能选到，
//   否则"建了新栏目却没法把任务放进去"，等于功能只做了一半。
import {
  BUILTIN_CATEGORIES,
  catLabel,
  loadLabelOverrides,
  loadUserCats,
  UNCATEGORIZED,
} from './categoryConfig';

type Tpl = {
  id: number;
  game_id: number;
  task_code: string;
  name: string;
  cycle: string;
  reset_at: string | null;
  reset_confidence: string;
  duration_estimate_min: number | null;
  confidence: string;
  is_official_task: boolean;
  /** ★ v4.49.3 完成粒度：'character' 进打卡矩阵；'account' 进「账号级日常」区块 */
  completion_scope: string;
  origin: string;
  /** ★ v4.74.4：手动排序位（0 = 还没排过，排在最后） */
  sort_order: number;
  /** ★ v4.74.4：本周期每个角色需要做几次。null = 没设次数（按"打了没"记） */
  limit_max: number | null;
  /** 计数单位（"次" / "个" / "次全额奖励"…） */
  limit_unit: string | null;
  /** ★ v4.74.6：分栏。null/空 = 未分类 */
  category: string | null;
  /** ★ v4.94.0：运行策略档（null = 没设过，等价于 always） */
  run_mode: string | null;
  /** ★ v4.94.0：为什么这样设（备注，不参与计算） */
  run_reason: string | null;
};

/**
 * ★ v4.94.0 三档运行策略。
 *
 * 为什么是"档位"而不是一个"启用/停用"开关：
 *   开关只能表达"做/不做"，表达不了**条件**——
 *   "银两袋池打满后才不做"是有条件的，用开关就得靠人每天记着今天是第几次。
 */
const RUN_MODE: { key: string; label: string; hint: string }[] = [
  { key: 'always', label: '照常', hint: '池满不满都做（池满时它也不再产银两袋，界面会如实说）' },
  { key: 'quota_driven', label: '池满即停', hint: '银两袋池打满后自动跳过 —— 这才是"打满后其余副本不再产出"的机器表达' },
  { key: 'yieldless', label: '确认无产出', hint: '已确认不再产出银两袋：默认收起、不占搬砖清单，但仍可手动开启打卡' },
];

const CYCLE: Record<string, string> = {
  daily: '每日',
  weekly: '每周',
  monthly: '每月',
  seasonal: '赛季',
  once: '一次性',
  unlimited: '不限次',
};

const CYCLE_COLOR: Record<string, string> = {
  daily: C.cyan,
  weekly: C.purple,
  monthly: C.blue,
  seasonal: C.orange,
  once: C.dim,
  unlimited: C.green,
};

const CONF_LABEL: Record<string, string> = {
  confirmed: '已核实',
  estimate: '估算',
  unconfirmed: '未核实',
};

/**
 * ★ v4.49.3 完成粒度。
 *
 * 这是"这条任务该记在谁头上"的问题，不是"谁能做"的问题：
 *   character = 每个角色各完成一次（日常副本、周常 boss 这类）→ 进打卡矩阵
 *   account   = 每个账号完成一次（每日签到、领邮件、账号仓库这类）→ 进账号级区块
 *
 * ⚠️ 两个都不选是不可能的：打卡页靠这个值分流，值只要对不上其中一支，
 *   这条任务在两处**都不出现**，而且不报错。所以后端对它做白名单校验。
 */
const SCOPE: Record<string, string> = {
  character: '每个角色各完成一次',
  account: '每个账号完成一次',
};

const SCOPE_HINT: Record<string, string> = {
  character: '日常副本 / 周常 boss 这类按角色算的任务。会出现在打卡矩阵的列里。',
  account: '每日签到 / 领邮件 / 账号仓库整理这类，一个账号只需要做一次。会出现在打卡页的「账号级日常」区块，一个账号一行。',
};

export function TemplatePanel({ gameId }: { gameId: number }) {
  const [rows, setRows] = useState<Tpl[]>([]);
  const [loading, setLoading] = useState(true);
  const [showAdd, setShowAdd] = useState(false);
  const [editing, setEditing] = useState<Tpl | null>(null);
  const [filter, setFilter] = useState<'all' | 'user' | 'builtin'>('all');
  const [form, setForm] = useState({
    name: '',
    cycle: 'daily',
    reset_at: '',
    duration_estimate_min: '',
    is_official_task: false,
    completion_scope: 'character',
    // ★ v4.74.4：所需次数 / 单位。空串 = 不设次数（按"打了没"记）
    limit_max: '',
    limit_unit: '',
    // ★ v4.74.6：分栏。空串 = 未分类
    category: '',
  });
  /** ★ v4.74.4：拖拽排序态（v4.74.8 起拖拽本身走统一引擎 useSortable，这里只留落库忙态） */
  const [orderBusy, setOrderBusy] = useState(false);
  /**
   * ★ v4.74.6：分栏来自 localStorage，打卡页那边改了这里要跟着变。
   *   本页可能一直挂着（切页签不一定卸载），所以每次 `load()` 都 +1，
   *   用它把下面的候选项 memo 顶掉 —— 否则"打卡页建了栏目、这里选不到"。
   */
  const [catTick, setCatTick] = useState(0);

  const load = useCallback(async () => {
    setLoading(true);
    try {
      setRows(await invoke<Tpl[]>('list_templates', { gameId }));
    } catch (e) {
      toast.err(String(e));
    }
    setCatTick((v) => v + 1);
    setLoading(false);
  }, [gameId]);

  useEffect(() => { load(); }, [load]);

  /**
   * ★ v4.74.6：分栏下拉的候选项 = 内置栏 + 本游戏自建栏 + 未分类。
   * 打卡页新建的栏目存在 localStorage（按游戏分开），这里要读同一份 ——
   * 读不到就选不中，用户会以为"新建栏目"是假的。
   */
  const catOptions = useMemo(() => {
    const userCats = loadUserCats(gameId);
    const overrides = loadLabelOverrides(gameId);
    const list = [
      ...BUILTIN_CATEGORIES.map((k) => ({
        key: k,
        label: catLabel(k, { userCats, overrides }),
      })),
      ...userCats.map((c) => ({ key: c.key, label: c.label })),
      { key: UNCATEGORIZED, label: catLabel(UNCATEGORIZED, { userCats, overrides }) },
    ];
    return list;
  }, [gameId, catTick]);

  /** 列表里显示的分栏名（取不到就显示"未分类"） */
  const catName = useCallback(
    (raw: string | null | undefined) => {
      const userCats = loadUserCats(gameId);
      const overrides = loadLabelOverrides(gameId);
      if (!raw) return catLabel(UNCATEGORIZED, { userCats, overrides });
      return catLabel(raw, { userCats, overrides });
    },
    [gameId, catTick],
  );

  const shown = useMemo(() => {
    if (filter === 'all') return rows;
    return rows.filter((r) => r.origin === filter);
  }, [rows, filter]);

  const byCycle = useMemo(() => {
    const m = new Map<string, Tpl[]>();
    for (const r of shown) {
      if (!m.has(r.cycle)) m.set(r.cycle, []);
      m.get(r.cycle)!.push(r);
    }
    return [...m.entries()];
  }, [shown]);

  /**
   * ★ v4.74.4：排序只在「全部」筛选下开放。
   *   为什么：落库传的是**完整顺序**，筛选后的列表是不完整的 ——
   *   拿半份列表当全量提交，会把没显示出来的那些栏位的序号一起顶乱。
   */
  const canReorder = filter === 'all';

  const userN = rows.filter((r) => r.origin === 'user').length;
  const dailyN = rows.filter((r) => r.cycle === 'daily').length;
  // ★ v4.49.3：账号级模板数。这个数**以前根本没有出口** ——
  //   用户在打卡页看不到账号级任务，也无法从任何地方知道"我一条都没声明过"。
  const acctN = rows.filter((r) => r.completion_scope === 'account').length;

  // ══════════════════════════════════════════════════════════════════
  // ★ v4.74.4：栏位顺序（拖拽 / 上移下移）—— 与「角色名录」同一套交互与落库口径
  //
  // 为什么传**完整顺序**而不是传"谁移到谁前面"：全量是幂等的，
  // 连点 / 重试都得到同一个结果；增量则会把顺序越推越乱。
  // 落库后一定 `load()`：顺序只有从库里读回来才算真的持久化了，
  // 只看前端 state 的变化等于自己证明自己。
  //
  // ★ 只允许在**同一周期**内换位：
  //   打卡矩阵是按周期分页的（每日 / 每周 / 每月 / 赛季各一张表），
  //   把一条"每周"任务拖进"每日"分组不会让它在每日页出现（后端按 cycle 取列），
  //   只会让两边列表都对不上 —— 那是数据错误，不是排序。
  // ══════════════════════════════════════════════════════════════════
  const persistOrder = async (next: Tpl[]) => {
    if (orderBusy) return;
    setOrderBusy(true);
    try {
      await invoke('reorder_templates', { ids: next.map((r) => r.id) });
      await load();
      toast.ok('顺序已保存', 1400);
    } catch (e) {
      toast.err(String(e));
    } finally {
      setOrderBusy(false);
    }
  };

  /** 组内上移/下移：只允许在**同一周期**内换位 */
  const move = (t: Tpl, dir: -1 | 1) => {
    const grp = rows.filter((r) => r.cycle === t.cycle);
    const i = grp.findIndex((r) => r.id === t.id);
    const j = i + dir;
    if (i < 0 || j < 0 || j >= grp.length) return; // 已到本组边缘
    const next = [...rows];
    const gi = next.findIndex((r) => r.id === grp[i].id);
    const gj = next.findIndex((r) => r.id === grp[j].id);
    const tmp = next[gi];
    next[gi] = next[gj];
    next[gj] = tmp;
    void persistOrder(next);
  };

  /**
   * 拖拽落点（★ v4.74.8 迁到统一引擎 useSortable）。
   * items 用**全量 rows**（跨周期分组渲染，但排序判定是"同周期内"）——
   * 每个周期分组是独立的一张表，items 下标即 rows 下标，跨周期由 canMove 拒绝。
   */
  const tplSrt = useSortable({
    items: rows,
    enabled: canReorder && rows.length >= 2,
    canMove: (a, b) => rows[a].cycle === rows[b].cycle,
    onMove: (a, b) => {
      if (a === b) return;
      if (rows[a].cycle !== rows[b].cycle) {
        toast.warn('只能在同一周期（如都在「每日」）内拖动排序 —— 跨周期拖动不会让任务换个周期');
        return;
      }
      const next = [...rows];
      const [moved] = next.splice(a, 1);
      next.splice(b, 0, moved);
      void persistOrder(next);
    },
  });
  /** 模板 id → rows 下标（分组渲染时要拿全局下标给 attrs/类名用） */
  const tplIdx = useMemo(() => {
    const m = new Map<number, number>();
    rows.forEach((r, i) => m.set(r.id, i));
    return m;
  }, [rows]);

  /** ★ v4.74.8：一键恢复默认顺序（同周期内按 id 升序 = 没手动排过时的顺序） */
  const restoreDefault = (cyc: string) => {
    const grp = rows.filter((r) => r.cycle === cyc).sort((a, b) => a.id - b.id);
    if (grp.length < 2) { toast.info('这一组还不到两条，没有可恢复的顺序'); return; }
    const rest = rows.filter((r) => r.cycle !== cyc);
    void persistOrder([...rest, ...grp]);
  };

  const openAdd = () => {
    setEditing(null);
    setForm({
      name: '',
      cycle: 'daily',
      reset_at: '',
      duration_estimate_min: '',
      is_official_task: false,
      completion_scope: 'character',
      limit_max: '',
      limit_unit: '',
      category: '',
    });
    setShowAdd(true);
  };

  const openEdit = (t: Tpl) => {
    setEditing(t);
    setForm({
      name: t.name,
      cycle: t.cycle,
      reset_at: t.reset_at ?? '',
      duration_estimate_min: t.duration_estimate_min === null ? '' : String(t.duration_estimate_min),
      is_official_task: t.is_official_task,
      // ★ 必须带上库里的值，不能固定写 'character' —— 那样一编辑就把
      //   账号级任务悄悄改成角色级，它在打卡页会当场从「账号级日常」跳到矩阵列里。
      completion_scope: t.completion_scope,
      // ★ 同理：次数与单位也要用库里的现值预填 —— 否则"只改个名字"会把
      //   官方给的次数约束悄悄抹成"没设次数"。
      limit_max: t.limit_max === null ? '' : String(t.limit_max),
      limit_unit: t.limit_unit ?? '',
      // ★ v4.74.6：分类同样要带原值，避免只改名字却把模板移到"未分类"。
      category: t.category ?? '',
    });
    setShowAdd(true);
  };

  const save = async () => {
    if (!form.name.trim()) { toast.warn('任务名不能为空'); return; }
    const d = form.duration_estimate_min.trim() ? Number(form.duration_estimate_min) : null;
    if (d !== null && (!Number.isFinite(d) || d <= 0)) { toast.warn('耗时要是不填或正数'); return; }
    // ★ v4.74.4：所需次数。空 = 不设次数；填了必须是正整数
    const lm = form.limit_max.trim() ? Number(form.limit_max) : null;
    if (lm !== null && (!Number.isFinite(lm) || !Number.isInteger(lm) || lm <= 0)) {
      toast.warn('所需次数要是留空或正整数（填 3 = 本周期每角色做 3 次）');
      return;
    }
    try {
      await invoke('save_template', {
        req: {
          id: editing?.id ?? null,
          game_id: gameId,
          name: form.name.trim(),
          cycle: form.cycle,
          reset_at: form.reset_at.trim() || null,
          duration_estimate_min: d,
          is_official_task: form.is_official_task,
          completion_scope: form.completion_scope,
          limit_max: lm,
          limit_unit: form.limit_unit.trim() || null,
          // ★ v4.74.6：空串传 null，让后端落未分类（NULL）。
          category: form.category.trim() || null,
          note: null,
        },
      });
      toast.ok(editing ? '已更新' : `已建成「${form.name.trim()}」`);
      setShowAdd(false);
      setEditing(null);
      load();
    } catch (e) { toast.err(String(e)); }
  };

  const archive = async (t: Tpl) => {
    try {
      await invoke('archive_template', { id: t.id });
      toast.ok(`已归档「${t.name}」—— 历史完成记录保留`);
      load();
    } catch (e) { toast.err(String(e)); }
  };

  /**
   * ★ v4.94.0：改一条副本的长期运行策略。
   *
   * 🔴 与「归档」是两件事，别混用：
   *   归档 = 这个副本本赛季**不存在了**（S4 噩梦难度就是这么处理的）；
   *   yieldless = 副本还在、你可能还为装备去打，只是**确认不再产银两袋**。
   *   用归档表达"不产钱"，会让"归档"这个词失去意义，历史口径也说不清。
   */
  const setRunMode = async (t: Tpl, mode: string) => {
    const def = RUN_MODE.find((m) => m.key === mode);
    try {
      await invoke('set_task_run_policy', {
        req: { template_id: t.id, mode, priority: null, reason: null },
      });
      toast.ok(`「${t.name}」策略已改为「${def?.label ?? mode}」`);
      load();
    } catch (e) { toast.err(String(e)); }
  };

  const hardDelete = async (t: Tpl) => {
    if (!window.confirm(
      `彻底删除「${t.name}」？\n\n归档只是藏起来、历史记录仍指得回；彻底删除会移除模板本身，历史完成记录保留但不再归属到它。此操作不可恢复。`,
    )) return;
    try {
      await invoke('delete_template', { id: t.id });
      toast.ok(`已彻底删除「${t.name}」`);
      load();
    } catch (e) { toast.err(String(e)); }
  };

  if (loading) {
    return (
      <div className="tb-wrap">
        <SectionTitle>任务模板</SectionTitle>
        <div className="tb-loading" role="status">加载中…</div>
      </div>
    );
  }

  return (
    <div className="tb-wrap">
      <SectionTitle
        sub="没有攻略的游戏，自己把做过的事记成模板"
        right={
          <>
            <Btn onClick={load}>刷新</Btn>
            <Btn kind="primary" onClick={openAdd}>＋ 建模板</Btn>
          </>
        }
      >
        任务模板
      </SectionTitle>

      <div className="tr-stats">
        <Stat label="总模板" value={fmt(rows.length)} />
        <Stat label="日常" value={fmt(dailyN)} color={C.cyan} />
        <Stat label="自建" value={fmt(userN)} color={C.green} />
        <Stat label="内置" value={fmt(rows.length - userN)} color={C.dim} />
        <Stat label="账号级" value={fmt(acctN)} color={acctN > 0 ? C.orange : C.dim} />
      </div>

      <Note>
        <b>新建模板不预填收益数字</b> —— 自建模板的价值来自你自己的历史观测，
        不是攻略给的数字。完成几次之后，系统会自动用<b>你自己的滚动均值</b>来填，
        那才是准的。
      </Note>

      {/* ★ v4.74.4：把"能改什么 / 改完存哪"一次说清 —— 这四条正是本页新增的能力 */}
      <Note>
        <b>名字、次数、分栏、顺序都能改，改完立刻落本地库</b> ——
        ① 点「编辑」可改<b>栏位名称</b>、<b>所需次数</b>与<b>分栏</b>（内置模板也能改，改过之后不会被下次启动覆盖）；
        ② 用 <b>↑ ↓</b> 或直接<b>拖动</b>整行调顺序，只能在<b>同一周期</b>内换（每日只能跟每日换）；
        ③ <b>分栏</b>决定它落在打卡矩阵的哪一栏 —— 想开一栏自己的，去打卡页点
        <b>「＋ 新建栏目」</b>，回来这里就能选到；
        ④ 顺序与次数都存在本机数据库里，<b>刷新 / 重启软件都保持不变</b>；
        ⑤ 新版本、新赛季换了任务清单，直接在本页改或新建即可，不用改代码。
        {!canReorder && ' ⚠️ 当前是筛选视图，排序已锁定 —— 切回「全部」才能拖动。'}
      </Note>

      {acctN === 0 && (
        /* ★ v4.49.3：说清楚"账号级"是个什么东西、以及不声明它会怎样。
           以前这一栏不存在，用户在打卡页看不到「账号级日常」区块，
           只会以为"那功能没做"，不会想到"是我没声明过"。 */
        <Note>
          这款游戏<b>还没有账号级任务</b>。每日签到 / 领邮件这类"一个账号只做一次"的事，
          建模板时把<b>完成粒度</b>选成「每个账号完成一次」，它才会出现在打卡页的
          「账号级日常」区块里；不选就默认按<b>角色</b>算，进的是打卡矩阵。
        </Note>
      )}

      <div className="cd-filter">
        {(['all', 'user', 'builtin'] as const).map((f) => (
          <Btn key={f} kind={filter === f ? 'primary' : 'plain'} onClick={() => setFilter(f)}>
            {f === 'all' ? '全部' : f === 'user' ? '自建' : '内置'}
          </Btn>
        ))}
      </div>

      {shown.length === 0 ? (
        <Empty
          icon="📋"
          title={rows.length === 0 ? '这款游戏还没有任何任务模板' : '该筛选下没有模板'}
          desc={
            rows.length === 0
              // ★ 不再列举"哪几款游戏是 0 条"：那份名单是数据，会随采集进度变。
              //   本页只知道当前这款游戏，就只说当前这款游戏。
              ? '这款游戏目前没有任何内置模板 —— 官方没公布完整任务清单，按项目规则不预置内容（宁可空白，也不编数据）。你在游戏里发现哪个日常值得刷，就在这里建一条，排班和打卡会带上它。'
              : '换一个筛选条件。'
          }
          action={<Btn kind="primary" onClick={openAdd}>＋ 建模板</Btn>}
        />
      ) : (
        byCycle.map(([cyc, list]) => (
          <Card key={cyc}>
            <div className="tp-h">
              <Tag color={CYCLE_COLOR[cyc] || C.dim}>{CYCLE[cyc] || cyc}</Tag>
              <span className="tp-h-n">{list.length} 条</span>
              {/* ★ v4.74.8：本组恢复默认顺序 */}
              <button
                type="button"
                className="cd-op"
                onClick={() => restoreDefault(cyc)}
                title="把这一组的顺序恢复成默认（按入库先后）。只动顺序，不动任务内容。"
              >
                ↺ 顺序
              </button>
            </div>
            <div className="tp-list">
              {list.map((t, idx) => {
                const gi = tplIdx.get(t.id) ?? -1;
                return (
                <div
                  key={t.id}
                  className={
                    'tp-i' +
                    (tplSrt.dragIdx === gi ? ' dragging' : '') +
                    (tplSrt.overIdx === gi && tplSrt.dragIdx !== gi ? ' over' : '')
                  }
                  {...tplSrt.attrs(gi)}
                >
                  <div className="tp-l">
                    <span className="tp-n">{t.name}</span>
                    {t.limit_max !== null && (
                      <Tag color={C.orange} title={`本周期每个角色需要做 ${t.limit_max}${t.limit_unit ?? '次'}（你自己设定的，可随时改）`}>
                        每{t.limit_unit ?? '次'}期 {t.limit_max}
                      </Tag>
                    )}
                    {t.origin === 'user' && <Tag color={C.green}>自建</Tag>}
                    {t.is_official_task && <Tag color={C.blue}>官方</Tag>}
                    {t.completion_scope === 'account' && <Tag color={C.orange}>账号级</Tag>}
                    {/* ★ v4.74.6：分栏必须看得见 —— 否则"这条任务会落在哪一栏"
                        只能靠去打卡页数一遍，改都没法改。 */}
                    <Tag color={C.purple} title="这一条在打卡矩阵里属于哪一栏（可在编辑里改）">
                      {catName(t.category)}
                    </Tag>
                    <Tag color={t.confidence === 'confirmed' ? C.green : C.dim}>
                      {CONF_LABEL[t.confidence] || t.confidence}
                    </Tag>
                  </div>
                  <div className="tp-m">
                    {t.duration_estimate_min !== null && (
                      <span>约 {t.duration_estimate_min} 分</span>
                    )}
                    {t.reset_at ? (
                      <span style={{ color: t.reset_confidence === 'confirmed' ? C.green : C.orange }}>
                        重置 {t.reset_at}
                        {t.reset_confidence !== 'confirmed' && '（待核实）'}
                      </span>
                    ) : (
                      <span className="tp-dim">未设重置</span>
                    )}
                    <span className="tp-dim">{t.limit_max === null ? '未设次数' : `${t.limit_max}${t.limit_unit ?? '次'}/周期`}</span>
                    <span className="tp-dim tp-code">{t.task_code}</span>
                  </div>
                  <div className="tp-ops">
                    <button
                      className="cd-op"
                      disabled={!canReorder || idx === 0}
                      onClick={() => move(t, -1)}
                      title={canReorder ? '上移（在同一周期内）' : '切到「全部」才能排序'}
                    >
                      ↑
                    </button>
                    <button
                      className="cd-op"
                      disabled={!canReorder || idx === list.length - 1}
                      onClick={() => move(t, 1)}
                      title={canReorder ? '下移（在同一周期内）' : '切到「全部」才能排序'}
                    >
                      ↓
                    </button>
                    {/*
                      ★ v4.94.0：策略档位切换（长期设置，跨周有效）。
                      放在「编辑/归档/删除」之前：改策略是高频且可逆的，
                      归档/删除是低频且重的，重操作放最后不容易误点。
                    */}
                    <span className="tp-runmode">
                      {RUN_MODE.map((m) => (
                        <button
                          key={m.key}
                          className={
                            (t.run_mode ?? 'always') === m.key ? 'cd-op tp-rm on' : 'cd-op tp-rm'
                          }
                          title={m.hint}
                          onClick={() => setRunMode(t, m.key)}
                        >
                          {m.label}
                        </button>
                      ))}
                    </span>
                    <button className="cd-op" onClick={() => openEdit(t)}>编辑</button>
                    <button className="cd-op danger" onClick={() => archive(t)} title="归档后不在列表出现，历史记录保留">归档</button>
                    <button className="cd-op danger" onClick={() => hardDelete(t)} title="彻底移除模板（历史完成记录保留但不再归属它），不可恢复">删除</button>
                  </div>
                </div>
                );
              })}
            </div>
          </Card>
        ))
      )}

      <Note kind="warn">
        <b>只归档，不删除。</b> 模板被历史完成记录引用着，硬删会让那些记录失去归属，
        滚动均值的样本跟着失效。归档后它不在列表出现，但你已经完成过的记录全部保留。
      </Note>

      {showAdd && (
        <Modal
          title={editing ? '编辑任务模板' : '新建任务模板'}
          onClose={() => { setShowAdd(false); setEditing(null); }}
          width={460}
          footer={
            <>
              <Btn onClick={() => { setShowAdd(false); setEditing(null); }}>取消</Btn>
              <Btn kind="primary" onClick={save}>保存</Btn>
            </>
          }
        >
          <div className="qa">
            <label className="qa-row">
              <span className="qa-l">任务名</span>
              <input
                className="tb-in"
                placeholder="如：每日委托 / 周常副本 / 生活采集"
                value={form.name}
                onChange={(e) => setForm({ ...form, name: e.target.value })}
                autoFocus
              />
            </label>

            <label className="qa-row">
              <span className="qa-l">周期</span>
              <select
                className="tb-in"
                value={form.cycle}
                onChange={(e) => setForm({ ...form, cycle: e.target.value })}
              >
                {Object.entries(CYCLE).map(([k, v]) => (
                  <option key={k} value={k}>{v}</option>
                ))}
              </select>
            </label>

            <label className="qa-row">
              <span className="qa-l">完成粒度</span>
              <select
                className="tb-in"
                value={form.completion_scope}
                onChange={(e) => setForm({ ...form, completion_scope: e.target.value })}
                title="这条任务该记在谁头上：每个角色各一次，还是每个账号只一次"
              >
                {Object.entries(SCOPE).map(([k, v]) => (
                  <option key={k} value={k}>{v}</option>
                ))}
              </select>
            </label>

            {/* ★ v4.74.6：分栏。决定这条任务在打卡矩阵里落在哪一栏。 */}
            <label className="qa-row">
              <span className="qa-l">分栏</span>
              <select
                className="tb-in"
                value={form.category}
                onChange={(e) => setForm({ ...form, category: e.target.value })}
                title="这一条任务在打卡矩阵里属于哪一栏"
              >
                <option value="">未分类</option>
                {catOptions.map((o) => (
                  <option key={o.key} value={o.key}>{o.label}</option>
                ))}
              </select>
            </label>

            <div className="qa-foot">
              {SCOPE_HINT[form.completion_scope] ?? ''}
              <br />
              这个值决定它出现在打卡页的<b>哪一块</b> —— 选错了不会报错，
              它只是换个地方出现（角色级进矩阵，账号级进「账号级日常」）。
              <br />
              <b>分栏</b>决定它在矩阵里落在哪一栏；想开一栏自己的，去打卡页点
              <b>「＋ 新建栏目」</b>，回来这里就能选到。
            </div>

            <div className="qa-grid">
              <label className="qa-row">
                <span className="qa-l">所需次数</span>
                <input
                  className="tb-in"
                  placeholder="留空 = 只记做了没"
                  value={form.limit_max}
                  onChange={(e) => setForm({ ...form, limit_max: e.target.value })}
                  inputMode="numeric"
                  title={'本周期每个角色要做几次。填 3 = 每周期每角色 3 次，打卡时会计成 1/3、2/3、3/3；留空则按「做了没」记一格'}
                />
              </label>
              <label className="qa-row">
                <span className="qa-l">次数单位</span>
                <input
                  className="tb-in"
                  placeholder="默认「次」"
                  value={form.limit_unit}
                  onChange={(e) => setForm({ ...form, limit_unit: e.target.value })}
                  title="如「次」/「个」/「次全额奖励」。留空默认按「次」"
                />
              </label>
            </div>

            <div className="qa-foot">
              <b>所需次数</b>决定这一栏在打卡矩阵里是「打了没」还是「N 次」：
              填了 3，列头会显示每角色 3 次、点格子会问「本次做了几回」，进度显示 2/3。
              ⚠️ 改写次数会<b>覆盖该任务原有的官方次数约束</b>（官方只给了次数的那部分），
              名字与周期不受影响。留空即恢复成「打了没」。
            </div>

            <div className="qa-grid">
              <label className="qa-row">
                <span className="qa-l">重置时间</span>
                <input
                  className="tb-in"
                  placeholder="如 06:00"
                  value={form.reset_at}
                  onChange={(e) => setForm({ ...form, reset_at: e.target.value })}
                  title="不确定就留空。填了但没核实会被标记为待核实"
                />
              </label>
              <label className="qa-row">
                <span className="qa-l">耗时(分)</span>
                <input
                  className="tb-in"
                  placeholder="可留空"
                  value={form.duration_estimate_min}
                  onChange={(e) => setForm({ ...form, duration_estimate_min: e.target.value })}
                  inputMode="numeric"
                />
              </label>
            </div>

            <label className="qa-row">
              <span className="qa-l">官方任务</span>
              <input
                type="checkbox"
                checked={form.is_official_task}
                onChange={(e) => setForm({ ...form, is_official_task: e.target.checked })}
                style={{ width: 16, height: 16 }}
              />
            </label>

            <div className="qa-foot">
              周期必须从下拉里选 —— 拼错（比如写成 <code>day</code> 或 <code>Daily</code>）
              会让这个任务<b>永远排不进来</b>，而且不报错，是最难排查的一类问题。
            </div>
          </div>
        </Modal>
      )}
    </div>
  );
}
