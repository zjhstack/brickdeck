// 今日打卡 —— 106 个角色 × 今日任务，谁没刷一眼看见
//
// ★ 为什么需要这个页面：
//   「日程排班」给你一张**该做什么**的清单，但不告诉你**做完了没有**。
//   106 个角色靠记忆是靠不住的，靠翻排班表要一个个对。
//   这里把「角色 × 任务」摊成矩阵，没做的格子一眼就看见。
//
// ★ 点格子直接切换完成状态，不弹窗。
//   打卡是高频重复动作，每格都要点"确定"的话 106×10 次能点死人。
//   误点一下再点回来即可 —— 撤销成本远低于确认成本。
//
// ★ 默认按账号分组折叠：106 个角色平铺一列太长，
//   分组后先看清"哪个号没刷完"，再展开具体到角色。
//   账号少的游戏（比如 2 个）可以切回平铺。
//
// ⚠️ 本页只做台账，不读游戏进程、不读内存（红线 R1/R3）。

import { memo, useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { Bar, Btn, Card, Empty, Modal, Note, SectionTitle, Stat, Tag } from '../../design/ui';
import { C, fmt } from '../../design/tokens';
import { toast } from '../../design/toast';
import { Icon } from '../../design/Icon';
import { useLatestAsync } from '../../design/useLatestAsync';
// ★ v4.74.8：全应用统一的拖拽排序引擎（鼠标 / 触屏 / 笔；禁滚动穿透；占位与吸附）
import { useSortable } from '../../design/useSortable';
// ★ v4.55.0：跳转时要顺手带一份"去补哪一款汇率"的上下文，
//   否则汇率台账只能按游戏基准通货预填 —— 常常是个错币种，还一声不吭。
import { setJumpRateContext } from '../../design/jumpContext';
import { ImportDropzone, type ImportTarget } from './ImportDropzone';
// ★ v4.73.0：次数型任务（周限 >1 次，如烽行险道每周 10 次）的完成弹窗。
//   点格子直接记 1 次的那条快路留给「打了没」型任务；
//   次数型必须问一句「本次打了几回」—— 否则唯一索引一周期只记一行，
//   用户打 3 次软件只认 1 次（矩阵显示 1/10），那就是界面在说谎。
import { CompletionDialog } from './CompletionDialog';
// ★ v4.52.0：批量记账结果的类型与文案搬到这里，与「引导卡」入口共用一份。
//   抽取前它们是本文件的局部私有定义，第二个入口只能再抄一遍 —— 两处口径必然漂移。
//   （`lineText` 只被 batchToast 用，所以本文件不再直接引用它。）
import {
  batchToast,
  dayRevenueText,
  rateMissingText,
  type BatchResult,
  type EarningLine,
  type Target,
} from './batchResult';
// ★ v4.74.6：分类栏配置抽到独立模块，ChecklistPanel 与 TemplatePanel 共用。
import {
  catLabel,
  catOf,
  catTone,
  loadCatOrder,
  loadCollapsed,
  loadHiddenCats,
  loadLabelOverrides,
  loadUserCats,
  makeUserCatKey,
  resetCatOrder,
  saveCatOrder,
  saveCollapsed,
  saveHiddenCats,
  saveLabelOverrides,
  saveUserCats,
  UNCATEGORIZED,
  type UserCategory,
} from './categoryConfig';

const CYCLE_TABS: { key: 'daily'|'weekly'|'monthly'|'seasonal'; label: string }[] = [
  { key: 'daily', label: '每日' },
  { key: 'weekly', label: '每周' },
  { key: 'monthly', label: '每月' },
  { key: 'seasonal', label: '赛季' },
];

/**
 * ★ v4.0.0 分栏表。
 *
 * 为什么要有它：用户 2026-09-23 的原话是
 *   「所有副本按类别清晰分栏；普通副本单独分类，与困难副本**严格分开不可混合**；
 *     5人困难本逐一列出具体是哪5个；动态困难副本**单独分类**，不得与其他副本混在一起」。
 * 根因不是"少了一个筛选器"，而是**列本身就不是一个可独立完成的动作** ——
 * 「每周五人困难本」一列塞了 5 个副本，打一个就整列打勾。
 * 所以先拆数据（0028 迁移），再在这里按 category 分带显示。
 *
 * ⚠️ 顺序即显示顺序：副本四栏排在最前面 —— 用户抱怨的就是副本，
 *    不要让他为了看到副本先横向滚过 11 列日常。
 * ★ v4.74.6：分类配置（顺序/显示名/用户自建/隐藏）集中到 categoryConfig.ts，
 *    ChecklistPanel 与 TemplatePanel 共用，避免白名单多处漂移。
 */

/** 周限配额池状态（与后端 core::checklist::QuotaStatus 对齐） */
type QuotaMember = {
  template_id: number;
  task_code: string;
  name: string;
  units_per_run: number;
  hits: number;
  consumed: number;
};

type QuotaStatus = {
  code: string;
  name: string;
  unit: string;
  weekly_cap: number;
  /** 单角色口径：本周消耗最多的那个角色 */
  used: number;
  used_total: number;
  characters_hit: number;
  exhausted: boolean;
  source_url: string | null;
  verified_at: string | null;
  confidence: string;
  note: string | null;
  members: QuotaMember[];
};

/**
 * ★ v4.73.0：一个格子的状态（与后端 core::checklist::CheckCell 同构）。
 *
 * 为什么从 `boolean` 换成结构体：唯一索引决定「一个角色一个周期只能记一条」，
 * 而烽行险道每周 10 次、用户实际打 3 次。只有 done 这一个 bit 时，
 * 矩阵对「周限 N 次」任务只能显示 1/N —— 打了 3 次也显示「已领 1/10」。
 * runs 让界面能说真话「3/10」。
 */
type CheckCell = {
  template_id: number;
  done: boolean;
  /** 本周期该角色这条任务记了几次（旧记录没有该字段时按 1 算） */
  runs: number;
  /**
   * ★ v4.94.0：本周期这条为什么被跳过（null = 不跳过）。
   *   `pool_exhausted` = 银两袋池已打满，继续打也不再产出；
   *   `no_yield` = 已确认不再产出银两袋（模板策略 yieldless）。
   *   🔴 这是**派生状态**（后端每周期现算），不落完成记录——
   *      否则会被池的已用量 SUM(units × runs) 当成"真打过一次"。
   */
  skip_reason: string | null;
  /** ★ v4.94.0：用户是否手动开启过（"本周仍要打"）。手动 > 自动跳过。 */
  manual: boolean;
};

type Row = {
  character_id: number;
  character_name: string;
  account_id: number;
  account_label: string;
  cells: CheckCell[];
  done_count: number;
  /** ★ v4.94.0：本行可见列里「已跳过」的格数（从完成率分母里扣掉） */
  skip_count?: number;
};

/**
 * 账号级任务（与后端 core::checklist::AccountLevelTask 对齐）。
 *
 * ★ v4.49.3：这里以前只有 `{ template_id, name, done }` —— **没有账号字段**。
 *   而账号级任务的完成是记在账号头上的（task_completions.account_id NOT NULL），
 *   缺了账号，前端就算想打卡也不知道该记给谁，也没法把"账号A做了"和
 *   "账号B没做"分开念。现在按账号展开：一行 = 一个账号 × 一条账号级任务。
 */
type AccountLevelItem = {
  template_id: number;
  name: string;
  account_id: number;
  account_label: string;
  done: boolean;
};

type Checklist = {
  headlines: string[];
  template_ids: number[];
  /**
   * ★ v4.0.0：与 headlines **等长**的分栏键。
   * 刻意用平行数组而不是把 headlines 改成对象数组 ——
   * headlines 在本文件被当 string[] 用了十几处，改类型会牵动一片。
   */
  headline_categories: (string | null)[];
  /**
   * ★ v4.71.0：与 headlines **等长**的「本任务本周期角色级次数上限」视图。
   * 取后端 build_checklist 从 limits_json 解析出的 scope='character' & period==当前周期 那一条。
   * None（数组里的 null）= 该任务本周期无角色级次数上限（纯"打了没"记录）。
   * 前端据此在列头显示「周限 N 次」、单元格显示「已领 (1/N)」，
   * 把"百花劫煞每周仅首通有奖励"这类官方约束如实呈现。
   */
  headline_limits: (TaskLimitView | null)[];
  /**
   * ★ v4.94.0：与 headlines **等长**的运行策略档。
   *   always = 池满也做；quota_driven = 只有池没满才做；yieldless = 确认不产银两袋。
   *   null = 老数据没设过（等价于 always，行为零变化）。
   */
  headline_run_modes?: (string | null)[];
  rows: Row[];
  /** ★ v4.49.3：按账号展开的账号级任务（一行一个账号） */
  account_level: AccountLevelItem[];
  cycle_key: string;
  /** ★ v4.94.0：本周策略执行小结（与格子同源计算，不另算一套） */
  policy?: PolicySummary;
};

/**
 * ★ v4.94.0：本周策略执行小结（与后端 core::run_policy::PolicySummary 同构）。
 *
 * 🔴 界面纪律：`quota_unavailable` 为 true 时，两个 skipped 数**不可信**，
 *    必须显示"取不到"——把"池状态读失败"画成"跳过 0 条"等于告诉用户"你都得打"，
 *    而真实情况可能是他其实已经打满了。
 */
type PolicySummary = {
  exhausted_pools: string[];
  skipped_pool: number;
  skipped_yieldless: number;
  manual_count: number;
  manual_items: string[];
  quota_unavailable: boolean;
};

/**
 * ★ v4.71.0：单个任务模板的「本周期角色级次数上限」视图（与后端 TaskLimitView 同构）。
 * 字段名照抄后端，前端不许按另一套口径念。
 */
type TaskLimitView = {
  scope: string;
  period: string;
  /** 本周期最多可领取次数；null = 官方未公布上限 */
  max: number | null;
  /** 计数单位（"次" / "个" / "活跃度点"…），用于列头文案 */
  unit: string | null;
  confidence: string;
  note: string | null;
};

// ★ v4.52.0：`Target` 已搬到 ./batchResult（与「引导卡」入口共用），本地副本已删除。

/** 收益明细样本（earning_evidence 返回），用于「这条数是哪次记账来的」溯源 */
type EarningEvidence = {
  completion_id: number;
  account_label: string;
  character_name: string | null;
  occurred_on: string;
  qty: number;
  unit: string | null;
  confidence: string;
  as_of_ms: number | null;
  source_type: string;
};

/**
 * ★ v4.49.0：溯源回放的整体结果。
 * `rows` 只是**回放出来的**样本；扫了多少、有没有坏数据、是否被截断，
 * 都要一并告诉用户 —— 只给 rows 会让人以为"就这几次记账"。
 */
/** ★ 字段名照抄后端 `EvidenceResult` 的文档，前端不许按另一套口径念。
 *  - `matched`  = 该物品在区间内的明细样本**真实总数**（不受 limit 裁剪）
 *  - `returned` = 实际返回的条数 = min(matched, limit)
 *  - `truncated`= matched > limit
 *  - `scan_capped` = 扫描触及硬上限 → matched 只是**下限**，不许当结论念
 */
type EvidenceResult = {
  rows: EarningEvidence[];
  scanned: number;
  matched: number;
  unreadable: number;
  returned: number;
  truncated: boolean;
  scan_capped: boolean;
  limit: number;
};

/** 某一 (游戏, 币种) 的折算合计。★ 不同币种绝不合并成一条总额 */
type CurrencyTotal = {
  game_id: number;
  currency_code: string;
  currency_name: string | null;
  qty: number;
  gross_cents: number;
  fee_cents: number;
  net_cents: number;
  fee_permille: number;
  rate_observed_at: number;
};

/** 有通货编号但台账里没汇率 → 折不了钱，要先去录一笔 */
type RateMissing = {
  game_id: number;
  currency_code: string;
  currency_name: string | null;
  qty: number;
};

/** 没有通货编号的产出（积分/宝图/材料）→ 只能显示数量 */
/**
 * ★ v4.26.0 A2：没有通货编号的产出。
 *   有物价就带 `priced_cents`（折出的到手金额，分）；
 *   折不出就带 `reason` 说明**为什么**（绝不留空着让人猜，也绝不填 0）。
 */
type Unpriced = {
  item_code: string;
  unit: string | null;
  qty: number;
  canonical_code: string | null;
  unit_price: number | null;
  priced_cents: number | null;
  price_observed_at: number | null;
  reason: string | null;
  warn: string | null;
};

type EarningsSummary = {
  cycle: string;
  cycle_key: string;
  lines: EarningLine[];
  records: number;
  with_values: number;
  blank: number;
  draft: number;
  confirmed: number;
  unreadable: number;
  /** 能折成钱的合计，按 (游戏, 币种) 分组 */
  currency_totals: CurrencyTotal[];
  /** 有通货编号但台账里没汇率 —— 折不了，要去录一笔 */
  rate_missing: RateMissing[];
  /** 没有通货编号的产出 —— ★ v4.26.0 A2：有物价就折出金额，没有就明说原因 */
  unpriced: Unpriced[];
  /** 非通货产出按物价折出的到手金额合计（分）。与 currency_totals 分开，不混加 */
  priced_total_cents: number;
};

/** 置信度 → 徽标文案 + 颜色 */
/**
 * 收益行（三档聚合：measured / mixed / estimate / unknown）的徽标。
 *
 * ★ v4.49.0：认不出的值**兜底到灰档「未知」，绝不落到绿色**。
 *   旧写法 `if measured / if estimate / return 混合` 是"兜底即中间档"，
 *   既会把 unknown 误报成"混合"，也会给真正脏数据盖一个看起来正常的章。
 */
function confBadge(c: string): { text: string; color: string } {
  if (c === 'measured') return { text: '实测', color: 'var(--green)' };
  if (c === 'mixed') return { text: '混合', color: 'var(--cyan)' };
  if (c === 'estimate') return { text: '估算', color: 'var(--orange)' };
  if (c === 'unknown') return { text: '无样本', color: 'var(--dim)' };
  return { text: `未知档位(${c || '空'})`, color: 'var(--dim)' };
}

/**
 * 溯源明细（earning_evidence）的徽标 —— **原始 6 档**，不压缩。
 *
 * ★ 为什么与 confBadge 分开：收益行是聚合结果，"混合"是有意义的结论；
 *   溯源明细是单条样本，混成 3 档就把「已过期、该修正」和「压根没数据」
 *   都报成 estimate，等于把"我不知道"说成"我估算了一下"。
 */
function evConfBadge(c: string): { text: string; cls: string } {
  switch (c) {
    case 'observed':
      return { text: '实测均值', cls: 'observed' };
    case 'confirmed':
      return { text: '已核实', cls: 'observed' };
    case 'custom':
      return { text: '手动确认', cls: 'observed' };
    case 'estimate':
      return { text: '估算', cls: 'estimate' };
    case 'stale':
      return { text: '估算·已过期', cls: 'stale' };
    case 'unknown':
      return { text: '无数据', cls: 'unknown' };
    default:
      // 保守兜底：认不出就说认不出，不套用任何一个"看起来正常"的档
      return { text: `未知档位(${c || '空'})`, cls: 'unknown' };
  }
}

/**
 * 一条收益行。可点击 → 打开溯源抽屉（调 earning_evidence）。
 * 实测 / 估算分段由父组件在传入前已分好，这里只负责渲染一行。
 */
/**
 * ★ v4.73.4：包 `memo`。收益行只在 `earn` 变化时才该重渲染；
 *   旧写法父组件因 quota / lastBatch / focus 等状态变化重渲染时，
 *   这些行（最多几十行）会跟着全量重渲染。memo 之后只重算真变的行。
 *   依赖 onOpen 已是稳定的 useCallback（openEvidence），所以 memo 有效。
 */
const EarnRow = memo(function EarnRow({ line, onOpen }: { line: EarningLine; onOpen: (item: string) => void }) {
  const u = line.unit && line.unit !== 'item' && line.unit !== 'point' ? ` ${line.unit}` : '';
  const c = confBadge(line.confidence);
  return (
    <button
      type="button"
      className="ern-ln ern-ln-btn"
      onClick={() => onOpen(line.item_code)}
      title="点击查看这条数来自哪几次记账"
    >
      <span className="ern-ln-n">{line.item_code}</span>
      <span className="ern-ln-v">+{line.qty.toLocaleString('zh-CN')}{u}</span>
      <span className="ern-ln-c">
        {line.estimate_qty > 0 && line.observed_qty > 0 ? (
          <>
            <i className="ern-tag obs">已核实 {line.observed_qty.toLocaleString('zh-CN')}</i>
            <i className="ern-tag est">估算 {line.estimate_qty.toLocaleString('zh-CN')}</i>
          </>
        ) : line.estimate_qty > 0 ? (
          <i className="ern-tag est">全部为估算值，建议核对</i>
        ) : (
          <i className="ern-tag obs">已核实 / 实测值</i>
        )}
        <i className="ern-tag cnt">{line.sample_count} 次记账</i>
        <Tag color={c.color}>{c.text}</Tag>
        {line.as_of_ms ? (
          <i className="ern-tag cnt">截至 {new Date(line.as_of_ms).toLocaleDateString('zh-CN')}</i>
        ) : null}
      </span>
    </button>
  );
});

/** 角色 × 任务 矩阵。抽成组件，分组/平铺两种模式共用。
 *
 * ★ v4.73.4：包 `memo`。
 *   这个表格最多 106 角色 × 18 列 = 近 2000 个按钮。旧写法每次父组件
 *   （ChecklistPanel）因「收益汇总加载完成 / 配额刷新 / 键盘焦点变化 /
 *   搜索框防抖后过滤」等**与矩阵无关**的状态变化而重渲染时，这 2000 个
 *   按钮全部跟着重渲染 —— 表现为切周期、打完一格之后整张表闪一下、卡一下。
 *   memo 之后：只有真正传给矩阵的 props 变了才重渲染；
 *   `earn` / `quota` / `lastBatch` / `kwInput` 这些不是 Matrix 的 props，
 *   它们变不再连累矩阵。
 *
 *   ⚠️ memo 生效的前提：所有回调 props（onCell/onRow/onCol/onRowUndo/
 *   onColUndo/localToGlobal/onFocus）必须是稳定引用 —— 见下方父级 useCallback。 */
const Matrix = memo(function Matrix({
  rows,
  headlines,
  categories,
  limits,
  colMap,
  onCell,
  onOverride,
  onRow,
  onCol,
  onRowUndo,
  onColUndo,
  busy,
  batchBusy,
  compactName,
  focus,
  onFocus,
  localToGlobal,
  catCtx,
  onReorderRow,
}: {
  rows: Row[];
  headlines: string[];
  /**
   * ★ v4.0.0：与 headlines 等长的**原始** category 值（未归并到 CategoryKey）。
   * 这是**显示用**的：只用来画栏目带。
   * 哪些列该显示由外层决定（它会把 headlines/cells 一起过滤好再传进来）。
   */
  categories?: (string | null)[];
  /**
   * ★ v4.74.6：画栏目带要用到的分类上下文（隐藏集 / 自建分类 / 改名覆盖）。
   *   与外层 chips **同一份** —— 否则会出现"chips 里改名了、栏目带还是旧名"。
   */
  catCtx: { hidden: Set<string>; userCats: UserCategory[]; overrides: Record<string, string> };
  /**
   * ★ v4.71.0：与 headlines **等长**的「本任务本周期角色级次数上限」视图。
   * 数组里的 null = 该列本周期无角色级次数上限（纯"打了没"记录）。
   * 列头据此显示「周限 N 次」、单元格显示「已领 (1/N)」。
   */
  limits?: (TaskLimitView | null)[];
  /**
   * ★ v4.94.0：与 headlines 等长的运行策略档（always / quota_driven / yieldless）。
   *   只用于**解释**这一列为什么被收起/被跳过，不参与"哪些列显示"的决定
   *   （那个决定在外层 visibleCols 里做，两层分开才不会互相打架）。
   */
  runModes?: (string | null)[];
  /** ★ v4.94.0：手动开启/交回（"本周仍要打"）。跳过态的格子点一下就是开。 */
  onOverride?: (rowIdx: number, colIdx: number, enable: boolean) => void;
  /**
   * ★ v4.0.0：本 Matrix 的第 ci 列对应**全局**第几列。
   * 为什么必须有：折叠某一栏后 headlines/cells 都被过滤过，
   * 此时 ci 是"过滤后"的下标，而 focus / busy / onCell 一律按**全局**下标工作。
   * 不做换算的话，点第 1 格会勾到第 6 格上 —— 用户看到的是"打错卡了"。
   */
  colMap?: number[];
  onCell: (rowIdx: number, colIdx: number) => void;
  /** 横向（整行）：该角色没做的可见项一次性补齐 */
  onRow?: (rowIdx: number) => void;
  /** 竖向（整列）：这项任务下所有没做的角色一次性补齐 */
  onCol?: (colIdx: number) => void;
  /**
   * ★ v4.3.0：整行 / 整列的**撤销**。
   * 为什么必须有：补和撤是一对。只能补不能撤时，自动检测勾错了用户
   * 只能一个个格子点回去（106 个角色 × 十几列），等于没法纠正 ——
   * 这正是「手动与自动状态不一致」最难解的一半。
   */
  onRowUndo?: (rowIdx: number) => void;
  onColUndo?: (colIdx: number) => void;
  busy: number | null;
  batchBusy: string | null;
  compactName?: boolean;
  /** 键盘焦点格 [行, 列]。null = 没进过键盘模式 */
  focus?: [number, number] | null;
  onFocus?: (f: [number, number] | null) => void;
  /**
   * 分组模式下，本地行号 → 全局行号 的换算。
   * ★ 为什么需要：分组时每个 Matrix 只渲染本账号的行，
   *   本地 ri 和全局 focus[0] 不是一回事。不做换算的话，
   *   焦点高亮会落到错误的角色上。
   */
  localToGlobal?: (localRi: number) => number;
  /**
   * ★ v4.74.7：行（角色名）排序 —— 拖拽或 ↑↓ 后由父级落库。
   *   参数是**全局**行号（已经过 localToGlobal 换算），
   *   kind='drag' 是拖拽落点（splice 移动语义），'swap' 是 ↑↓ 相邻换位语义。
   *   为什么复用 characters.sort_order：与「角色名录」页同一列、同一套
   *   reorder_characters 通道 —— 矩阵里排完，名录里顺序一致，刷新重启都不丢。
   *   undefined = 本矩阵不支持排序（父级没传回调时名字格不出现手柄与 ↑↓）。
   */
  onReorderRow?: (fromGri: number, toGri: number, kind: 'drag' | 'swap') => void;
}) {
  const [showIcons] = useState<boolean>(() => {
    try { return JSON.parse(localStorage.getItem('brickdeck.prefs.v1') || '{}')?.showIcons !== false; }
    catch { return true; }
  });

  // ── v4.74.7 行（角色名）排序：拖拽 + ↑↓ ─────────────────────
  // dragRi = 正在被拖的**本地**行号；overRi = 悬停目标行号。
  // 视觉反馈三态：拖拽行半透明（ck-row-dragging）、合法落点高亮（ck-row-over）、
  // 跨账号落点标红（ck-row-over-no，drop 会被父级拒绝）。
  // ── v4.74.7 行（角色名）排序：拖拽 + ↑↓ ─────────────────────
  // ★ v4.74.8：迁到全应用统一的 Pointer Events 引擎 useSortable ——
  //   鼠标 / 触屏 / 触控笔一套代码；拖拽激活期间禁滚动穿透（body.srt-active）；
  //   占位与吸附反馈由 dragIdx/overIdx/overSide/overOk 驱动。
  //   落点合法性（同账号）由 canMove 判；提交时换算成**全局**行号上报父级。
  const srt = useSortable({
    items: rows,
    enabled: !!onReorderRow && rows.length >= 2,
    canMove: (a, b) => rows[a].account_id === rows[b].account_id,
    onMove: (a, b) =>
      onReorderRow?.(
        localToGlobal ? localToGlobal(a) : a,
        localToGlobal ? localToGlobal(b) : b,
        'drag',
      ),
  });
  /** 单行 / 未启用排序：不出现手柄与 ↑↓（自然也拖不动 —— 「单条数据禁止拖动」） */
  const canReorder = !!onReorderRow && rows.length >= 2;

  /** ↑↓：与「角色名录」同一规则 —— 只在同一账号内换位 */
  const rowMove = (ri: number, dir: -1 | 1) => {
    if (!onReorderRow) return;
    const j = ri + dir;
    if (j < 0 || j >= rows.length) return;
    if (rows[j].account_id !== rows[ri].account_id) return;
    onReorderRow(
      localToGlobal ? localToGlobal(ri) : ri,
      localToGlobal ? localToGlobal(j) : j,
      'swap',
    );
  };

  /** 本 Matrix 的第 i 列 → 全局列号 */
  const gcol = (i: number) => (colMap ? colMap[i] : i);

  /**
   * 栏目带：把连续的同类列合并成一段（colSpan）。
   * ★ 合并成"连续段"而不是"按类聚合"是刻意的 ——
   *   同一分类的列在前端是连续的（后端按 id 排序，seed 按分栏顺序写入），
   *   如果哪天不连续了，宁可画出**两段同名带**（一眼能看出数据排错了），
   *   也不要把远处的列硬拼在一起（那会让点击落在错误的位置上）。
   */
  const bands = useMemo(() => {
    if (!categories) return [];
    const out: { key: string; label: string; span: number }[] = [];
    for (const raw of categories) {
      const k = catOf(raw, { hidden: catCtx.hidden });
      const last = out[out.length - 1];
      if (last && last.key === k) last.span += 1;
      else out.push({ key: k, label: catLabel(k, catCtx), span: 1 });
    }
    return out;
  }, [categories, catCtx]);

  /**
   * ★ v3.3.0：每列的完成数（本 Matrix 覆盖的角色范围）。
   *
   * 为什么在表头上再写一次数字：角色多、列也多的时候，
   * 「哪个任务整体还没刷完」比「哪个角色没刷完」更难看出来 ——
   * 得横向扫一整行格子才知道。把计数放到列头，一眼就能定位到该补哪一列。
   * 分组模式下每个 Matrix 只覆盖本账号的角色，所以这里的数是**本账号**的。
   */
  const colDone = useMemo(() => {
    const n = headlines.length;
    const acc: number[] = new Array(n).fill(0);
    for (const r of rows) {
      for (let ci = 0; ci < n; ci++) if (r.cells[ci].done) acc[ci]++;
    }
    return acc;
  }, [rows, headlines]);

  return (
    <div className="ck-scroll">
      <table className="ck-tbl">
        <thead>
          {bands.length > 0 && (
            <tr className="ck-band">
              <th className="ck-th-name ck-band-name">分类</th>
              {bands.map((b, i) => (
                <th
                  key={`${b.key}-${i}`}
                  className={`ck-band-cell tone-${catTone(catOf(b.key, { hidden: catCtx.hidden }))}`}
                  colSpan={b.span}
                >
                  {b.label}
                  {b.span > 1 && <span className="ck-band-n">{b.span}</span>}
                </th>
              ))}
            </tr>
          )}
          <tr>
            <th className="ck-th-name">{compactName ? '角色' : '角色 / 账号'}</th>
            {headlines.map((h, i) => {
              const n = rows.length;
              const dn = colDone[i] ?? 0;
              const full = n > 0 && dn === n;
              const g = gcol(i);
              // ★ v4.71.0：本列本周期的角色级次数上限（null = 无上限）
              const lim = limits?.[i] ?? null;
              return (
                <th
                  key={i}
                  className="ck-th"
                  title={
                    n > 0
                      ? lim && lim.max != null
                        ? `${h}（已完成 ${dn}/${n} · 本周期每角色限 ${lim.max}${lim.unit ?? '次'}）`
                        : `${h}（已完成 ${dn}/${n}）`
                      : h
                  }
                >
                  {onCol ? (
                    <button
                      className={full && onColUndo ? 'ck-th-btn ck-th-btn-undo' : 'ck-th-btn'}
                      onClick={() => (full && onColUndo ? onColUndo(g) : onCol(g))}
                      disabled={batchBusy === `c${g}`}
                      title={
                        full && onColUndo
                          ? `「${h}」：本列已全部完成 —— 点击**撤销**这 ${n} 个角色的记录`
                          : `「${h}」：把这个任务下所有没做的角色一次性标记`
                      }
                    >
                      <span className="ck-thb">{batchBusy === `c${g}` ? '…' : h}</span>
                      <span className={full ? 'ck-thb-s full' : 'ck-thb-s'}>{dn}/{n}</span>
                      {lim && lim.max != null && (
                        <span className="ck-th-lim" title={lim.note ?? `本周期每个角色最多 ${lim.max}${lim.unit ?? '次'}（官方约束，重复打不给奖励）`}>周限 {lim.max}{lim.unit ?? '次'}</span>
                      )}
                    </button>
                  ) : (
                    <>
                      <span className="ck-thb">{h}</span>
                      <span className={full ? 'ck-thb-s full' : 'ck-thb-s'}>{dn}/{n}</span>
                      {lim && lim.max != null && (
                        <span className="ck-th-lim" title={lim.note ?? `本周期每个角色最多 ${lim.max}${lim.unit ?? '次'}（官方约束，重复打不给奖励）`}>周限 {lim.max}{lim.unit ?? '次'}</span>
                      )}
                    </>
                  )}
                </th>
              );
            })}
          </tr>
        </thead>
        <tbody>
          {rows.map((r, ri) => {
            // ★ v4.94.0：可见项里"已做 + 已跳过"铺满 = 这个角色没你的事了。
            //   只按 done 判的话，全跳过那周行名字永远是"补齐"态，点了又没东西可补。
            const all = r.done_count + (r.skip_count ?? 0) >= headlines.length;
            /**
             * ★ v4.73.4：局部行号 → 全局行号 只算一次（移到 cells.map 外面）。
             * 旧写法在 cells.map 里对每个格子都调一次 `localToGlobal(ri)`
             * （分组模式下是 `rows.findIndex(...)`），等于每个格子上都跑一遍
             * 全表线性查找 —— 106 角色 × 18 列 = 近 2000 次 findIndex / 渲染。
             * 提到行级循环外后降为每渲染 106 次，且父级已改用 O(1) 的 Map 查表
             * （见 ChecklistPanel 的 globalByChar），实际几乎零成本。
             */
            const gri = localToGlobal ? localToGlobal(ri) : ri;
            // ★ v4.74.8 行排序：三态视觉（拖拽行半透明 / 落点整行高亮 / 跨账号落点标红）
            const overRow = srt.overIdx === ri && srt.dragIdx !== ri;
            // ↑↓ 边界：邻行是别的账号时置灰（与名录同一规则）
            const prevSame = ri > 0 && rows[ri - 1].account_id === r.account_id;
            const nextSame = ri < rows.length - 1 && rows[ri + 1].account_id === r.account_id;
            const rowCls =
              (all ? 'ck-full' : '') +
              (srt.dragIdx === ri ? ' ck-row-dragging' : '') +
              (overRow ? (srt.overOk ? ' ck-row-over' : ' ck-row-over-no') : '');
            return (
              <tr key={r.character_id} className={rowCls} {...srt.attrs(ri)}>
                <td className="ck-td-name">
                  {canReorder && <span className="ck-row-grip srt-handle" title="拖动调整角色顺序">⠿</span>}
                  {onRow ? (
                    <button
                      className={all && onRowUndo ? 'ck-cname-btn ck-cname-undo' : 'ck-cname-btn'}
                      onClick={() => (all && onRowUndo ? onRowUndo(gri) : onRow(gri))}
                      disabled={batchBusy === `r${r.character_id}`}
                      title={
                        all && onRowUndo
                          ? `${r.character_name} 已全部完成 —— 点击**撤销**这 ${headlines.length} 项`
                          : '点名字：把该角色今天没做的项一次性补齐'
                      }
                    >
                      {batchBusy === `r${r.character_id}` ? '…' : r.character_name}
                    </button>
                  ) : (
                    <span className="ck-cname">{r.character_name}</span>
                  )}
                  {!compactName && <span className="ck-acct">{r.account_label}</span>}
                  {/*
                    ★ v4.94.0：分母扣掉「已跳过」的格。
                    分母不减的话，池打满那周每个角色都显示 0/18 ——
                    那是把"没你的事了"画成"你什么都没干"。
                    分母为 0 说明可见项全跳过了（此时 done_count 必为 0），
                    显示 0/0 是实话：这周没你的事了。
                  */}
                  <span className="ck-dn">
                    {r.done_count}/{Math.max(0, headlines.length - (r.skip_count ?? 0))}
                  </span>
                  {canReorder && (
                    <span className="ck-row-ops">
                      <button
                        type="button"
                        className="ck-row-op-b"
                        disabled={!prevSame}
                        title={prevSame ? '上移一位' : '上面已是别的账号，只能在同一账号内排序'}
                        onClick={() => rowMove(ri, -1)}
                      >↑</button>
                      <button
                        type="button"
                        className="ck-row-op-b"
                        disabled={!nextSame}
                        title={nextSame ? '下移一位' : '下面已是别的账号，只能在同一账号内排序'}
                        onClick={() => rowMove(ri, 1)}
                      >↓</button>
                    </span>
                  )}
                </td>
                {r.cells.map((cell, ci) => {
                  const g = gcol(ci);
                  const k = r.character_id * 10000 + g;
                  // ★ v4.71.0：本列本周期角色级上限（null = 无上限）
                  const lim = limits?.[ci] ?? null;
                  const done = cell.done;
                  /**
                   * ★ v4.94.0：第三种格子状态 —— 「已跳过」。
                   *
                   * 为什么必须要有第三态：银两袋池打满后其余副本**不再产出**，
                   * 但旧界面只有 done / 未done 两态，那些副本就永远挂在"未完成"，
                   * 用户每天看见一屏欠账 —— 那是软件在制造虚假的待办。
                   * 「已跳过」是**事实**（真的打了也不给袋子），不是"完成了"，
                   * 所以刻意不画成 ✓、也不计入完成率（见父级 countSkipAsDone 说明）。
                   */
                  const skipped = !done && cell.skip_reason != null;
                  const skipLabel =
                    cell.skip_reason === 'pool_exhausted'
                      ? '池满'
                      : cell.skip_reason === 'no_yield'
                        ? '无产出'
                        : '跳过';
                  const skipWhy =
                    cell.skip_reason === 'pool_exhausted'
                      ? '银两袋本周已打满，再打也不再产出'
                      : cell.skip_reason === 'no_yield'
                        ? '已确认不再产出银两袋'
                        : '本周跳过';
                  return (
                    <td key={ci} className="ck-td">
                      <button
                        data-cell={`${ri}-${g}`}
                      className={
                        (done ? 'ck-cell on' : skipped ? 'ck-cell ck-cell-skip' : 'ck-cell') +
                        (lim && lim.max != null && done ? ' ck-cell-lim-on' : '') +
                        (focus && gri === focus[0]
                          && focus[1] === g ? ' ck-focus' : '')
                      }
                      onClick={() => {
                        onFocus?.([gri, g]);
                        // ★ 跳过的格子点一下 = 「本周仍要打」（手动覆盖），不是记完成。
                        //   它本来就没打，点成 ✓ 就是在账上造假。
                        if (skipped && onOverride) onOverride(gri, g, true);
                        else onCell(gri, g);
                      }}
                        disabled={busy === k}
                        title={
                          skipped
                            ? `${r.character_name} · ${headlines[ci]}：${skipWhy} —— 点击「本周仍要打」可手动开启`
                            : lim && lim.max != null
                              ? `${r.character_name} · ${headlines[ci]}（${
                                  done
                                    ? `本周已做 ${cell.runs}/${lim.max}${lim.unit ?? '次'}，点击撤销`
                                    : '未完成，点击标记'
                                }）`
                              : `${r.character_name} · ${headlines[ci]}（${done ? '已完成，点击撤销' : '未完成，点击标记'}）`
                        }
                      >
                        {done ? (
                          <span className="ck-cell-in">
                            {showIcons
                              ? <Icon name="done" dir="action" size={15} round title="已完成" fallback="✓" />
                              : '✓'}
                            {lim && lim.max != null && (
                              // ★ v4.73.0：显示真实次数 N/M，不再写死 1/M。
                              //   v4.71.0 这里恒显「1/N」—— 用户打了 3 次也显示 1/10，
                              //   那是界面在说谎（本版根因之一）。
                              <span className="ck-cell-lim">{cell.runs}/{lim.max}</span>
                            )}
                          </span>
                        ) : skipped ? (
                          // ★ 刻意画成「跳过」而不是 ✓ 或空 —— 前者撒谎、后者制造虚假待办
                          <span className="ck-cell-skip-in" title={skipWhy}>{skipLabel}</span>
                        ) : ''}
                      </button>
                      {cell.manual && (
                        <button
                          type="button"
                          className="ck-cell-manual"
                          title={`「${headlines[ci]}」本周手动开启中（不受自动跳过影响）· 点击交回自动策略`}
                          onClick={() => onOverride?.(gri, g, false)}
                        >手</button>
                      )}
                    </td>
                  );
                })}
              </tr>
            );
          })}
        </tbody>
      </table>
    </div>
  );
});

export function ChecklistPanel({
  gameId,
  accountId,
  onGoTemplates,
  onGo,
}: {
  gameId: number;
  accountId: number;
  /** 空状态时跳到「任务模板」页自建模板，避免用户卡在空白页 */
  onGoTemplates?: () => void;
  /** ★ 候选5：互跳锚点 —— 跳到任务看板（同一游戏上下文由顶栏共享） */
  onGo?: (tab: string) => void;
}) {
  const [data, setData] = useState<Checklist | null>(null);
  const [loading, setLoading] = useState(true);
  // ★ v2.13.3：失败要与"没有模板"区分开。原先失败只 setData(null)，
  //   界面会显示「这款游戏还没有日常任务模板」——把加载失败伪装成"设计如此"。
  const [err, setErr] = useState<string | null>(null);
  const [onlyUndone, setOnlyUndone] = useState(false);
  // ★ v4.54.0：上次批量记账的结果。
  //   toast 一闪而过，而「缺汇率」是要用户**做一个动作**的事，
  //   光靠 toast 等于把缺什么说了、路没指 —— 与 §8.27「只报告不搭桥」同一个病。
  const [lastBatch, setLastBatch] = useState<BatchResult | null>(null);
  /**
   * ★ v4.73.3：搜索框拆成「输入值」与「生效的过滤值」两份。
   *
   * 为什么：`kw` 一变，下面的 rows / groups / stats / Matrix 全部重算，
   * 而矩阵最多是 106 个角色 × 几十列 = 几千个按钮。
   * 旧写法每敲一个字符就整套重渲染一遍，用户体感就是「打字卡」。
   *
   * 现在输入框只动 `kwInput`（轻，不参与任何派生计算），
   * `kw` 延迟 120ms 再跟上 —— 停下来那一次才做真正的过滤。
   * 清除按钮同时清两份，不会出现「框空了但矩阵还筛着」。
   */
  const [kwInput, setKwInput] = useState('');
  const [kw, setKw] = useState('');
  useEffect(() => {
    const t = window.setTimeout(() => setKw(kwInput), 120);
    return () => window.clearTimeout(t);
  }, [kwInput]);
  // 图标开关跟主界面一致
  const [showIcons] = useState<boolean>(() => {
    try { return JSON.parse(localStorage.getItem('brickdeck.prefs.v1') || '{}')?.showIcons !== false; }
    catch { return true; }
  });
  const [busy, setBusy] = useState<number | null>(null);
  const [batchBusy, setBatchBusy] = useState<string | null>(null);
  /** 全部角色一键补齐的确认框（R4：批量操作必须显式确认） */
  const [confirmAll, setConfirmAll] = useState(false);
  /**
   * ★ v4.3.0：整行 / 整列**撤销**的确认框。
   * 撤销一次动几十条，且用户往往是在"以为只是看看"时点到列头 ——
   * 所以要先把范围摆出来（哪个角色 / 哪个任务、多少条），再让他点头。
   */
  const [confirmUndo, setConfirmUndo] = useState<{
    title: string;
    desc: string;
    targets: Target[];
  } | null>(null);
  /** Phase 2 导入式自动打卡面板（只能点击触发，绝不自动弹出/跳转） */
  const [importOpen, setImportOpen] = useState(false);

  /**
   * ★ Phase 2：导入打卡确认回调。
   * 把预览命中的 Target[] 交给现有 writeBatch（即后端 record_completion_batch），
   * 用 batchToast（**唯一真源在 ./batchResult**）提示结果。仍是记账：用户点了确认才落库，不替用户判断。
   */
  const handleImport = async (targets: ImportTarget[]) => {
    if (targets.length === 0) return;
    setBatchBusy('import');
    try {
      const res = await writeBatch(targets);
      if (res) {
        toast.ok(batchToast(res, '导入打卡'));
        setImportOpen(false);
        await load({ silent: true });
        await loadEarnings();
      }
    } catch (e) {
      toast.err(String(e));
    }
    setBatchBusy(null);
  };
  // ★ 周期切换：v2.10 之前这里写死 daily，周常/月常永远打不了卡，
  //   而 DNF、诛仙这类游戏的收益大头恰恰在周常。
  const [cycle, setCycle] = useState<'daily'|'weekly'|'monthly'|'seasonal'>('daily');
  // ★ 分组折叠：106 个角色平铺太长，默认先按账号收拢
  const [grouped, setGrouped] = useState(true);
  /**
   * ★ v4.73.0：次数型任务的完成弹窗状态（null = 没开）。
   * 只由「本周期角色级上限 > 1 次」的列触发（烽行险道 10 次 / 风云事件 10 次 /
   * 邪枭 3 次 / 北荒战云 4 次……）—— 这些任务一次点格只能记 1 次，
   * 要按实际次数记就得问一句。
   */
  const [dlg, setDlg] = useState<{
    templateId: number;
    taskName: string;
    accountId: number;
    characterId?: number;
    characterName: string;
    limitMax: number;
    limitUnit: string;
    /** 上限说明原文（含「前 3 次有额外奖励」等激励口径），弹窗原样展示 */
    limitNote: string | null;
  } | null>(null);
  const [openAccts, setOpenAccts] = useState<Set<number>>(new Set());
  // ★ 键盘焦点：106 个角色 × 10 个任务，全靠鼠标点会累死。
  //   方向键移动 + 空格切换，手不用离开键盘。
  const [focus, setFocus] = useState<[number, number] | null>(null);
  /** 本期收益汇总。null = 取不到（**不等于**没有收益） */
  const [earn, setEarn] = useState<EarningsSummary | null>(null);
  /** 溯源抽屉：当前正在查看明细收益行的物品 code */
  const [evidenceItem, setEvidenceItem] = useState<string | null>(null);
  const [evidence, setEvidence] = useState<EarningEvidence[] | null>(null);
  /**
   * ★ v4.49.0：溯源的**统计口径**。以前只拿到一个数组，
   *   用户无从知道"命中 12 次、只回放 5 条、另有 2 条格式异常" ——
   *   于是默认"看到的就是全部"。溯源面板的全部价值就是可信，
   *   少列样本和编造样本一样是谎报。
   */
  const [evidenceMeta, setEvidenceMeta] = useState({
    scanned: 0,
    matched: 0,
    unreadable: 0,
    returned: 0,
    truncated: false,
    scan_capped: false,
    limit: 50,
  });
  const [evidenceLoading, setEvidenceLoading] = useState(false);
  const [evidenceErr, setEvidenceErr] = useState<string | null>(null);

  /**
   * ★ v3.3.0：空状态里的条数必须**由数据算出来**，不能写死。
   *   旧文案列举了各游戏内置模板的条数，两个错：
   *   ① 那是 v3.3.0 拆分模板**之前**的旧数字，拆分之后全不对；
   *   ② 它按"游戏"统计，本页却按"游戏 × 周期"取列 —— 用户看到某游戏几十条，
   *      却在当前周期只看到三列，只会以为软件坏了，比直接留空更糟。
   *   这类"文案在描述数据、数据变了文案没变"的缺陷，和把多个活动挤成一列
   *   是同一族：都是**界面在讲一件数据没说过的事**。
   *   现在改成只报这款游戏各周期的**真实**条数（数不出来就说不出来，不编）。
   *   ⚠️ 旧文案里的具体数字不再保留在注释里 —— scripts/redline_check.cjs
   *      有一条守卫专门拦「内置/预置 + 数字 + 条」，注释里留一个就会踩红。
   *      这是刻意的：留下旧数字等于给下一个读代码的人埋一次误导。
   */
  const [tplByCycle, setTplByCycle] = useState<Record<string, number> | null>(null);

  const run = useLatestAsync();

  const load = useCallback(async (opts?: { silent?: boolean }) => {
    // ★ v4.74.7 silent：排序落库后的回读确认不闪加载态（矩阵整页闪一下很难受）。
    //   错误照常报告；silent 失败时**不清 data**（保留界面现状，等下次正常加载纠正）。
    if (!opts?.silent) { setLoading(true); setErr(null); }
    // ★ 只有最后一次请求的结果会被采纳（快速切账号/周期时防旧数据覆盖）
    const res = await run(
      () => invoke<Checklist>('today_checklist', { gameId, cycle }),
      setData,
      // ★ v4.88.0：跨页签缓存键。切回打卡页若在 60s 内，秒显上次矩阵再后台校正，
      // 消除切页签的 loading 闪烁。键含 gameId/cycle，与查询一致。
      `checklist:${gameId}:${cycle}`,
    );
    if (res === 'stale') return;
    if (res === 'error') {
      toast.err('加载打卡数据失败');
      if (!opts?.silent) { setErr('打卡数据加载失败'); setData(null); }
    }
    if (!opts?.silent) setLoading(false);
  }, [gameId, cycle, run]);

  useEffect(() => { load(); }, [load]);

  /**
   * 只在「当前周期一列都没有」时才去数其他周期 —— 正常有列时不发这次 IPC，
   * 免得平白多一次请求、也免得它的失败影响正常渲染。
   * 数不出来就保持 null（界面说"去建模板"，不编条数）。
   */
  useEffect(() => {
    if (loading || err || !data || data.headlines.length > 0) {
      setTplByCycle(null);
      return;
    }
    let alive = true;
    (async () => {
      try {
        const list = await invoke<{ cycle: string }[]>('list_templates', { gameId });
        if (!alive) return;
        const acc: Record<string, number> = {};
        for (const t of list) acc[t.cycle] = (acc[t.cycle] ?? 0) + 1;
        setTplByCycle(acc);
      } catch {
        if (alive) setTplByCycle(null);
      }
    })();
    return () => { alive = false; };
  }, [loading, err, data, gameId]);

  /**
   * 本期收益汇总。
   *
   * ★ 刻意**不做成**"加载失败就当 0"：收益是这页最重要的数字，
   *   拿不到就必须显示"取不到"，否则用户会以为今天一分钱没赚。
   */
  const loadEarnings = useCallback(async () => {
    // ★ period 必填、无默认：默认近 30 天（与 Rust summarize 的必填口径一致）
    const to = Date.now();
    const from = to - 30 * 24 * 60 * 60 * 1000;
    try {
      const s = await invoke<EarningsSummary>('earnings_summary', {
        gameId,
        cycle,
        accountId: accountId > 0 ? accountId : null,
        periodStartMs: from,
        periodEndMs: to,
      });
      setEarn(s);
    } catch {
      setEarn(null);
    }
  }, [gameId, cycle, accountId]);

  useEffect(() => { loadEarnings(); }, [loadEarnings]);

  /**
   * 打开某条收益行的溯源抽屉：调用 earning_evidence，拉回该物品的明细样本。
   *
   * ★ 用项目既有 useLatestAsync 的 `run`（引用稳定），杜绝 effect 无限重跑。
   * ★ 加载失败渲染独立错误态 + 重试，**绝不**把故障伪装成"没有数据"。
   */
  const openEvidence = useCallback(
    (item: string) => {
      setEvidenceItem(item);
      setEvidence(null);
      setEvidenceMeta({
        scanned: 0,
        matched: 0,
        unreadable: 0,
        returned: 0,
        truncated: false,
        scan_capped: false,
        limit: 50,
      });
      setEvidenceErr(null);
      setEvidenceLoading(true);
      const to = Date.now();
      const from = to - 30 * 24 * 60 * 60 * 1000;
      void run(
        () =>
          invoke<EvidenceResult>('earning_evidence', {
            req: {
              game_id: gameId,
              scope: accountId > 0 ? 'account' : 'game',
              scope_id: accountId > 0 ? accountId : null,
              item_key: item,
              period_start_ms: from,
              period_end_ms: to,
              limit: 50,
            },
          }),
        (v) => {
          setEvidence(v?.rows ?? []);
          setEvidenceMeta({
            scanned: v?.scanned ?? 0,
            matched: v?.matched ?? 0,
            unreadable: v?.unreadable ?? 0,
            returned: v?.returned ?? 0,
            truncated: v?.truncated ?? false,
            scan_capped: v?.scan_capped ?? false,
            limit: v?.limit ?? 50,
          });
          setEvidenceLoading(false);
        },
      ).then((res) => {
        if (res === 'error') {
          setEvidenceErr('溯源数据加载失败，可重试');
          setEvidenceLoading(false);
        }
      });
    },
    [gameId, accountId, run],
  );

  /**
   * ★ 批量记账（阶段四核心）。
   *
   * 旧实现是在前端 for 循环里一个个调 record_completion，并且传 `prefilled: []` ——
   * 结果是：打卡记进去了，但**收益永远是空的**，而且 1060 次 IPC 慢得离谱。
   * 现在统一走一个事务，由后端把产出值填好、顺带把收益算出来。
   *
   * ⚠️ 这仍然是"记账"：只在用户点了完成之后写账，不替用户判断任务做没做。
   */
  /**
   * ★ v4.73.4：改用 useCallback 稳住引用。
   *   它是 toggle / batchRow / batchCol / undoRow 等「喂给 Matrix」的回调的
   *   共同依赖 —— 不稳住它，这些回调每次渲染都是新引用，Matrix 的 memo 就白挂。
   *   唯一会变的是 cycle（切周期），所以依赖只放 [cycle]。
   */
  const writeBatch = useCallback(
    async (targets: Target[]): Promise<BatchResult | null> => {
      if (targets.length === 0) return null;
      const r = await invoke<BatchResult>('record_completion_batch', {
        req: { cycle, targets },
      });
      // ★ 所有记账入口都过这里（单格 / 整行 / 整列 / 全部 / 导入），
      //   所以只在这一处记录就够 —— 在调用方各记一遍必然漂移。
      setLastBatch(r);
      return r;
    },
    [cycle],
  );

  // ★ v4.52.0：batchToast 已抽到 ./batchResult（与「引导卡」入口共用一份口径），
  //   本地副本已删除 —— 两处各算一遍必然漂移。

  // ══════════════════════════════════════════════════════════════════
  // ★ v4.0.0 分栏视图
  //
  // 为什么需要这一层：用户明确要求「所有副本按类别清晰分栏；普通本与困难本**严格分开**；
  // 动态困难**单独分类**」。拆数据（0028 迁移）之后，每列才是一个可独立完成的动作 ——
  // 但界面上还得把 18 列按栏折叠起来，否则用户仍然要横着滚一整屏。
  //
  // ★ 三条不变的纪律：
  //   1. 折叠只影响**显示**，不改任何数据。hidden 的列照样在库里、在收益里。
  //   2. 列头 / 分类 / 每行 cells **三者同源过滤**（同一份 idx），
  //      任何一处单独过滤都会让勾选落到别的任务上。
  //   3. 批量操作只补**可见**的列 —— "我看到的都没打勾，一点却把没看见的也补了"
  //      是最容易被投诉的那类意外。
  // ══════════════════════════════════════════════════════════════════

  /** 折叠的栏。默认收起「普通副本」与「已停用·往季」——
   *  用户原话：「普通本基本不参与但必须保留显示」。保留 + 默认收，两句都满足。
   *  ★ 候选4：折叠态持久化到 localStorage —— 刷新后保持用户上次的折叠选择，
   *    不强制回到默认。仅显示偏好，不碰任何数据。
   *  ★ v4.74.6：读写共用 categoryConfig 的 loadCollapsed/saveCollapsed。 */
  const [collapsed, setCollapsed] = useState<Set<string>>(() => loadCollapsed());
  useEffect(() => { saveCollapsed(collapsed); }, [collapsed]);

  /** ★ v4.74.6：用户自建分类（可改名 / 新建 / 删除）。按游戏分别存。 */
  const [userCats, setUserCats] = useState<UserCategory[]>(() => loadUserCats(gameId));
  useEffect(() => { setUserCats(loadUserCats(gameId)); }, [gameId]);

  /** ★ v4.74.6：内置分类的**显示名覆盖**（改名只改显示，不动数据）。 */
  const [labelOverrides, setLabelOverrides] = useState<Record<string, string>>(
    () => loadLabelOverrides(gameId),
  );
  useEffect(() => { setLabelOverrides(loadLabelOverrides(gameId)); }, [gameId]);

  /** ★ v4.74.6：被删除（隐藏）的分类。其下的列会并进「未分类」。 */
  const [hiddenCats, setHiddenCats] = useState<Set<string>>(() => loadHiddenCats(gameId));
  useEffect(() => { setHiddenCats(loadHiddenCats(gameId)); }, [gameId]);

  /** 送给 Matrix 的分类上下文（画栏目带要用同一套键与显示名） */
  const catCtx = useMemo(
    () => ({ hidden: hiddenCats, userCats, overrides: labelOverrides }),
    [hiddenCats, userCats, labelOverrides],
  );

  /** ★ v4.74.4：分栏顺序跟随游戏切换（每款游戏各存一套） */
  const [catOrder, setCatOrder] = useState<string[]>(() => loadCatOrder(gameId));
  useEffect(() => {
    setCatOrder(loadCatOrder(gameId));
  }, [gameId, userCats]);

  /** 落盘：只写显示偏好，写不进也不阻塞渲染 */
  const saveOrder = useCallback(
    (next: string[]) => {
      setCatOrder(next);
      saveCatOrder(gameId, next);
    },
    [gameId],
  );

  /** 分类上移/下移 */
  const moveCat = useCallback(
    (k: string, dir: -1 | 1) => {
      const i = catOrder.indexOf(k);
      const j = i + dir;
      if (i < 0 || j < 0 || j >= catOrder.length) return;
      const next = [...catOrder];
      const tmp = next[i];
      next[i] = next[j];
      next[j] = tmp;
      saveOrder(next);
    },
    [catOrder, saveOrder],
  );

  // ══════════════════════════════════════════════════════════════════
  // ★ v4.74.6：分类栏改名 / 新建 / 删除
  //
  // 为什么必须补这三样：分栏是用户自己组织任务的**主视图**（他说的"板块"就是它），
  // 但此前分类键写死在代码白名单里 —— 改不了名、建不了新栏、删不掉不用的栏。
  // 结果就是"游戏更新换了玩法分类，用户只能看着旧栏目干瞪眼"。
  //
  // ★ 三条边界（与"栏位"那套能力刻意分开）：
  //   1. 改名 = 只改**显示名**（localStorage），不动任何任务数据；
  //   2. 新建 = 生成一个 `ucat_` 前缀的键，登记到本游戏的自建分类表并排进顺序；
  //   3. 删除 = 把该键标为隐藏，其下的列**并进「未分类」** —— 一列都不会丢，
  //      只是不再单独成栏。删除自建分类时才顺手清掉它的改名记录。
  // ══════════════════════════════════════════════════════════════════

  /** 改名弹窗：`{ key, label }`，null = 关着 */
  const [catEdit, setCatEdit] = useState<{ key: string; label: string } | null>(null);
  /** 新建分类弹窗：null = 关着，'' = 开着还没填 */
  const [showCatNew, setShowCatNew] = useState(false);
  const [catNew, setCatNew] = useState('');
  /**
   * ★ v4.74.6：刚建好、还一条任务都没有的自建栏。
   *   用它给一条**带直达按钮**的提示 —— 空栏本身没法操作，
   *   不给入口用户会以为"新建栏目"是个没用的按钮。
   */
  const [newCatHint, setNewCatHint] = useState<{ key: string; label: string } | null>(null);

  const commitRename = useCallback(() => {
    if (!catEdit) return;
    const next = catEdit.label.trim();
    if (!next) { toast.warn('分类名不能为空'); return; }
    // ★ 自建分类改的是它自己的真名；内置分类改的是显示覆盖（内置键名不能动）
    if (catEdit.key.startsWith('ucat_')) {
      const cats = userCats.map((c) => (c.key === catEdit.key ? { ...c, label: next } : c));
      setUserCats(cats);
      saveUserCats(gameId, cats);
    } else {
      const ov = { ...labelOverrides, [catEdit.key]: next };
      setLabelOverrides(ov);
      saveLabelOverrides(gameId, ov);
    }
    setCatEdit(null);
    toast.ok('已改名', 1200);
  }, [catEdit, userCats, labelOverrides, gameId]);

  const resetRename = useCallback(() => {
    if (!catEdit) return;
    if (catEdit.key.startsWith('ucat_')) { setCatEdit(null); return; }
    const ov = { ...labelOverrides };
    delete ov[catEdit.key];
    setLabelOverrides(ov);
    saveLabelOverrides(gameId, ov);
    setCatEdit(null);
    toast.ok('已恢复默认名', 1200);
  }, [catEdit, labelOverrides, gameId]);

  const addCat = useCallback(() => {
    const name = catNew.trim();
    if (!name) { toast.warn('分类名不能为空'); return; }
    const key = makeUserCatKey(name);
    const cats = [...userCats, { key, label: name }];
    setUserCats(cats);
    saveUserCats(gameId, cats);
    // 新栏排到最后，但不排在「未分类」后面 —— 未分类永远是兜底栏
    const next = [...catOrder];
    const at = next.indexOf(UNCATEGORIZED);
    if (at < 0) next.push(key); else next.splice(at, 0, key);
    saveOrder(next);
    setCatNew('');
    setShowCatNew(false);
    // ★ 新栏是空的 —— 不给直达入口，用户得自己想起来去模板页分任务，
    //   多数人想不起来，于是"新建栏目"看起来就是个没用的按钮。
    setNewCatHint({ key, label: name });
    toast.ok(`已新建栏目「${name}」`, 1600);
  }, [catNew, userCats, catOrder, saveOrder, gameId]);

  const deleteCat = useCallback((k: string, label: string, n: number) => {
    // ★ 「未分类」是兜底栏，删掉它等于把所有列都塞进一个看不见的栏里 —— 直接拒绝。
    if (k === UNCATEGORIZED) { toast.warn('「未分类」是兜底栏，不能删'); return; }
    const isUser = k.startsWith('ucat_');
    // ★ 删的是"栏目"，不是任务：只影响显示，列并入「未分类」，一条数据都不丢。
    if (n > 0 && !window.confirm(
      `删除栏目「${label}」？\n\n它下面的 ${n} 列**不会丢** —— 会并进「未分类」栏继续显示。\n（只是不再单独成栏，可随时在下方「＋ 新建栏目」重建）`,
    )) return;
    if (!n && !window.confirm(`删除空栏目「${label}」？`)) return;
    if (isUser) {
      // 自建分类：从登记表里摘掉（它已经没有列，或列已并入未分类）
      const cats = userCats.filter((c) => c.key !== k);
      setUserCats(cats);
      saveUserCats(gameId, cats);
      const ov = { ...labelOverrides };
      delete ov[k];
      setLabelOverrides(ov);
      saveLabelOverrides(gameId, ov);
    } else {
      // 内置分类：只能"隐藏"，键名要留给 seed 数据与迁移守卫
      const nx = new Set(hiddenCats);
      nx.add(k);
      setHiddenCats(nx);
      saveHiddenCats(gameId, nx);
    }
    // 隐藏/删除后从折叠态与顺序里撤下来，避免留下一个点不动的空气按钮
    const nxCol = new Set(collapsed);
    nxCol.delete(k);
    setCollapsed(nxCol);
    saveOrder(catOrder.filter((x) => x !== k));
    setNewCatHint((h) => (h && h.key === k ? null : h));
    toast.ok(isUser ? `已删除栏目「${label}」` : `已隐藏栏目「${label}」`, 1600);
  }, [userCats, labelOverrides, hiddenCats, collapsed, catOrder, saveOrder, gameId]);

  /** 当前可见的**全局**列下标（顺序即显示顺序） */
  /** ★ v4.94.0：显示已收起的「确认不产银两袋」的副本（run_mode='yieldless'） */
  const [showDisabled, setShowDisabled] = useState(false);

  const visibleCols = useMemo(() => {
    if (!data) return [] as number[];
    const cats = data.headline_categories ?? [];
    const modes = data.headline_run_modes ?? [];
    const rank = (k: string) => {
      const i = catOrder.indexOf(k);
      return i < 0 ? catOrder.length : i;
    };
    const out: number[] = [];
    for (let i = 0; i < data.headlines.length; i++) {
      if (collapsed.has(catOf(cats[i], { hidden: hiddenCats }))) continue;
      // ★ v4.94.0：确认不再产出银两袋的副本默认收起，开关打开才回来。
      //   **不是归档**——它还在库里、历史记录也完整，只是不再占搬砖清单的位置。
      if (!showDisabled && modes[i] === 'yieldless') continue;
      out.push(i);
    }
    // ★ v4.74.4：先按用户排的**分类顺序**，同分类内保持栏位自身的顺序（sort_order）。
    //   Array.prototype.sort 在现代引擎里是稳定的，所以"同分类内不乱"是语言保证的，
    //   不需要再自己带一份原始下标。
    return out.sort((a, b) => {
      const d =
        rank(catOf(cats[a], { hidden: hiddenCats })) -
        rank(catOf(cats[b], { hidden: hiddenCats }));
      return d !== 0 ? d : a - b;
    });
  }, [data, collapsed, catOrder, hiddenCats, showDisabled]);

  /** 折叠后的显示向量：列头 / 分类 / 每行 cells 同源切片 */
  const view = useMemo(() => {
    if (!data) {
      return { headlines: [] as string[], categories: [] as (string | null)[], rowCells: null };
    }
    const idx = visibleCols;
    return {
      headlines: idx.map((i) => data.headlines[i]),
      categories: idx.map((i) => data.headline_categories?.[i] ?? null),
      /** ★ v4.71.0：与 headlines 同源切片的「本周期角色级次数上限」视图。
       *  列头据此显示「周限 N 次」、单元格显示「已领 (1/N)」。 */
      limits: idx.map((i) => data.headline_limits?.[i] ?? null) as (TaskLimitView | null)[],
      /** ★ v4.94.0：与 headlines 同源切片的运行策略档（列头/格子据此判断是否已跳过） */
      runModes: idx.map((i) => data.headline_run_modes?.[i] ?? null) as (string | null)[],
      rowCells: (cells: CheckCell[]) =>
        idx.map(
          (i) =>
            cells[i] ?? {
              template_id: 0,
              done: false,
              runs: 0,
              skip_reason: null,
              manual: false,
            },
        ),
    };
  }, [data, visibleCols]);

  /**
   * 参与折叠的栏（有数据的才算，避免出现点了没反应的空气按钮）。
   * ★ v4.74.6：两条新增规则 ——
   *   ① 被删/隐藏的栏不出现在 chips 里（它的列已经并进「未分类」）；
   *   ② 用户**自建**的栏即使还没有任何列也要显示，否则点完「新建」看不到结果，
   *      用户只会以为按钮没生效。内置空栏仍然不显示（那只是"这款游戏没这类任务"）。
   */
  const catChips = useMemo(() => {
    if (!data) return [] as { key: string; label: string; n: number }[];
    const m = new Map<string, number>();
    for (const c of data.headline_categories ?? []) {
      const k = catOf(c, { hidden: hiddenCats });
      m.set(k, (m.get(k) ?? 0) + 1);
    }
    const userKeys = new Set(userCats.map((c) => c.key));
    const ordered = catOrder.filter(
      (k) => !hiddenCats.has(k) && (m.has(k) || userKeys.has(k)),
    );
    return ordered.map((k) => ({
      key: k,
      label: catLabel(k, { userCats, overrides: labelOverrides }),
      n: m.get(k) ?? 0,
    }));
  }, [data, catOrder, hiddenCats, userCats, labelOverrides]);

  /**
   * 分类拖拽落点（★ v4.74.8 迁到统一引擎 useSortable）。
   * 分类是横向排列的一排 chips：`touch-action: pan-y` 让横拖归我们、竖滚归浏览器，
   * 触屏上也能整栏拖动（HTML5 DnD 在触屏上根本不派发 drag 事件）。
   */
  const catSrt = useSortable({
    items: catChips,
    enabled: catChips.length >= 2,
    onMove: (from, to) => {
      if (from === to) return;
      const next = [...catOrder];
      const a = next.indexOf(catChips[from].key);
      const b = next.indexOf(catChips[to].key);
      if (a < 0 || b < 0) return;
      const [moved] = next.splice(a, 1);
      next.splice(b, 0, moved);
      saveOrder(next);
    },
  });

  const hiddenCols = (data?.headlines.length ?? 0) - visibleCols.length;

  /** ★ v4.17.0（P1-1）：列控制的首次引导。
   *  功能其实一直在（下方那排「显示列」chips + localStorage 持久化），
   *  产品侧一度把它记成"功能缺失"，实测不是 —— 真正的缺口是**看不懂**：
   *  入口原来叫「分栏」，新用户不知道那就是控制"显示哪些列"的开关；
   *  而收起一列后完成度会从 40% 跳到 90%（分母变了），用户不知道该怀疑哪一边。
   *  所以这里补一条一次性说明，点「知道了」后不再出现（仅显示偏好，落 localStorage）。 */
  const COLS_HINT_KEY = 'brickdeck.checklist.colsHinted.v1';
  const [colsHinted, setColsHinted] = useState<boolean>(() => {
    try { return localStorage.getItem(COLS_HINT_KEY) === '1'; } catch { return false; }
  });
  const dismissColsHint = useCallback(() => {
    setColsHinted(true);
    try { localStorage.setItem(COLS_HINT_KEY, '1'); } catch { /* 写不进也不阻塞 */ }
  }, []);

  const toggleCat = useCallback((k: string) => {
    setCollapsed((prev) => {
      const nx = new Set(prev);
      if (nx.has(k)) nx.delete(k); else nx.add(k);
      return nx;
    });
  }, []);

  /**
   * ★ 周限配额池状态（跨副本共享）。
   *
   * 用户原话：「银两袋每周上限 10 个，**打满后其余副本不再产出**，
   *   须在软件中明确反映该上限机制」。
   * 这一条**不随周期页签变化** —— 池是周口径，而池里的动作既有每日（普通本）
   * 也有每周（困难本），挂在某个周期页签下会让用户在另一个页签里看不到它。
   * 取不到就显示"取不到"，**绝不当成 0**：把失败画成"你没拿过"等于骗用户。
   */
  const [quota, setQuota] = useState<QuotaStatus[] | null>(null);
  const [quotaErr, setQuotaErr] = useState(false);
  const loadQuota = useCallback(async () => {
    try {
      const q = await invoke<QuotaStatus[]>('quota_status', { gameId });
      setQuota(q);
      setQuotaErr(false);
    } catch {
      setQuota(null);
      setQuotaErr(true);
    }
  }, [gameId]);
  // ★ v4.147.0：去掉 data 依赖。池是周口径，与当前周期/矩阵数据无关；
  //   旧依赖让每次打卡后 load() 更新 data 都再触发一次 quota_status IPC
  //   （而写操作本身已经在 writeBatch/batchRow 等处显式 loadQuota 过了）。
  //   loadQuota 已依赖 gameId，切游戏仍会自动重拉。
  useEffect(() => { void loadQuota(); }, [loadQuota]);

  const rows = useMemo(() => {
    if (!data) return [];
    let arr = data.rows;
    if (accountId > 0) arr = arr.filter((r) => r.account_id === accountId);
    // ★ 「只看未完成」按**可见列**判断：折叠了普通本，就不该因为普通本没打而把角色列出来
    if (onlyUndone) {
      // ★ v4.94.0：「已跳过」不是待办（打了也不给袋子），
      //   不排除的话，只剩跳过项的角色会一直挂在"未完成"里 —— 又是虚假待办。
      arr = arr.filter(
        (r) => visibleCols.some((i) => !r.cells[i].done && r.cells[i].skip_reason == null),
      );
    }
    if (kw.trim()) {
      const k = kw.trim().toLowerCase();
      arr = arr.filter(
        (r) =>
          r.character_name.toLowerCase().includes(k) ||
          r.account_label.toLowerCase().includes(k),
      );
    }
    return arr;
  }, [data, accountId, onlyUndone, kw, visibleCols]);

  /**
   * ★ v4.73.4：角色 id → 在 `rows` 中的**全局**下标，O(1) 查表。
   *
   * 分组模式下，每个 Matrix 只渲染本账号的行（本地 ri），
   * 但 onCell/onRow 拿到的是 `rows`（= 全局过滤后数组）的下标。
   * 旧写法在 Matrix 内部对每个格子调 `rows.findIndex(...)` 做换算
   * （见 v4.73.4 对 Matrix 的注释），是 O(行×列) 的线性查找。
   * 这里预建一次 Map，Matrix 的 localToGlobal 改成 `globalByChar.get(id)`。
   */
  /**
   * ★ v4.94.0：手动开启 / 交回自动策略（"本周仍要打"）。
   *
   * 🔴 为什么这是**覆盖**而不是"记一次完成"：
   *   跳过的格子本来就没打。点它若记成完成，账上就多了一笔没发生过的事，
   *   收益汇总与完成率都会跟着掺水 —— 那正是本项目最忌的"界面在说谎"。
   *   覆盖只是告诉软件"这条本周别替我跳过"，打没打仍由用户自己打卡决定。
   *
   * ★ 只在本周期生效：cycle_key 一变（跨过重置点）覆盖行自动不匹配，
   *   下周回到长期策略，不需要用户来还原 —— 也不该需要。
   */
  const doOverride = useCallback(
    async (rowIdx: number, colIdx: number, enable: boolean) => {
      if (!data) return;
      const row = rows[rowIdx];
      const tpl = data.template_ids[colIdx];
      if (!row) {
        toast.err(`操作失败：定位不到第 ${rowIdx + 1} 行的角色（刚改过筛选？刷新后再试）`);
        return;
      }
      if (tpl == null) {
        toast.err(`操作失败：定位不到第 ${colIdx + 1} 列的任务（刚折叠过栏目？刷新后再试）`);
        return;
      }
      try {
        await invoke('set_task_override', {
          req: {
            template_id: tpl,
            character_id: row.character_id,
            cycle_key: data.cycle_key,
            enable,
          },
        });
        toast.ok(
          enable
            ? `${row.character_name} · ${data.headlines[colIdx]}：本周手动开启，不再自动跳过`
            : `${row.character_name} · ${data.headlines[colIdx]}：已交回自动策略`,
        );
        await load({ silent: true });
      } catch (e) {
        toast.err(`操作失败：${String(e)}`);
      }
    },
    [data, rows, load],
  );

  const globalByChar = useMemo(() => {
    const m = new Map<number, number>();
    rows.forEach((r, i) => m.set(r.character_id, i));
    return m;
  }, [rows]);

  /**
   * ★ v4.74.8：一键恢复默认角色顺序。
   * 默认顺序 = 同账号内按 id 升序 —— 等价于"从没手动排过"时的
   * `ORDER BY a.label, sort_order(=0), ch.id`。所以不必新写后端命令，
   * 把 id 升序提交一次 reorder_characters 即可（同一落库通道，幂等）。
   * 不传 accountId = 全部账号（平铺模式）。
   */
  const restoreRowOrder = useCallback(
    async (accountId?: number) => {
      const cur = dataRef.current;
      if (!cur) return;
      if (reorderBusyRef.current) return;
      const ids = cur.rows
        .filter((r) => (accountId != null ? r.account_id === accountId : true))
        .sort((a, b) => a.character_id - b.character_id)
        .map((r) => r.character_id);
      if (ids.length < 2) { toast.info('角色太少，没有可恢复的顺序'); return; }
      reorderBusyRef.current = true;
      try {
        await invoke('reorder_characters', { ids });
        await load({ silent: true });
        toast.ok('已恢复默认顺序', 1400);
      } catch (e) {
        toast.err(`恢复默认顺序失败：${e}`);
      } finally {
        reorderBusyRef.current = false;
      }
    },
    [load],
  );

  // ── v4.74.7 行（角色名）排序：父级统一落库 ─────────────────────
  // 为什么矩阵里排序要落库而不是存 localStorage：角色顺序是**清单本身**
  // 的一部分（哪个号先刷），跟数据库备份走；而且「角色名录」页早就用
  // characters.sort_order + reorder_characters 管顺序 —— 矩阵复用同一列，
  // 两页天然一致，不存在"矩阵排了、名录没变"的分裂。
  const dataRef = useRef(data); dataRef.current = data;
  const rowsRef = useRef(rows); rowsRef.current = rows;
  const reorderBusyRef = useRef(false);

  const reorderRows = useCallback(
    async (fromGri: number, toGri: number, kind: 'drag' | 'swap') => {
      // 快速连续拖动：上一条还没落库前忽略本次（本地 sqlite 写入是毫秒级，窗口极小；
      // 与「角色名录」的 persistOrder 同一防抖策略 —— 半套顺序比旧顺序更糟）
      if (reorderBusyRef.current) return;
      const cur = dataRef.current;
      const vis = rowsRef.current;
      const fr = vis[fromGri];
      const tr = vis[toGri];
      if (!cur || !fr || !tr || fr.character_id === tr.character_id) return;
      if (fr.account_id !== tr.account_id) {
        // 与名录同一规则：跨账号不是排序，是把角色塞进别的区服 —— 数据错误
        toast.warn('只能在同一账号（区服）内调整顺序');
        return;
      }
      // ★ 在**完整顺序**（data.rows，未过滤）上做移动，再换算 ——
      //   「只看未完成」/ 搜索开着时可见列表是子集，直接在子集上换位
      //   会把"隔着被滤行"的两行当成相邻，落库顺序就错了。
      const full = cur.rows;
      const fi = full.findIndex((x) => x.character_id === fr.character_id);
      let ti = full.findIndex((x) => x.character_id === tr.character_id);
      if (fi < 0 || ti < 0) return;
      const next = [...full];
      if (kind === 'swap') {
        const tmp = next[fi]; next[fi] = next[ti]; next[ti] = tmp;
      } else {
        const [moved] = next.splice(fi, 1);
        if (fi < ti) ti -= 1; // 先删后插：删除点在目标之前时目标下标左移一位
        next.splice(ti, 0, moved);
      }
      reorderBusyRef.current = true;
      setFocus(null); // 行号全变了：旧焦点会高亮到别的角色头上，直接清掉
      setData({ ...cur, rows: next }); // 乐观更新：新顺序立即上屏
      try {
        // 只提交**本账号**的角色 id（新顺序）：其余账号的 sort_order 不动，
        // reorder_characters 按 0..n 重新编号 —— 组内相对顺序即所见图序
        const ids = next
          .filter((x) => x.account_id === fr.account_id)
          .map((x) => x.character_id);
        await invoke('reorder_characters', { ids });
        await load({ silent: true }); // 回读落库结果 —— 只看前端 state 等于自己证明自己
        toast.ok('顺序已保存', 1200);
      } catch (e) {
        toast.err(`排序保存失败：${e}`);
        await load({ silent: true }); // 失败：回滚到库里的真顺序，不让界面说谎
      } finally {
        reorderBusyRef.current = false;
      }
    },
    [load],
  );

  /**
   * ★ v4.49.4：**未筛选前**的角色总数。
   *
   * 为什么要单独拿一个：`rows.length === 0` 同时表示三种完全不同的情况，
   * 而旧的空态把它们全说成「这个游戏还没有『每日』任务」——
   * 真库里 DNF 是「6 个账号、0 个角色、3 条每日任务」，那句话**是假的**：
   * 任务是有的，缺的是角色（矩阵的一行就是一个角色）。
   * ⇒ 没有这个数就区分不了「真的没有角色」和「被筛选筛没了」。
   */
  const totalChars = data?.rows.length ?? 0;
  /** 当前选中的账号在这款游戏下到底有没有角色（账号筛选也可能把矩阵筛空） */
  const acctHasChar =
    accountId <= 0 || (data?.rows.some((r) => r.account_id === accountId) ?? false);

  /** 送进 Matrix 的行：cells 已按可见列切片（与 headlines / colMap 同源） */
  const dispRows = useMemo(() => {
    if (!view.rowCells) return [] as Row[];
    return rows.map((r) => {
      const cells = view.rowCells!(r.cells);
      return {
        ...r,
        cells,
        done_count: cells.filter((c) => c.done).length,
        // ★ v4.94.0：与 done_count 同一次切片现算 —— 分开算两遍必然漂移。
        //   分母扣掉它：跳过的副本不该把完成率摊薄成"今天什么都没干"。
        skip_count: cells.filter((c) => !c.done && c.skip_reason != null).length,
      };
    });
  }, [rows, view]);

  const groups = useMemo(() => {
    const m = new Map<number, { label: string; rows: Row[] }>();
    for (const r of dispRows) {
      if (!m.has(r.account_id)) m.set(r.account_id, { label: r.account_label, rows: [] });
      m.get(r.account_id)!.rows.push(r);
    }
    const n = visibleCols.length;
    // ★ v4.73.4：为每个分组预计算**稳定**的 localToGlobal（本地行号 → 全局行号）。
    // 旧写法在 Matrix 调用点写内联箭头 `(lri) => ...`，每次父级重渲染都生成新引用，
    // 击穿 Matrix 的 memo —— 分组模式下整张矩阵随父重渲染（焦点/批量态一变就全重画）。
    // 现闭包捕获稳定的 globalByChar Map（自身由 rows 派生，rows 不变则引用不变），
    // 随 groups 一起 memo：父级因 focus/busy 等非数据态重渲染时，该引用保持恒定，
    // Matrix 的 memo 才真正生效。数据态（rows/dispRows/visibleCols）变化时 groups 重算、
    // 闭包随之重建 —— 这正是 Matrix 该重渲染的时刻，不影响正确性。
    return [...m.entries()].map(([aid, g]) => ({
      account_id: aid,
      label: g.label,
      rows: g.rows,
      // ★ v4.94.0：分母同样扣掉「已跳过」—— 一个角色这周能做的只剩跳过项时，
      //   分组完成率不该显示 0%（那是把"没你的事了"画成"你什么都没干"）。
      done: g.rows.reduce((s, r) => s + r.done_count, 0),
      total: g.rows.length * n - g.rows.reduce((s, r) => s + (r.skip_count ?? 0), 0),
      full: g.rows.filter((r) => r.done_count + (r.skip_count ?? 0) >= n).length,
      localToGlobal: (lri: number) => globalByChar.get(g.rows[lri].character_id) ?? 0,
    }));
  }, [dispRows, visibleCols, globalByChar]);

  // ══════════════════════════════════════════════════════════════
  // ★ v4.75.0：账号（分组）顺序 —— 与角色行同一套引擎、同一套落库纪律
  //
  // 此前账号分组顺序写死在 SQL 的 a.label 字典序，用户改不了。
  // 现在：分组表头可拖拽 / ↑↓ / ↺ 恢复默认，落 accounts.sort_order
  // （reorder_accounts），矩阵、名录、顶部切换器三处同源。
  //
  // ⚠️ 与角色行排序的关键差异：groups 来自 dispRows（**可能被筛选过**），
  //   所以提交的只是可见账号的子集 —— 后端会把没提交的账号接尾补齐
  //   （core::account::reorder_accounts）。前端乐观更新必须**模拟同一结果**：
  //   可见分组按新序 + 被挡掉的分组按原相对序接后，否则回读会和上屏的不一致。
  // ══════════════════════════════════════════════════════════════
  const groupsRef = useRef(groups); groupsRef.current = groups;
  const acctBusyRef = useRef(false);

  const reorderAccountGroups = useCallback(
    async (fromAi: number, toAi: number, kind: 'drag' | 'swap') => {
      if (acctBusyRef.current) return; // 快速连续拖动：上一条没落库前忽略本次
      if (fromAi === toAi) return;
      const cur = dataRef.current;
      const gs = groupsRef.current;
      const fg = gs[fromAi];
      const tg = gs[toAi];
      if (!cur || !fg || !tg) return;

      // 新账号顺序（可见分组的全序 —— 筛选口径与 groups 同源）
      const order = gs.map((g) => g.account_id);
      if (kind === 'swap') {
        const tmp = order[fromAi]; order[fromAi] = order[toAi]; order[toAi] = tmp;
      } else {
        const [moved] = order.splice(fromAi, 1);
        order.splice(toAi, 0, moved);
      }

      // 乐观更新：按新账号分块顺序重排 data.rows（组内角色相对顺序不动），
      // 不可见账号的块按原相对顺序接在后面 —— 与后端补齐口径一致。
      const byAcct = new Map<number, Row[]>();
      for (const r of cur.rows) {
        if (!byAcct.has(r.account_id)) byAcct.set(r.account_id, []);
        byAcct.get(r.account_id)!.push(r);
      }
      const visible = new Set(order);
      const nextRows: Row[] = [];
      for (const aid of order) nextRows.push(...(byAcct.get(aid) ?? []));
      const tail = new Set<number>();
      for (const r of cur.rows) {
        if (visible.has(r.account_id) || tail.has(r.account_id)) continue;
        tail.add(r.account_id);
        nextRows.push(...(byAcct.get(r.account_id) ?? []));
      }

      acctBusyRef.current = true;
      setData({ ...cur, rows: nextRows });
      try {
        await invoke('reorder_accounts', { gameId, ids: order });
        await load({ silent: true }); // 回读落库结果 —— 只看前端 state 等于自己证明自己
        toast.ok('账号顺序已保存', 1200);
      } catch (e) {
        toast.err(`账号排序保存失败：${e}`);
        await load({ silent: true }); // 失败：回滚到库里的真顺序，不让界面说谎
      } finally {
        acctBusyRef.current = false;
      }
    },
    [gameId, load],
  );

  /** ★ v4.75.0：账号分组恢复默认顺序（按 id 升序 = 没手动排过时的顺序） */
  const restoreAccountOrder = useCallback(async () => {
    const gs = groupsRef.current;
    if (gs.length < 2) { toast.info('账号分组太少，没有可恢复的顺序'); return; }
    if (acctBusyRef.current) return;
    acctBusyRef.current = true;
    try {
      await invoke('reorder_accounts', {
        gameId,
        ids: gs.map((g) => g.account_id).sort((a, b) => a - b),
      });
      await load({ silent: true });
      toast.ok('账号顺序已恢复默认', 1200);
    } catch (e) {
      toast.err(`恢复默认顺序失败：${e}`);
    } finally {
      acctBusyRef.current = false;
    }
  }, [gameId, load]);

  /**
   * 账号分组拖拽（★ v4.75.0）。
   * ★ ns='acct'：分组层与角色行层嵌套，必须用不同属性名分区 ——
   *   共用 data-sort-idx 的话，拖分组时指针经过角色行会命中行的下标，
   *   外层引擎拿着内层下标换位，顺序当场错乱。
   * ★ canMove 恒 true：同一游戏内的账号分组任意换位都合法
   *   （跨游戏根本不在同一个 groups 里）。
   */
  const acctSrt = useSortable({
    items: groups,
    enabled: grouped && groups.length >= 2,
    ns: 'acct',
    canMove: () => true,
    onMove: (a, b) => { void reorderAccountGroups(a, b, 'drag'); },
  });

  /**
   * ★ v4.49.3：账号级任务按账号分组。
   *
   * 过滤口径**故意与矩阵同源**：
   *   · 账号筛选（accountId > 0）—— 选了账号就只看这个账号，与矩阵行一致；
   *   · 关键词 kw —— 搜索是整页的，账号名或任务名命中都算；
   *   · 只看未完成 —— 与矩阵行为一致（矩阵也是整行消失）。
   * 不同源的话，用户点「只看未完成」后会看到下方还挂着一堆已完成的账号级任务，
   * 那又是一处"界面在说谎"。
   */
  const levelGroups = useMemo(() => {
    if (!data) return [] as { account_id: number; label: string; items: AccountLevelItem[] }[];
    let arr = data.account_level;
    if (accountId > 0) arr = arr.filter((x) => x.account_id === accountId);
    if (onlyUndone) arr = arr.filter((x) => !x.done);
    if (kw.trim()) {
      const k = kw.trim().toLowerCase();
      arr = arr.filter(
        (x) => x.name.toLowerCase().includes(k) || x.account_label.toLowerCase().includes(k),
      );
    }
    const m = new Map<number, { account_id: number; label: string; items: AccountLevelItem[] }>();
    for (const x of arr) {
      if (!m.has(x.account_id)) {
        m.set(x.account_id, { account_id: x.account_id, label: x.account_label, items: [] });
      }
      m.get(x.account_id)!.items.push(x);
    }
    return [...m.values()];
  }, [data, accountId, onlyUndone, kw]);

  /** 账号级任务的完成计数（只统计**筛选后**可见的那些，与上面同源） */
  const levelStat = useMemo(() => {
    const all = levelGroups.flatMap((g) => g.items);
    return { done: all.filter((x) => x.done).length, total: all.length };
  }, [levelGroups]);

  const stats = useMemo(() => {
    if (!data) return { total: 0, done: 0, chars: 0, full: 0 };
    const arr = accountId > 0 ? data.rows.filter((r) => r.account_id === accountId) : data.rows;
    const n = visibleCols.length;
    const cells = arr.length * n;
    // ★ 完成度按**可见列**算，并把被折叠的列数一并显示出来 ——
    //   否则"折起普通本后完成度从 40% 跳到 90%"会被当成 bug。
    const done = arr.reduce((s, r) => s + visibleCols.filter((i) => r.cells[i].done).length, 0);
    const full = arr.filter((r) => visibleCols.every((i) => r.cells[i].done)).length;
    return { total: cells, done, chars: arr.length, full };
  }, [data, accountId, visibleCols]);

  /** 点格子：已完成 → 撤销；未完成 → 记录。
   *
   * ★ v4.73.0：**次数型任务**（本周期角色级上限 > 1 次，如烽行险道每周 10 次）
   *   不再「点了就记 1 次」，而是弹完成对话框 —— 让用户填「本次打了几回」。
   *   旧行为下打了 3 次也只能记 1 次（唯一索引一周期一行），
   *   矩阵显示 1/10，第 2、3 次被静默跳过 —— 那就是「每周 10 次打卡栏不对劲」的来历。
   *   撤销仍走原路（点了就撤），不因次数型而变。 */
  /**
   * ★ v4.73.4：useCallback 稳住引用（它是 Matrix 的 onCell，不稳住 memo 白挂）。
   *   依赖：data / rows 两个会变的派生数据；writeBatch / load / loadEarnings /
   *   loadQuota 都已稳定；setBusy / setDlg 是 setState，稳定。
   */
  const toggle = useCallback(
    async (rowIdx: number, colIdx: number) => {
      if (!data) return;
      const row = rows[rowIdx];
      const tpl = data.template_ids[colIdx];
      // ★ 2026-10-19 用户报障「打卡点了没反应」排查后补的防御：
      //   下标越界时旧代码走 `row.cells[colIdx]` 抛 TypeError，
      //   而 onClick 没有承接 → 未处理的 Promise rejection →
      //   界面毫无变化、控制台报一句没人看的错。用户看到的就是"点了没反应"。
      //   宁可说清楚"哪一行/列找不到"，也不要静默。
      if (!row) {
        toast.err(`打卡失败：定位不到第 ${rowIdx + 1} 行的角色（刚改过筛选或排序？刷新后再试）`);
        return;
      }
      if (tpl == null) {
        toast.err(`打卡失败：定位不到第 ${colIdx + 1} 列的任务（刚折叠过栏目？刷新后再试）`);
        return;
      }
      const wasDone = row.cells[colIdx].done;
      const lim = data.headline_limits?.[colIdx] ?? null;
      if (!wasDone && lim && lim.max != null && lim.max > 1) {
        // 次数型：开对话框（次数 + 产出一起填）
        setDlg({
          templateId: tpl,
          taskName: data.headlines[colIdx],
          accountId: row.account_id,
          characterId: row.character_id,
          characterName: row.character_name,
          limitMax: lim.max,
          limitUnit: lim.unit ?? '次',
          limitNote: lim.note ?? null,
        });
        return;
      }
      const key = row.character_id * 10000 + colIdx;
      setBusy(key);
      try {
        if (wasDone) {
          await invoke('delete_today_completion', {
            templateId: tpl,
            characterId: row.character_id,
            accountId: row.account_id,
            cycleKey: data.cycle_key,
          });
        } else {
          // ★ 走批量命令（这里就是 1 条）：产出值由后端填，不再传空数组
          const r = await writeBatch([
            { template_id: tpl, account_id: row.account_id, character_id: row.character_id },
          ]);
          // ★ 2026-10-19 用户报障「打卡点了没反应」的根因修复之二：
          //   原门控是 `need_confirm > 0`，于是「本周期已经记过、被幂等跳过」
          //   时一句提示都没有 —— 格子看着没动、也没有 toast，用户只能反复点。
          //   改成「结果里有任何需要说明的事就讲出来」；纯成功
          //   （written>0 且无需任何说明）仍保持安静，不打扰高频操作。
          if (r) {
            const needTell =
              r.skipped > 0 ||
              r.failed > 0 ||
              r.no_data > 0 ||
              r.need_confirm > 0 ||
              (r.rate_missing?.length ?? 0) > 0;
            if (r.written === 0 && r.skipped > 0) {
              // 什么都没写进去，且唯一原因是记过 —— 必须说清"不是坏了"
              toast.info(
                `${row.character_name} · ${data.headlines[colIdx]}：本周期已经记过了，不重复记`,
              );
            } else if (needTell) {
              toast.info(
                batchToast(r, `${row.character_name} · ${data.headlines[colIdx]} 已记账`),
              );
            }
          }
        }
        // ★ v4.88.0：单格勾选改为乐观本地更新——只翻这一格、其余行引用不变，
        //   界面瞬时响应、不再等整表 today_checklist 重拉（原 load({silent:true}) 每次都全量重拉）。
        //   收益面板（loadEarnings/loadQuota）仍需后台刷新；失败由下方 catch 回退整表 load 校正。
        //
        // ★★★ v4.89.2 真 bug 修复：乐观更新必须按 character_id 定位行 ★★★
        //   rowIdx 是「过滤后 rows」的下标（按账号/只看未完成/搜索过滤过），
        //   而 cur.rows 是 today_checklist 返回的**全量**角色列表。
        //   旧代码直接 `next[rowIdx]` —— 按账号筛选时 rows 只有 3 行，
        //   cur.rows 却有 18 行，于是点「角色庚」(rowIdx=0) 翻到的是「角色丁」(全局 0)。
        //   后果：**账记对了**（写入用的是过滤后的 row，character_id 正确），
        //   但**格子亮错行** —— 用户点的格子永远不亮，再点还提示「本周期已经记过了」，
        //   这就是「打卡点了没反应」的真正形态；取消筛选后还会看到别人头上多了个勾。
        setData((cur) => {
          if (!cur) return cur;
          const gi = cur.rows.findIndex((r) => r.character_id === row.character_id);
          if (gi < 0) return cur;
          const next = cur.rows.slice();
          const grow = next[gi];
          if (!grow) return cur;
          const cells = grow.cells.slice();
          const c = cells[colIdx];
          if (!c) return cur;
          const done = !c.done;
          cells[colIdx] = { ...c, done, runs: done ? Math.max(1, c.runs) : 0 };
          next[gi] = {
            ...grow,
            cells,
            done_count: cells.filter((x) => x.done).length,
          };
          return { ...cur, rows: next };
        });
        loadEarnings();
        loadQuota();
      } catch (e) { toast.err(String(e)); await load(); }
      setBusy(null);
    },
    [data, rows, writeBatch, load, loadEarnings, loadQuota],
  );

  /**
   * ★ v4.73.4：useCallback 稳住（Matrix 的 onRow / onRowUndo 共用底层引用族）。
   * 依赖：data / rows / visibleCols（三者决定补哪些格）；writeBatch / load 族稳定。
   */
  const batchRow = useCallback(
    async (rowIdx: number) => {
      if (!data) return;
      const r = rows[rowIdx];
      // ★ 只补**可见**列：折叠起来的普通本不该被顺手打上勾
      // ★ v4.94.0：同时排除「已跳过」的格子。
      //   跳过的副本本来就没打，批量补齐把它记成完成就是掺水；
      //   用户真要打，点那一格的「本周仍要打」即可。
      const targets: Target[] = visibleCols
        .filter((ci) => !r.cells[ci].done && r.cells[ci].skip_reason == null)
        .map((ci) => ({
          template_id: data.template_ids[ci],
          account_id: r.account_id,
          character_id: r.character_id,
        }));
      if (targets.length === 0) return;
      setBatchBusy(`r${r.character_id}`);
      try {
        const res = await writeBatch(targets);
        if (res) {
          toast.ok(batchToast(res, r.character_name));
          await load({ silent: true });
          await loadEarnings();
          await loadQuota();
        }
      } catch (e) { toast.err(String(e)); }
      setBatchBusy(null);
    },
    [data, rows, visibleCols, writeBatch, load, loadEarnings, loadQuota],
  );

  /** 整个账号一键全清（只补可见列） */
  const batchAccount = async (aid: number, label: string) => {
    if (!data) return;
    const g = groups.find((x) => x.account_id === aid);
    if (!g) return;
    const targets: Target[] = [];
    for (const r of g.rows) {
      visibleCols.forEach((ci) => {
        if (r.cells[ci].done) return;
        targets.push({
          template_id: data.template_ids[ci],
          account_id: r.account_id,
          character_id: r.character_id,
        });
      });
    }
    if (targets.length === 0) { toast.info(`${label} 已经全部记完`); return; }
    setBatchBusy(`a${aid}`);
    try {
      const res = await writeBatch(targets);
      if (res) {
        toast.ok(batchToast(res, label));
        await load({ silent: true });
        await loadEarnings();
        await loadQuota();
      }
    } catch (e) { toast.err(String(e)); }
    setBatchBusy(null);
  };

  /**
   * 整列补齐：这个任务下所有还没做的角色一次性标记。
   *
   * ★ 为什么需要：有些本是"所有号都要刷一遍"的，一个个点 106 次太蠢。
   *   但反过来也正因如此，这个操作影响面大 ——
   *   所以在按钮 title 里写清楚范围，并且只对「未完成」的格子下手，
   *   已经打了卡的不会被重复写。
   */
  /**
   * ★ v4.73.4：useCallback 稳住（Matrix 的 onCol / onColUndo 共用）。
   * 依赖：data / rows（决定哪些角色要补）；writeBatch / load 族稳定。
   */
  const batchCol = useCallback(
    async (colIdx: number) => {
      if (!data) return;
      const tpl = data.template_ids[colIdx];
      const name = data.headlines[colIdx];
      // ★ v4.94.0：与 batchRow 同口径 —— 跳过态不进批量补齐
      const targets: Target[] = rows
        .filter((r) => !r.cells[colIdx].done && r.cells[colIdx].skip_reason == null)
        .map((r) => ({
          template_id: tpl,
          account_id: r.account_id,
          character_id: r.character_id,
        }));
      if (targets.length === 0) { toast.info('这项所有角色都已完成'); return; }
      setBatchBusy(`c${colIdx}`);
      try {
        const res = await writeBatch(targets);
        if (res) {
          toast.ok(batchToast(res, `「${name}」`));
          await load({ silent: true });
          await loadEarnings();
          await loadQuota();
        }
      } catch (e) { toast.err(String(e)); }
      setBatchBusy(null);
    },
    [data, rows, writeBatch, load, loadEarnings, loadQuota],
  );

  /**
   * ★ 批量撤销：**与 writeBatch 对称**的另一半。
   * 走同一个 `undo_completion_batch`，周期键由后端按同一套规则算 ——
   * 前端绝不自己拼周期键（那是"两处真源"，迟早出现撤不掉）。
   */
  const undoBatch = async (targets: Target[]): Promise<{ removed: number; missing: number } | null> => {
    if (targets.length === 0) return null;
    return await invoke<{ removed: number; missing: number; cycle_key: string }>(
      'undo_completion_batch',
      { req: { cycle, targets } },
    );
  };

  const afterUndo = async (r: { removed: number; missing: number } | null) => {
    if (!r) return;
    toast.ok(
      `已撤销 ${r.removed} 项` +
        (r.missing > 0 ? ` · ${r.missing} 项本来就没记过` : ''),
    );
    await load({ silent: true });
    await loadEarnings();
    await loadQuota();
  };

  // ══════════════════════════════════════════════════════════════════
  // ★ v4.49.3 账号级任务打卡
  //
  // 为什么以前打不了：这一块渲染出来的是**纯 <span>** —— 没有 onClick、
  // 没有 button、没有键盘入口。它长得像打卡清单，但点不动。
  // 属于本项目最忌讳的那一族：不报错、不崩溃，功能从不发生。
  //
  // 为什么不用新增 IPC：后端 `record_completion_batch` / `undo_completion_batch`
  // 早就支持 `character_id: null`（earnings.rs 里对 Some / None 各写了一条 SQL，
  // `already_recorded` 也分了支）。缺的从来不是后端能力，是**没有任何界面调用它**。
  // 所以这里复用既有的 writeBatch / undoBatch，一个字节的 Rust 都不用改。
  // ══════════════════════════════════════════════════════════════════

  /** 点账号级任务：未完成 → 记账；已完成 → 撤销。与矩阵点格子同一个交互模型。 */
  const toggleAccountLevel = async (x: AccountLevelItem) => {
    const key = `L${x.account_id}_${x.template_id}`;
    setBatchBusy(key);
    try {
      if (x.done) {
        const r = await undoBatch([
          { template_id: x.template_id, account_id: x.account_id, character_id: null },
        ]);
        await afterUndo(r);
      } else {
        const r = await writeBatch([
          { template_id: x.template_id, account_id: x.account_id, character_id: null },
        ]);
        if (r) {
          toast.ok(batchToast(r, `${x.account_label} · ${x.name}`));
          await load({ silent: true });
          await loadEarnings();
          await loadQuota();
        }
      }
    } catch (e) { toast.err(String(e)); }
    setBatchBusy(null);
  };

  /** 单个账号的账号级任务一键补齐（只补未完成的） */
  const batchAccountLevel = async (
    aid: number,
    label: string,
    items: AccountLevelItem[],
  ) => {
    const targets: Target[] = items
      .filter((x) => !x.done)
      .map((x) => ({
        template_id: x.template_id,
        account_id: x.account_id,
        character_id: null,
      }));
    if (targets.length === 0) { toast.info(`${label} 的账号级任务已经全部记完`); return; }
    setBatchBusy(`LA${aid}`);
    try {
      const r = await writeBatch(targets);
      if (r) {
        toast.ok(batchToast(r, `${label} · 账号级`));
        await load({ silent: true });
        await loadEarnings();
        await loadQuota();
      }
    } catch (e) { toast.err(String(e)); }
    setBatchBusy(null);
  };

  /**
   * ★ v4.73.4：useCallback 稳住（Matrix 的 onRowUndo）。
   * 依赖：data / rows / visibleCols（决定撤哪些格）。
   */
  const undoRow = useCallback(
    (rowIdx: number) => {
      const r = rows[rowIdx];
      if (!data || !r) return;
      const targets: Target[] = visibleCols
        .filter((ci) => r.cells[ci].done)
        .map((ci) => ({
          template_id: data.template_ids[ci],
          account_id: r.account_id,
          character_id: r.character_id,
        }));
      if (targets.length === 0) { toast.info(`${r.character_name} 没有已完成的项`); return; }
      setConfirmUndo({
        title: `撤销 ${r.character_name} 的完成记录`,
        desc: `将撤销该角色在本页可见的 ${targets.length} 项完成记录（含自动检测勾上的）。被折叠的分类不受影响。`,
        targets,
      });
    },
    [data, rows, visibleCols],
  );

  /**
   * ★ v4.73.4：useCallback 稳住（Matrix 的 onColUndo）。
   * 依赖：data / rows（决定撤哪些角色）。
   */
  const undoCol = useCallback(
    (colIdx: number) => {
      if (!data) return;
      const tpl = data.template_ids[colIdx];
      const name = data.headlines[colIdx];
      const targets: Target[] = rows
        .filter((r) => r.cells[colIdx].done)
        .map((r) => ({
          template_id: tpl,
          account_id: r.account_id,
          character_id: r.character_id,
        }));
      if (targets.length === 0) { toast.info(`「${name}」没有已完成的角色`); return; }
      setConfirmUndo({
        title: `撤销「${name}」`,
        desc: `将撤销 ${targets.length} 个角色在这一项上的完成记录（含自动检测勾上的）。`,
        targets,
      });
    },
    [data, rows],
  );

  /** 全部角色待记账格子数（不受「只看未完成 / 账号筛选 / 搜索」影响，但**只算可见列**） */
  const allPending = useMemo(() => {
    if (!data) return 0;
    return data.rows.reduce(
      (s, r) => s + visibleCols.filter((i) => !r.cells[i].done).length,
      0,
    );
  }, [data, visibleCols]);

  /**
   * ★ 全部角色一键补齐（跨账号 / 跨角色）。
   *
   * 需求：角色数量庞大，原来「整个账号一键全清」仍要按账号逐个点。
   * 这里直接遍历 data.rows（该游戏全部角色），**一次事务**写完，
   * 复用现有幂等 record_completion_batch —— 已记过的项会 skipped，不会重复记账。
   *
   * ⚠️ 红线 R4：批量操作必须有显式用户确认 → 确认框在按钮处，用户点了才进到这里。
   * ⚠️ 这仍然是记账：不探测游戏、不判断任务是否真的完成。
   */
  const batchAll = async () => {
    if (!data) return;
    const targets: Target[] = [];
    for (const r of data.rows) {
      // ★ 只补可见列：折叠起来的栏（默认是普通本 / 已停用）不该被顺手打勾
      visibleCols.forEach((ci) => {
        if (!r.cells[ci].done) {
          targets.push({
            template_id: data.template_ids[ci],
            account_id: r.account_id,
            character_id: r.character_id,
          });
        }
      });
    }
    if (targets.length === 0) {
      toast.info('全部角色都已记过，没有待记账项');
      setConfirmAll(false);
      return;
    }
    setBatchBusy('all');
    try {
      const res = await writeBatch(targets);
      if (res) {
        toast.ok(batchToast(res, `全部 ${data.rows.length} 个角色`));
        await load({ silent: true });
        await loadEarnings();
        await loadQuota();
      }
    } catch (e) { toast.err(String(e)); }
    setBatchBusy(null);
    setConfirmAll(false);
  };

  /**
   * 键盘导航。
   * ↑↓←→ 移动焦点，空格 / 回车 切换当前格，Shift+↓ 整行补齐，
   * Home / End 跳到行首 / 行尾。
   *
   * ★ 一个刻意的处理：焦点行索引是「当前可见行」的索引。
   *   筛选（只看未完成 / 搜索）会改变行数，如果记的是原始索引，
   *   焦点会漂到别的角色上。所以每次 rows 变化都要夹一次边界。
   */
  /** ★ v4.73.4：键盘区域 ref + 只在挂载时聚焦一次。
   *   旧写法用内联 `ref={(el)=>{ if(el && focus===null) el.focus(); }}`：
   *   因为 ref 每次渲染都是新函数，React 会在每次重渲染时重新调用它，
   *   于是**只要 focus 还是 null，每次重渲染都会把焦点抢回键盘区** ——
   *   用户在搜索框敲第一个字，父组件一重渲染，焦点就被抢走，搜索框没法用。
   *   改成稳定 ref + 一次性 mount effect：只在首次挂载聚焦，之后不再抢焦点。 */
  const kbdRef = useRef<HTMLDivElement | null>(null);
  useEffect(() => {
    kbdRef.current?.focus();
  }, []);

  const onKey = useCallback(
    (e: React.KeyboardEvent) => {
      if (!data || rows.length === 0) return;
      const nCol = data.headlines.length;
      const [ri, ci] = focus ?? [0, 0];
      // 行/列越界保护：rows 可能因为筛选变短
      const r0 = Math.min(Math.max(ri, 0), rows.length - 1);
      const c0 = Math.min(Math.max(ci, 0), nCol - 1);

      let nr = r0, nc = c0;
      if (e.key === 'ArrowDown') {
        if (e.shiftKey) { batchRow(r0); e.preventDefault(); return; }
        nr = Math.min(r0 + 1, rows.length - 1);
      } else if (e.key === 'ArrowUp') {
        nr = Math.max(r0 - 1, 0);
      } else if (e.key === 'ArrowRight') {
        nc = Math.min(c0 + 1, nCol - 1);
      } else if (e.key === 'ArrowLeft') {
        nc = Math.max(c0 - 1, 0);
      } else if (e.key === 'Home') {
        nc = 0;
      } else if (e.key === 'End') {
        nc = nCol - 1;
      } else if (e.key === ' ' || e.key === 'Enter') {
        toggle(r0, c0);
        e.preventDefault();
        return;
      } else {
        return;
      }
      e.preventDefault();
      setFocus([nr, nc]);
      // 焦点格滚动到可见区域
      requestAnimationFrame(() => {
        document
          .querySelector(`[data-cell="${nr}-${nc}"]`)
          ?.scrollIntoView({ block: 'nearest', inline: 'nearest' });
      });
    },
    [data, rows, focus, batchRow, toggle],
  );

  const toggleGroup = (aid: number) => {
    const n = new Set(openAccts);
    if (n.has(aid)) n.delete(aid); else n.add(aid);
    setOpenAccts(n);
  };

  if (loading) {
    return (
      <div className="tb-wrap">
        <SectionTitle>今日打卡</SectionTitle>
        <div className="tb-loading" role="status">加载中…</div>
      </div>
    );
  }

  // ★ 失败态单独渲染：绝不能让它掉进下面的"没有模板"分支
  if (err) {
    return (
      <div className="tb-wrap">
        <SectionTitle>今日打卡</SectionTitle>
        <div className="tb-panel tb-err">
          <b>{err}</b>
          <div className="ck-errdesc">
            已停在当前界面，不会自动跳转。多为后端命令报错或数据库暂不可用，可重试。
          </div>
          <div className="tb-row" style={{ marginTop: 10 }}>
            <Btn kind="primary" onClick={load}>重试</Btn>
          </div>
        </div>
      </div>
    );
  }

  // ★ v4.0.0：全部栏目都被折叠时，visibleCols 为空 → 会走上面那段"没有模板"的空态，
  //   而那句话说反了事实（模板是有的，是用户自己折起来了）。
  //   这两件事必须分开说：一句"你去建模板"会让用户白建一遍。
  if (data && data.headlines.length > 0 && visibleCols.length === 0) {
    return (
      <div className="tb-wrap">
        <SectionTitle>今日打卡</SectionTitle>
        <Empty
          icon="▸"
          title="所有分栏都被折叠了"
          desc={`本周期共有 ${data.headlines.length} 条任务，但每一栏都被你折起来了，所以矩阵是空的。展开需要看的栏即可。`}
          action={
            <div className="tb-row" style={{ gap: 8, alignItems: 'center', flexWrap: 'wrap' }}>
              <Btn kind="primary" onClick={() => setCollapsed(new Set())}>全部展开</Btn>
            </div>
          }
        />
      </div>
    );
  }

  // ════════════════════════════════════════════════════════════════════
  // ★ 账号级日常区块 —— 抽成渲染函数，供「仅账号级」精简分支与下方主视图两处复用，
  //   避免复制粘贴导致两处口径分叉（本项目反复踩的坑）。
  //   依赖的 levelGroups / levelStat / toggleAccountLevel / batchAccountLevel
  //   均在本函数之前定义，且只依赖 data.account_level、不碰 headlines，
  //   所以 headlines 为空时也能安全渲染。data 的非空收窄跨函数边界会丢失，故加 guard。
  // ════════════════════════════════════════════════════════════════════
  const renderAccountLevelSection = () => {
    if (!data) return null;
    return (
      <Card>
        <div className="ck-h2">
          账号级日常（不绑角色）
          {levelStat.total > 0 && (
            <span className="ck-al-n">{levelStat.done}/{levelStat.total}</span>
          )}
        </div>
        {levelGroups.length === 0 ? (
          <Empty
            icon="🗓"
            title={data.account_level.length > 0 ? '当前筛选下没有账号级任务' : '还没有账号级任务'}
            desc={
              data.account_level.length > 0
                ? '账号筛选 / 只看未完成 / 关键词把它们都滤掉了。清掉筛选条件就能看到。'
                : '这款游戏还没有声明过任何「一个账号只做一次」的任务。每日签到 / 领邮件这类，去「任务模板」把它的完成粒度选成「每个账号完成一次」，它就会出现在这里 —— 一个账号一行，点一下即可打卡。'
            }
          />
        ) : (
          <div className="ck-al-wrap">
            {levelGroups.map((g) => {
              const undone = g.items.filter((x) => !x.done).length;
              return (
                <div key={g.account_id} className="ck-al-g">
                  <div className="ck-al-gh">
                    <span className="ck-al-gl">{g.label}</span>
                    <span className="ck-al-gn">
                      {g.items.length - undone}/{g.items.length}
                    </span>
                    {undone > 0 && (
                      <button
                        type="button"
                        className="ck-al-gall"
                        disabled={batchBusy !== null}
                        onClick={() => batchAccountLevel(g.account_id, g.label, g.items)}
                        title={`把这个账号还没做的 ${undone} 项账号级任务一次性标记完成`}
                      >
                        {batchBusy === `LA${g.account_id}` ? '…' : `补齐 ${undone} 项`}
                      </button>
                    )}
                  </div>
                  <div className="ck-al">
                    {g.items.map((x) => (
                      <button
                        key={x.template_id}
                        type="button"
                        className={x.done ? 'ck-al-i on' : 'ck-al-i'}
                        disabled={batchBusy !== null}
                        onClick={() => toggleAccountLevel(x)}
                        title={
                          x.done
                            ? '点一下撤销这次打卡（本期收益会相应减少）'
                            : '点一下记为已完成（产出值由系统按你自己的历史填）'
                        }
                      >
                        <span>{x.done ? (showIcons
                          ? <Icon name="done" dir="action" size={14} round title="已完成" fallback="✓" />
                          : '✓') : '○'}</span>
                        <span>{x.name}</span>
                      </button>
                    ))}
                  </div>
                </div>
              );
            })}
          </div>
        )}
      </Card>
    );
  };

  // ★ 情况 (b)：headlines 空但有账号级任务 —— 只渲染账号级区块，跳过角色×任务矩阵。
  //   wowf「魔兽世界:无限」15 条模板全是账号级就是这样：以前被下面「没有模板」的
  //   分支挡住，账号级区块根本渲染不到，副标题还自相矛盾地说「共有 15 条模板·没有模板」。
  //   这里如实说明：有账号级任务、已列在下方，没有角色级任务所以没有矩阵。
  if (data && data.headlines.length === 0 && data.account_level.length > 0) {
    const cycLabel = CYCLE_TABS.find((c) => c.key === cycle)?.label ?? cycle;
    return (
      <div className="tb-wrap">
        <SectionTitle>今日打卡</SectionTitle>
        <Empty
          icon="☑"
          title="本周期只有账号级任务，没有角色级任务"
          desc={`这款游戏「${cycLabel}」周期有 ${data.account_level.length} 条账号级任务（不绑角色），已按账号列在下方；没有角色级任务，所以没有角色×任务矩阵。点下面的格子即可打卡。`}
        />
        {renderAccountLevelSection()}
        <Note>
          矩阵只列<b>角色级</b>任务。本周期没有角色级任务时矩阵为空属正常；
          上方账号级任务（一个账号只做一次，如每日签到 / 领邮件）按账号单独列出，点一下即可打卡。
          <br />
          想让某条任务进矩阵，去「任务模板」把它的<b>完成粒度</b>选成「每个角色各完成一次」。
        </Note>
      </div>
    );
  }

  if (!data || (data.headlines.length === 0 && data.account_level.length === 0)) {
    const cycLabel = CYCLE_TABS.find((c) => c.key === cycle)?.label ?? cycle;
    // 其他周期有模板 → 用户只是「站错了周期」，给他一键切过去
    const others = CYCLE_TABS.filter((c) => c.key !== cycle && (tplByCycle?.[c.key] ?? 0) > 0);
    const total = tplByCycle
      ? Object.values(tplByCycle).reduce((s, n) => s + n, 0)
      : null;
    // ★ v4.0.0：「每月」为空要说清是**数据如此**，不是用户漏建。
    //   本轮逐游戏核查过：诛仙世界 / DNF / 梦幻西游 PC / 流放之路 2 当前版本
    //   都只有每日与每周两档，月度任务在官方渠道查不到确证清单。
    //   不写清楚的话，用户会以为"每月"这个页签坏了，或者以为软件漏了数据。
    const monthlyNote =
      cycle === 'monthly'
        ? '★ 逐游戏核查过（时点在 v4.0.0）：诛仙世界 S4 碧落凡心、DNF 千海天、梦幻西游 PC、流放之路 2 0.5.5 禁祀，当时都只有「每日」与「每周」两档，官方渠道查不到月度任务的确定清单 —— 所以这一栏是空的，属于「数据如此」，不是漏建。以后某款游戏确实出了月常，在这里建一条就会自动出现。'
        : '';
    const desc =
      total === null
        ? '「今日打卡」是按任务模板生成矩阵的，没有模板就没有列。点下面的按钮去「任务模板」页建几条，矩阵立刻就有内容。'
        : total === 0
          ? '这款游戏目前 0 条模板 —— 官方没有公布完整任务清单，按项目规则不预置任何内容（宁可空白，也不编数据）。你可以照着游戏里的实际任务自己建几条。'
          : `这款游戏共有 ${total} 条模板：${CYCLE_TABS.map((c) => `${c.label} ${tplByCycle?.[c.key] ?? 0} 条`).join(' · ')}。本页只画当前周期，所以这一格是空的。`;
    return (
      <div className="tb-wrap">
        <SectionTitle>今日打卡</SectionTitle>
        <Empty
          icon="☑"
          title={
            cycle === 'monthly'
              ? '「每月」周期：当前版本没有月度任务'
              : `这款游戏「${cycLabel}」周期还没有任务模板`
          }
          desc={
            <>
              {monthlyNote && (
                <div style={{ marginBottom: 8 }}>{monthlyNote}</div>
              )}
              <div>{desc}</div>
            </>
          }
          action={
            <div className="tb-row" style={{ gap: 8, alignItems: 'center', flexWrap: 'wrap' }}>
              {others.map((c) => (
                <Btn key={c.key} kind="primary" onClick={() => setCycle(c.key)}>
                  切到「{c.label}」（{tplByCycle?.[c.key]} 条）
                </Btn>
              ))}
              {onGoTemplates && (
                <Btn kind={others.length ? 'plain' : 'primary'} onClick={onGoTemplates}>
                  去建任务模板
                </Btn>
              )}
              <Btn onClick={load}>刷新</Btn>
            </div>
          }
        />
      </div>
    );
  }

  const pct = stats.total > 0 ? (stats.done / stats.total) * 100 : 0;

  return (
    <div className="tb-wrap">
      <SectionTitle
        sub={`周期 ${data.cycle_key} · 点格子切换，误点再点一下撤销`}
        right={
          <>
            <Btn onClick={() => setGrouped((v) => !v)} kind={grouped ? 'primary' : 'plain'}>
              {grouped ? '按账号分组' : '平铺'}
            </Btn>
            <Btn onClick={() => setOnlyUndone((v) => !v)} kind={onlyUndone ? 'primary' : 'plain'}>
              {onlyUndone ? '✓ 只看未完成' : '只看未完成'}
            </Btn>
            <Btn onClick={load}>刷新</Btn>
            {/* ★ 候选5：互跳锚点 —— 从打卡矩阵跳到任务看板（同一游戏上下文由顶栏共享） */}
            {onGo && (
              <Btn kind="plain" onClick={() => onGo('task')} title="跳到任务看板，看同一款游戏的任务模板与完成记录">
                去任务看板
              </Btn>
            )}
            {/* ★ Phase 2 导入式自动打卡：点击才展开，绝不自动弹出 */}
            <Btn
              kind={importOpen ? 'primary' : 'plain'}
              onClick={() => setImportOpen((v) => !v)}
              disabled={!data || data.template_ids.length === 0 || batchBusy !== null}
              title={
                !data || data.template_ids.length === 0
                  ? '该游戏当前周期没有任务模板，无法导入（请先自建模板）'
                  : '从导出文件 / 文本批量打卡（点一次确认落库）'
              }
            >
              导入打卡
            </Btn>
            {/* ★ 全部角色一键补齐（跨账号/跨角色）R4：批量操作必须显式确认 */}
            <Btn
              kind="primary"
              onClick={() => setConfirmAll(true)}
              disabled={!data || batchBusy !== null}
              title="对全部角色补齐本周期未完成项（会先弹确认）"
            >
              一键全部角色{allPending > 0 ? `（${allPending}）` : ''}
            </Btn>
          </>
        }
      >
        打卡
      </SectionTitle>

      {/* ★ v4.54.0：上次记账折了多少钱 / 缺哪一款汇率。
          金额与缺口都照「当天累计」的口径说，不许说成「本次收益」。 */}
      {lastBatch && (
        <div
          style={{
            display: 'flex',
            alignItems: 'center',
            gap: 10,
            flexWrap: 'wrap',
            margin: '2px 0 10px',
            padding: '8px 12px',
            borderRadius: 8,
            border: `1px solid ${C.line}`,
            background: 'rgba(255,255,255,.05)',
            fontSize: 12,
          }}
        >
          <b style={{ color: C.cyan }}>
            {dayRevenueText(lastBatch.day_revenue_cents ?? 0)}
          </b>
          {lastBatch.rate_missing && lastBatch.rate_missing.length > 0 ? (
            <>
              <span style={{ color: C.orange }}>
                {rateMissingText(lastBatch.rate_missing)}
              </span>
              {/* ★ v4.55.0：缺汇率的不一定就是顶栏选中的那款游戏（一次打卡可能横跨多款），
                  所以要把「哪款游戏 / 哪个币种 / 多少量」一起带过去。
                  只跳页签的话，台账会按游戏基准通货预填一个八成错的币种。 */}
              {onGo && (
                <Btn
                  kind="primary"
                  onClick={() => {
                    const m = lastBatch.rate_missing?.[0];
                    if (m) {
                      setJumpRateContext({
                        game_id: m.game_id,
                        currency_code: m.currency_code,
                        currency_name: m.currency_name,
                        qty: m.qty,
                        from: 'checklist',
                      });
                    }
                    onGo('rate');
                  }}
                  title="跳到汇率台账，把缺汇率的那款游戏和币种预填好，录一笔后回来金额会自动折出来"
                >
                  去补汇率
                </Btn>
              )}
            </>
          ) : (
            <span style={{ color: C.dim }}>汇率齐全，已按汇率折成钱</span>
          )}
          <button
            type="button"
            onClick={() => setLastBatch(null)}
            title="收起"
            style={{
              marginLeft: 'auto',
              background: 'transparent',
              border: 'none',
              color: C.dim,
              cursor: 'pointer',
              fontSize: 14,
              lineHeight: 1,
            }}
          >
            ×
          </button>
        </div>
      )}

      {importOpen && (
        <div className="ck-imp-wrap">
          <ImportDropzone
            gameId={gameId}
            cycle={cycle}
            disabled={!data || data.template_ids.length === 0}
            onConfirm={handleImport}
            onClose={() => setImportOpen(false)}
          />
        </div>
      )}

      {confirmAll && data && (
        <Modal
          title="一键全部角色补齐"
          onClose={() => setConfirmAll(false)}
          width={480}
          footer={
            <>
              <Btn kind="plain" onClick={() => setConfirmAll(false)}>取消</Btn>
              <Btn kind="primary" onClick={batchAll} disabled={batchBusy === 'all'}>
                {batchBusy === 'all' ? '执行中…' : `确认补齐 ${allPending} 项`}
              </Btn>
            </>
          }
        >
          <div className="ern-hint">
            将对 <b>{data.rows.length}</b> 个角色补齐本周期（{data.cycle_key}）的
            <b> {allPending} </b> 项未完成记账。
          </div>
          <div className="ern-hint" style={{ marginTop: 8 }}>
            这只是<b>记账</b>：不探测游戏、不判断任务是否真的完成，请确认这些任务确实已刷完再点。
            已记过的项会自动跳过（幂等，不会重复记账）。
          </div>
        </Modal>
      )}

      {confirmUndo && (
        <Modal
          title={confirmUndo.title}
          onClose={() => setConfirmUndo(null)}
          width={480}
          footer={
            <>
              <Btn kind="plain" onClick={() => setConfirmUndo(null)}>取消</Btn>
              <Btn
                kind="danger"
                onClick={async () => {
                  const t = confirmUndo.targets;
                  setConfirmUndo(null);
                  setBatchBusy('undo');
                  try {
                    const r = await undoBatch(t);
                    await afterUndo(r);
                  } catch (e) {
                    toast.err(`撤销失败：${String(e)}`);
                  }
                  setBatchBusy(null);
                }}
              >
                确认撤销 {confirmUndo.targets.length} 项
              </Btn>
            </>
          }
        >
          <div className="ern-hint">{confirmUndo.desc}</div>
          {/* ★ 不许说"不影响收益"：收益就是从这些完成记录里算出来的，
              撤掉记录必然让本期收益变少 —— 说不影响等于骗用户。 */}
          <div className="ern-hint" style={{ marginTop: 8 }}>
            撤销只删「本周期（{data?.cycle_key ?? '—'}）」的完成记录，不影响其它周期。
            但<b>本期收益会相应减少</b> —— 收益就是从这些记录里加总出来的，撤掉就扣掉。
          </div>
        </Modal>
      )}

      {/* ★ v4.74.6：栏目改名。只改**显示名**，不动任何任务数据 ——
          内置栏改的是"显示覆盖"（键名要留给 seed 与迁移守卫），
          自建栏改的是它自己的真名。 */}
      {catEdit && (
        <Modal
          title="给这一栏改名"
          onClose={() => setCatEdit(null)}
          width={420}
          footer={
            <>
              {!catEdit.key.startsWith('ucat_') && (
                <Btn kind="plain" onClick={resetRename}>恢复默认名</Btn>
              )}
              <Btn onClick={() => setCatEdit(null)}>取消</Btn>
              <Btn kind="primary" onClick={commitRename}>保存</Btn>
            </>
          }
        >
          <div className="qa">
            <label className="qa-row">
              <span className="qa-l">栏目名</span>
              <input
                className="tb-in"
                value={catEdit.label}
                onChange={(e) => setCatEdit({ ...catEdit, label: e.target.value })}
                onKeyDown={(e) => { if (e.key === 'Enter') commitRename(); }}
                autoFocus
              />
            </label>
          </div>
          <div className="qa-foot">
            只改这一栏<b>显示的名字</b>，下面的任务一条都不会动 ——
            顺序、次数、历史打卡记录全部照旧。
          </div>
        </Modal>
      )}

      {/* ★ v4.74.6：新建栏目。建完是空的，要到「任务模板」页把任务分进来。 */}
      {showCatNew && (
        <Modal
          title="新建栏目"
          onClose={() => { setShowCatNew(false); setCatNew(''); }}
          width={420}
          footer={
            <>
              <Btn onClick={() => { setShowCatNew(false); setCatNew(''); }}>取消</Btn>
              <Btn kind="primary" onClick={addCat}>创建</Btn>
            </>
          }
        >
          <div className="qa">
            <label className="qa-row">
              <span className="qa-l">栏目名</span>
              <input
                className="tb-in"
                placeholder="如：我的周常 / 活动副本 / 小号日常"
                value={catNew}
                onChange={(e) => setCatNew(e.target.value)}
                onKeyDown={(e) => { if (e.key === 'Enter') addCat(); }}
                autoFocus
              />
            </label>
          </div>
          <div className="qa-foot">
            新建的栏目<b>一开始是空的</b> —— 建好后到「任务模板」页，
            编辑任意任务、把「分栏」选成它，任务就会出现在这一栏里。
          </div>
        </Modal>
      )}

      <div className="tr-stats">
        <Stat label="角色" value={fmt(stats.chars)} />
        <Stat label="已全清" value={fmt(stats.full)} color={C.green} />
        <Stat label="完成度" value={`${pct.toFixed(0)}%`}
          color={pct >= 100 ? C.green : pct >= 50 ? C.cyan : C.orange} />
        <Stat label="格子" value={`${stats.done}/${stats.total}`} />
        {/* ★ v4.49.3：账号级任务**不进**下面的完成度（那个分母是"角色 × 展开的列"）。
            所以必须把"它还另有 N 项"明说出来 —— 否则用户在矩阵全绿时
            会以为整个打卡页都清完了，而账号级那边一项没打。 */}
        {levelStat.total > 0 && (
          <Stat
            label="账号级任务"
            value={`${levelStat.done}/${levelStat.total}`}
            sub="不计入完成度"
            color={levelStat.done === levelStat.total ? C.green : C.orange}
          />
        )}
        {hiddenCols > 0 && (
          /* ★ 折起来的列必须显式说出来：否则"折起普通本后完成度从 40% 跳到 90%"
             会被当成 bug，而用户不知道该怀疑哪一边。 */
          <Stat label="已折叠列" value={`${hiddenCols}（不计入完成度）`} color={C.dim} />
        )}
      </div>

      <div className="ck-prog">
        <Bar value={stats.done} max={Math.max(1, stats.total)} color={C.green} h={6} />
      </div>

      <div className="ck-cyc">
        {CYCLE_TABS.map((t) => (
          <button
            key={t.key}
            className={cycle === t.key ? 'ck-cyc-b on' : 'ck-cyc-b'}
            onClick={() => setCycle(t.key)}
          >
            {t.label}
          </button>
        ))}
        {data && <span className="ck-cyc-k">周期 {data.cycle_key}</span>}
      </div>

      {/* ★ v4.0.0 分栏开关 ——「所有副本按类别清晰分栏」的落点。
          为什么做成"开关"而不是纯标签：列数拆分后每周有 18 列，
          用户实际每天关心的只是其中 2-3 栏。折叠是让"分栏"真的可用，
          而不是把一列塞多个换成 18 列并排塞满。 */}
      {catChips.length > 0 && !colsHinted && (
        <div className="ck-cols-hint">
          <span>
            下方<b>「显示列」</b>里的每个类别都可以点一下<b>收起 / 展开</b>。
            默认已收起「普通副本」和「往季」——<b>完成度只按展开的列计算</b>，
            所以收起一列后百分比会变大，这是正常的，不是数据丢了。
            鼠标<b>悬停</b>在任一栏目上还能<b>改名 ✎</b>、<b>删除 ✕</b>，
            拖动或用 <b>↑ ↓</b> 调顺序；最右边<b>「＋ 新建栏目」</b>可以开一栏自己的。
          </span>
          <button type="button" className="ck-cols-hint-x" onClick={dismissColsHint}>
            知道了
          </button>
        </div>
      )}
      {/* ★ v4.74.8：空板块引导态 —— 一个栏目都不显示时给指引，不给空白。
          两种成因分开说：没任务 / 全被折叠隐藏了（用户自己收起来的，别误导他去建任务）。 */}
      {catChips.length === 0 && (
        <div className="ck-cols-hint">
          <span>
            {hiddenCats.size > 0
              ? '所有栏目都被折叠隐藏了 —— 点下面「全部展开」把它们放出来（数据一条都没少）。'
              : '这款游戏还没有任何任务模板，所以也没有栏目可显示。到「任务模板」页建几条，这里就会出现对应的分类栏。'}
          </span>
          {hiddenCats.size > 0 ? (
            <Btn kind="primary" onClick={() => setCollapsed(new Set())}>全部展开</Btn>
          ) : (
            onGoTemplates && <Btn kind="primary" onClick={onGoTemplates}>去建任务模板</Btn>
          )}
        </div>
      )}
      {catChips.length > 0 && (
        <div className="ck-cats">
          <span className="ck-cats-lb">显示列</span>
          {catChips.map((c, i) => {
            const off = collapsed.has(c.key);
            return (
              /* ★ v4.74.4：整栏可拖动排序 + 悬停出现 ↑↓。
                 分类顺序决定矩阵里"哪一栏排在前面"，与栏位自身的顺序（模板页拖拽）
                 互不冲突：先按分类分组，同分类内保持栏位顺序。
                 ★ v4.74.6：悬停再出 ✎ 改名 / ✕ 删除 ——
                   平时不占位置，避免 14 个栏目各自挂一排按钮把整条挤爆。 */
              <span
                key={c.key}
                className={
                  'ck-cat-wrap srt-hstrip' +
                  (catSrt.dragIdx === i ? ' dragging' : '') +
                  (catSrt.overIdx === i && catSrt.dragIdx !== i ? ' over' : '')
                }
                {...catSrt.attrs(i)}
              >
                <button
                  type="button"
                  className={
                    'ck-cat tone-' + catTone(c.key) + (off ? ' off' : '')
                  }
                  onClick={() => toggleCat(c.key)}
                  title={off ? '展开这一栏' : '折叠这一栏（只影响显示，数据不动）'}
                >
                  <span className="ck-cat-b">{off ? '▸' : '▾'}</span>
                  {c.label}
                  <span className="ck-cat-n">{c.n}</span>
                </button>
                <span className="ck-cat-mv">
                  <button
                    type="button"
                    className="ck-cat-mv-b"
                    disabled={i === 0}
                    onClick={() => moveCat(c.key, -1)}
                    title="整栏前移（顺序会记住，刷新后保持）"
                  >
                    ↑
                  </button>
                  <button
                    type="button"
                    className="ck-cat-mv-b"
                    disabled={i === catChips.length - 1}
                    onClick={() => moveCat(c.key, 1)}
                    title="整栏后移（顺序会记住，刷新后保持）"
                  >
                    ↓
                  </button>
                </span>
                <span className="ck-cat-op">
                  <button
                    type="button"
                    className="ck-cat-op-b"
                    onClick={() => setCatEdit({ key: c.key, label: c.label })}
                    title="给这一栏改名（只改显示，不动任务数据）"
                  >
                    ✎
                  </button>
                  <button
                    type="button"
                    className="ck-cat-op-b danger"
                    disabled={c.key === UNCATEGORIZED}
                    onClick={() => deleteCat(c.key, c.label, c.n)}
                    title={
                      c.key === UNCATEGORIZED
                        ? '「未分类」是兜底栏，不能删'
                        : c.key.startsWith('ucat_')
                          ? '删除这一栏（下面的列并入「未分类」，不会丢）'
                          : '隐藏这一栏（下面的列并入「未分类」，不会丢）'
                    }
                  >
                    ✕
                  </button>
                </span>
              </span>
            );
          })}
          <button
            type="button"
            className="ck-cat ck-cat-add"
            onClick={() => { setCatNew(''); setShowCatNew(true); }}
            title="新建一个自己的栏目（建好后去「任务模板」页把任务分进去）"
          >
            ＋ 新建栏目
          </button>
          {/* ★ v4.74.8：一键恢复默认顺序 —— 拖乱了不用一栏栏挪回去。
              只动顺序：自建栏 / 改名 / 隐藏状态都不碰（见 categoryConfig.resetCatOrder）。 */}
          <button
            type="button"
            className="ck-cat ck-cat-reset"
            onClick={() => { saveOrder(resetCatOrder(gameId)); toast.ok('已恢复默认栏目顺序', 1400); }}
            title="把栏目顺序恢复成默认（内置顺序 + 自建栏 + 未分类）。只动顺序，不改名、不删栏、不动隐藏状态。"
          >
            ↺ 恢复默认顺序
          </button>
          {collapsed.size > 0 && (
            <button
              type="button"
              className="ck-cat ck-cat-reset"
              onClick={() => setCollapsed(new Set())}
            >
              全部展开
            </button>
          )}
        </div>
      )}

      {/* ★ v4.74.6：刚建好的自建栏是空的 —— 空栏本身没法点、没法拖，
          不给一个直达入口，用户会以为「＋ 新建栏目」是个没用的按钮。
          这里把"下一步"直接摆出来：一键跳到任务模板页，把任务分进这一栏。 */}
      {newCatHint && (
        <div className="ck-cols-hint">
          <span>
            已新建栏目<b>「{newCatHint.label}」</b> —— 它现在还是空的。
            到「任务模板」页编辑任意任务，把<b>「分栏」</b>选成它，任务就会出现在这一栏里。
          </span>
          {onGoTemplates && (
            <Btn kind="primary" onClick={onGoTemplates}>去把任务分进这一栏</Btn>
          )}
          <button
            type="button"
            className="ck-cols-hint-x"
            onClick={() => setNewCatHint(null)}
          >
            知道了
          </button>
        </div>
      )}

      {/* ★ v4.0.0 周限配额 ——「银两袋每周上限 10 个，打满后其余副本不再产出」的落点。
          刻意放在打卡页顶部、且**不随周期页签切换而消失**：
          池是周口径，池里的动作既有每日（普通本）也有每周（困难本），
          挂在某个周期下会让用户在另一个页签里看不到它。 */}
      {quotaErr && (
        <Card>
          <div className="ern-hd">
            <span className="ern-t">周限配额</span>
            <span className="ern-meta">取不到</span>
          </div>
          <div className="ern-hint">
            配额状态读取失败（不影响打卡记录本身）。切一下周期或刷新可重试。
            <Btn kind="plain" onClick={() => void loadQuota()}>重试</Btn>
          </div>
        </Card>
      )}
      {!quotaErr && quota && quota.map((q) => {
        const left = Math.max(0, q.weekly_cap - q.used);
        return (
          <Card key={q.code}>
            <div className="ern-hd">
              <span className="ern-t">{q.name} · 周限 {q.weekly_cap} 个</span>
              <span className="ern-meta">
                {q.exhausted
                  ? '本周已打满 —— 其余副本不再产出'
                  : `还差 ${left} 个打满`}
                {q.characters_hit > 1 && ` · 全账号本周合计 ${q.used_total} 个（${q.characters_hit} 个角色）`}
              </span>
            </div>
            <div className="ck-prog">
              <Bar
                value={Math.min(q.used, q.weekly_cap)}
                max={Math.max(1, q.weekly_cap)}
                color={q.exhausted ? C.orange : C.cyan}
                h={8}
              />
            </div>
            <div className="ern-hint" style={{ marginTop: 6 }}>
              按<b>单个角色</b>口径计（本周最高 {q.used}/{q.weekly_cap}）。官方只说「每周可获取 10 次」，
              未说明按角色还是按账号 —— 软件取更保守的一侧。
              {q.exhausted && <b> 打满后继续刷副本不会再多得袋子。</b>}
            </div>
            {q.members.length > 0 && (
              <details className="ck-q-det">
                <summary>逐条明细（谁吃掉的）</summary>
                <div className="ck-q-list">
                  {q.members.map((m) => (
                    <div key={m.template_id} className="ck-q-i">
                      <span className="ck-q-nm">{m.name}</span>
                      <span className="ck-q-u">每次 {m.units_per_run} 个</span>
                      <span className="ck-q-h">{m.hits} 次打卡</span>
                      <span className="ck-q-c">占 {m.consumed} 个</span>
                    </div>
                  ))}
                </div>
              </details>
            )}
            {(q.source_url || q.note) && (
              <div className="ern-hint" style={{ marginTop: 6 }}>
                {q.verified_at && <span>核实于 {q.verified_at} · </span>}
                {q.source_url && (
                  <a href={q.source_url} target="_blank" rel="noreferrer">来源</a>
                )}
                {q.note && <div style={{ marginTop: 4 }}>{q.note}</div>}
              </div>
            )}
          </Card>
        );
      })}

      {/* ★ v4.94.0「本周策略执行」—— 软件替你跳过了什么、为什么、你手动开了什么。
          放在池卡片正下方：这两块讲的是同一件事（池打满 → 其余副本不再产出），
          分开摆会让人以为是两个互不相干的功能。
          🔴 池状态取不到时**不显示 0**，而是明说"取不到"——
             把"读失败"画成"跳过 0 条"等于告诉用户"你全都得打"，
             而他可能其实已经打满了。 */}
      {(() => {
        const p = data?.policy;
        if (!p) return null;
        const yieldlessCols = (data?.headline_run_modes ?? []).filter(
          (m) => m === 'yieldless',
        ).length;
        const nothing = p.skipped_pool === 0 && p.skipped_yieldless === 0 && p.manual_count === 0;
        return (
          <Card>
            <div className="ern-hd">
              <span className="ern-t">本周策略执行</span>
              <span className="ern-meta">
                {p.quota_unavailable ? '池状态取不到' : p.exhausted_pools.length > 0 ? '已有池打满' : '本周暂无池打满'}
              </span>
            </div>
            {p.quota_unavailable ? (
              <div className="ern-hint">
                配额状态读取失败，<b>下面的跳过数不可信</b>，因此一个都不显示 ——
                宁可让你多跑一趟，也不说"你不用打了"。刷新可重试。
              </div>
            ) : nothing ? (
              <div className="ern-hint">
                本周还没有任何自动跳过或手动开启。池打满后，吃这个池且策略为「池满即停」的副本会自动标为「已跳过」。
              </div>
            ) : (
              <div className="ern-hint" style={{ marginTop: 2 }}>
                {p.skipped_pool > 0 && <div>自动跳过 <b>{p.skipped_pool}</b> 格 · 原因：银两袋池已打满，再打也不再产出</div>}
                {p.skipped_yieldless > 0 && <div>自动跳过 <b>{p.skipped_yieldless}</b> 格 · 原因：已确认不再产出银两袋</div>}
                {p.manual_count > 0 && (
                  <div>
                    手动开启 <b>{p.manual_count}</b> 格（不受自动跳过影响，只在本周期生效）
                    {p.manual_items.length > 0 && `：${p.manual_items.join('、')}`}
                  </div>
                )}
              </div>
            )}
            {yieldlessCols > 0 && (
              <div style={{ marginTop: 6 }}>
                <Btn
                  kind={showDisabled ? 'primary' : 'plain'}
                  onClick={() => setShowDisabled((v) => !v)}
                  title="「确认不产银两袋」的副本默认收起，不占搬砖清单的位置；打开后它们回到矩阵，可正常打卡"
                >
                  {showDisabled ? '收起已停用的副本' : `显示全部副本（含已收起的 ${yieldlessCols} 条）`}
                </Btn>
              </div>
            )}
          </Card>
        );
      })()}

      {/* ★ 本期收益 —— 阶段四新增。
          打卡页原来只显示"格子数"，用户看不到这一周期实际记了多少账。
          这里按物品聚合，并把**实测 / 估算**分开标注：
          混成一个数字展示等于把估算伪装成实测。 */}
      <Card>
        <div className="ern-hd">
          <span className="ern-t">本期收益（已记账部分）</span>
          {earn && earn.records > 0 && (
            <span className="ern-meta">
              {earn.confirmed} 条已确认 · {earn.draft} 条待核对
              {earn.blank > 0 && ` · ${earn.blank} 条无产出数据`}
            </span>
          )}
        </div>

        {earn === null ? (
          <div className="ern-hint">收益汇总取不到（不影响打卡记录本身）。切一下周期或刷新可重试。</div>
        ) : earn.records === 0 ? (
          <div className="ern-hint">
            本周期还没有任何记账记录。勾选上方的格子后，这里会按物品汇总产出。
          </div>
        ) : earn.lines.length === 0 ? (
          <div className="ern-hint">
            已有 {earn.records} 条记录，但都<b>没有产出数据</b>
            {earn.blank > 0 && `（${earn.blank} 条）`}。两种常见原因：
            ① 模板里这些任务的奖励只写了名称、<b>没写数量</b>；
            ② 写了数量但可信度还是「<b>未核实</b>」——未核实的数字本系统不拿来填，
            宁可留空。去「任务模板」补上数量、把可信度改成「已核实」，
            或做完一次后手动填入实际值，系统才会开始按你的实测计算。
            此处<b>不填 0</b>，因为"没有数据"和"收益为零"是两回事。
          </div>
        ) : (
          <div className="ern-lines">
            {(() => {
              const measured = earn.lines.filter((l) => l.confidence === 'measured');
              // ★ v4.49.1：二分法会把 `unknown` 塞进「估算 / 过期」。
              //   那正是本项目一直在追的谎言 —— 「零样本」不是估算、也不是过期，
              //   是**还没有任何样本**。三者必须分成三堆、各有自己的标题。
              const estimate = earn.lines.filter((l) => l.confidence === 'estimate' || l.confidence === 'mixed');
              const nosample = earn.lines.filter(
                (l) => l.confidence !== 'measured' && l.confidence !== 'estimate' && l.confidence !== 'mixed',
              );
              return (
                <>
                  {measured.length > 0 && (
                    <>
                      <div className="ern-sub">实测 / 自定义（可直接入账）</div>
                      {measured.map((l) => (
                        <EarnRow key={l.item_code} line={l} onOpen={openEvidence} />
                      ))}
                    </>
                  )}
                  {estimate.length > 0 && (
                    <>
                      <div className="ern-sub">估算 / 过期（待核对，不建议直接入账）</div>
                      {estimate.map((l) => (
                        <EarnRow key={l.item_code} line={l} onOpen={openEvidence} />
                      ))}
                    </>
                  )}
                  {nosample.length > 0 && (
                    <>
                      <div className="ern-sub">无样本（还没有任何记账数据，不能入账）</div>
                      {nosample.map((l) => (
                        <EarnRow key={l.item_code} line={l} onOpen={openEvidence} />
                      ))}
                    </>
                  )}
                  {measured.length === 0 && estimate.length === 0 && nosample.length === 0 && (
                    <div className="ern-hint">没有可展示的收益行。</div>
                  )}
                </>
              );
            })()}
          </div>
        )}

        {/* ★ 数量 → 钱。
            折汇必须过"通货编号 + 汇率台账"两道关，所以这里有三种如实状态：
              ① 折得出来 → 按币种分行给金额（**绝不跨币种相加**）
              ② 有编号没汇率 → 明说"缺哪个币种的汇率"，不显示 0 元
              ③ 没编号 → 只列数量，说明"要靠人工录价"
            旧版连这层都没有：收益永远只有数量，用户看不到钱。 */}
        {earn && earn.currency_totals.length > 0 && (
          <div className="ern-money">
            {earn.currency_totals.map((t) => (
              <div key={`${t.game_id}-${t.currency_code}`} className="ern-money-row">
                <span className="ern-money-k">
                  {t.currency_name ?? t.currency_code}
                  <i className="ern-tag cnt">{t.currency_code}</i>
                </span>
                <span className="ern-money-v">
                  {t.qty.toLocaleString('zh-CN')} → <b>¥{(t.net_cents / 100).toFixed(2)}</b>
                </span>
                <span className="ern-money-note">
                  已扣手续费 {(t.fee_permille / 10).toFixed(1)}% · 汇率取自{' '}
                  {new Date(t.rate_observed_at).toLocaleDateString('zh-CN')}
                </span>
              </div>
            ))}
          </div>
        )}

        {earn && earn.rate_missing.length > 0 && (
          <div className="ern-warn">
            这些产出是游戏通货，但<b>汇率台账里还没有对应的成交价</b>，
            所以只算了数量、折不成钱：
            {earn.rate_missing.map((m) => (
              <span key={`${m.game_id}-${m.currency_code}`} style={{ marginLeft: 6 }}>
                <i className="ern-tag est">
                  {m.currency_name ?? m.currency_code}（{m.currency_code}）
                </i>
              </span>
            ))}
            。到「汇率台账」把你自己的真实成交价记一笔，这里就会开始显示金额。
            此处<b>不显示 0 元</b> —— "没录汇率"和"值 0 元"是两回事。
          </div>
        )}

        {/* ★ v4.26.0 A2：非通货产出也不再"只能按数量记"。
            有物价 → 折出金额（走 数量×单价×基准通货汇率）；
            没物价 / 缺汇率 / 登记为不可折钱 → 逐项**明说原因**，绝不静默留空也绝不填 0。 */}
        {earn && earn.unpriced.length > 0 && (
          <div className="ern-note">
            {earn.priced_total_cents > 0 && (
              <div className="ern-money-row">
                <span className="ern-money-k">
                  道具折钱<i className="ern-tag est">按物价</i>
                </span>
                <span className="ern-money-v">
                  <b>¥{(earn.priced_total_cents / 100).toFixed(2)}</b>
                </span>
                <span className="ern-money-note">
                  非通货产出按你在物价台账录的单价折算，与上面的通货金额分开统计（口径不同，不混加）
                </span>
              </div>
            )}
            {earn.unpriced.map((u) => (
              <div key={u.item_code} style={{ marginTop: 4 }}>
                <span className="ern-money-k">{u.item_code}</span>{' '}
                <span className="ern-money-v">
                  {u.qty.toLocaleString('zh-CN')}
                  {u.unit ? ` ${u.unit}` : ''}
                  {u.priced_cents !== null && (
                    <>
                      {' → '}
                      <b>¥{(u.priced_cents / 100).toFixed(2)}</b>
                    </>
                  )}
                </span>
                {u.unit_price !== null && u.priced_cents !== null && (
                  <span className="ern-money-note">
                    {' '}
                    · 单价 {u.unit_price.toLocaleString('zh-CN')} 游戏币
                    {u.price_observed_at
                      ? ` · 价取自 ${new Date(u.price_observed_at).toLocaleDateString('zh-CN')}`
                      : ''}
                  </span>
                )}
                {u.reason && <span className="ern-money-note"> · {u.reason}</span>}
              </div>
            ))}
            {earn.unpriced.some((u) => u.warn) && (
              <div className="ern-warn" style={{ marginTop: 6 }}>
                {earn.unpriced
                  .filter((u) => u.warn)
                  .map((u) => (
                    <div key={`w-${u.item_code}`}>⚠️ {u.warn}</div>
                  ))}
              </div>
            )}
          </div>
        )}

        {earn && earn.unreadable > 0 && (
          <div className="ern-warn">
            有 {earn.unreadable} 条历史记录的产出数据无法解析，未计入上面的合计。
            这些记录多半来自早期版本，不影响本次打卡。
          </div>
        )}
        {earn && earn.draft > 0 && (
          <div className="ern-warn">
            其中 {earn.draft} 条是用<b>估算值</b>自动填的草稿，尚未经你确认。
            到「任务看板」逐条改成实际值后，系统才会把真实样本沉淀下来，
            之后同一任务的填入值会越来越贴近你自己的实测。
          </div>
        )}
      </Card>

      <div className="cd-filter">
        <input
          className="tb-in"
          placeholder="搜角色名 / 账号…"
          value={kwInput}
          onChange={(e) => setKwInput(e.target.value)}
        />
        {(kw || kwInput) && (
          <Btn
            onClick={() => { setKwInput(''); setKw(''); }}
            kind="ghost"
          >
            清除
          </Btn>
        )}
        {grouped && (
          <Btn onClick={() => setOpenAccts(new Set(groups.map((g) => g.account_id)))}>
            展开全部
          </Btn>
        )}
        {/* ★ v4.75.0：账号（分组）顺序恢复默认（按 id 升序 = 没手动排过时的顺序） */}
        {grouped && groups.length >= 2 && (
          <Btn
            kind="ghost"
            onClick={() => void restoreAccountOrder()}
            title="把账号分组顺序恢复成默认（按入库先后）。只动分组顺序，不动角色顺序与打卡数据。"
          >
            ↺ 账号顺序
          </Btn>
        )}
        {/* ★ v4.74.8：平铺模式的恢复默认顺序入口（分组模式在各自账号头上） */}
        {!grouped && rows.length >= 2 && (
          <Btn kind="ghost" onClick={() => void restoreRowOrder()} title="把角色顺序恢复成默认（同账号内按入库先后）。只动顺序，不动打卡数据。">
            ↺ 恢复默认顺序
          </Btn>
        )}
      </div>

      {/* ★ 键盘提示：功能做了不告诉用户等于不存在 */}
      <div className="ck-kbd-tip">
        <b>键盘可用</b>
        <span>方向键移动 · 空格切换 · Shift+↓ 整行补齐 · Home/End 行首行尾</span>
        <span>· 点角色名=整行补齐 · 点列头=该任务全角色补齐 · 分组里的「一键全清」=整个账号</span>
        {/* ★ v4.74.7：行排序入口不告诉用户等于不存在（手柄平时是隐形的） */}
        <span>· 角色名上悬停出 ⠿ 可拖动排序（或 ↑↓），顺序与「角色名录」共用、落库保存</span>
        {/* ★ v4.75.0：账号（分组）顺序同样可调 */}
        <span>· 账号分组头悬停出 ⠿ 可拖动调序（或 ↑↓），矩阵 / 名录 / 顶部切换器三处同源</span>
      </div>

      <div
        className="ck-kbd"
        tabIndex={0}
        onKeyDown={onKey}
        ref={kbdRef}
      >
      {rows.length === 0 ? (
        // ★ v4.49.4：矩阵空了先分清是哪一种空，再说对应的下一步。
        //   下面四支**顺序有意义**：先判"数据层面根本没角色"（最常见也最容易被说反），
        //   再判筛选（账号 / 关键词 / 只看未完成），最后才是兜底。
        totalChars === 0 ? (
          <Empty
            icon="👤"
            title="这一页现在画不出任何格子：角色名录是空的"
            desc={
              <>
                <div>
                  这一周期有 <b>{data?.headlines.length ?? 0}</b> 条任务等着记
                  {data && data.headlines.length > 0 && (
                    <>（{data.headlines.slice(0, 3).join('、')}
                      {data.headlines.length > 3 ? ' 等' : ''}）</>
                  )}
                  ，但打卡矩阵的<b>一行就是一个角色</b> —— 这个游戏下 0 个角色，
                  所以没有行可画。<b>不是任务没建</b>。
                </div>
                <div style={{ marginTop: 6 }}>
                  去「角色」页给这个游戏加几个角色，切回来立刻可以勾选；
                  也可以先在顶栏换到一个已经有角色的游戏。
                </div>
              </>
            }
            action={
              <div className="tb-row" style={{ gap: 8, alignItems: 'center', flexWrap: 'wrap' }}>
                {onGo && <Btn kind="primary" onClick={() => onGo('chars')}>去加角色</Btn>}
                {onGoTemplates && <Btn onClick={onGoTemplates}>去看任务模板</Btn>}
                <Btn onClick={load}>刷新</Btn>
              </div>
            }
          />
        ) : !acctHasChar ? (
          <Empty
            icon="👤"
            title="当前选中的账号在这个游戏下没有角色"
            desc={`这一页共 ${totalChars} 个角色，但都不在你选的这个账号下。把顶栏的账号切回「全部」或换成别的账号即可。`}
            action={<Btn onClick={load}>刷新</Btn>}
          />
        ) : kw.trim() ? (
          <Empty
            icon="🔍"
            title="没有匹配的角色"
            desc={`「${kw.trim()}」没匹配到任何角色名或账号名。换个关键词，或把关键词清空。`}
          />
        ) : onlyUndone ? (
          <Empty
            icon="🎉"
            title="全部刷完了"
            desc={`当前可见的 ${visibleCols.length} 列下，${totalChars} 个角色全部已完成。辛苦了。`}
          />
        ) : (
          <Empty
            icon="▸"
            title="当前筛选下没有角色"
            desc={`这一页共 ${totalChars} 个角色，都被上面的筛选条件挡掉了。清掉筛选即可看到矩阵。`}
          />
        )
      ) : grouped ? (
        <div className="ck-grps">
          {groups.map((g, gi) => {
            const open = openAccts.has(g.account_id);
            const allDone = g.full === g.rows.length;
            return (
              <div
                key={g.account_id}
                className={
                  'ck-g' +
                  (allDone ? ' done' : '') +
                  (acctSrt.dragIdx === gi ? ' srt-drag' : '') +
                  (acctSrt.overIdx === gi && acctSrt.dragIdx !== gi
                    ? acctSrt.overSide === 'after' ? ' srt-over-after' : ' srt-over-before'
                    : '')
                }
                {...acctSrt.attrs(gi)}
              >
                <div className="ck-g-hd">
                  {/* ★ v4.75.0：账号分组拖拽手柄（触屏入口；鼠标从整块都能起手） */}
                  <span className="ck-g-grip srt-handle" title="拖动调整账号分组顺序">⠿</span>
                  <button className="ck-g-btn" onClick={() => toggleGroup(g.account_id)}>
                    <span className="ck-g-ar">{open ? '▾' : '▸'}</span>
                    <span className="ck-g-n">{g.label}</span>
                    <span className="ck-g-c">{g.rows.length} 个角色</span>
                    <span className="ck-g-p">{g.done}/{g.total}</span>
                    {allDone && <span className="ck-g-ok">全清</span>}
                  </button>
                  <span className="ck-g-bar">
                    <Bar value={g.done} max={Math.max(1, g.total)} color={C.green} h={5} />
                  </span>
                  {/* ★ v4.75.0：账号分组 ↑↓（与手柄同一落库通道，边界处自动禁用） */}
                  <span className="ck-row-ops">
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
                  {!allDone && (
                    <button
                      className="cd-op"
                      onClick={() => batchAccount(g.account_id, g.label)}
                      disabled={batchBusy === `a${g.account_id}`}
                      title="把这个账号今天没做的项全部标记完成"
                    >
                      {batchBusy === `a${g.account_id}` ? '…' : '一键全清'}
                    </button>
                  )}
                  {/* ★ v4.74.8：本账号角色顺序恢复默认（按 id 升序 = 没手动排过时的顺序） */}
                  <button
                    type="button"
                    className="cd-op"
                    onClick={() => void restoreRowOrder(g.account_id)}
                    title="把这个账号下的角色顺序恢复成默认（按入库先后）。只动顺序，不动任何打卡数据。"
                  >
                    ↺ 顺序
                  </button>
                </div>
                {open && (
                  <Card>
                    {/* ★ v4.73.4：直接传稳定引用（useCallback），不再包内联箭头；
                        本地行号 → 全局行号由 Matrix 经下方 localToGlobal 换算后，
                        以 gri 作为 rowIdx 传进来 —— toggle/batchRow/undoRow 用
                        全局 rows[gri] 定位，与扁平模式同一套语义。 */}
                    <Matrix
                      rows={g.rows}
                      headlines={view.headlines}
                      categories={view.categories}
                      limits={view.limits}
                      runModes={view.runModes}
                      colMap={visibleCols}
                      onCell={toggle}
                      onOverride={doOverride}
                      onRow={batchRow}
                      onRowUndo={undoRow}
                      onCol={batchCol}
                      onColUndo={undoCol}
                      busy={busy}
                      batchBusy={batchBusy}
                      compactName
                      focus={focus}
                      onFocus={setFocus}
                      localToGlobal={g.localToGlobal}
                      catCtx={catCtx}
                      onReorderRow={reorderRows}
                    />
                  </Card>
                )}
              </div>
            );
          })}
        </div>
      ) : (
        <Card>
          <Matrix
            rows={dispRows}
            headlines={view.headlines}
            categories={view.categories}
            limits={view.limits}
            runModes={view.runModes}
            colMap={visibleCols}
            onCell={toggle}
            onOverride={doOverride}
            onRow={batchRow}
            onCol={batchCol}
            onRowUndo={undoRow}
            onColUndo={undoCol}
            busy={busy}
            batchBusy={batchBusy}
            focus={focus}
            onFocus={setFocus}
            catCtx={catCtx}
            onReorderRow={reorderRows}
          />
        </Card>
      )}

      {/* ══════════════════════════════════════════════════════════════
          ★ v4.49.3 账号级日常 —— 这一整块以前是**不可交互的死文字**。

          它身上叠了三个缺陷，每一个单独都能让功能"从不发生"：
            ① 模板表里没有"完成粒度"这一列 → 没有任何途径声明一条任务是账号级；
            ② 区块内容靠 `EXISTS(... character_id IS NULL)` 反推 → 循环依赖，恒为空
               （真实库取证：task_completions 0 行 ⇒ 连标题都不渲染）；
            ③ 即使有数据，这里渲染的也只是 <span> —— 没有 onClick、没有键盘入口。
          所以"账号级任务打不了卡"不是一处漏写，而是三层叠起来的结果；
          只修第 ③ 层会在真实库上毫无变化（列表本来就是空的）。

          ★ 现已抽成 renderAccountLevelSection()，供本视图与上方「仅账号级」精简分支
          共用同一份逻辑，避免两处口径分叉。
          ══════════════════════════════════════════════════════════════ */}
      {renderAccountLevelSection()}

      </div>

      <Note>
        矩阵只列<b>角色级</b>任务，可切「每日 / 每周 / 每月 / 赛季」。
        账号级任务（一个账号只做一次，如每日签到 / 领邮件）单独列在上方，
        因为它们在角色名录里找不到对应的人，混进矩阵会变成无法勾选的幽灵行。
        <br />
        <b>哪条任务算账号级，是你在「任务模板」里声明的</b> —— 建模板时把
        <b>完成粒度</b>选成「每个账号完成一次」的任务进上方区块；
        选「每个角色各完成一次」（默认）的进矩阵。
        两边都不进的只有一种情况：粒度值写错了 —— 所以它只能从下拉里选。
      </Note>

      {evidenceItem && (
        <Modal title={`溯源 · ${evidenceItem}`} onClose={() => setEvidenceItem(null)} width={560}>
          <div className="ern-ev">
            {evidenceLoading && <div className="ern-hint">加载溯源中…</div>}
            {evidenceErr && (
              <div className="ern-warn">
                {evidenceErr}
                <div className="tb-row">
                  <Btn kind="primary" onClick={() => openEvidence(evidenceItem)}>重试</Btn>
                </div>
              </div>
            )}
            {!evidenceLoading && !evidenceErr && evidence && evidence.length === 0 && (
              <div className="ern-hint">
                {evidenceMeta.unreadable > 0 ? (
                  <>
                    近 30 天有 <b>{evidenceMeta.unreadable}</b> 条记账，但它们的产出数据
                    <b>格式异常、无法解析</b>，因此一条明细也没能回放。
                    <br />
                    这不是"没有记过账"，而是"记了但读不出来"。可在「数据体检」里查这几条记录。
                  </>
                ) : (
                  '没有找到这条物品的记账明细（可能已超出近 30 天范围）。'
                )}
              </div>
            )}
            {!evidenceLoading && !evidenceErr && evidence && evidence.length > 0 && (
              <>
                {/* ★ v4.49.1：口径必须自洽。
                    旧文案一句话里混了两个上限 —— 先说「样本数超过单次上限 50 条」，
                    紧接着「此处只回放最近 N 条」（N 是页面真正渲染的 ≤5 条），
                    而后端的 LIMIT 截的是**记账记录**、前端却按"样本条数"念 —— 自相矛盾。
                    现在 matched 是真实总数，页面照实说「命中多少 / 这里列多少 / 还有多少没展开」。 */}
                <div className="ern-ev-hint">
                  近 30 天共扫 <b>{evidenceMeta.scanned}</b> 次记账，命中{' '}
                  <b>{evidenceMeta.matched}</b> 条明细；下面按时间倒序列出最近{' '}
                  {Math.min(evidence.length, 5)} 条，其余{' '}
                  {Math.max(evidenceMeta.matched - Math.min(evidence.length, 5), 0)} 条未展开。
                </div>
                {evidenceMeta.scan_capped && (
                  <div className="ern-ev-warn">
                    近 30 天的记账记录过多，本次只扫了最近 {evidenceMeta.scanned} 次，
                    更早的没有参与 —— 上面的 <b>{evidenceMeta.matched}</b> 条只是
                    <b>下限</b>，实际可能更多。想看全，请缩小时间范围。
                  </div>
                )}
                {evidenceMeta.unreadable > 0 && (
                  <div className="ern-ev-warn">
                    另有 {evidenceMeta.unreadable} 条记账的产出数据格式异常，未能解析、
                    未参与本次回放 —— 这里的次数因此偏少，不代表这些账没记过。
                  </div>
                )}
                {evidence.slice(0, 5).map((e) => {
                  const cb = evConfBadge(e.confidence);
                  return (
                    <div key={`${e.completion_id}_${e.occurred_on}`} className="ern-ev-row">
                      <span className="ern-ev-ch">{e.character_name ?? '账号级'}</span>
                      <span className="ern-ev-ac">{e.account_label}</span>
                      <span className="ern-ev-d">{e.occurred_on}</span>
                      <span className="ern-ev-q">
                        +{e.qty.toLocaleString('zh-CN')}
                        {e.unit && e.unit !== 'item' && e.unit !== 'point' ? ` ${e.unit}` : ''}
                      </span>
                      <span className="ern-ev-src">{e.source_type}</span>
                      <span className={`ern-ev-conf ${cb.cls}`}>{cb.text}</span>
                    </div>
                  );
                })}
              </>
            )}
          </div>
        </Modal>
      )}

      {/* ★ v4.73.0：次数型任务的完成弹窗（烽行险道每周 10 次那一类）。
          录完刷新三处：矩阵（看 N/10）、收益汇总、周限配额条。 */}
      {dlg && (
        <CompletionDialog
          gameId={gameId}
          templateId={dlg.templateId}
          taskName={dlg.taskName}
          cycle={cycle}
          accountId={dlg.accountId}
          characterId={dlg.characterId}
          limitMax={dlg.limitMax}
          limitUnit={dlg.limitUnit}
          limitNote={dlg.limitNote}
          onClose={() => setDlg(null)}
          onConfirmed={() => {
            setDlg(null);
            load({ silent: true });
            loadEarnings();
            loadQuota();
          }}
        />
      )}
    </div>
  );
}
