// T-TASK-09 阶段四：记账自动化（批量勾选 → 自动带入产出 → 完成即计收益）
//
// ⚠️ 本模块**只记账**。
//    它不读游戏进程、不读内存、不发送任何输入（红线 R1/R2/R3）。
//
// ★ 「自动打卡」在本项目里的确切含义，必须说清楚：
//     用户点「已完成」→ 系统按**已有数据**自动把产出数值填进去并汇总收益。
//     而不是系统替用户判断任务是否完成。
//   BrickDeck 读不到游戏内状态，任何"自动判定完成"都是编造。
//   所以本模块提供的是**批量记账**：一键把一批 (任务 × 角色) 记成完成，
//   并保证每条记录都带上可溯源的产出值，而不是空壳。
//
// ★ 为什么要新开一个模块（原链路断在哪）：
//   旧路径 checklist → `record_completion(prefilled: [])` 传的是**空数组**，
//   连锁引发三个问题：
//     ① outputs_json 恒为 "[]" → 打卡录进去的收益永远是空的
//     ② 没有数据可加 → 收益汇总无从算起（界面只能显示格子数）
//     ③ confirm_completion 从未被调用 → 自校准永远拿不到样本
//   本模块把「解析填入值」与「写入完成记录」合并成**一次事务**，
//   顺带把 N 次 IPC 压成 1 次（106 角色 × 10 任务 = 1060 次调用 → 1 次）。
//
// ★ 一条刻意不做的设计：**自动填出的值不回流成观测样本**。
//   第 1 级取值本来就来自 player_observations 的滚动均值，如果把它再写回去，
//   同一个数字会被反复当成新样本，均值被自己锁死（自我强化污染）。
//   只有**用户手动修正过**的值才值得回流 —— 那条路径在 completion.rs 里，保持不动。

use std::collections::{HashMap, HashSet};

use rusqlite::{Connection, Result as SqlResult};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::core::auto_fill::{resolve_all_rewards, Confidence, FillResult, FillSource};
use crate::core::completion::cycle_key_for;

// ────────────────────────── 入参 ──────────────────────────

/// 一个待记账的目标：某角色的某任务
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BatchTarget {
    pub template_id: i64,
    pub account_id: i64,
    #[serde(default)]
    pub character_id: Option<i64>,
    /// ★ v4.73.0：本次记录代表「本周期做了 N 次」（默认 1）。
    ///
    /// 为什么需要它：唯一索引 (template_id, account_id, character_id, cycle_key)
    /// 决定了一个角色一个周期只能有一条完成记录。烽行险道每周 10 次、
    /// 用户实际每角色打 3 次 —— 旧模型只能记 1 次，第 2、3 次被 `already_recorded`
    /// 静默跳过，矩阵也只能显示「1/10」。
    ///
    /// ⚠️ runs 只驱动**次数显示与配额池累计**，不参与收益换算：
    ///    产出按用户填的合计走（`outputs_json`），再按 runs 乘一遍会把总量乘大。
    /// ⚠️ 越界值（<1 或 >MAX_RUNS）整条记 `failed`，不静默钳制 ——
    ///    钳成 1 等于把用户打的 3 次说成 1 次，又是界面在说谎。
    #[serde(default)]
    pub runs: Option<i64>,
}

/// 单次记录的最大次数。防止手误（多打一个 0）把矩阵显示成 100/10。
pub const MAX_RUNS: i64 = 999;

/// 把入参里的 runs 归一成合法次数：缺省 = 1，越界 = None（调用方记 failed）。
pub fn normalize_runs(runs: Option<i64>) -> Option<i64> {
    match runs {
        None => Some(1),
        Some(n) if n >= 1 && n <= MAX_RUNS => Some(n),
        Some(_) => None,
    }
}

/// 次数越界时给用户看的话（批量路径记 failed、单条路径返回 Err，共用同一份文案）。
pub fn runs_err() -> String {
    format!(
        "完成次数必须是 1 到 {} 之间的整数。不填按 1 次记；\
         多打一个 0（如把 3 打成 30）会让矩阵显示成 30/10。",
        MAX_RUNS
    )
}

#[derive(Debug, Clone, Deserialize)]
pub struct BatchRequest {
    /// daily / weekly / monthly / seasonal
    pub cycle: String,
    pub targets: Vec<BatchTarget>,
    /// ★ v4.4.0：批量撤销时显式携带写入时用的周期键，杜绝「时间漂移导致的键不一致」
    ///   （写与撤跨过重置点的极端情况下，按 `now` 重算会得到不同的键，表现为撤不掉）。
    ///   写入路径忽略此字段；仅 `undo_batch` 在 `Some` 时优先使用。
    #[serde(default)]
    pub cycle_key: Option<String>,
}

// ────────────────────────── 出参 ──────────────────────────

/// 按物品聚合的一行收益。
///
/// ★ `qty` 是**总量**，但必须同时给出 `observed_qty` / `estimate_qty` 的拆分：
///   实测值可以直接信，估算值只能算"待核对"。把两者混成一个数字展示，
///   等于把估算伪装成实测 —— 那正是本项目要避免的假象。
#[derive(Debug, Clone, Serialize)]
pub struct EarningLine {
    pub item_code: String,
    pub unit: Option<String>,
    pub qty: i64,
    /// 其中来自实测均值 / 用户自定义的部分（可直接入账）
    pub observed_qty: i64,
    /// 其中来自模板估算 / 已过期的部分（需核对）
    pub estimate_qty: i64,
    /// 由多少条记录累加而来
    pub parts: usize,
    /// 该行由多少条【完整体】记账聚合而来（qty>0 的样本数）。
    /// ★ 与 `parts` 不同：parts 是"产出项次数"，sample_count 是"记账条数"。
    pub sample_count: i64,
    /// 整行置信度：measured / mixed / estimate。按样本里最保守那一项取——
    /// 一条记录里 4 项实测 + 1 项估算，不能因为第一项实测就报成实测。
    pub confidence: String,
    /// 样本里最新的 completed_at_ms（界面要标"截至何时"，否则旧数据当现数据）
    pub as_of_ms: Option<i64>,
    /// 最早一条 completion 的 id（溯源锚点：点开即可逐条核对是哪次记账来的）
    pub last_completion_id: Option<i64>,
    /// 产出所属游戏。跨游戏总览（game_id<=0）时靠它把每行归回自己的游戏，
    /// 否则折汇会拿错游戏的汇率。
    pub game_id: Option<i64>,
    /// 通货编号（items.code）。仅当该项产出就是游戏的基准通货时才有值。
    /// 有值 + 台账里有汇率 → 能折成钱；没有 → 只能显示数量。
    pub currency: Option<String>,
}

/// 某一 (游戏, 币种) 的折算合计。
///
/// ★ 按 (游戏, 币种) 分组，**绝不跨币种相加**：
///   DNF 的金币和 PoE2 的混沌石加在一起没有任何意义，
///   硬加出来的那个"总收益 ¥"是纯粹的垃圾数字。
#[derive(Debug, Clone, Serialize)]
pub struct CurrencyTotal {
    pub game_id: i64,
    pub currency_code: String,
    /// 通货显示名（items.name_cn），取不到就是 None
    pub currency_name: Option<String>,
    pub qty: i64,
    pub gross_cents: i64,
    pub fee_cents: i64,
    pub net_cents: i64,
    pub fee_permille: i64,
    /// 折算依据的汇率观察时间 —— 界面必须标出来，否则等于把旧行情当现价
    pub rate_observed_at: i64,
}

/// 有通货编号、但汇率台账里还没有该币种的记录 → 折不了钱。
///
/// ★ 如实单列，不是"失败"。用户看到这一条就知道该去「汇率台账」录一笔，
///   而不是对着一个 0 元发呆。
#[derive(Debug, Clone, Serialize)]
pub struct RateMissing {
    pub game_id: i64,
    pub currency_code: String,
    pub currency_name: Option<String>,
    pub qty: i64,
}

