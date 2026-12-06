// 批量记账结果 —— 唯一真源（v4.52.0 从 ChecklistPanel.tsx 抽出）
//
// ★ 为什么要抽出来
//
// 「导入式打卡」这条链路有**两个**入口：
//   ① 「打卡」页的 ImportDropzone → ChecklistPanel.handleImport
//   ② 「引导卡」的快速开始（v4.51.0）→ QuickStartDialog
//
// 抽取前，`BatchResult` / `lineText` / `batchToast` 都是 ChecklistPanel 的**局部私有定义**，
// 第二个入口想显示同一句落库结果，只能把这段逻辑再抄一份 ——
// 而「两处各算一遍」正是本项目最贵的缺陷来源（口径漂移，两边悄悄不一致，且永不报错）。
// 所以这里把类型与文案**抽成一份**，两个入口都 import 它。
//
// ⚠️ 纪律：改这个文件等于改**所有**批量记账结果的显示。
//   任何"这里显示得更好看一点"的改动都会同时影响打卡页的提示，
//   不许在调用方各自加工 —— 那就又变成两份口径了。

/** 按物品聚合的收益行。★ 实测/估算必须分开读，混在一起等于把估算伪装成实测 */
export type EarningLine = {
  item_code: string;
  unit: string | null;
  qty: number;
  observed_qty: number;
  estimate_qty: number;
  parts: number;
  /** 由多少条「完整体记账」（qty>0）聚合而来 */
  sample_count: number;
  /** measured / mixed / estimate：按样本里最保守那一项取 */
  confidence: string;
  /** 样本里最新的 completed_at（毫秒） */
  as_of_ms: number | null;
  /** 最早一条 completion 的 id（溯源锚点） */
  last_completion_id: number | null;
  game_id: number | null;
  /** 通货编号（items.code）。只有"这一项产出就是游戏基准通货"时才有值 */
  currency: string | null;
};

/**
 * 折不出钱的通货：有币种编号，但汇率台账里还没有这款游戏的汇率。
 *
 * ★ v4.54.0：与「根本没打卡」必须分得开 —— 两者金额都是 0，
 *   但一个该去补汇率、一个该去打卡。分不开 = 把用户引向错误的动作。
 */
export type RateMissing = {
  game_id: number;
  currency_code: string;
  currency_name: string | null;
  qty: number;
};

/** 一条待记账目标（与后端 BatchTarget 对齐） */
export type Target = { template_id: number; account_id: number; character_id: number | null };

/** `record_completion_batch` 的返回值。★ 字段名照抄后端 `earnings::BatchResult` */
export type BatchResult = {
  written: number;
  skipped: number;
  failed: number;
  /** 写入成功但产出完全无数据（收益留空，不是 0） */
  no_data: number;
  /** 填入值含估算/过期，已存为草稿待核对 */
  need_confirm: number;
  earnings: EarningLine[];
  cycle_key: string;
  /** v4.54.0：本次记账后，涉及账号**当天**的日收益合计（分）。
   *   ⚠️ 口径是「当天累计」不是「本次新增」—— 文案必须照这个说。 */
  day_revenue_cents: number;
  /** v4.54.0：折不出钱的通货（缺汇率）。空数组 = 不缺。 */
  rate_missing: RateMissing[];
};

/** 收益行的紧凑文案：`金币 +1,200` */
export function lineText(l: EarningLine): string {
  const unit = l.unit && l.unit !== 'item' && l.unit !== 'point' ? l.unit : '';
  const n = l.qty.toLocaleString('zh-CN');
  return unit ? `${l.item_code} +${n} ${unit}` : `${l.item_code} +${n}`;
}

/**
 * 把一批记账结果变成一句人话。
 *
 * ★ 为什么要连「跳过 / 无产出 / 待核对」都念出来：
 *   只报「成功 N 项」会把三件必须知道的事藏起来 ——
 *   哪些因为已经记过被跳过（用户以为记了 10 条其实 4 条是重复的）、
 *   哪些写进去了但收益是空的（后面折钱时会发现没数）、
 *   哪些是估算值需要核对（草稿态，不确认就一直是估算）。
 */
export function batchToast(r: BatchResult, prefix: string): string {
  const parts = [`${prefix}：${r.written} 项`];
  if (r.skipped > 0) parts.push(`跳过 ${r.skipped}（已记过）`);
  if (r.failed > 0) parts.push(`失败 ${r.failed}`);
  if (r.earnings.length > 0) parts.push(r.earnings.slice(0, 3).map(lineText).join(' · '));
  if (r.no_data > 0) parts.push(`${r.no_data} 项无产出数据（已留空）`);
  if (r.need_confirm > 0) parts.push(`${r.need_confirm} 项为估算值待核对`);
  if (r.rate_missing && r.rate_missing.length > 0) {
    parts.push(rateMissingText(r.rate_missing));
  }
  return parts.join(' · ');
}

/** 分 → 元（两位小数） */
export function yuan(cents: number): string {
  return (cents / 100).toFixed(2);
}

/**
 * 「今天折了多少钱」那一句。
 *
 * ★ 口径是**当天累计**，不是本次新增 —— 今天打第二次卡时这里含第一次那份。
 *   说成「本次收益」就是把累计当新增，属于界面在说谎。
 */
export function dayRevenueText(cents: number): string {
  return `今天累计 ¥${yuan(cents)}`;
}

/**
 * 缺汇率那一句 —— 告诉用户**缺的是哪一款**，好让他知道去录什么。
 *
 * ★ 为什么必须单列一句：金额 0 有两种完全不同的成因
 *   （根本没打卡 / 打了但缺汇率），只把金额念出来等于没说。
 */
export function rateMissingText(missing: RateMissing[]): string {
  if (!missing || missing.length === 0) return '';
  const names = Array.from(
    new Set(missing.map((m) => m.currency_name || m.currency_code)),
  );
  return `${missing.length} 项折不出钱：汇率台账里还没有「${names.join('、')}」的汇率`;
}