/// 没有通货编号的产出（积分 / 宝图 / 门票材料 ……）。
///
/// ★ v4.26.0 A2 之前：这些**只能显示数量**（折钱得用户自己心算）。
///   现在会先去**物价台账**查单价，查得到就折出金额（`priced_cents`）；
///   查不到就在 `reason` 里**明说为什么折不了**（不许静默显示"没金额"）。
///
/// ⚠️ 铁律不变：**折不出就留空，绝不填 0**。「没录物价」和「值 0 元」是两回事。
#[derive(Debug, Clone, Serialize)]
pub struct Unpriced {
    /// 原始写法（通常是中文显示名）
    pub item_code: String,
    pub unit: Option<String>,
    pub qty: i64,
    /// ★ A2：A1 编号表解析出来的规范编号。界面拿它去物价台账对号入座
    pub canonical_code: Option<String>,
    /// ★ A2：物价台账里的单价（游戏币 / 单位）。没有 = None
    pub unit_price: Option<i64>,
    /// ★ A2：按「数量 × 单价 × 基准通货汇率」折出的**到手金额（分）**。折不出 = None
    pub priced_cents: Option<i64>,
    /// 折算所用的那条物价的观察时间（界面要标注"按 X 月 X 日的价"）
    pub price_observed_at: Option<i64>,
    /// ★ 为什么没折成钱（折成了则为 None）。给界面明说，不许含糊
    pub reason: Option<String>,
    /// ★ 警告：登记表里它是「不可折钱」的（泛称 / 非交易品），
    ///   但物价台账里你确实录了价 —— 按你的录入算了，但请确认这个价有意义
    pub warn: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct BatchResult {
    /// 新写入的完成记录条数
    pub written: usize,
    /// 已有记录、跳过（幂等：重复点不该产生第二条）
    pub skipped: usize,
    /// 单条失败（不中断整批）
    pub failed: usize,
    /// 写入成功但**产出完全无数据**的条数 —— 收益留空，绝不填 0
    pub no_data: usize,
    /// 写入成功但填入值含估算/过期的条数 —— 已存为草稿，等用户核对
    pub need_confirm: usize,
    /// 本批带来的收益（按物品聚合）
    pub earnings: Vec<EarningLine>,
    pub cycle_key: String,
    /// ★ v4.4.0：本次**实际写入**的目标清单（与 `written` 一一对应）。
    ///   供「自动检测 → 一键撤销误判」复用，是写/撤对称的另一半真源。
    pub written_targets: Vec<BatchTarget>,

    // ── v4.54.0：把「折成多少钱 / 缺哪一款汇率」带回界面 ──
    //
    // 起因：v4.53.0 把「打卡 → 日收益」接通了，但用户打完卡看到的**仍是 0 元**，
    //   而且不知道差在哪一步 —— 缺的是这款游戏的汇率。
    //   「缺什么」光后端知道没用，得让用户当场看见、并且够得着补的地方。

    /// 本次记账后，涉及账号**当天**的日收益合计（分）。
    ///
    /// ⚠️ 口径是「当天累计」不是「本次新增」：今天打第二次卡时这里含第一次那份。
    ///   界面文案必须照这个口径说（「今天累计」）—— 把累计说成新增也是界面在说谎。
    pub day_revenue_cents: i64,
    /// 本次记账里**折不出钱**的通货：有币种编号，但汇率台账里没有这款游戏的汇率。
    ///
    /// ★ 与「根本没打卡」必须分得开 —— 两者金额都是 0，
    ///   但前者该去补汇率、后者该去打卡；分不开 = 把用户引向错误的动作。
    ///   已按 (游戏, 币种) 合并：20 个账号各缺一次，界面只该看到「缺 1 款汇率」。
    pub rate_missing: Vec<RateMissing>,
}

#[derive(Debug, Clone, Serialize)]
pub struct EarningsSummary {
    pub cycle: String,
    pub cycle_key: String,
    pub lines: Vec<EarningLine>,
    /// 该周期有完成记录的总条数
    pub records: usize,
    /// 其中带产出数值的
    pub with_values: usize,
    /// 产出留空的（无数据）
    pub blank: usize,
    /// 仍是草稿、未经用户确认的
    pub draft: usize,
    /// 用户已确认过的
    pub confirmed: usize,
    /// outputs_json 解析失败的条数。
    /// ★ 如实计数并上报，不静默吞掉 —— 静默吞掉会让"解析失败"看起来像"没有收益"。
    pub unreadable: usize,
    /// 能折成钱的合计，按 (游戏, 币种) 分组
    pub currency_totals: Vec<CurrencyTotal>,
    /// 有通货编号但台账里没汇率 —— 折不了，要去录一笔
    pub rate_missing: Vec<RateMissing>,
    /// 没有通货编号的产出 —— ★ v4.26.0 A2：有物价就折出金额，没有就明说原因
    pub unpriced: Vec<Unpriced>,
    /// ★ v4.26.0 A2：非通货产出按物价折算出的**到手金额合计（分）**。
    ///   ⚠️ 刻意与 `currency_totals` **分开**：那是通货（有汇率、有手续费档），
    ///   这是道具（先折成游戏币再套基准通货汇率），口径不同不能混加 ——
    ///   混在一起就是把两种"钱"当成一种，正是本项目最忌讳的算法不诚实。
    pub priced_total_cents: i64,
}

// ────────────────────────── 核心：批量记账 ──────────────────────────

/// ★ 一批 targets 共用的周期键。**写入与撤销必须都调它** ——
///   两边各算一遍就迟早会算出不同的键，表现是"打了卡却撤不掉 / 撤掉别人的记录"。
fn batch_cycle_key(conn: &Connection, req: &BatchRequest, at_ms: i64) -> String {
    // ★ v4.3.0：周期键必须走规则感知的唯一入口（否则"写进去的键"与"读出来的键"会不是同一个）。
    //   同一批 targets 来自同一款游戏的矩阵，取首个模板所属游戏即可（复用本文件既有的
    //   `template_game_id`，它返回 Option）。
    let key_game = req
        .targets
        .first()
        .and_then(|t| template_game_id(conn, t.template_id))
        .unwrap_or(0);
    cycle_key_for(conn, key_game, &req.cycle, at_ms)
}

/// 批量记「已完成」，并在同一事务里把产出值填进去。
///
/// 幂等：同一 (模板, 账号, 角色, 周期键) 已存在则跳过，不产生第二条。
pub fn record_batch(conn: &mut Connection, req: &BatchRequest) -> SqlResult<BatchResult> {
    let now = now_ms();
    let key = batch_cycle_key(conn, req, now);

    let mut written = 0usize;
    let mut skipped = 0usize;
    let mut failed = 0usize;
    let mut no_data = 0usize;
    let mut need_confirm = 0usize;
    let mut earnings: Vec<EarningLine> = Vec::new();
    // ★ v4.4.0：收集实际写入的目标，供「自动检测 → 一键撤销」复用
    let mut written_targets: Vec<BatchTarget> = Vec::new();
    // ★ v4.53.0：收集本次真正写入的完成记录 id，供 commit 后重算日收益唯一真源。
    //   打卡此前只写 `task_completions`，而趋势 / 账本快照 / ROI 只读
    //   `account_health_daily.revenue_cents` —— 两边之间**没有任何东西把它们接起来**，
    //   于是用户打了卡，那三块依然是空的（v4.52.0 修完判据后仍补不上的根因）。
    let mut written_ids: Vec<i64> = Vec::new();

    let tx = conn.transaction()?;

    // ★ v4.73.4：一次性预取所有 target 的 template → game 映射，干掉循环内的 N+1 点查。
    //   旧写法 `template_game_id(&tx, t.template_id)` 在 1060 格循环里逐个发
    //   `SELECT game_id FROM task_templates WHERE id=?1`，把事务拉成上千次索引/全表点查。
    //   一键打卡的"卡一下"很大一部分来自这里。改成进循环前一次性 `WHERE id IN (...)` 建内存 Map，
    //   循环内 O(1) 查表。IN 占位符按目标去重后的实际数量动态生成（最多 = 模板数）。
    let mut game_of_template: HashMap<i64, i64> = HashMap::new();
    {
        let distinct_ids: Vec<i64> = req
            .targets
            .iter()
            .map(|t| t.template_id)
            .collect::<std::collections::HashSet<_>>()
            .into_iter()
            .collect();
        if !distinct_ids.is_empty() {
            let placeholders = vec!["?"; distinct_ids.len()].join(",");
            let sql = format!(
                "SELECT id, game_id FROM task_templates WHERE id IN ({})",
                placeholders
            );
            let mut stmt = tx.prepare(&sql)?;
            let ids: Vec<&dyn rusqlite::types::ToSql> =
                distinct_ids.iter().map(|v| v as &dyn rusqlite::types::ToSql).collect();
            let rows = stmt.query_map(rusqlite::params_from_iter(ids), |r| {
                Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?))
            })?;
            for row in rows {
                if let Ok((tid, gid)) = row {
                    game_of_template.insert(tid, gid);
                }
            }
        }
    }

    for t in &req.targets {
        // 0. ★ v4.73.0：次数归一化。越界（<1 或 >999）整条记 failed 并跳过 ——
        //    不静默钳制成 1：那等于把用户打的 3 次说成 1 次。
        let runs = match normalize_runs(t.runs) {
            Some(n) => n,
            None => {
                failed += 1;
                continue;
            }
        };
        // 1. 幂等检查（角色为 NULL 时唯一索引不生效，必须自己查）
        if already_recorded(&tx, t, &key)? {
            skipped += 1;
            continue;
        }

        // 2. 四级取值：解析该任务的全部产出项
        let fills = match resolve_all_rewards(&tx, t.template_id, t.account_id, t.character_id) {
            Ok(v) => v,
            // 单条失败不中断整批 —— 一个模板的 rewards_json 坏了
            // 不该让另外 1000 条也记不上账
            Err(_) => {
                failed += 1;
                continue;
            }
        };

        let valued: Vec<&FillResult> = fills.iter().filter(|f| has_value(f)).collect();
        if valued.is_empty() {
            no_data += 1;
        } else if valued.iter().any(|f| !f.confidence.can_auto_post()) {
            need_confirm += 1;
        }

        let (source, confidence) = most_conservative(&fills);
        // ★ 草稿判定：只有**全部有值且全部可直接入账**才直接确认。
        //   有任何一项是估算/过期/无数据，就留成草稿等用户核对 ——
        //   一键批量写进去的数字，系统没有资格替用户宣布它准确。
        let all_postable = !valued.is_empty() && valued.len() == fills.len()
            && valued.iter().all(|f| f.confidence.can_auto_post());
        let is_draft = if all_postable { 0i64 } else { 1i64 };

        let outputs_json = serde_json::to_string(&fills).unwrap_or_else(|_| "[]".to_string());
        tx.execute(
            "INSERT INTO task_completions
             (uuid, template_id, account_id, character_id, cycle_key, completed_at,
              fill_source, fill_confidence, is_draft, outputs_json, runs, created_at)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?6)",
            rusqlite::params![
                Uuid::new_v4().to_string(),
                t.template_id,
                t.account_id,
                t.character_id,
                key,
                now,
                source_str(source),
                confidence_str(confidence),
                is_draft,
                outputs_json,
                runs,
            ],
        )?;

        // ★ 必须在下一条 INSERT 之前取 —— last_insert_rowid 只记得住最后一行
        written_ids.push(tx.last_insert_rowid());
        written += 1;
        // ★ v4.73.4：O(1) 查表，不再为每条 target 发一次点查（见上方 game_of_template 预取）
        let gid = game_of_template.get(&t.template_id).copied();
        accumulate(&mut earnings, &fills, gid);
        written_targets.push(t.clone());
    }
    tx.commit()?;

    // ★ v4.53.0：打卡写入后，把当天的日收益唯一真源重算一遍。
    //   ⚠️ 失败一律忽略 —— 这是尽力而为的辅助动作，
    //   它不该有能力让"打卡"这件用户已经做成的事失败（§8.25 纪律 4：辅助功能失败要闭嘴）。
    // ★ v4.54.0 两处改进：
    //   ① 原来按 completion_id **逐条**重算，一次记 20 条 = 20 次全表重算，
    //      结果完全一样。改成按「账号 + 本地日期」去重后再算。
    //      （派生点仍然只有一个：`health::reconcile_daily_revenue`。）
    //   ② 重算之后**再读一遍**，把「折成多少 / 缺什么」如实带回界面 ——
    //      读是为了展示，不是第二处真源；换算仍走 `monetize_lines` 那一条路。
    let day: String = conn
        .query_row(
            "SELECT date(?1/1000,'unixepoch','localtime')",
            rusqlite::params![now],
            |r| r.get(0),
        )
        .unwrap_or_else(|_| String::new());

    let mut day_revenue_cents: i64 = 0;
    let mut rate_missing: Vec<RateMissing> = Vec::new();
    let mut touched: Vec<i64> = Vec::new();
    for t in &written_targets {
        if !touched.contains(&t.account_id) {
            touched.push(t.account_id);
        }
    }
    if !day.is_empty() {
        for account_id in &touched {
            // 写：派生唯一真源（手工 + 场次 + 打卡，三份各自记各自的）
            // ★ v4.54.0：辅助动作失败不许**完全**无声 —— 至少留一条日志。
            //   「辅助功能失败要闭嘴」的本意是**不打扰用户**（不弹错、不阻断打卡），
            //   不是连日志都不写：静默到日志里都没有 = 事后完全无法排查。
            if let Err(e) = crate::core::health::reconcile_daily_revenue(conn, *account_id, &day) {
                eprintln!(
                    "[日收益] 打卡后重算失败，日收益未更新 account={} day={} err={}",
                    account_id, day, e
                );
            }
            // 读：只为把「折成多少 / 缺什么」如实带回界面
            if let Ok(c) = crate::core::health::checkin_revenue(conn, *account_id, &day) {
                day_revenue_cents = day_revenue_cents.saturating_add(c.total_cents);
                merge_rate_missing(&mut rate_missing, &c.rate_missing);
            }
        }
    }

    earnings.sort_by(|a, b| b.qty.cmp(&a.qty));
    Ok(BatchResult {
        written,
        skipped,
        failed,
        no_data,
        need_confirm,
        earnings,
        cycle_key: key,
        written_targets,
        day_revenue_cents,
        rate_missing,
    })
}

/// 把多个账号的「缺汇率」按 (游戏, 币种) 合并。
///
/// 界面要回答的是「缺哪几款汇率」，不是「20 个账号各缺一次」——
/// 后者会把一件简单的事显示成 20 件，用户根本看不完。
fn merge_rate_missing(acc: &mut Vec<RateMissing>, add: &[RateMissing]) {
    for m in add {
        match acc
            .iter_mut()
            .find(|a| a.game_id == m.game_id && a.currency_code == m.currency_code)
        {
            Some(x) => x.qty = x.qty.saturating_add(m.qty),
            None => acc.push(m.clone()),
        }
    }
}

/// 批量撤销的出参。
///
/// ★ `missing` 必须如实报：点了"撤销这一整列"却只撤掉一半时，
///   用户需要知道另一半根本没记过（而不是以为全撤了）。
#[derive(Debug, Clone, Serialize)]
pub struct UndoResult {
    /// 实际删掉的记录条数
    pub removed: usize,
    /// 目标里本来就**没有**完成记录、无需撤销的条数
    pub missing: usize,
    /// 这批撤销作用在哪个周期键上（与写入时用同一个键算法）
    pub cycle_key: String,
}

/// ★ v4.3.0：批量撤销 —— 与 `record_batch` **对称**的另一半。
///
/// 为什么必须有它：撤销原本只有 `delete_today_completion`（单格、且 cycle_key 由前端传），
/// 于是"整行 / 整列撤销"根本做不了，而**只能补不能撤**正是
/// 「手动与自动状态不一致」的温床 —— 自动检测勾上了，用户发现是误判却只能一个个点回去。
///
/// ⚠️ 与写入共用 `batch_cycle_key`：**写进去的键就是撤掉的键**。
///    两边各算一遍 = 两处真源，迟早算出不同的键（表现：撤不掉 / 撤掉别人的记录）。
pub fn undo_batch(conn: &mut Connection, req: &BatchRequest) -> SqlResult<UndoResult> {
    // ★ v4.4.0：若调用方显式携带写入时用的周期键，优先用它 —— 杜绝写撤之间
    //   跨过重置点时、按 `now` 重算得到不同键而「撤不掉」的漂移。
    let key = match &req.cycle_key {
        Some(k) => k.clone(),
        None => batch_cycle_key(conn, req, now_ms()),
    };
    let mut removed = 0usize;
    let mut missing = 0usize;
    // ★ v4.53.0：撤销也必须把日收益重算回去，否则「打卡涨了收益、撤销却不掉」
    //   —— 那正是本项目最忌讳的"手动与自动状态不一致"。
    //   ⚠️ 必须在 DELETE **之前**取日期：删完这条记录就查不到了。
    let mut touched: Vec<(i64, String)> = Vec::new();

    let tx = conn.transaction()?;
    for t in &req.targets {
        let when: Option<String> = match t.character_id {
            Some(cid) => tx
                .query_row(
                    "SELECT date(completed_at/1000,'unixepoch','localtime')
                       FROM task_completions
                      WHERE template_id=?1 AND account_id=?2 AND character_id=?3 AND cycle_key=?4",
                    rusqlite::params![t.template_id, t.account_id, cid, key],
                    |r| r.get(0),
                )
                .ok(),
            None => tx
                .query_row(
                    "SELECT date(completed_at/1000,'unixepoch','localtime')
                       FROM task_completions
                      WHERE template_id=?1 AND account_id=?2 AND character_id IS NULL AND cycle_key=?3",
                    rusqlite::params![t.template_id, t.account_id, key],
                    |r| r.get(0),
                )
                .ok(),
        };
        if let Some(d) = when {
            if !touched.contains(&(t.account_id, d.clone())) {
                touched.push((t.account_id, d));
            }
        }
        let n = match t.character_id {
            Some(cid) => tx.execute(
                "DELETE FROM task_completions
                  WHERE template_id=?1 AND account_id=?2 AND character_id=?3 AND cycle_key=?4",
                rusqlite::params![t.template_id, t.account_id, cid, key],
            )?,
            None => tx.execute(
                "DELETE FROM task_completions
                  WHERE template_id=?1 AND account_id=?2 AND character_id IS NULL AND cycle_key=?3",
                rusqlite::params![t.template_id, t.account_id, key],
            )?,
        };
        if n > 0 {
            removed += n;
        } else {
            missing += 1;
        }
    }
    tx.commit()?;

    // ★ 与写入对称：撤销后同一天也要重算（尽力而为，失败不阻断）
    for (account_id, date) in &touched {
        let _ = crate::core::health::reconcile_daily_revenue(conn, *account_id, date);
    }

    Ok(UndoResult { removed, missing, cycle_key: key })
}

// ────────────────────────── 核心：收益汇总 ──────────────────────────

/// 汇总某游戏在某周期的已记录收益。
///
/// `game_id <= 0` 表示不过滤游戏（用于跨游戏总览）。
pub fn summarize(
    conn: &Connection,
    game_id: i64,
    cycle: &str,
    account_id: Option<i64>,
    period_start_ms: i64,
    period_end_ms: i64,
) -> SqlResult<EarningsSummary> {
    let key = cycle_key_for(conn, game_id, cycle, now_ms());

    // ★ Phase 3：改用「时间区间」过滤，而不是 cycle_key 字符串。
    //   period 必填、无默认 —— 避免"永远固定 30 天"的隐含口径。
    //   取 tc.id / tc.completed_at 是为了回填溯源字段（as_of_ms / last_completion_id）。
    let mut sql = String::from(
        "SELECT tc.id, tc.is_draft, tc.completed_at, tc.outputs_json, t.game_id
           FROM task_completions tc
           JOIN task_templates t ON t.id = tc.template_id
          WHERE tc.completed_at >= ?1 AND tc.completed_at < ?2
            AND t.archived_at IS NULL",
    );
    // 账要能按游戏、按账号收窄 —— 106 个角色全混在一起没法看
    let mut prms: Vec<rusqlite::types::Value> = vec![
        rusqlite::types::Value::Integer(period_start_ms),
        rusqlite::types::Value::Integer(period_end_ms),
    ];
    if game_id > 0 {
        sql.push_str(&format!(" AND t.game_id = ?{}", prms.len() + 1));
        prms.push(rusqlite::types::Value::Integer(game_id));
    }
    if let Some(a) = account_id {
        sql.push_str(&format!(" AND tc.account_id = ?{}", prms.len() + 1));
        prms.push(rusqlite::types::Value::Integer(a));
    }

    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt
        .query_map(rusqlite::params_from_iter(prms), |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, Option<String>>(3)?,
                r.get::<_, i64>(4)?,
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;

    let mut records = 0usize;
    let mut with_values = 0usize;
    let mut blank = 0usize;
    let mut draft = 0usize;
    let mut confirmed = 0usize;
    let mut unreadable = 0usize;
    let mut lines: Vec<EarningLine> = Vec::new();
    // ★ Phase 3：按物品聚合溯源信息（样本数 / 最新时间 / 最早 id / 最保守置信度）
    let mut agg: HashMap<String, LineAgg> = HashMap::new();

    for (cid, is_draft, completed_at, json, gid) in rows {
        records += 1;
        if is_draft != 0 {
            draft += 1;
        } else {
            confirmed += 1;
        }
        match parse_outputs(json.as_deref()) {
            None => unreadable += 1,
            Some(fills) => {
                if fills.iter().any(has_value) {
                    with_values += 1;
                } else {
                    blank += 1;
                }
                // 同一个 completion 里若同一物品出现多次，样本数只 +1（按条记账计，不是按产出项计）
                let mut counted: HashSet<String> = HashSet::new();
                for f in &fills {
                    if !has_value(f) {
                        continue;
                    }
                    let a = agg.entry(f.item_code.clone()).or_default();
                    if counted.insert(f.item_code.clone()) {
                        a.samples += 1;
                    }
                    if a.as_of_ms.map_or(true, |m| completed_at > m) {
                        a.as_of_ms = Some(completed_at);
                    }
                    if a.last_at.map_or(true, |m| completed_at < m) {
                        a.last_at = Some(completed_at);
                        a.last_id = Some(cid);
                    }
                    if is_measured_class(f.confidence) {
                        a.has_measured = true;
                    } else {
                        a.has_estimate = true;
                    }
                }
                accumulate(&mut lines, &fills, Some(gid));
            }
        }
    }

    // ★ 把溯源信息回填到收益行（按 item_code 对齐，分组口径与 accumulate 一致）
    for l in &mut lines {
        if let Some(a) = agg.get(&l.item_code) {
            l.sample_count = a.samples;
            l.as_of_ms = a.as_of_ms;
            l.last_completion_id = a.last_id;
            l.confidence = confidence_label(a.has_measured, a.has_estimate);
        }
    }

    lines.sort_by(|a, b| b.qty.cmp(&a.qty));
    let (currency_totals, rate_missing, unpriced) = monetize_lines(conn, &lines)?;
    // ★ v4.26.0 A2：非通货产出按物价折出的合计（分）。
    //   与 currency_totals 分开统计，口径不同绝不混加。
    let priced_total_cents: i64 = unpriced
        .iter()
        .filter_map(|u| u.priced_cents)
        .fold(0i64, |a, b| a.saturating_add(b));
    Ok(EarningsSummary {
        cycle: cycle.to_string(),
        cycle_key: key,
        lines,
        records,
        with_values,
        blank,
        draft,
        confirmed,
        unreadable,
        currency_totals,
        rate_missing,
        unpriced,
        priced_total_cents,
    })
}

/// 收益行溯源聚合（按 item_code 累计）
#[derive(Default)]
struct LineAgg {
    samples: i64,
    as_of_ms: Option<i64>,
    last_at: Option<i64>,
    last_id: Option<i64>,
    has_measured: bool,
    has_estimate: bool,
}

// ────────────────────────── 内部工具 ──────────────────────────

/// 模板属于哪款游戏。批量记账时用来给收益行标注来源游戏 ——
/// 没有游戏 ID 就取不到汇率，收益也就折不成钱。
fn template_game_id(conn: &Connection, template_id: i64) -> Option<i64> {
    conn.query_row(
        "SELECT game_id FROM task_templates WHERE id=?1",
        [template_id],
        |r| r.get::<_, i64>(0),
    )
    .ok()
}

fn already_recorded(conn: &Connection, t: &BatchTarget, key: &str) -> SqlResult<bool> {    let n: i64 = match t.character_id {
        Some(cid) => conn.query_row(
            "SELECT COUNT(*) FROM task_completions
              WHERE template_id=?1 AND account_id=?2 AND character_id=?3 AND cycle_key=?4",
            rusqlite::params![t.template_id, t.account_id, cid, key],
            |r| r.get(0),
        )?,
        None => conn.query_row(
            "SELECT COUNT(*) FROM task_completions
              WHERE template_id=?1 AND account_id=?2 AND character_id IS NULL AND cycle_key=?3",
            rusqlite::params![t.template_id, t.account_id, key],
            |r| r.get(0),
        )?,
    };
    Ok(n > 0)
}

/// 有产出值才算"有数据"。
///
/// ★ `qty = Some(0)` 也算无数据：任务不可能产出 0 个银两，
///   出现 0 只可能是上游把"不知道"写成了 0。宁可留空，也不要显示 0。
fn has_value(f: &FillResult) -> bool {
    matches!(f.qty, Some(q) if q > 0)
}

/// 累加进收益行；无值/非正数直接跳过（**绝不累加 0**）。
pub fn accumulate(lines: &mut Vec<EarningLine>, fills: &[FillResult], game_id: Option<i64>) {
    for f in fills {
        let qty = match f.qty {
            Some(q) if q > 0 => q,
            _ => continue,
        };
        let idx = match lines.iter().position(|l| l.item_code == f.item_code) {
            Some(i) => i,
            None => {
                lines.push(EarningLine {
                    item_code: f.item_code.clone(),
                    unit: f.unit.clone(),
                    qty: 0,
                    observed_qty: 0,
                    estimate_qty: 0,
                    parts: 0,
                    sample_count: 0,
                    confidence: String::new(),
                    as_of_ms: None,
                    last_completion_id: None,
                    game_id,
                    currency: f.currency.clone(),
                });
                lines.len() - 1
            }
        };
        let l = &mut lines[idx];
        if l.unit.is_none() {
            l.unit = f.unit.clone();
        }
        // ★ 通货编号只在第一次有值时落定，且**不允许被别的值覆盖**：
        //   同一个物品名在两条任务里若一个写了通货编号、一个没写，
        //   合并后必须保留那个编号，否则整行就折不了汇了。
        if l.currency.is_none() {
            l.currency = f.currency.clone();
        }
        l.qty += qty;
        if f.confidence.can_auto_post() {
            l.observed_qty += qty;
        } else {
            l.estimate_qty += qty;
        }
        l.parts += 1;
    }
}

/**
 * ★ v4.26.0 A2：给「没有通货编号的产出」按物价台账折一次钱。
 *
 * 链路（每一步都诚实可查）：
 *   产出数量 × 物价台账单价（游戏币）→ 折成游戏币总额 → 套基准通货汇率 → 到手金额（分）
 *
 * ★ 为什么必须每一步都可能"折不出"且**明说原因**：
 *   折不出就留空（`priced_cents = None`），界面显示的是"为什么折不了"，不是 0。
 *   「没录物价」和「值 0 元」是两回事 —— 这是本项目反复强调的那条铁律
 *   （v2.19.0 曾经用 `unwrap_or(0.003)` 编了一个汇率出来，用户看到的是凭空算出的金额）。
 *
 * ★ `warn` 的存在理由：
 *   A1 编号表里 `priceable=false` 的项（斜杠拼盘 / 积分 / 外观 / 账绑材料）**不该折钱**。
 *   但如果用户自己在物价台账里给它录了价 —— 那是用户的事实断言，比"待核实"更可靠，
 *   所以**照算**，同时挂一条 warn 提示确认。既不吞掉用户的录入，也不假装"应该有价"。
 */
fn price_unpriced(conn: &Connection, l: &EarningLine) -> Unpriced {
    let mut u = Unpriced {
        item_code: l.item_code.clone(),
        unit: l.unit.clone(),
        qty: l.qty,
        canonical_code: None,
        unit_price: None,
        priced_cents: None,
        price_observed_at: None,
        reason: None,
        warn: None,
    };

    let gid = match l.game_id {
        Some(g) => g,
        None => {
            u.reason = Some("这条产出连属于哪款游戏都没记下来，无从取物价".to_string());
            return u;
        }
    };
    // 游戏 code（编号表按 game_code 关联，不是 game_id）
    let game_code: Option<String> = conn
        .query_row("SELECT code FROM games WHERE id=?1", [gid], |r| r.get(0))
        .ok();
    let game_code = match game_code {
        Some(c) => c,
        None => {
            u.reason = Some("找不到这条产出所属的游戏，无从取物价".to_string());
            return u;
        }
    };

    // ① 显示名 → 规范编号（A1）
    let canonical = crate::core::item_registry::resolve_code(conn, &game_code, &l.item_code)
        .unwrap_or(None)
        .unwrap_or_else(|| l.item_code.clone());
    u.canonical_code = Some(canonical.clone());
    let entry = crate::core::item_registry::get(conn, &game_code, &canonical).unwrap_or(None);

    // ② 物价台账：规范编号优先、原名兜底
    let price = match crate::core::price::latest_price_any(conn, gid, &canonical, &l.item_code) {
        Ok(p) => p,
        Err(_) => {
            u.reason = Some("读物价台账时出错（不影响其它产出）".to_string());
            return u;
        }
    };
    // ③ ★ v4.67.0 兜底：编号表登记的**默认参考单价**（如诛仙「天级挖宝材料」= 40 万银两）。
    //    只在台账里一条记录都没有时启用，且**必须挂 warn 说明它是默认值** ——
    //    用户一旦在台账记过真实成交价，② 优先，默认值自动失效。
    //    ⚠️ 绝不许让默认值冒充"已核实的行情"。
    let (unit, observed_at) = match price {
        Some(p) => (p.price, Some(p.observed_at)),
        None => match entry.as_ref().and_then(|e| e.default_unit_price) {
            Some(p) => {
                u.warn = Some(format!(
                    "物价台账里还没有它的记录，暂按登记表的默认参考单价 {} 游戏币/个计算 —— 请到「物价台账」记一笔你的实际成交价",
                    p
                ));
                (p, None)
            }
            None => {
                u.reason = Some(match entry.as_ref() {
                    Some(e) if !e.priceable => format!(
                        "编号表把它登记为「不可折钱」（category={}）—— 它是{}，本来就不该有单价",
                        e.category.as_deref().unwrap_or("未分类"),
                        match e.category.as_deref() {
                            Some("aggregate") => "一个泛称（斜杠拼盘），不是单个道具",
                            Some("cosmetic") => "账号绑定的外观，不可交易",
                            Some("score") => "积分/贡献，非交易品",
                        Some("resource") => "消耗类资源，不是商品",
                        Some("cost") => "开销项，不是产出",
                            _ => "不可交易品",
                        }
                    ),
                    _ => "物价台账里还没有它的单价 —— 到「物价台账」记一笔，这里就会开始折钱".to_string(),
                });
                return u;
            }
        },
    };
    u.unit_price = Some(unit);
    u.price_observed_at = observed_at;

    if entry.as_ref().map(|e| !e.priceable).unwrap_or(false) {
        u.warn = Some(format!(
            "编号表把它登记为「不可折钱」（category={}），\
             但你在物价台账里给它录了价 —— 已按你的录入计算，请确认这个价有意义",
            entry.as_ref().and_then(|e| e.category.clone()).unwrap_or_default()
        ));
    }

    // ③ 游戏币 → 人民币：套基准通货汇率（没有汇率就没有金额，绝不编）
    let base = match crate::core::currency::base_currency(conn, gid) {
        Ok(b) => b,
        Err(_) => None,
    };
    let base = match base {
        Some(b) => b,
        None => {
            u.reason = Some("这款游戏没登记基准通货，折不出人民币金额".to_string());
            return u;
        }
    };
    let rate = match crate::core::currency::latest_rate(conn, gid, &base) {
        Ok(r) => r,
        Err(_) => None,
    };
    // qty × 单价 = 游戏币总额，再套汇率（单位与打卡那一路完全相同）
    let in_game = l.qty.saturating_mul(unit.max(0));
    match crate::core::currency::monetize(in_game, rate.as_ref()) {
        Some(m) => u.priced_cents = Some(m.net_cents),
        None => {
            u.reason = Some(format!(
                "已录单价 {} 游戏币/个，但基准通货「{}」还没录汇率 —— \
                 到「汇率台账」记一笔真实成交价就能折出金额（此处不显示 0 元）",
                unit, base
            ));
        }
    }
    u
}

// ────────────────────────── v4.67.0：按数量 × 单价录入 ──────────────────────────
//
// 为什么要单开这一路（而不是让用户自己算好人民币金额填进「收益补录」）：
//   搬砖的现场事实是**数量**（挖到 3 个天级材料、开出 2 个灵珠袋），
//   不是金额。金额是"数量 × 当时的价"的**派生量**，而价格随区服/赛季浮动。
//   让用户每次心算等于把易变量固化成常量 —— 记多了账就对不上，
//   而且回头想改价时无从改起（原始数量已经丢了）。
//
//   所以这里只收 (物品, 数量)，单价取自物价台账（用户可改），
//   **折钱算法与打卡产出那一路完全相同**（`price_unpriced` 的同款链路）,
//   保证"同一款游戏同一个物品，在哪儿录出来的钱都一样"。

/// 一行「按数量 × 单价」录入
#[derive(Debug, Clone, Deserialize)]
pub struct QtyRow {
    /// 规范编号，或中文显示名（内部会过一遍别名表解析）
    pub item_code: String,
    pub qty: i64,
    /// 当场改过的单价；不传则取物价台账最新价
    pub unit_price: Option<i64>,
}

/// 一行「按数量 × 单价」的折算结果
#[derive(Debug, Clone, Serialize)]
pub struct QtyLine {
    pub item_code: String,
    pub name_cn: String,
    pub qty: i64,
    pub unit_price: Option<i64>,
    /// 数量 × 单价 = 游戏币总额
    pub in_game: Option<i64>,
    /// 折成人民币后的**净到手**金额（分）
    pub net_cents: Option<i64>,
    /// 单价来自台账时的观察时间（用户当场手填则为 None）
    pub price_observed_at: Option<i64>,
    /// 折不出钱时**明说原因**（绝不返回 0）
    pub reason: Option<String>,
    /// 登记为不可折钱、但用户仍给了价的提醒
    pub warn: Option<String>,
}

/// 把「物品 + 数量」按现有口径逐行折钱。**不会写库** —— 落库由 `health::add_qty_revenue` 负责。
///
/// ★ 单价取值的优先级（刻意写死在这里，免得两处各写一份）：
///     ① 界面当场填的单价（用户拍板，最可信）
///     ② 物价台账最新价（`price::latest_price_any`，先按规范编号找，再按显示名兜底）
///     ③ 都没有 → `net_cents = None` + `reason`，**不填 0**
pub fn price_qty_rows(
    conn: &Connection,
    game_id: i64,
    rows: &[QtyRow],
) -> SqlResult<Vec<QtyLine>> {
    let game_code: Option<String> = conn
        .query_row("SELECT code FROM games WHERE id=?1", [game_id], |r| r.get(0))
        .ok();
    let game_code = match game_code {
        Some(c) => c,
        None => return Ok(Vec::new()),
    };
    // 游戏币 → 人民币：套基准通货汇率（缺汇率就折不出，与 unpriced 那一路一致）
    let base = crate::core::currency::base_currency(conn, game_id).ok().flatten();
    let rate = match base.as_deref() {
        Some(b) => crate::core::currency::latest_rate(conn, game_id, b)
            .ok()
            .flatten(),
        None => None,
    };

    let mut out = Vec::with_capacity(rows.len());
    for r in rows {
        let canonical = crate::core::item_registry::resolve_code(conn, &game_code, &r.item_code)
            .unwrap_or(None)
            .unwrap_or_else(|| r.item_code.clone());
        let entry = crate::core::item_registry::get(conn, &game_code, &canonical).unwrap_or(None);
        let mut line = QtyLine {
            item_code: canonical.clone(),
            name_cn: entry
                .as_ref()
                .map(|e| e.name_cn.clone())
                .unwrap_or_else(|| r.item_code.clone()),
            qty: r.qty,
            unit_price: None,
            in_game: None,
            net_cents: None,
            price_observed_at: None,
            reason: None,
            warn: None,
        };

        // ③ 兜底：编号表登记的**默认参考单价**（例如诛仙「天级挖宝材料」= 40 万银两）。
        //    它是"可编辑默认值"，不是价格真源 —— 用户一旦在台账里记过价，② 优先。
        let price: Option<(i64, Option<i64>)> = match r.unit_price {
            Some(p) if p >= 0 => Some((p, None)),
            _ => match crate::core::price::latest_price_any(conn, game_id, &canonical, &r.item_code)
            {
                Ok(Some(p)) => Some((p.price, Some(p.observed_at))),
                _ => entry
                    .as_ref()
                    .and_then(|e| e.default_unit_price)
                    .map(|p| (p, None)),
            },
        };
        let (unit, observed_at) = match price {
            Some(v) => v,
            None => {
                line.reason = Some(
                    "物价台账里还没有它的单价 —— 到「物价台账」记一笔，或在本行直接填单价".to_string(),
                );
                out.push(line);
                continue;
            }
        };
        line.unit_price = Some(unit);
        line.price_observed_at = observed_at;

        if entry.as_ref().map(|e| !e.priceable).unwrap_or(false) {
            line.warn = Some(format!(
                "编号表把它登记为「不可折钱」（category={}），但你正在给它录价 —— \
                 已按你的录入计算，请确认这个价有意义",
                entry
                    .as_ref()
                    .and_then(|e| e.category.clone())
                    .unwrap_or_default()
            ));
        }

        let in_game = r.qty.saturating_mul(unit.max(0));
        line.in_game = Some(in_game);
        match crate::core::currency::monetize(in_game, rate.as_ref()) {
            Some(m) => line.net_cents = Some(m.net_cents),
            None => {
                line.reason = Some(match base.as_deref() {
                    Some(b) => format!(
                        "已录单价 {} 游戏币/个，但基准通货「{}」还没录汇率 —— \
                         到「汇率台账」记一笔真实成交价就能折出金额（此处不显示 0 元）",
                        unit, b
                    ),
                    None => "这款游戏没登记基准通货，折不出人民币金额".to_string(),
                });
            }
        }
        out.push(line);
    }
    Ok(out)
}

/// 「按数量 × 单价」的落库入口。
///
/// ★ 为什么不直接写 `revenue_cents`：
///   它是唯一真源、由 `reconcile_daily_revenue` 从四路派生。
///   这里只负责把**本路**的累计值写进 `qty_revenue_cents`，再调一次重算即可 ——
///   与手工 / 场次 / 打卡三路完全对称。任何一路自己去写 `revenue_cents`
///   都会覆盖掉其它路（v4.20.0 之前那族缺陷的根因）。
///
/// ★ 语义：**累加**（同一天可以多次录入数量）。
///   数量型录入天然是"今天又挖到几个"，覆盖语义会让第二次录入抹掉第一次。
///   界面同时提供「清零」，并常显今日累计值，避免重复点击叠加却看不见。
#[derive(Debug, Clone, Serialize)]
pub struct QtyEarningResult {
    pub lines: Vec<QtyLine>,
    /// 本次入账的金额（分）
    pub posted_cents: i64,
    /// 该账号该日「按数量录入」的累计金额（分）
    pub day_qty_cents: i64,
    /// 是否真的落库（有任意一行折不出钱 → false，一行都不写）
    pub posted: bool,
    pub note: String,
}

pub fn add_qty_revenue(
    conn: &mut Connection,
    account_id: i64,
    date: &str,
    rows: &[QtyRow],
) -> SqlResult<QtyEarningResult> {
    let gid: Option<i64> = conn
        .query_row(
            "SELECT game_id FROM accounts WHERE id=?1",
            [account_id],
            |r| r.get(0),
        )
        .ok();
    let gid = match gid {
        Some(g) => g,
        None => {
            return Ok(QtyEarningResult {
                lines: Vec::new(),
                posted_cents: 0,
                day_qty_cents: 0,
                posted: false,
                note: "找不到这个账号属于哪款游戏".to_string(),
            })
        }
    };

    let lines = price_qty_rows(conn, gid, rows)?;
    // ★ 有任意一行折不出钱 → **整批不落库**。
    //   写一半会让当日收益变成一个"说不清怎么来的"数字，比不写更难查。
    let broken = lines.iter().any(|l| l.net_cents.is_none());
    let posted_cents: i64 = lines
        .iter()
        .filter_map(|l| l.net_cents)
        .fold(0i64, |a, b| a.saturating_add(b));
    if broken {
        return Ok(QtyEarningResult {
            lines,
            posted_cents: 0,
            day_qty_cents: current_qty_revenue(conn, account_id, date)?,
            posted: false,
            note: "有物品折不出钱（缺单价或缺汇率），本次未入账。补上后再记一次即可。".to_string(),
        });
    }
    if posted_cents == 0 {
        return Ok(QtyEarningResult {
            lines,
            posted_cents: 0,
            day_qty_cents: current_qty_revenue(conn, account_id, date)?,
            posted: false,
            note: "没有可入账的行（数量为 0 或未填）".to_string(),
        });
    }

    let tx = conn.transaction()?;
    tx.execute(
        "INSERT INTO account_health_daily (account_id, date, qty_revenue_cents, created_at)
         VALUES (?1,?2,?3,?4)
         ON CONFLICT(account_id,date) DO UPDATE SET qty_revenue_cents = qty_revenue_cents + ?3",
        rusqlite::params![account_id, date, posted_cents, now_ms()],
    )?;
    // ★ v4.72.0：同事务写**单物品明细**（补 v4.67.0「只折钱、丢数量」的缺口）。
    //   走到这里 broken 已排除 —— 每行都有 unit_price 与 net_cents，故 NOT NULL 列不会缺。
    //   与金额写同一个事务：要么都落、要么都不落，不会出现「钱到了、明细丢了」。
    let created = now_ms();
    for l in &lines {
        let (unit, cents) = match (l.unit_price, l.net_cents) {
            (Some(u), Some(c)) => (u, c),
            // 理论上不可达（broken 已提前返回）；真出现就跳过这行，不写半条明细
            _ => continue,
        };
        tx.execute(
            "INSERT INTO qty_earning_lines (account_id, date, item_code, qty, unit_price, net_cents, created_at)
             VALUES (?1,?2,?3,?4,?5,?6,?7)",
            rusqlite::params![account_id, date, l.item_code, l.qty, unit, cents, created],
        )?;
    }
    tx.commit()?;
    crate::core::health::reconcile_daily_revenue(conn, account_id, date)?;
    Ok(QtyEarningResult {
        lines,
        posted_cents,
        day_qty_cents: current_qty_revenue(conn, account_id, date)?,
        posted: true,
        note: "已计入当日收益（与手工 / 场次 / 打卡三路相加，互不覆盖）".to_string(),
    })
}

/// 某账号某日「按数量录入」的累计金额（分）
pub fn current_qty_revenue(conn: &Connection, account_id: i64, date: &str) -> SqlResult<i64> {
    conn.query_row(
        "SELECT COALESCE(qty_revenue_cents,0) FROM account_health_daily
          WHERE account_id=?1 AND date=?2",
        rusqlite::params![account_id, date],
        |r| r.get(0),
    )
    .or(Ok(0))
}

/// ★ v4.67.0：清零某账号某日的「按数量录入」金额（撤销用，与 `add_qty_revenue` 对称）。
///
/// ★ v4.72.0：连明细一起删。只清零金额会留下「钱没了、明细还在」的幽灵行 ——
///   按物品统计会把它们算进去，用户看到「明明清零过怎么还有数」。
pub fn clear_qty_revenue(conn: &Connection, account_id: i64, date: &str) -> SqlResult<i64> {
    conn.execute(
        "DELETE FROM qty_earning_lines WHERE account_id=?1 AND date=?2",
        rusqlite::params![account_id, date],
    )?;
    conn.execute(
        "UPDATE account_health_daily SET qty_revenue_cents = 0
          WHERE account_id=?1 AND date=?2",
        rusqlite::params![account_id, date],
    )?;
    crate::core::health::reconcile_daily_revenue(conn, account_id, date)?;
    Ok(current_qty_revenue(conn, account_id, date)?)
}

// ────────────── v4.72.0：按物品统计 / 当日明细（读 qty_earning_lines） ──────────────
//
// ★ 为什么需要它（用户原话：「天级挖宝材料统计栏在哪里，这也是收益的一个内容」）：
//   v4.67.0 的数量通道只把折成的钱累加进 qty_revenue_cents，原始「几个」被丢掉 ——
//   「我这一共挖到几个天级挖宝材料」这种最基本的问题系统答不上来。
//   明细表（0039）补上原始记录，这两个查询把它变成界面上的统计栏。
//
// ★ 诚实口径：v4.72.0 之前录入的没有明细、**补不回来**（数量在被丢的那一刻就无法重建）。
//   所以统计只覆盖有明细的日期；界面会明说「统计自 v4.72.0 起」，
//   不把「查不到的历史」显示成 0 冒充完整。

/// 一个物品的累计统计（跨该游戏全部账号）
#[derive(Debug, Clone, Serialize)]
pub struct QtyItemStat {
    pub item_code: String,
    pub name_cn: String,
    /// 累计数量
    pub total_qty: i64,
    /// 累计游戏币（Σ 数量 × 当时单价）
    pub total_in_game: i64,
    /// 累计折合人民币（分）
    pub total_cents: i64,
    /// 录入笔数
    pub entry_count: i64,
    pub first_date: Option<String>,
    pub last_date: Option<String>,
}

/// 当日已入账的一行明细（审计追溯用：这笔钱是哪些物品凑的）
#[derive(Debug, Clone, Serialize)]
pub struct QtyDayLine {
    pub item_code: String,
    pub name_cn: String,
    pub qty: i64,
    pub unit_price: i64,
    pub net_cents: i64,
    pub created_at: i64,
}

/// 按物品统计「按数量录入」的累计数量与价值。
///
/// `days = None` → 全部时间；`Some(n)` → 最近 n 天（含今天，本地日期口径）。
/// 作用域是**整款游戏的全部账号**（统计「我挖了多少」，不是「某个账号挖了多少」）。
pub fn qty_item_stats(conn: &Connection, game_id: i64, days: Option<i64>) -> SqlResult<Vec<QtyItemStat>> {
    let since: Option<String> = days.and_then(|n| {
        if n <= 0 {
            return None;
        }
        let today = chrono::Local::now().date_naive();
        // ★ 上限 3650（10 年，v4.89.4）：n 极大时 Duration::days 会越界 panic。
        Some((today - chrono::Duration::days(n.min(3650) - 1))
            .format("%Y-%m-%d")
            .to_string())
    });
    let mut stmt = conn.prepare(
        "SELECT l.item_code,
                COALESCE(ir.name_cn, l.item_code),
                SUM(l.qty),
                SUM(l.qty * l.unit_price),
                SUM(l.net_cents),
                COUNT(*),
                MIN(l.date),
                MAX(l.date)
           FROM qty_earning_lines l
           JOIN accounts a ON a.id = l.account_id
           JOIN games g ON g.id = a.game_id
           LEFT JOIN item_registry ir ON ir.game_code = g.code AND ir.code = l.item_code
          WHERE a.game_id = ?1 AND (?2 IS NULL OR l.date >= ?2)
          GROUP BY l.item_code, ir.name_cn
          ORDER BY SUM(l.net_cents) DESC, SUM(l.qty) DESC",
    )?;
    let rows = stmt.query_map(rusqlite::params![game_id, since], |r| {
        Ok(QtyItemStat {
            item_code: r.get(0)?,
            name_cn: r.get(1)?,
            total_qty: r.get(2)?,
            total_in_game: r.get(3)?,
            total_cents: r.get(4)?,
            entry_count: r.get(5)?,
            first_date: r.get(6)?,
            last_date: r.get(7)?,
        })
    })?;
    let mut out = Vec::new();
    for r in rows {
        out.push(r?);
    }
    Ok(out)
}

/// 某账号某日「按数量录入」的明细行（按录入顺序）。
pub fn list_qty_lines(conn: &Connection, account_id: i64, date: &str) -> SqlResult<Vec<QtyDayLine>> {
    let mut stmt = conn.prepare(
        "SELECT l.item_code,
                COALESCE(ir.name_cn, l.item_code),
                l.qty,
                l.unit_price,
                l.net_cents,
                l.created_at
           FROM qty_earning_lines l
           JOIN accounts a ON a.id = l.account_id
           JOIN games g ON g.id = a.game_id
           LEFT JOIN item_registry ir ON ir.game_code = g.code AND ir.code = l.item_code
          WHERE l.account_id = ?1 AND l.date = ?2
          ORDER BY l.id",
    )?;
    let rows = stmt.query_map(rusqlite::params![account_id, date], |r| {
        Ok(QtyDayLine {
            item_code: r.get(0)?,
            name_cn: r.get(1)?,
            qty: r.get(2)?,
            unit_price: r.get(3)?,
            net_cents: r.get(4)?,
            created_at: r.get(5)?,
        })
    })?;
    let mut out = Vec::new();
    for r in rows {
        out.push(r?);
    }
    Ok(out)
}

/// 把聚合好的收益行拆成「能折汇的 / 缺汇率的 / 本来就没通货编号的」三堆。
///
/// ★ 这是收益从"数量"走向"钱"的那一步。规则：
///   - 有通货编号 + 台账里有汇率 → 折算，按 (游戏, 币种) 分别合计
///   - 有通货编号 + 台账里没汇率 → 进 rate_missing，界面上提示去录一笔，**不显示 0**
///   - 没通货编号 → 进 unpriced，只显示数量
///   任何情况下都不使用默认汇率，也不把不同币种加到一起。
pub fn monetize_lines(
    conn: &Connection,
    lines: &[EarningLine],
) -> SqlResult<(Vec<CurrencyTotal>, Vec<RateMissing>, Vec<Unpriced>)> {
    let mut totals: Vec<CurrencyTotal> = Vec::new();
    let mut missing: Vec<RateMissing> = Vec::new();
    let mut unpriced: Vec<Unpriced> = Vec::new();

    for l in lines {
        let code = match l.currency.as_deref() {
            Some(c) if !c.trim().is_empty() => c,
            _ => {
                unpriced.push(price_unpriced(conn, l));
                continue;
            }
        };
        let gid = match l.game_id {
            Some(g) => g,
            None => {
                // 连游戏都不知道，就无从取汇率也无从取物价 —— 当"没通货编号"处理，不猜
                unpriced.push(price_unpriced(conn, l));
                continue;
            }
        };

        match crate::core::currency::latest_rate(conn, gid, code)? {
            Some(rate) => match crate::core::currency::monetize(l.qty, Some(&rate)) {
                Some(m) => {
                    let name = crate::core::currency::currency_name(conn, gid, code);
                    match totals
                        .iter_mut()
                        .find(|t| t.game_id == gid && t.currency_code == code)
                    {
                        Some(t) => {
                            t.qty += m.qty;
                            t.gross_cents += m.gross_cents;
                            t.fee_cents += m.fee_cents;
                            t.net_cents += m.net_cents;
                        }
                        None => totals.push(CurrencyTotal {
                            game_id: gid,
                            currency_code: code.to_string(),
                            currency_name: name,
                            qty: m.qty,
                            gross_cents: m.gross_cents,
                            fee_cents: m.fee_cents,
                            net_cents: m.net_cents,
                            fee_permille: m.fee_permille,
                            rate_observed_at: m.rate_observed_at,
                        }),
                    }
                }
                None => missing.push(RateMissing {
                    game_id: gid,
                    currency_code: code.to_string(),
                    currency_name: crate::core::currency::currency_name(conn, gid, code),
                    qty: l.qty,
                }),
            },
            None => missing.push(RateMissing {
                game_id: gid,
                currency_code: code.to_string(),
                currency_name: crate::core::currency::currency_name(conn, gid, code),
                qty: l.qty,
            }),
        }
    }

    totals.sort_by(|a, b| b.net_cents.cmp(&a.net_cents));
    Ok((totals, missing, unpriced))
}

/// 取"最保守"的那一项作为整条记录的置信度。
///
/// 为什么不用第一项：一条记录里 4 项实测 + 1 项估算，
/// 用第一项会显示成"实测"，等于把那条估算洗白了。
fn most_conservative(fills: &[FillResult]) -> (FillSource, Confidence) {
    fn rank(c: Confidence) -> u8 {
        match c {
            Confidence::Observed => 0,
            Confidence::Confirmed => 1,
            Confidence::Custom => 2,
            Confidence::Estimate => 3,
            Confidence::Stale => 4,
            Confidence::Unknown => 5,
        }
    }
    let worst = fills
        .iter()
        .max_by_key(|f| rank(f.confidence))
        .map(|f| (f.source, f.confidence))
        .unwrap_or((FillSource::Manual, Confidence::Unknown));
    worst
}

/// 单条产出是否属于"实测 / 自定义"类（可直接入账）。
/// 估算 / 过期 / 未知 都算另一类。
pub fn is_measured_class(c: Confidence) -> bool {
    matches!(c, Confidence::Observed | Confidence::Confirmed | Confidence::Custom)
}

/// 把一组样本里最保守的置信度归类成 measured / mixed / estimate / unknown。
///
/// ★ 规则（与产品铁律一致）：
///   - 全是实测/自定义           → measured
///   - 出现任意估算/过期/无数据  → 降为 mixed
///   - 全是估算/过期/无数据      → estimate
///   - **一个样本都没有**        → unknown
///
/// ★ v4.49.0：第四档 `unknown` 是补上的窟窿。
///   旧代码写的是 `_ => "measured"`，把 `(false, false)`（零样本）
///   兜底成**最乐观**的那一档 —— 与 v4.44.0 在前端修掉的
///   `STATUS[a.status] ?? STATUS.ok` 是同一个错误，只是发生在 Rust 侧。
///   零样本说成"实测"，等于凭空给一行数据盖了章。
pub fn confidence_label(has_measured: bool, has_estimate: bool) -> String {
    match (has_measured, has_estimate) {
        (true, true) => "mixed",
        (false, true) => "estimate",
        (true, false) => "measured",
        // ★ 穷举而非 `_`：新增布尔维度时编译器会强制你补这一臂，
        //   不会静默掉进最乐观的分支。
        (false, false) => "unknown",
    }
    .to_string()
}

/// 单条样本的原始置信度档（不做 3 档压缩）。
///
/// ★ 溯源面板要能区分「估算」和「已过期」和「无数据」——
///   三者压成一个 `estimate` 就等于把"我不知道"说成"我估算了一下"。
pub fn confidence_raw(c: Confidence) -> &'static str {
    confidence_str(c)
}

fn source_str(s: FillSource) -> &'static str {
    match s {
        FillSource::UserRollingAvg => "user_rolling_avg",
        FillSource::UserCustom => "user_custom",
        FillSource::TemplateConfirmed => "template_confirmed",
        FillSource::TemplateEstimate => "template_estimate",
        FillSource::Manual => "manual",
    }
}

fn confidence_str(c: Confidence) -> &'static str {
    match c {
        Confidence::Observed => "observed",
        Confidence::Confirmed => "confirmed",
        Confidence::Custom => "custom",
        Confidence::Estimate => "estimate",
        Confidence::Stale => "stale",
        Confidence::Unknown => "unknown",
    }
}

/// 宽容解析历史 outputs_json。
///
/// ★ 库里其实存在**两种形状**，必须都认：
///     ① `FillResult`  {qty: Option<i64>, item_code, confidence, unit, ...} —— 本模块与草稿路径写入
///     ② `OutputItem`  {item_code, qty: i64, unit}                        —— confirm_and_feedback 写入
///   只认一种的话，另一批记录会被算成"没有收益" —— 那就把"用户确认过的真实收益"
///   变成了看不见的数据，比不统计更糟。
///
///   返回 None 表示 JSON 完全无法解析（计入 unreadable，如实上报）。
/// ★ v4.53.0：按 (账号, 本地日期) 聚合当天打卡记下的产出。
///
/// 为什么要有它 —— 这是 v4.52.0 留下的那个洞的另一半：
///   打卡只写 `task_completions`，而收益唯一真源 `account_health_daily.revenue_cents`
///   此前只有「自动日报手工填表」与「计时场次对账」两条写路径。
///   ⇒ 用户按引导打了卡，趋势 / 账本快照 / ROI 三块**依然全空**。
///   v4.52.0 只把判据改对了（不再谎报就绪），但**路还没通**，本版才真正铺路。
///
/// ★ 职责边界：这里只做「取数 + 聚合成收益行」，折钱一律交给 `monetize_lines`。
///   绝不在这里另写一套换算 —— 打卡页看到的钱和趋势页看到的钱必须是同一个算法
///   算出来的，另写一套就是两处真源，迟早算出两个不同的数。
///
/// ★ 日期归属口径：`date(completed_at/1000,'unixepoch','localtime')`，
///   与 `health::reconcile_daily_revenue` 里场次那半边（`ended_at ?? started_at`）是
///   两条独立的记账来源，但**落在同一天同一个格子里**，所以日期口径必须都能对上。
///
/// ★ 解析失败的产出**如实跳过**，绝不静默当成 0 累加：
///   把「数据坏了」累加成「收益 0」正是本项目最忌讳的那种谎。
pub fn account_day_lines(
    conn: &Connection,
    account_id: i64,
    date: &str,
) -> SqlResult<Vec<EarningLine>> {
    let mut stmt = conn.prepare(
        "SELECT tc.id, tc.completed_at, tc.outputs_json, t.game_id
           FROM task_completions tc
           JOIN task_templates t ON t.id = tc.template_id
          WHERE tc.account_id = ?1
            AND date(tc.completed_at / 1000, 'unixepoch', 'localtime') = ?2
            AND t.archived_at IS NULL",
    )?;
    let rows = stmt
        .query_map(rusqlite::params![account_id, date], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, Option<String>>(2)?,
                r.get::<_, i64>(3)?,
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;

    let mut lines: Vec<EarningLine> = Vec::new();
    let mut unreadable: usize = 0;
    for (_cid, _completed_at, json, gid) in rows {
        match parse_outputs(json.as_deref()) {
            Some(fills) => accumulate(&mut lines, &fills, Some(gid)),
            None => unreadable += 1,
        }
    }
    // ★ 解析失败的条数如实打日志：静默跳过会让人以为"今天没产出"，
    //   实际是"有产出但读不出来"，两件事，后者要能被查到。
    if unreadable > 0 {
        eprintln!(
            "[打卡收益] 账号 {} 在 {} 有 {} 条完成记录的产出无法解析，已跳过、未计入收益",
            account_id, date, unreadable
        );
    }
    lines.sort_by(|a, b| b.qty.cmp(&a.qty));
    Ok(lines)
}

pub fn parse_outputs(raw: Option<&str>) -> Option<Vec<FillResult>> {
    let raw = raw?;
    let v: Vec<LooseOutput> = serde_json::from_str(raw).ok()?;
    Some(
        v.into_iter()
            .map(|o| {
                let confidence = match o.confidence.as_deref() {
                    Some("observed") => Confidence::Observed,
                    Some("confirmed") => Confidence::Confirmed,
                    Some("custom") => Confidence::Custom,
                    Some("estimate") => Confidence::Estimate,
                    Some("stale") => Confidence::Stale,
                    Some("unknown") => Confidence::Unknown,
                    // ★ `None`（字段**缺失**）= 形状 ②，即用户确认后写入的真实值。
                    //   按"可直接入账"处理才对得上它的来路。
                    None => Confidence::Custom,
                    // ★ `Some(未知值)`（字段在但认不出）= 脏数据，或将来版本写入的新档位。
                    //   绝不能落到 Custom —— 那是绿档"可直接入账"，
                    //   等于把一个看不懂的值洗成"用户确认过的真实值"。
                    //   与 v4.44.0 前端修掉的 `STATUS[a.status] ?? STATUS.ok` 同一类错误：
                    //   查表失败必须落到**最保守**的那一档，不是最乐观的。
                    Some(_) => Confidence::Unknown,
                };
                FillResult {
                    qty: o.qty,
                    min_qty: None,
                    max_qty: None,
                    item_code: o.item_code.or(o.item).unwrap_or_default(),
                    source: FillSource::Manual,
                    confidence,
                    sample_size: None,
                    badge: None,
                    unit: o.unit,
                    currency: o.currency,
                }
            })
            .collect(),
    )
}

#[derive(Debug, Deserialize)]
struct LooseOutput {
    #[serde(default)]
    item_code: Option<String>,
    /// 模板 rewards_json 里用的是 `item`，一并兼容
    #[serde(default)]
    item: Option<String>,
    #[serde(default)]
    qty: Option<i64>,
    #[serde(default)]
    unit: Option<String>,
    /// 通货编号（items.code）。老记录没有这个字段 → None，属正常。
    #[serde(default)]
    currency: Option<String>,
    #[serde(default)]
    confidence: Option<String>,
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

// ────────────────────────── 单元测试 ──────────────────────────

#[cfg(test)]
mod tests {
    use super::*;
    use rusqlite::params;

    fn mem() -> Connection {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch("PRAGMA foreign_keys = ON;").unwrap();
        crate::data::migrate::run(&c).unwrap();
        c
    }

    fn fill(code: &str, qty: Option<i64>, c: Confidence) -> FillResult {
        FillResult {
            qty,
            min_qty: None,
            max_qty: None,
            item_code: code.to_string(),
            source: FillSource::TemplateEstimate,
            confidence: c,
            sample_size: None,
            badge: None,
            unit: Some("gold".to_string()),
            currency: None,
        }
    }

    /// 带通货编号的产出（能折汇的那一类）
    fn fill_cur(code: &str, qty: Option<i64>, c: Confidence, cur: &str) -> FillResult {
        FillResult {
            currency: Some(cur.to_string()),
            ..fill(code, qty, c)
        }
    }

    /// 塞一条汇率（模拟用户自己录了一笔成交）
    fn add_rate(c: &Connection, game_id: i64, code: &str, cents_per_unit: f64, fee: i64) {
        c.execute(
            "INSERT INTO exchange_rates
             (uuid, game_id, currency_code, cents_per_unit, units_per_yuan,
              fee_permille, source, observed_at, confidence, created_at)
             VALUES (?1,?2,?3,?4,?5,?6,'user_input',?7,'confirmed',?7)",
            params![
                format!("t-{}", code),
                game_id,
                code,
                cents_per_unit,
                100.0 / cents_per_unit,
                fee,
                1_760_000_000_000i64
            ],
        )
        .unwrap();
    }

    // ─────────── v4.26.0 A2：非通货产出按物价折钱 ───────────

    fn gid(c: &Connection, code: &str) -> i64 {
        c.query_row("SELECT id FROM games WHERE code=?1", [code], |r| r.get(0))
            .unwrap()
    }

    fn add_price(c: &Connection, game_id: i64, item_code: &str, name: &str, price: i64) {
        c.execute(
            "INSERT INTO price_records
             (game_id, item_code, item_name, price, unit, server_name, note, observed_at, created_at)
             VALUES (?1,?2,?3,?4,'个',NULL,NULL,?5,?5)",
            params![game_id, item_code, name, price, 1_760_000_000_000i64],
        )
        .unwrap();
    }

    /// A2 主链路：宝图（非通货）录了单价 + 基准通货有汇率 → 必须折出金额。
    #[test]
    fn 非通货产出有物价时折出金额() {
        let c = mem();
        let g = gid(&c, "mhxy");
        add_price(&c, g, "baotu", "宝图", 12_000); // 1.2 万梦幻币 / 张
        add_rate(&c, g, "mhbar", 0.0077, 0); // 1 梦幻币 = 0.0077 分

        let line = EarningLine {
            item_code: "宝图".into(),
            unit: Some("张".into()),
            qty: 10,
            observed_qty: 10,
            estimate_qty: 0,
            parts: 1,
            sample_count: 1,
            confidence: "measured".into(),
            as_of_ms: Some(1_760_000_000_000),
            last_completion_id: None,
            game_id: Some(g),
            currency: None,
        };
        let u = price_unpriced(&c, &line);
        assert_eq!(u.canonical_code.as_deref(), Some("baotu"), "显示名必须解析到规范编号");
        assert_eq!(u.unit_price, Some(12_000));
        // 10 张 × 12000 梦幻币 × 0.0077 分 = 924 分
        assert_eq!(u.priced_cents, Some(924), "数量×单价×汇率 = 实际到手（分）");
        assert!(u.reason.is_none(), "折出来了就不该再有原因");
    }

    /// 没录物价 → 折不出，**reason 要明说去哪录**，绝不能是 0。
    #[test]
    fn 没录物价时明说去哪录而不是填零() {
        let c = mem();
        let g = gid(&c, "mhxy");
        let line = EarningLine {
            item_code: "宝图".into(),
            unit: Some("张".into()),
            qty: 10,
            observed_qty: 10,
            estimate_qty: 0,
            parts: 1,
            sample_count: 1,
            confidence: "measured".into(),
            as_of_ms: None,
            last_completion_id: None,
            game_id: Some(g),
            currency: None,
        };
        let u = price_unpriced(&c, &line);
        assert_eq!(u.priced_cents, None, "没录物价 → 留空，不是 0");
        let r = u.reason.as_deref().unwrap_or("");
        assert!(r.contains("物价台账"), "原因要指到具体该去哪录：{r}");
    }

    /// ★ 聚合泛称（斜杠拼盘）没录价时，reason 要说明"它本来就不该有单价"，
    ///   而不是催用户去录一笔 —— 催了就是在制造一个假的价格。
    #[test]
    fn 泛称没录价时说明它本来就不该有单价() {
        let c = mem();
        let g = gid(&c, "mhxy");
        let line = EarningLine {
            item_code: "体力/活力".into(),
            unit: None,
            qty: 3,
            observed_qty: 3,
            estimate_qty: 0,
            parts: 1,
            sample_count: 1,
            confidence: "measured".into(),
            as_of_ms: None,
            last_completion_id: None,
            game_id: Some(g),
            currency: None,
        };
        let u = price_unpriced(&c, &line);
        assert_eq!(u.priced_cents, None);
        let r = u.reason.as_deref().unwrap_or("");
        assert!(r.contains("泛称") || r.contains("不可折钱"), "要说清它是泛称：{r}");
        assert!(!r.contains("物价台账里还没有"), "不该再去催用户给泛称录价");
    }

    /// ★ 有物价、但基准通货**还没录汇率** → 折不出人民币，reason 指向汇率台账。
    ///   这是"两步都有数据、缺第三步"的情况，最容易被人误做成"填 0"或"编个汇率"。
    #[test]
    fn 有物价但缺汇率时绝不编汇率() {
        let c = mem();
        let g = gid(&c, "mhxy");
        add_price(&c, g, "baotu", "宝图", 12_000);
        let line = EarningLine {
            item_code: "宝图".into(),
            unit: Some("张".into()),
            qty: 10,
            observed_qty: 10,
            estimate_qty: 0,
            parts: 1,
            sample_count: 1,
            confidence: "measured".into(),
            as_of_ms: None,
            last_completion_id: None,
            game_id: Some(g),
            currency: None,
        };
        let u = price_unpriced(&c, &line);
        assert_eq!(u.unit_price, Some(12_000), "单价是有的");
        assert_eq!(u.priced_cents, None, "没汇率就没有金额");
        let r = u.reason.as_deref().unwrap_or("");
        assert!(r.contains("汇率台账"), "要指到汇率台账：{r}");
    }

    /// ★ 登记为「不可折钱」的项，用户却真录了价 → **照算**，但挂 warn 请他确认。
    ///   既不吞掉用户的录入，也不假装"它本来就该有价"。
    #[test]
    fn 不可折钱项若用户录了价则照算但给警告() {
        let c = mem();
        let g = gid(&c, "mhxy");
        add_price(&c, g, "stamina_vitality", "体力/活力", 500);
        add_rate(&c, g, "mhbar", 0.0077, 0);
        let line = EarningLine {
            item_code: "体力/活力".into(),
            unit: None,
            qty: 100,
            observed_qty: 100,
            estimate_qty: 0,
            parts: 1,
            sample_count: 1,
            confidence: "measured".into(),
            as_of_ms: None,
            last_completion_id: None,
            game_id: Some(g),
            currency: None,
        };
        let u = price_unpriced(&c, &line);
        assert!(u.priced_cents.is_some(), "用户录了价就照算，不吞掉");
        assert!(u.warn.is_some(), "但必须挂一条警告请用户确认");
        assert!(u.warn.as_deref().unwrap().contains("不可折钱"));
    }

    /// 汇总里的 priced_total_cents 必须等于各非通货产出折出金额之和，
    /// 且**不混进** currency_totals（两种"钱"口径不同）。
    #[test]
    fn 道具折钱合计与通货合计分开统计() {
        let c = mem();
        let g = gid(&c, "mhxy");
        add_price(&c, g, "baotu", "宝图", 12_000);
        add_rate(&c, g, "mhbar", 0.0077, 0);

        let (totals, _missing, unpriced) = monetize_lines(
            &c,
            &[
                EarningLine {
                    item_code: "宝图".into(),
                    unit: Some("张".into()),
                    qty: 10,
                    observed_qty: 10,
                    estimate_qty: 0,
                    parts: 1,
                    sample_count: 1,
                    confidence: "measured".into(),
                    as_of_ms: None,
                    last_completion_id: None,
                    game_id: Some(g),
                    currency: None,
                },
                EarningLine {
                    item_code: "梦幻币".into(),
                    unit: Some("mhbar".into()),
                    qty: 100_000,
                    observed_qty: 100_000,
                    estimate_qty: 0,
                    parts: 1,
                    sample_count: 1,
                    confidence: "measured".into(),
                    as_of_ms: None,
                    last_completion_id: None,
                    game_id: Some(g),
                    currency: Some("mhbar".into()),
                },
            ],
        )
        .unwrap();

        assert_eq!(totals.len(), 1, "通货那一路单独一组");
        assert!(totals[0].net_cents > 0);
        assert_eq!(unpriced.len(), 1);
        let sum: i64 = unpriced.iter().filter_map(|u| u.priced_cents).sum();
        assert_eq!(sum, 924, "道具折出的钱单独合计，不与通货混加");
        assert_ne!(sum, totals[0].net_cents, "两路的金额本就不该相等");
    }

    // ── 纯函数 ──

    #[test]
    fn 无数据的项不得被累加为_0() {
        let mut lines = Vec::new();
        accumulate(&mut lines, &[fill("金币", None, Confidence::Unknown)], None);
        assert!(lines.is_empty(), "无数据不该产生收益行（填 0 会让人以为真没收益）");
    }

    #[test]
    fn 为零的产出视为无数据不累加() {
        let mut lines = Vec::new();
        accumulate(&mut lines, &[fill("金币", Some(0), Confidence::Unknown)], None);
        assert!(lines.is_empty(), "0 应被当作『不知道』，不能入账");
    }

    #[test]
    fn 实测与估算分开累计且总量正确() {
        let mut lines = Vec::new();
        accumulate(
            &mut lines,
            &[
                fill("金币", Some(100), Confidence::Observed),
                fill("金币", Some(50), Confidence::Estimate),
                fill("金币", Some(30), Confidence::Observed),
            ],
            None,
        );
        assert_eq!(lines.len(), 1, "同一物品应合并成一行");
        let l = &lines[0];
        assert_eq!(l.qty, 180);
        assert_eq!(l.observed_qty, 130, "实测部分必须单独可读");
        assert_eq!(l.estimate_qty, 50, "估算部分必须单独可读");
        assert_eq!(l.parts, 3);
    }

    #[test]
    fn 不同物品分行() {
        let mut lines = Vec::new();
        accumulate(
            &mut lines,
            &[
                fill("金币", Some(10), Confidence::Observed),
                fill("帮贡", Some(5), Confidence::Observed),
            ],
            None,
        );
        assert_eq!(lines.len(), 2);
    }

    #[test]
    fn 合并同一物品时通货编号不能被无编号的那条顶掉() {
        let mut lines = Vec::new();
        accumulate(
            &mut lines,
            &[
                fill("银两", Some(10), Confidence::Observed),
                fill_cur("银两", Some(20), Confidence::Observed, "silver"),
            ],
            Some(1),
        );
        assert_eq!(lines.len(), 1);
        assert_eq!(
            lines[0].currency.as_deref(),
            Some("silver"),
            "先遇到没编号的、后遇到有编号的，合并后必须保住编号，\
             否则整行就折不了汇了"
        );
        assert_eq!(lines[0].qty, 30);
    }

    #[test]
    fn 整条记录取最保守的置信度() {
        // 4 项实测 + 1 项估算 → 必须报成估算，不能被第一项洗白
        let fills = vec![
            fill("a", Some(1), Confidence::Observed),
            fill("b", Some(1), Confidence::Observed),
            fill("c", Some(1), Confidence::Observed),
            fill("d", Some(1), Confidence::Observed),
            fill("e", Some(1), Confidence::Estimate),
        ];
        assert_eq!(most_conservative(&fills).1, Confidence::Estimate);
    }

    #[test]
    fn 无数据项最保守() {
        let fills = vec![
            fill("a", Some(1), Confidence::Estimate),
            fill("b", None, Confidence::Unknown),
        ];
        assert_eq!(most_conservative(&fills).1, Confidence::Unknown);
    }

    #[test]
    fn 空列表不panic且报未知() {
        assert_eq!(most_conservative(&[]).1, Confidence::Unknown);
    }

    #[test]
    fn 两种历史形状都能解析() {
        // 形状 ①：FillResult（带 confidence）
        let a = parse_outputs(Some(
            r#"[{"qty":100,"item_code":"金币","confidence":"observed","unit":"gold","currency":"gold"}]"#,
        ))
        .unwrap();
        assert_eq!(a[0].qty, Some(100));
        assert_eq!(a[0].confidence, Confidence::Observed);
        assert_eq!(
            a[0].currency.as_deref(),
            Some("gold"),
            "存进 outputs_json 的通货编号要能读回来，否则历史记录永远折不了汇"
        );

        // 老记录没有 currency 字段 —— 必须能正常解析成 None，不能整条失败
        let old = parse_outputs(Some(
            r#"[{"qty":100,"item_code":"金币","confidence":"observed","unit":"gold"}]"#,
        ))
        .unwrap();
        assert_eq!(old[0].currency, None);

        // 形状 ②：OutputItem（用户确认后写入，无 confidence）
        let b = parse_outputs(Some(r#"[{"item_code":"梦幻币","qty":80000}]"#)).unwrap();
        assert_eq!(b[0].qty, Some(80000));
        assert_eq!(
            b[0].confidence,
            Confidence::Custom,
            "无 confidence 字段 = 用户确认过的真实值"
        );
    }

    #[test]
    fn 坏json返回none而不是空数组() {
        // 返回空数组会把"解析失败"伪装成"没有收益"
        assert!(parse_outputs(Some("{不是数组")).is_none());
        assert!(parse_outputs(None).is_none());
        // 空数组是合法的"确实没有产出"
        assert_eq!(parse_outputs(Some("[]")).unwrap().len(), 0);
    }

    // ── 需要数据库 ──

    fn seed_target(c: &Connection) -> (i64, i64, i64) {
        let (tpl, game): (i64, i64) =
            c.query_row("SELECT id, game_id FROM task_templates LIMIT 1", [], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })
            .unwrap();
        let (acct, ch): (i64, i64) = c.query_row(
            "SELECT a.id, ch.id FROM accounts a JOIN characters ch ON ch.account_id=a.id
              WHERE a.game_id=?1 LIMIT 1",
            params![game],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
        (tpl, acct, ch)
    }

    #[test]
    fn 批量写入幂等且收益不为空() {
        let mut c = mem();
        let (tpl, acct, ch) = seed_target(&c);
        // 先把模板产出改成确定有值的估算项，避免依赖 seed 的 null 值
        c.execute(
            "UPDATE task_templates SET rewards_json=?1 WHERE id=?2",
            params![
                r#"[{"item":"金币","min_qty":100,"max_qty":200,"unit":"gold","confidence":"estimate","as_of":"2099-01"}]"#,
                tpl
            ],
        )
        .unwrap();

        let req = BatchRequest {
            cycle: "daily".into(),
            targets: vec![BatchTarget { template_id: tpl, account_id: acct, character_id: Some(ch), runs: None }],
            cycle_key: None,
        };
        let r1 = record_batch(&mut c, &req).unwrap();
        assert_eq!(r1.written, 1);
        assert_eq!(r1.earnings.len(), 1);
        assert_eq!(r1.earnings[0].qty, 150, "min+max 取中点");
        assert_eq!(r1.earnings[0].estimate_qty, 150, "估算值必须落在估算侧");
        assert_eq!(r1.earnings[0].observed_qty, 0);
        assert_eq!(r1.need_confirm, 1, "估算值应标为待核对");

        // 再记一次必须跳过
        let r2 = record_batch(&mut c, &req).unwrap();
        assert_eq!(r2.written, 0);
        assert_eq!(r2.skipped, 1);
    }

    // ─────────── v4.73.0：一条记录记 N 次（runs） ───────────
    //
    // 根因：唯一索引 (模板,账号,角色,周期键) 决定一周期只有一行，而烽行险道
    // 每周 10 次、用户每角色打 3 次 —— 旧模型只能记 1 次，第 2、3 次被
    // already_recorded 静默跳过，矩阵只能显示 1/10。
    // 修法：一行加 runs 列表示「本周期做了 N 次」。
    //
    // ⚠️ 三条红线对应三条测试：
    //   ① runs 缺省 = 1（旧调用方零改动，行为不变）
    //   ② runs 越界整条 failed，不静默钳成 1（钳了就是界面在说谎）
    //   ③ runs 不参与收益换算（产出按合计填，再乘一遍会把总量乘大）

    #[test]
    fn normalize_runs缺省为1越界为none() {
        assert_eq!(normalize_runs(None), Some(1), "不填按 1 次记");
        assert_eq!(normalize_runs(Some(1)), Some(1));
        assert_eq!(normalize_runs(Some(3)), Some(3), "烽行险道打 3 回要能记 3");
        assert_eq!(normalize_runs(Some(MAX_RUNS)), Some(999), "上界含端点");
        assert_eq!(
            normalize_runs(Some(0)),
            None,
            "0 次是录入错误（没打过就别记），必须拒"
        );
        assert_eq!(normalize_runs(Some(-2)), None, "负数同样拒");
        assert_eq!(
            normalize_runs(Some(MAX_RUNS + 1)),
            None,
            "超上界拒 —— 钳成 999 会把用户手误（多打一个 0）变成事实"
        );
    }

    #[test]
    fn runs越界整条记failed且不落库() {
        let mut c = mem();
        let (tpl, acct, ch) = seed_target(&c);
        for (i, bad) in [0i64, -1, 1000].iter().enumerate() {
            let req = BatchRequest {
                cycle: "daily".into(),
                targets: vec![BatchTarget {
                    template_id: tpl,
                    account_id: acct,
                    character_id: Some(ch),
                    runs: Some(*bad),
                }],
                cycle_key: None,
            };
            let r = record_batch(&mut c, &req).unwrap();
            assert_eq!(r.failed, 1, "runs={} 必须整条记 failed，不静默钳制", bad);
            assert_eq!(r.written, 0, "runs={} 不许落库", bad);
            let n: i64 = c
                .query_row(
                    "SELECT COUNT(*) FROM task_completions WHERE template_id=?1",
                    params![tpl],
                    |r| r.get(0),
                )
                .unwrap();
            assert_eq!(n, 0, "第 {} 个越界值也不该留下任何行", i + 1);
        }
    }

    #[test]
    fn runs写入次数且不乘收益() {
        let mut c = mem();
        let (tpl, acct, ch) = seed_target(&c);
        c.execute(
            "UPDATE task_templates SET rewards_json=?1 WHERE id=?2",
            params![
                r#"[{"item":"金币","min_qty":100,"max_qty":200,"unit":"gold","confidence":"estimate","as_of":"2099-01"}]"#,
                tpl
            ],
        )
        .unwrap();

        // 记 3 回：产出填的是这 3 回的**合计**（中点 150 就是合计本身）
        let req = BatchRequest {
            cycle: "daily".into(),
            targets: vec![BatchTarget {
                template_id: tpl,
                account_id: acct,
                character_id: Some(ch),
                runs: Some(3),
            }],
            cycle_key: None,
        };
        let r = record_batch(&mut c, &req).unwrap();
        assert_eq!(r.written, 1);

        let runs_val: i64 = c
            .query_row(
                "SELECT runs FROM task_completions WHERE template_id=?1",
                params![tpl],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(runs_val, 3, "记了 3 回，runs 列就必须是 3");
        assert_eq!(
            r.earnings[0].qty, 150,
            "产出是合计口径：150 就是 3 回的合计，不许再 ×3 成 450"
        );

        // 再记一次同样 runs=3：唯一索引决定还是同一条 → 跳过，不变成 6
        let r2 = record_batch(&mut c, &req).unwrap();
        assert_eq!(r2.written, 0);
        assert_eq!(r2.skipped, 1, "同周期同角色同模板只能一行，重复记必须跳过");
    }

    /// ★ 守卫：写入与撤销必须**互为逆操作**，且作用在**同一个周期键**上。
    ///
    /// 这条守的是「手动与自动双向一致」里最容易坏的一半：
    /// 打卡矩阵 / 任务看板 / 自动检测写进去的记录，用户点撤销却撤不掉
    /// （于是他再点一次、系统又写一条 → 数据越点越乱）。
    /// 典型成因就是撤销时另算了一遍周期键（两处真源）。
    #[test]
    fn 撤销必须撤掉写入的那一条且周期键相同() {
        let mut c = mem();
        let (tpl, acct, ch) = seed_target(&c);
        let req = BatchRequest {
            cycle: "daily".into(),
            targets: vec![BatchTarget { template_id: tpl, account_id: acct, character_id: Some(ch), runs: None }],
            cycle_key: None,
        };

        let w = record_batch(&mut c, &req).unwrap();
        assert_eq!(w.written, 1, "前提：先得记进去");

        let u = undo_batch(&mut c, &req).unwrap();
        assert_eq!(u.removed, 1, "刚写进去的那条必须撤得掉");
        assert_eq!(u.missing, 0);
        assert_eq!(
            u.cycle_key, w.cycle_key,
            "写入和撤销必须落在同一个周期键上 —— 键不同就是两处真源，等于撤了个寂寞"
        );

        // 撤完之后必须真的查不到（is_completed 走的是同一个键入口）
        assert!(
            !crate::core::completion::is_completed(&c, tpl, acct, Some(ch), "daily")
                .unwrap_or(true),
            "撤销后仍被判定为已完成 → 界面会一直显示打过卡"
        );

        // 再撤一次：如实报「本来就没有」，不许假装撤掉了
        let u2 = undo_batch(&mut c, &req).unwrap();
        assert_eq!(u2.removed, 0);
        assert_eq!(u2.missing, 1, "没记过的目标必须报 missing，不许报成已撤销");
    }

    /// ★ v4.4.0：record_batch 必须回传本次**实际写入**的目标清单，
    ///   这是「自动检测 → 一键撤销误判」真源的另一半（写/撤对称）。
    #[test]
    fn record_batch返回实际写入目标() {
        let mut c = mem();
        let (tpl, acct, ch) = seed_target(&c);
        let req = BatchRequest {
            cycle: "daily".into(),
            targets: vec![BatchTarget {
                template_id: tpl,
                account_id: acct,
                character_id: Some(ch),
                runs: None,
            }],
            cycle_key: None,
        };
        let w = record_batch(&mut c, &req).unwrap();
        assert_eq!(w.written, 1);
        assert_eq!(
            w.written_targets.len(),
            1,
            "必须回传实际写入的目标，供前端列出「本次勾了哪些」并撤销"
        );
        assert_eq!(w.written_targets[0].template_id, tpl);
        assert_eq!(w.written_targets[0].account_id, acct);
        assert_eq!(w.written_targets[0].character_id, Some(ch));
    }

    // ─────────── v4.54.0：打卡结果要能回答「折了多少 / 缺什么」 ───────────
    //
    // 起因：v4.53.0 把「打卡 → 日收益」接通，但结果只留在后端 ——
    // 用户打完卡看到的仍是 0 元，也不知道差的是这款游戏的汇率。
    // 于是「发现缺 → 补上 → 看到金额」这最后一环必须由**出参**带出去。

    /// 造一次带指定产出的批量记账，返回 `record_batch` 的**原始出参**。
    ///
    /// ⚠️ 不复用 `seed_record`：它把出参吞了，而本组断言要看的正是出参。
    fn seed_batch_raw(c: &mut Connection, game: &str, rewards: &str) -> BatchResult {
        let tpl: i64 = c
            .query_row(
                "SELECT id FROM task_templates WHERE game_id=(SELECT id FROM games WHERE code=?1) LIMIT 1",
                params![game],
                |r| r.get(0),
            )
            .unwrap();
        c.execute(
            "UPDATE task_templates SET rewards_json=?1 WHERE id=?2",
            params![rewards, tpl],
        )
        .unwrap();
        let acct: i64 = c
            .query_row(
                "SELECT id FROM accounts WHERE game_id=(SELECT id FROM games WHERE code=?1) LIMIT 1",
                params![game],
                |r| r.get(0),
            )
            .unwrap();
        let ch: Option<i64> = c
            .query_row(
                "SELECT id FROM characters WHERE account_id=?1 LIMIT 1",
                params![acct],
                |r| r.get(0),
            )
            .ok();
        record_batch(
            c,
            &BatchRequest {
                cycle: "daily".into(),
                targets: vec![BatchTarget {
                    template_id: tpl,
                    account_id: acct,
                    character_id: ch,
                    runs: None,
                }],
                cycle_key: None,
            },
        )
        .unwrap()
    }

    /// 一条「就是游戏基准通货」的产出，数量 `qty`。
    fn currency_rewards(code: &str, qty: i64) -> String {
        format!(
            r#"[{{"item":"{code}","min_qty":{qty},"max_qty":{qty},"unit":"gold","currency_code":"{code}","confidence":"confirmed","as_of":"2026-09"}}]"#
        )
    }

    #[test]
    fn 打卡结果要带回当天折出的金额() {
        let mut c = mem();
        let gid: i64 = c
            .query_row("SELECT id FROM games WHERE code='dnf'", [], |r| r.get(0))
            .unwrap();
        // 100 万金币 = 30 元 → 1 金币 = 0.003 分，手续费 5‰
        add_rate(&c, gid, "gold", 0.003, 50);
        let r = seed_batch_raw(&mut c, "dnf", &currency_rewards("gold", 1_000_000));
        assert_eq!(r.written, 1);
        assert_eq!(
            r.day_revenue_cents, 2850,
            "打完卡要能当场看到今天折出的钱（100万×0.003分 − 5‰手续费 = 2850）"
        );
        assert!(r.rate_missing.is_empty(), "汇率齐全就不该报缺口");

        // ★ 出参好看还不够 —— 派生必须真的落进日收益唯一真源。
        //   少了这一条，会出现「界面显示 2850 元，而趋势 / 账本快照 / ROI 仍然是空的」：
        //   那三块只读 `account_health_daily.revenue_cents`，不看 `BatchResult`。
        //   （红验证里把 reconcile 那一行去掉，正是这条断言变红，其余断言全绿。）
        let acct: i64 = c
            .query_row(
                "SELECT id FROM accounts WHERE game_id=(SELECT id FROM games WHERE code='dnf') LIMIT 1",
                [],
                |r| r.get(0),
            )
            .unwrap();
        // ★ 与后端 `account_day_lines` **同一个表达式**反查刚写入那条记录的本地日期。
        //   不用 `date('now','localtime')`：它与 Rust 侧 `now_ms()` 在跨午夜时会差一天，
        //   测试会变成每天凌晨必红的定时炸弹。
        let day: String = c
            .query_row(
                "SELECT date(completed_at/1000,'unixepoch','localtime')
                   FROM task_completions ORDER BY id DESC LIMIT 1",
                [],
                |r| r.get(0),
            )
            .unwrap();
        let stored: i64 = c
            .query_row(
                "SELECT COALESCE(revenue_cents,0) FROM account_health_daily
                  WHERE account_id=?1 AND date=?2",
                params![acct, day],
                |r| r.get(0),
            )
            .unwrap_or(0);
        assert_eq!(
            stored, 2850,
            "打卡必须真的写进日收益唯一真源，否则那三块面板依然是空的"
        );
    }

    /// ★ 三个数必须合看，只看一个就会误判：
    ///   `day_revenue_cents == 0` 既可能是「没打卡」也可能是「打了但折不出来」，
    ///   只有 `rate_missing` 非空才能区分 —— 分不开就会把用户引向错误的动作。
    #[test]
    fn 缺汇率时打卡结果要把缺口如实列出来() {
        let mut c = mem();
        // 诛仙银两可折汇，但台账里一条汇率都没有
        let r = seed_batch_raw(&mut c, "zsx", &currency_rewards("silver", 10_000));
        assert_eq!(r.written, 1, "卡确实记进去了");
        assert_eq!(
            r.day_revenue_cents, 0,
            "缺汇率时折不出钱 —— 但这是 0，不是「今天收益 0 元」这个结论"
        );
        assert_eq!(r.rate_missing.len(), 1, "必须明确告知缺哪一款汇率");
        assert_eq!(r.rate_missing[0].currency_code, "silver");
        assert_eq!(r.rate_missing[0].qty, 10_000);
        assert!(
            r.rate_missing[0].currency_name.is_some(),
            "要带通货显示名，否则用户不知道去录哪一个"
        );
    }

    /// 「没打卡」不该被报成「缺汇率」—— 那是把用户引向一个不需要的动作。
    #[test]
    fn 打卡但没有任何产出时不报汇率缺口() {
        let mut c = mem();
        let r = seed_batch_raw(&mut c, "zsx", "[]");
        assert_eq!(r.written, 1);
        assert_eq!(r.no_data, 1, "写入成功但产出为空");
        assert!(
            r.rate_missing.is_empty(),
            "一条产出都没有 ≠ 缺汇率，不许报缺口"
        );
        assert_eq!(r.day_revenue_cents, 0);
    }

    /// ★ v4.4.0：批量撤销时显式携带的周期键必须**优先于按 now 重算**。
    ///   否则写撤之间跨过重置点时，重算会得到不同的键 → 撤不掉（或误删别的周期）。
    #[test]
    fn 撤销显式周期键优先于重算() {
        let mut c = mem();
        let (tpl, acct, ch) = seed_target(&c);
        let req = BatchRequest {
            cycle: "daily".into(),
            targets: vec![BatchTarget {
                template_id: tpl,
                account_id: acct,
                character_id: Some(ch),
                runs: None,
            }],
            cycle_key: None,
        };
        let w = record_batch(&mut c, &req).unwrap();

        // 故意传一个不匹配的显式键：必须 0 删除，绝不能偷偷按 now 重算出正确键去删
        let wrong = undo_batch(
            &mut c,
            &BatchRequest {
                cycle: "daily".into(),
                targets: req.targets.clone(),
                cycle_key: Some("no-such-key".into()),
            },
        )
        .unwrap();
        assert_eq!(
            wrong.removed, 0,
            "显式键不匹配就撤不掉，证明走显式键而非重算"
        );

        // 传回写入时的正确键：精确删除
        let ok = undo_batch(
            &mut c,
            &BatchRequest {
                cycle: "daily".into(),
                targets: req.targets.clone(),
                cycle_key: Some(w.cycle_key.clone()),
            },
        )
        .unwrap();
        assert_eq!(ok.removed, 1);
    }

    #[test]
    fn 产出全无数据时记为空且不写_0() {
        let mut c = mem();
        let (tpl, acct, ch) = seed_target(&c);
        c.execute(
            "UPDATE task_templates SET rewards_json=?1 WHERE id=?2",
            params![
                r#"[{"item":"随机材料","min_qty":null,"max_qty":null,"unit":null,"confidence":"unconfirmed"}]"#,
                tpl
            ],
        )
        .unwrap();

        let r = record_batch(
            &mut c,
            &BatchRequest {
                cycle: "daily".into(),
                targets: vec![BatchTarget {
                    template_id: tpl,
                    account_id: acct,
                    character_id: Some(ch),
                    runs: None,
                }],
                cycle_key: None,
            },
        )
        .unwrap();
        assert_eq!(r.written, 1, "记录仍要写（任务确实做了）");
        assert_eq!(r.no_data, 1);
        assert!(r.earnings.is_empty(), "无数据时收益必须为空，不能是 0");
    }

    #[test]
    fn 汇总能统计留空与草稿() {
        let mut c = mem();
        let (tpl, acct, ch) = seed_target(&c);
        c.execute(
            "UPDATE task_templates SET rewards_json=?1 WHERE id=?2",
            params![
                r#"[{"item":"金币","min_qty":100,"max_qty":100,"unit":"gold","confidence":"estimate","as_of":"2099-01"}]"#,
                tpl
            ],
        )
        .unwrap();
        let game: i64 = c
            .query_row("SELECT game_id FROM task_templates WHERE id=?1", params![tpl], |r| r.get(0))
            .unwrap();
        record_batch(
            &mut c,
            &BatchRequest {
                cycle: "daily".into(),
                targets: vec![BatchTarget { template_id: tpl, account_id: acct, character_id: Some(ch), runs: None }],
                cycle_key: None,
            },
        )
        .unwrap();

        let s = summarize(&c, game, "daily", None, 0, i64::MAX).unwrap();
        assert_eq!(s.records, 1);
        assert_eq!(s.with_values, 1);
        assert_eq!(s.blank, 0);
        assert_eq!(s.draft, 1, "估算值写的记录应是草稿");
        assert_eq!(s.confirmed, 0);
        assert_eq!(s.lines[0].qty, 100);
    }

    #[test]
    fn 无记录的周期汇总全为零而不是报错() {
        let c = mem();
        let s = summarize(&c, 999999, "daily", None, 0, i64::MAX).unwrap();
        assert_eq!(s.records, 0);
        assert!(s.lines.is_empty());
        assert!(s.currency_totals.is_empty());
        assert!(s.rate_missing.is_empty());
        assert!(s.unpriced.is_empty());
    }

    /// 造一条指定游戏、指定产出的记账记录，供折汇测试用
    fn seed_record(c: &mut Connection, game: &str, rewards_json: &str) -> i64 {
        let tpl: i64 = c
            .query_row(
                "SELECT id FROM task_templates WHERE game_id=(SELECT id FROM games WHERE code=?1) LIMIT 1",
                params![game],
                |r| r.get(0),
            )
            .unwrap();
        c.execute(
            "UPDATE task_templates SET rewards_json=?1 WHERE id=?2",
            params![rewards_json, tpl],
        )
        .unwrap();
        // ★ 不是每款游戏都种了角色（DNF 有 6 个账号但角色由用户在应用内录入）。
        //   没有角色就用 account 级记账 —— 本测试验的是"折汇"，与角色粒度无关。
        let acct: i64 = c
            .query_row(
                "SELECT id FROM accounts WHERE game_id=(SELECT id FROM games WHERE code=?1) LIMIT 1",
                params![game],
                |r| r.get(0),
            )
            .unwrap();
        let ch: Option<i64> = c
            .query_row(
                "SELECT id FROM characters WHERE account_id=?1 LIMIT 1",
                params![acct],
                |r| r.get(0),
            )
            .ok();
        record_batch(
            c,
            &BatchRequest {
                cycle: "daily".into(),
                targets: vec![BatchTarget {
                    template_id: tpl,
                    account_id: acct,
                    character_id: ch,
                    runs: None,
                }],
                cycle_key: None,
            },
        )
        .unwrap();
        c.query_row("SELECT id FROM games WHERE code=?1", params![game], |r| r.get(0))
            .unwrap()
    }

    #[test]
    fn 账上没录汇率时只报缺汇率不报金额() {
        let mut c = mem();
        // 诛仙银两已核实 → 可折汇，但台账里一条汇率都没有
        let game = seed_record(
            &mut c,
            "zsx",
            r#"[{"item":"银两","min_qty":10000,"max_qty":10000,"unit":"silver",
                 "currency_code":"silver","confidence":"confirmed","as_of":"2026-09"}]"#,
        );
        let s = summarize(&c, game, "daily", None, 0, i64::MAX).unwrap();
        assert!(s.currency_totals.is_empty(), "没汇率就不该出现任何金额");
        assert_eq!(s.rate_missing.len(), 1, "必须明确告知缺哪个币种的汇率");
        assert_eq!(s.rate_missing[0].currency_code, "silver");
        assert_eq!(s.rate_missing[0].qty, 10000);
        assert!(
            s.rate_missing[0].currency_name.is_some(),
            "要带上通货显示名，否则用户不知道去录哪个"
        );
    }

    #[test]
    fn 有汇率时收益能折成钱() {
        let mut c = mem();
        let game = seed_record(
            &mut c,
            "dnf",
            r#"[{"item":"金币","min_qty":1000000,"max_qty":1000000,"unit":"gold",
                 "currency_code":"gold","confidence":"confirmed","as_of":"2026-09"}]"#,
        );
        // 100 万金币 = 30 元 → 1 金币 = 0.003 分，手续费 5%
        add_rate(&c, game, "gold", 0.003, 50);
        let s = summarize(&c, game, "daily", None, 0, i64::MAX).unwrap();
        assert_eq!(s.currency_totals.len(), 1);
        let t = &s.currency_totals[0];
        assert_eq!(t.qty, 1_000_000);
        assert_eq!(t.gross_cents, 3000);
        assert_eq!(t.fee_cents, 150);
        assert_eq!(t.net_cents, 2850, "实际到手要扣手续费");
        assert_eq!(t.currency_name.as_deref(), Some("金币"));
        assert!(s.rate_missing.is_empty());
        assert!(
            t.rate_observed_at > 0,
            "必须带上汇率观察时间，界面要标『按 X 时间折算』"
        );
    }

    #[test]
    fn 没有通货编号的产出只列数量不折汇() {
        let mut c = mem();
        let game = seed_record(
            &mut c,
            "mhxy",
            r#"[{"item":"副本积分","min_qty":500,"max_qty":500,"unit":"point",
                 "confidence":"confirmed","as_of":"2026-09"}]"#,
        );
        // 就算硬塞了汇率，没通货编号也不该折
        add_rate(&c, game, "mhbar", 0.5, 0);
        let s = summarize(&c, game, "daily", None, 0, i64::MAX).unwrap();
        assert!(s.currency_totals.is_empty(), "没通货编号不能凭汇率猜");
        assert!(s.rate_missing.is_empty(), "它不是『缺汇率』，是本来就不该折");
        assert_eq!(s.unpriced.len(), 1);
        assert_eq!(s.unpriced[0].item_code, "副本积分");
        assert_eq!(s.unpriced[0].qty, 500);
    }

    #[test]
    fn 不同币种绝不合并成一条总额() {
        let mut c = mem();
        // 账上同一游戏混入两种通货（例如 DNF 金币 + 可交易的代币）
        let game = seed_record(
            &mut c,
            "poe2",
            r#"[{"item":"混沌石","min_qty":100,"max_qty":100,"unit":"chaos",
                 "currency_code":"chaos","confidence":"confirmed","as_of":"2026-09"},
                {"item":"神圣石","min_qty":2,"max_qty":2,"unit":"divine",
                 "currency_code":"divine","confidence":"confirmed","as_of":"2026-09"}]"#,
        );
        add_rate(&c, game, "chaos", 10.0, 0);
        add_rate(&c, game, "divine", 2000.0, 0);
        let s = summarize(&c, game, "daily", None, 0, i64::MAX).unwrap();
        assert_eq!(
            s.currency_totals.len(),
            2,
            "两种通货必须各占一行 —— 相加得到的『总收益』没有意义"
        );
        assert_eq!(s.currency_totals[0].net_cents, 4000, "神圣石 2×2000 分");
        assert_eq!(s.currency_totals[1].net_cents, 1000, "混沌石 100×10 分");
    }

    // ── Phase 3：溯源字段 ──

    /// 直接往 task_completions 塞两条同物品的记账（一条实测、一条估算），
    /// 验 summarize 回填的 sample_count / confidence / as_of_ms / last_completion_id。
    /// ★ 两条记录必须用**不同的 cycle_key** —— (模板, 账号, 角色, 周期键) 上有唯一索引，
    ///   同键插第二条会直接 UNIQUE 冲突（不是 summarize 的问题）。
    fn insert_record(c: &Connection, tpl: i64, acct: i64, ch: i64, at: i64, json: &str, key: &str) -> i64 {
        c.execute(
            "INSERT INTO task_completions
             (uuid, template_id, account_id, character_id, cycle_key, completed_at,
              fill_source, fill_confidence, is_draft, outputs_json, created_at)
             VALUES (?1,?2,?3,?4,?7,?5,'manual','observed',0,?6,?5)",
            params![format!("u-{}", at), tpl, acct, ch, at, json, key],
        )
        .unwrap();
        c.last_insert_rowid()
    }

    #[test]
    fn 汇总回填样本数与置信度() {
        let c = mem();
        let (tpl, acct, ch) = seed_target(&c);
        let game: i64 = c
            .query_row("SELECT game_id FROM task_templates WHERE id=?1", params![tpl], |r| r.get(0))
            .unwrap();
        let t0 = 1_700_000_000_000i64;
        let day = 86_400_000i64;
        // 同一物品「银两」：先一条实测，后一条估算
        let id1 = insert_record(
            &c, tpl, acct, ch, t0,
            r#"[{"item_code":"银两","qty":100,"unit":"silver","confidence":"observed"}]"#,
            "k-observed",
        );
        insert_record(
            &c, tpl, acct, ch, t0 + day,
            r#"[{"item_code":"银两","qty":50,"unit":"silver","confidence":"estimate"}]"#,
            "k-estimate",
        );

        let s = summarize(&c, game, "daily", None, 0, i64::MAX).unwrap();
        let l = s.lines.iter().find(|l| l.item_code == "银两").unwrap();
        assert_eq!(l.qty, 150);
        assert_eq!(l.sample_count, 2, "两条完整体记账 = 2 个样本（不是按产出项计）");
        assert_eq!(l.confidence, "mixed", "实测+估算混合，绝不能报成 measured");
        assert_eq!(l.as_of_ms, Some(t0 + day), "取样本里最新的时间（截至何时）");
        assert_eq!(l.last_completion_id, Some(id1), "锚点指向最早一条 completion");
    }

    #[test]
    fn 无数据的记账不产生样本也不拉低置信度() {
        let c = mem();
        let (tpl, acct, ch) = seed_target(&c);
        let game: i64 = c
            .query_row("SELECT game_id FROM task_templates WHERE id=?1", params![tpl], |r| r.get(0))
            .unwrap();
        // qty=0 视为「不知道」，不进收益行 —— 也就不能算进 sample_count
        insert_record(
            &c, tpl, acct, ch, 1_700_000_000_000i64,
            r#"[{"item_code":"银两","qty":0,"unit":"silver","confidence":"unknown"}]"#,
            "k-zero",
        );
        let s = summarize(&c, game, "daily", None, 0, i64::MAX).unwrap();
        assert!(s.lines.is_empty(), "qty=0 不该产生收益行");
        assert_eq!(s.blank, 1);
    }

    #[test]
    fn 置信度归类_实测混合估算三档() {
        assert_eq!(confidence_label(true, false), "measured");
        assert_eq!(confidence_label(true, true), "mixed");
        assert_eq!(confidence_label(false, true), "estimate");
    }

    /// ★ v4.49.0 回归守卫：零样本必须报 `unknown`，绝不能报 `measured`。
    ///   旧代码是 `_ => "measured"`，把"一个样本都没有"兜底成**最乐观**的那一档 ——
    ///   与 v4.44.0 在前端修掉的 `STATUS[a.status] ?? STATUS.ok` 是同一个错误，
    ///   只是这次发生在 Rust 侧。零样本说成"实测"，等于凭空给一行数据盖了章。
    #[test]
    fn 置信度归类_零样本不许报实测() {
        assert_eq!(
            confidence_label(false, false),
            "unknown",
            "零样本说成实测 = 凭空盖章，这是最严重的一类假绿"
        );
    }

    /// ★ v4.49.0 回归守卫：置信度字段**存在但认不出**时，必须落到 Unknown，
    ///   不能落到 Custom（Custom 是"可直接入账"的绿档）。
    ///   只有字段**缺失**（形状 ②，用户确认后写入的真实值）才走 Custom。
    #[test]
    fn 解析outputs_认不出的置信度不许洗成已核实() {
        let a = parse_outputs(Some(r#"[{"item_code":"金币","qty":100,"confidence":"Observed"}]"#))
            .unwrap();
        assert_eq!(
            a[0].confidence,
            Confidence::Unknown,
            "大写 Observed 是脏数据/未来档位，不能当成 Custom（绿档·可直接入账）"
        );
        let b = parse_outputs(Some(r#"[{"item_code":"金币","qty":100,"confidence":"whatever"}]"#))
            .unwrap();
        assert_eq!(b[0].confidence, Confidence::Unknown);

        // 字段**缺失**才是 Custom —— 那是 confirm_and_feedback 写入的真实值
        let c = parse_outputs(Some(r#"[{"item_code":"金币","qty":100}]"#)).unwrap();
        assert_eq!(c[0].confidence, Confidence::Custom);

        // 显式 unknown 仍是 Unknown
        let d = parse_outputs(Some(r#"[{"item_code":"金币","qty":100,"confidence":"unknown"}]"#))
            .unwrap();
        assert_eq!(d[0].confidence, Confidence::Unknown);
    }

    // ── v4.72.0：按数量录入的单物品明细 + 按物品统计 ──

    /// ★ 用户原话「天级挖宝材料统计栏在哪里，这也是收益的一个内容」的行为级守卫。
    ///   源码级契约（qtyEarning.contract.test.ts）只守字符串结构，**守不住 SQL 能不能真跑** ——
    ///   这条在真实迁移库上弹执行：录入落明细 → 统计按物品汇总 → 清零连明细一起删。
    #[test]
    fn 按数量录入落明细_统计按物品汇总_清零连明细一起删() {
        let mut c = mem();
        let g = gid(&c, "zsx");
        // 天级挖宝材料：编号表默认单价 40 万银两（不传 unit_price，走「默认值」那条路）
        add_rate(&c, g, "silver", 0.0001, 0); // 1 银两 = 0.0001 分 → 40 万银两 = 40 分
        let acct: i64 = c
            .query_row(
                "SELECT id FROM accounts WHERE game_id=?1 LIMIT 1",
                params![g],
                |r| r.get(0),
            )
            .unwrap();

        // ① 录 3 个：3 × 400000 = 120 万银两 × 0.0001 = 120 分
        let r = add_qty_revenue(
            &mut c,
            acct,
            "2026-10-13",
            &[QtyRow {
                item_code: "xz_tianji".into(),
                qty: 3,
                unit_price: None,
            }],
        )
        .unwrap();
        assert!(r.posted, "有默认单价有汇率必须入账：{}", r.note);
        assert_eq!(r.posted_cents, 120);

        // ② 明细落库：一行，数量 / 单价 / 金额都在，中文名联查得到（不裸奔编号）
        let lines = list_qty_lines(&c, acct, "2026-10-13").unwrap();
        assert_eq!(lines.len(), 1, "一笔录入 = 一行明细");
        assert_eq!(lines[0].item_code, "xz_tianji");
        assert_eq!(lines[0].name_cn, "天级挖宝材料");
        assert_eq!(lines[0].qty, 3);
        assert_eq!(lines[0].unit_price, 400_000);
        assert_eq!(lines[0].net_cents, 120);

        // ③ 统计按物品汇总（作用域 = 整款游戏的全部账号）
        let s = qty_item_stats(&c, g, None).unwrap();
        assert_eq!(s.len(), 1);
        assert_eq!(s[0].total_qty, 3);
        assert_eq!(s[0].total_in_game, 1_200_000);
        assert_eq!(s[0].total_cents, 120);
        assert_eq!(s[0].entry_count, 1);
        assert_eq!(s[0].last_date.as_deref(), Some("2026-10-13"));

        // ④ 再录 2 个 → 累加（同日多次录入不互相覆盖）
        let r2 = add_qty_revenue(
            &mut c,
            acct,
            "2026-10-13",
            &[QtyRow {
                item_code: "xz_tianji".into(),
                qty: 2,
                unit_price: None,
            }],
        )
        .unwrap();
        assert!(r2.posted);
        assert_eq!(r2.day_qty_cents, 200, "当日累计 = 120 + 80");
        let s2 = qty_item_stats(&c, g, None).unwrap();
        assert_eq!(s2[0].total_qty, 5, "统计必须跟着累加");
        assert_eq!(s2[0].entry_count, 2);

        // ⑤ 清零 → 明细一起没（不许留「钱没了、明细还在」的幽灵行）
        clear_qty_revenue(&c, acct, "2026-10-13").unwrap();
        assert!(list_qty_lines(&c, acct, "2026-10-13").unwrap().is_empty());
        assert!(
            qty_item_stats(&c, g, None).unwrap().is_empty(),
            "明细删了统计必须归空"
        );
    }

    /// 折不出钱（缺汇率）时**整批不落库**，明细表也不许多出一行。
    #[test]
    fn 折不出钱时明细一行都不写() {
        let mut c = mem();
        let g = gid(&c, "zsx");
        // 故意不录汇率 → 有默认单价也折不出钱
        let acct: i64 = c
            .query_row(
                "SELECT id FROM accounts WHERE game_id=?1 LIMIT 1",
                params![g],
                |r| r.get(0),
            )
            .unwrap();
        let r = add_qty_revenue(
            &mut c,
            acct,
            "2026-10-13",
            &[QtyRow {
                item_code: "xz_tianji".into(),
                qty: 3,
                unit_price: None,
            }],
        )
        .unwrap();
        assert!(!r.posted, "缺汇率必须整批不落库");
        assert!(list_qty_lines(&c, acct, "2026-10-13").unwrap().is_empty());
    }
}
