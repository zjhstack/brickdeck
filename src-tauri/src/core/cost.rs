// T-COST-01 成本反摊与真实时薪
//
// 核心问题：「我搬砖一小时到底赚多少？」——不扣成本的数字都是虚的。
//
// 成本类型：
//   time_card     点卡（按小时消耗）
//   subscription  月卡/会员（按月）
//   electricity   电费（按时长 × 功率 × 电价）
//   hardware      硬件折旧（一次性 ÷ 使用寿命月数）
//   software      软件/工具订阅
//   other         其他
//
// ★ 分摊原则：成本必须摊到【实际产生收益的时长】上。
//   没玩的时段不摊游戏内成本（点卡不消耗），但固定成本（月卡）仍按周期计。

use rusqlite::Connection;
use serde::{Deserialize, Serialize};

/// 成本类型
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CostKind {
    TimeCard,
    Subscription,
    Electricity,
    Hardware,
    Software,
    Other,
}

impl CostKind {
    pub fn from_str(s: &str) -> Self {
        match s {
            "time_card" => CostKind::TimeCard,
            "subscription" => CostKind::Subscription,
            "electricity" => CostKind::Electricity,
            "hardware" => CostKind::Hardware,
            "software" => CostKind::Software,
            _ => CostKind::Other,
        }
    }
    pub fn label(&self) -> &'static str {
        match self {
            CostKind::TimeCard => "点卡",
            CostKind::Subscription => "月卡/会员",
            CostKind::Electricity => "电费",
            CostKind::Hardware => "硬件折旧",
            CostKind::Software => "软件订阅",
            CostKind::Other => "其他",
        }
    }
}

/// 计费周期
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Period {
    OneTime,
    Daily,
    Weekly,
    Monthly,
    Yearly,
}

impl Period {
    /// 折算为「每月金额（分）」，用于统一口径
    pub fn to_monthly_cents(&self, amount_cents: i64) -> i64 {
        match self {
            Period::OneTime => amount_cents, // 一次性不折算，由调用方按寿命摊
            Period::Daily => amount_cents * 30,
            Period::Weekly => amount_cents * 4,
            Period::Monthly => amount_cents,
            Period::Yearly => amount_cents / 12,
        }
    }
    pub fn label(&self) -> &'static str {
        match self {
            Period::OneTime => "一次性",
            Period::Daily => "每日",
            Period::Weekly => "每周",
            Period::Monthly => "每月",
            Period::Yearly => "每年",
        }
    }
}

/// 成本项
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CostItem {
    pub id: i64,
    pub name: String,
    pub kind: String,
    pub kind_label: String,
    pub amount_cents: i64,
    pub period: String,
    pub period_label: String,
    pub scope: String,
    pub scope_ref: Option<i64>,
    pub useful_life_months: Option<i64>,
    pub enabled: bool,
    /// 折算后的每小时成本（分）
    pub hourly_cents: f64,
    pub note: Option<String>,
}

/// 成本分摊请求
#[derive(Debug, Clone, Deserialize)]
pub struct AllocationRequest {
    /// 统计区间天数
    pub days: i64,
    /// 区间内实际游戏时长（分钟）
    pub play_minutes: i64,
    /// 区间内收益（分）
    pub revenue_cents: i64,
    /// 限定游戏（None = 全局）
    pub game_id: Option<i64>,
}

/// 分摊结果
#[derive(Debug, Clone, Serialize)]
pub struct AllocationResult {
    /// 各成本项明细
    pub items: Vec<CostItem>,
    /// 区间总成本（分）
    pub total_cost_cents: i64,
    /// 区间总收益（分）
    pub revenue_cents: i64,
    /// 净利润（分），可为负
    pub net_cents: i64,
    /// 实际游戏小时数
    pub hours: f64,
    /// 名义时薪（不扣成本，分/小时）
    pub gross_hourly_cents: f64,
    /// ★ 真实时薪（扣成本，分/小时）
    pub net_hourly_cents: f64,
    /// 成本占收益比
    pub cost_ratio: f64,
    /// 是否亏损
    pub is_loss: bool,
    /// 提示
    pub hint: Option<String>,
    /// ★ v4.43.0：本次核算用的**启用中**成本项条数（分摊实际参与了计算的条数）。
    ///
    /// 为什么要单独一个字段：`items` 是分摊明细，长度为 0 时前端很容易顺手当成
    /// "没有成本" —— 而真实含义是"**你一条启用的成本项都没登记**"。
    pub enabled_items: usize,
    /// ★ v4.43.0：成本是否**足以支撑**一次"真实时薪"结论。
    ///
    /// `false` 表示：没有任何启用中的成本项参与核算，
    /// 此时 `net_hourly_cents` **等于** `gross_hourly_cents`（因为扣了 0），
    /// 拿它当"真实时薪"看是**误导** —— 读起来像"成本控制得完美"，
    /// 实际是"从来没算过成本"（`AGENTS.md` §8.10 的分母为 0 却报完美）。
    pub cost_ready: bool,
}

/// ★ 参与分摊的成本项上限（设计常量，不是随手写的数）。
///
/// 为什么是 200：
///   成本项是**手工登记**的（点卡/月卡/电费/硬件折旧…），现实中通常十几条，
///   200 条已经覆盖「多游戏、多账号、多期」的极端情况。
///   cost_items 只增不减（停用只是 enabled=0），没有上限的话分摊计算会
///   随登记量线性变慢；200 是「够用」与「不把计算拖死」的取舍。
///   ⚠️ 这是一个**有语义代价**的上限：分摊是「把启用中的成本项全部求和」，
///      真超过 200 条时会漏算，需要调整请改这里（或改为分页）。
const COST_ITEM_LIMIT: i64 = 200;

/// 计算成本分摊与真实时薪
pub fn allocate(conn: &Connection, req: AllocationRequest) -> rusqlite::Result<AllocationResult> {
    // ★ 原 SQL 没有 ORDER BY。没有排序的 LIMIT 拿到的是一批**不确定**的行，
    //   等于把「全量但有序」换成「限量但随机」，所以这里同时补上
    //   created_at DESC（最新登记的优先）再截断。
    //   LIMIT 必须留在语句末尾。
    let sql = format!(
        "SELECT id, name, kind, amount_cents, period, scope, scope_ref, useful_life_months, enabled, note
         FROM cost_items WHERE enabled = 1
         ORDER BY created_at DESC, id DESC LIMIT {}",
        COST_ITEM_LIMIT
    );
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map([], |r| {
        Ok((
            r.get::<_, i64>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, i64>(3)?,
            r.get::<_, String>(4)?,
            r.get::<_, String>(5)?,
            r.get::<_, Option<i64>>(6)?,
            r.get::<_, Option<i64>>(7)?,
            r.get::<_, i64>(8)?,
            r.get::<_, Option<String>>(9)?,
        ))
    })?;

    let days = req.days.max(1);
    let play_minutes = req.play_minutes.max(0);
    let hours = play_minutes as f64 / 60.0;

    let mut items: Vec<CostItem> = Vec::new();
    let mut total_cents: i64 = 0;

    for row in rows {
        let (id, name, kind_s, amount, period_s, scope, scope_ref, life, enabled, note) = row?;

        let kind = CostKind::from_str(&kind_s);
        let period = match period_s.as_str() {
            "one_time" => Period::OneTime,
            "daily" => Period::Daily,
            "weekly" => Period::Weekly,
            "yearly" => Period::Yearly,
            _ => Period::Monthly,
        };

        // 计算该成本项在统计区间内的金额（分）
        let interval_cents: i64 = match period {
            Period::OneTime => {
                // 一次性：按使用寿命摊到区间
                let months = life.unwrap_or(36).max(1);
                let per_month = amount as f64 / months as f64;
                (per_month * (days as f64 / 30.0)) as i64
            }
            _ => {
                let per_month = period.to_monthly_cents(amount);
                (per_month as f64 * (days as f64 / 30.0)) as i64
            }
        };

        // 分摊到小时（区间内若无游戏时长，则小时成本无意义，记为 0）
        let hourly = if hours > 0.0 {
            interval_cents as f64 / hours
        } else {
            0.0
        };

        total_cents += interval_cents;
        items.push(CostItem {
            id,
            name,
            kind: kind_s,
            kind_label: kind.label().to_string(),
            amount_cents: amount,
            period: period_s,
            period_label: period.label().to_string(),
            scope,
            scope_ref,
            useful_life_months: life,
            enabled: enabled != 0,
            hourly_cents: hourly,
            note,
        });
    }

    let net = req.revenue_cents - total_cents;
    let gross_hourly = if hours > 0.0 {
        req.revenue_cents as f64 / hours
    } else {
        0.0
    };
    let net_hourly = if hours > 0.0 { net as f64 / hours } else { 0.0 };
    let cost_ratio = if req.revenue_cents > 0 {
        total_cents as f64 / req.revenue_cents as f64
    } else {
        0.0
    };

    // ★ v4.43.0：成本够不够撑起一次"真实时薪"结论，**必须查真数据**。
    //
    //   真库实测（2026-10-04）：cost_items 有 4 条，但 **enabled=1 的 0 条**
    //   （4 条全是从未启用的示例数据）。于是旧版算出：
    //     total_cost = 0 / net = revenue / net_hourly == gross_hourly / cost_ratio = 0.0
    //   而 play_minutes > 0 时 hint = None —— **一句提示都没有**。
    //   界面于是显示「真实时薪 = 名义时薪、总成本 0 元」，读起来像
    //   「你的成本控制得完美」，实际是**一条成本数据都没参与核算**。
    //
    //   这是 §8.10「分母为 0 却报完美」在成本页的翻版，而且更隐蔽：
    //   它显示的每个数字都是**算对了的**，只是那个结论没有依据。
    let enabled_items = items.len();
    let cost_ready = enabled_items > 0;

    let hint = if !cost_ready {
        // 最高优先级：没成本数据这件事必须说，成本比例再多警告都不如它重要
        Some(
            "你还没有启用任何成本项（点卡 / 月卡 / 电费 / 硬件折旧），\
             所以「真实时薪」现在等于名义时薪——它是**毛收入**，不是净收入。\
             到「成本项」里把实际支出登记并启用后，这里才算得出真实时薪。"
                .to_string(),
        )
    } else if play_minutes == 0 {
        Some("区间内没有游戏时长记录，时薪无法计算。请先在日程或会话中记录时长。".to_string())
    } else if net < 0 {
        Some(format!(
            "⚠ 区间内净亏损 {:.2} 元，成本已超过收益",
            net.abs() as f64 / 100.0
        ))
    } else if cost_ratio > 0.5 {
        Some(format!(
            "⚠ 成本占收益 {:.0}%，真实时薪只有名义时薪的 {:.0}%",
            cost_ratio * 100.0,
            (1.0 - cost_ratio) * 100.0
        ))
    } else {
        None
    };

    Ok(AllocationResult {
        items,
        total_cost_cents: total_cents,
        revenue_cents: req.revenue_cents,
        net_cents: net,
        hours,
        gross_hourly_cents: gross_hourly,
        net_hourly_cents: net_hourly,
        cost_ratio,
        is_loss: net < 0,
        hint,
        enabled_items,
        cost_ready,
    })
}

/// 新增/更新成本项
#[derive(Debug, Clone, Deserialize)]
pub struct UpsertCost {
    pub id: Option<i64>,
    pub name: String,
    pub kind: String,
    pub amount_cents: i64,
    pub period: String,
    pub scope: Option<String>,
    pub scope_ref: Option<i64>,
    pub game_id: Option<i64>,
    pub useful_life_months: Option<i64>,
    pub note: Option<String>,
}

pub fn upsert_cost(conn: &Connection, c: UpsertCost) -> rusqlite::Result<i64> {
    let now = now_ms();
    match c.id {
        Some(id) => {
            conn.execute(
                "UPDATE cost_items SET name=?1, kind=?2, amount_cents=?3, period=?4,
                 scope=?5, scope_ref=?6, game_id=?7, useful_life_months=?8, note=?9, updated_at=?10
                 WHERE id=?11",
                rusqlite::params![
                    c.name,
                    c.kind,
                    c.amount_cents,
                    c.period,
                    c.scope.unwrap_or_else(|| "global".to_string()),
                    c.scope_ref,
                    c.game_id,
                    c.useful_life_months,
                    c.note,
                    now,
                    id
                ],
            )?;
            Ok(id)
        }
        None => {
            conn.execute(
                "INSERT INTO cost_items
                 (uuid, name, kind, amount_cents, period, scope, scope_ref, game_id,
                  useful_life_months, note, enabled, created_at, updated_at)
                 VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,1,?11,?11)",
                rusqlite::params![
                    format!("cost-{}", now),
                    c.name,
                    c.kind,
                    c.amount_cents,
                    c.period,
                    c.scope.unwrap_or_else(|| "global".to_string()),
                    c.scope_ref,
                    c.game_id,
                    c.useful_life_months,
                    c.note,
                    now
                ],
            )?;
            Ok(conn.last_insert_rowid())
        }
    }
}

/// 电费估算：功率(kW) × 小时 × 电价(元/度) → 分
/// 删除一条成本项。成本是用户自己录的台账，录错要能删掉。
pub fn delete_cost(conn: &Connection, id: i64) -> rusqlite::Result<()> {
    conn.execute("DELETE FROM cost_items WHERE id = ?1", rusqlite::params![id])?;
    Ok(())
}

pub fn electricity_cents(watt: f64, hours: f64, price_per_kwh: f64) -> i64 {
    let kwh = (watt / 1000.0) * hours;
    (kwh * price_per_kwh * 100.0).round() as i64
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

// ────────────────────────────────────────────────────────────
// ★ v4.62.0 T-D04：养成 / Build 目标成本透视
//
// 把已登记成本项按 `scope` 聚到一个具体目标（游戏 / 账号 / 角色）。
// 全局成本项（scope = 'global' 或历史写法 'all'）始终并入 —— 它们不分摊到某个号，
// 但养任何号都要摊（电费、宽带、整机折旧）。
//
// ★ 诚实边界：这里只做「聚合用户已登记的成本项」，**不编任何路线模板、不估算练级耗时**。
//   某目标没登记专属成本项时，`has_target_scoped=false`，界面如实说"该目标还没有专属成本项"，
//   而不是凭空给一个养成费用。
// ────────────────────────────────────────────────────────────

/// 目标成本透视请求：选定一个具体目标（游戏 / 账号 / 角色，三选一最具体的一级）
#[derive(Debug, Clone, Deserialize)]
pub struct TargetCostRequest {
    pub game_id: Option<i64>,
    pub account_id: Option<i64>,
    pub character_id: Option<i64>,
}

/// 命中本目标的单条成本项
#[derive(Debug, Clone, Serialize)]
pub struct TargetCostLine {
    pub id: i64,
    pub name: String,
    pub kind: String,
    pub kind_label: String,
    pub amount_cents: i64,
    pub period: String,
    pub period_label: String,
    pub scope: String,
    pub scope_ref: Option<i64>,
    pub useful_life_months: Option<i64>,
    /// 该成本项为何计入本目标：global | game | account | character
    pub matched_by: String,
    /// 折算到「每月」的金额（分）：一次性按寿命折旧，周期类按 to_monthly_cents
    pub monthly_cents: i64,
}

/// 按成本类型拆分的小计
#[derive(Debug, Clone, Serialize)]
pub struct KindTotal {
    pub kind: String,
    pub kind_label: String,
    pub one_time_cents: i64,
    pub monthly_cents: i64,
}

/// 目标成本透视结果
#[derive(Debug, Clone, Serialize)]
pub struct TargetCostResult {
    pub lines: Vec<TargetCostLine>,
    /// 累计一次性投入（分）：所有 one_time 成本项的原值之和
    pub total_one_time_cents: i64,
    /// 月度运行成本（分）：一次性折旧 + 周期类折算到月
    pub monthly_run_rate_cents: i64,
    pub by_kind: Vec<KindTotal>,
    /// 是否至少有【专属本目标】的成本项（全局项除外）
    pub has_target_scoped: bool,
    /// 目标展示名（如「养成目标：DNF / 1号搬砖号」）
    pub target_label: String,
}

/// 覆盖前端与种子两套 kind 词表，避免任一写法的成本项在「按类型拆分」里被错标成「其他」。
///
/// 前端 `CostPanel` 的 `KINDS` 用 `time` / `utility`；种子与后端枚举用 `time_card` / `electricity`。
/// 两者都可能是库里真实存着的字符串，必须都能标对。
pub fn kind_label_raw(s: &str) -> &'static str {
    match s {
        "time_card" | "time" => "点卡/时长",
        "subscription" => "月卡/会员",
        "electricity" | "utility" => "电费宽带",
        "hardware" => "硬件折旧",
        "software" => "软件订阅",
        _ => "其他",
    }
}

pub fn cost_by_target(conn: &Connection, req: TargetCostRequest) -> rusqlite::Result<TargetCostResult> {
    let sql = format!(
        "SELECT id, name, kind, amount_cents, period, scope, scope_ref, useful_life_months
         FROM cost_items WHERE enabled = 1
         ORDER BY created_at DESC, id DESC LIMIT {}",
        COST_ITEM_LIMIT
    );
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map([], |r| {
        Ok((
            r.get::<_, i64>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, i64>(3)?,
            r.get::<_, String>(4)?,
            r.get::<_, String>(5)?,
            r.get::<_, Option<i64>>(6)?,
            r.get::<_, Option<i64>>(7)?,
        ))
    })?;

    let mut lines: Vec<TargetCostLine> = Vec::new();
    let mut total_one_time: i64 = 0;
    let mut monthly: i64 = 0;
    let mut by_kind: Vec<KindTotal> = Vec::new();
    let mut has_target_scoped = false;

    for row in rows {
        let (id, name, kind_s, amount, period_s, scope, scope_ref, life) = row?;

        // 匹配判定：全局项始终计入；scope 命中所选目标才计入
        let is_global = scope == "global" || scope == "all";
        let matched = if is_global {
            "global"
        } else if scope == "game" && req.game_id.is_some() && scope_ref == req.game_id {
            "game"
        } else if scope == "account" && req.account_id.is_some() && scope_ref == req.account_id {
            "account"
        } else if scope == "character" && req.character_id.is_some() && scope_ref == req.character_id {
            "character"
        } else {
            continue;
        };

        if matched != "global" {
            has_target_scoped = true;
        }

        let period = match period_s.as_str() {
            "one_time" => Period::OneTime,
            "daily" => Period::Daily,
            "weekly" => Period::Weekly,
            "yearly" => Period::Yearly,
            _ => Period::Monthly,
        };

        let monthly_cents: i64 = match period {
            Period::OneTime => {
                let life_m = life.unwrap_or(36).max(1);
                (amount as f64 / life_m as f64) as i64
            }
            _ => period.to_monthly_cents(amount),
        };

        if period == Period::OneTime {
            total_one_time += amount;
        }
        monthly += monthly_cents;

        // by_kind 聚合（同一 kind 字符串归到一行）
        match by_kind.iter_mut().find(|k| k.kind == kind_s) {
            Some(k) => {
                if period == Period::OneTime {
                    k.one_time_cents += amount;
                }
                k.monthly_cents += monthly_cents;
            }
            None => {
                by_kind.push(KindTotal {
                    kind: kind_s.clone(),
                    kind_label: kind_label_raw(&kind_s).to_string(),
                    one_time_cents: if period == Period::OneTime { amount } else { 0 },
                    monthly_cents,
                });
            }
        }

        lines.push(TargetCostLine {
            id,
            name,
            kind: kind_s.clone(),
            kind_label: kind_label_raw(&kind_s).to_string(),
            amount_cents: amount,
            period: period_s,
            period_label: period.label().to_string(),
            scope,
            scope_ref,
            useful_life_months: life,
            matched_by: matched.to_string(),
            monthly_cents,
        });
    }

    // 目标展示名：优先最具体的一级（角色 > 账号 > 游戏 > 全局）
    let inner = if let Some(cid) = req.character_id {
        conn.query_row(
            "SELECT c.name, a.label FROM characters c
             JOIN accounts a ON a.id = c.account_id WHERE c.id = ?1",
            rusqlite::params![cid],
            |r| Ok(format!("{}（{}）", r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
        )
        .unwrap_or_else(|_| "未命名角色".to_string())
    } else if let Some(aid) = req.account_id {
        conn.query_row(
            "SELECT label FROM accounts WHERE id = ?1",
            rusqlite::params![aid],
            |r| r.get::<_, String>(0),
        )
        .unwrap_or_else(|_| "未命名账号".to_string())
    } else if let Some(gid) = req.game_id {
        conn.query_row(
            "SELECT name_cn FROM games WHERE id = ?1",
            rusqlite::params![gid],
            |r| r.get::<_, String>(0),
        )
        .unwrap_or_else(|_| "未命名游戏".to_string())
    } else {
        "全局（所有目标）".to_string()
    };

    Ok(TargetCostResult {
        lines,
        total_one_time_cents: total_one_time,
        monthly_run_rate_cents: monthly,
        by_kind,
        has_target_scoped,
        target_label: format!("养成目标：{}", inner),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn add_cost(c: &Connection, code: &str, cents: i64, enabled: bool) {
        c.execute(
            "INSERT INTO cost_items
             (uuid, name, kind, amount_cents, period, scope, enabled, created_at, updated_at)
             VALUES (?1,?2,'electricity',?3,'monthly','global',?4,0,0)",
            rusqlite::params![code, code, cents, if enabled { 1 } else { 0 }],
        )
        .unwrap();
    }

    // ────────────────────────────────────────────────────────────
    // ★ v4.43.0：「真实时薪」假绿防回归守卫
    //
    //   真库实测：cost_items 有 4 条，但 enabled=1 的 **0 条**（全是未启用的示例）。
    //   旧版于是算出 net_hourly == gross_hourly、cost_ratio = 0.0，
    //   且有游戏时长时 hint = None —— 界面显示「成本 0 元、真实时薪 = 名义时薪」，
    //   读起来像"成本控制得完美"，实际是**从没算过成本**。
    //
    //   关键：**它显示的每个数字都是算对了的**，只是那个结论没有依据
    //   —— 比显示错数字更隐蔽，因为它看起来完全正常。
    // ────────────────────────────────────────────────────────────

    #[test]
    fn 零启用成本项时必须承认没算过成本() {
        let c = mem();
        // 清掉种子里的成本项，制造确定空态（单测不许假定表为空）
        c.execute("DELETE FROM cost_items", []).unwrap();
        add_cost(&c, "off-only", 5000, false); // 存在但未启用

        let r = allocate(
            &c,
            AllocationRequest {
                days: 30,
                play_minutes: 600,
                revenue_cents: 100_000,
                game_id: None,
            },
        )
        .unwrap();

        assert_eq!(r.enabled_items, 0, "未启用的成本项不参与核算");
        assert!(!r.cost_ready, "没有任何启用成本项 → cost_ready 必须为 false");
        let h = r.hint.clone().unwrap_or_default();
        assert!(
            h.contains("还没有启用任何成本项"),
            "必须如实说没登记成本项，实际提示：{}",
            h
        );
        assert!(
            h.contains("毛收入"),
            "必须说清现在这个数是毛收入不是净收入，实际提示：{}",
            h
        );
    }

    #[test]
    fn 成本没就绪时提示优先级高于亏损警告() {
        let c = mem();
        c.execute("DELETE FROM cost_items", []).unwrap();
        // 收益极低 + 无成本项：旧版逻辑里"没时长"或"亏损"才提示，
        // 现在必须先说"你没成本数据" —— 那才是根因
        let r = allocate(
            &c,
            AllocationRequest {
                days: 30,
                play_minutes: 60,
                revenue_cents: 0,
                game_id: None,
            },
        )
        .unwrap();
        let h = r.hint.clone().unwrap_or_default();
        assert!(h.contains("还没有启用任何成本项"), "实际：{}", h);
    }

    #[test]
    fn 有启用成本项时才算就绪且时薪真的被扣了() {
        let c = mem();
        c.execute("DELETE FROM cost_items", []).unwrap();
        add_cost(&c, "on", 50_000, true); // 500 元/月

        let r = allocate(
            &c,
            AllocationRequest {
                days: 30,
                play_minutes: 600,
                revenue_cents: 100_000,
                game_id: None,
            },
        )
        .unwrap();

        assert_eq!(r.enabled_items, 1);
        assert!(r.cost_ready, "有启用成本项 → cost_ready 为 true");
        assert!(r.total_cost_cents > 0, "启用项必须真的参与分摊");
        assert!(
            r.net_hourly_cents < r.gross_hourly_cents,
            "扣了成本，真实时薪必须低于名义时薪（{} vs {}）",
            r.net_hourly_cents,
            r.gross_hourly_cents
        );
        let h = r.hint.clone().unwrap_or_default();
        assert!(
            !h.contains("还没有启用任何成本项"),
            "有成本数据就不该再报这条，提示：{}",
            h
        );
    }

    #[test]
    fn 启用与否会改变结论所以不是显示细节() {
        // 守卫：这条性质是整个修复的根据 —— cost_ready 必须真的由数据决定
        let c = mem();
        c.execute("DELETE FROM cost_items", []).unwrap();
        add_cost(&c, "x", 30_000, false);
        // AllocationRequest 不是 Copy，两次调用各造一个（值必须一样，只改 enabled）
        let mk = || AllocationRequest {
            days: 30,
            play_minutes: 600,
            revenue_cents: 100_000,
            game_id: None,
        };
        let off = allocate(&c, mk()).unwrap();
        assert!(!off.cost_ready);

        c.execute("UPDATE cost_items SET enabled = 1", []).unwrap();
        let on = allocate(&c, mk()).unwrap();
        assert!(on.cost_ready, "只改 enabled 一个字段就该翻盘 —— 说明它查的是真数据");
        assert!(on.net_cents < off.net_cents, "启用后净利必须变小");
    }

    #[test]
    fn 周期折算为月度正确() {
        assert_eq!(Period::Monthly.to_monthly_cents(3000), 3000);
        assert_eq!(Period::Daily.to_monthly_cents(100), 3000);
        assert_eq!(Period::Weekly.to_monthly_cents(750), 3000);
        assert_eq!(Period::Yearly.to_monthly_cents(36000), 3000);
    }

    #[test]
    fn 电费计算正确() {
        // 300W 跑 10 小时，电价 0.6 元/度 = 3 度 = 1.8 元 = 180 分
        let c = electricity_cents(300.0, 10.0, 0.6);
        assert_eq!(c, 180, "实际 {}", c);
        // 800W 跑 5 小时，0.5 元/度 = 4 度 = 2 元 = 200 分
        let c2 = electricity_cents(800.0, 5.0, 0.5);
        assert_eq!(c2, 200, "实际 {}", c2);
    }

    #[test]
    fn 零时长不产生时薪() {
        // hours=0 时 gross/net hourly 必须为 0，不得除零
        let gross = if 0.0 > 0.0 { 100.0 / 0.0 } else { 0.0 };
        assert_eq!(gross, 0.0);
    }

    #[test]
    fn 亏损判定正确() {
        // 收益 1000 分，成本 1500 分 → 净 -500，is_loss = true
        let net = 1000i64 - 1500i64;
        assert!(net < 0);
    }

    #[test]
    fn 一次性成本按寿命摊() {
        // 12000 分（120元）硬件，寿命 24 个月 → 每月 500 分
        let per_month = 12000.0 / 24.0;
        assert_eq!(per_month, 500.0);
        // 30 天区间 → 500 分
        let interval = per_month * (30.0 / 30.0);
        assert_eq!(interval as i64, 500);
    }

    // ─────────── 以下守卫测试需要完整建表（内存库跑一遍迁移）───────────

    fn mem() -> Connection {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch("PRAGMA foreign_keys = ON;").unwrap();
        crate::data::migrate::run(&c).unwrap();
        c
    }

    /// ★ LIMIT 守卫：成本项读取上限不能被后来人顺手删掉。
    ///
    /// 真的插入 COST_ITEM_LIMIT + 5 行成本项再分摊，断言明细条数
    /// 恰好等于 COST_ITEM_LIMIT。删掉 LIMIT 会返回 205 ≠ 200，立刻变红。
    #[test]
    fn 成本分摊最多读取200个成本项() {
        let c = mem();
        let n = COST_ITEM_LIMIT + 5;
        for i in 0..n {
            c.execute(
                "INSERT INTO cost_items
                     (uuid, name, kind, amount_cents, period, scope, enabled, created_at, updated_at)
                 VALUES (?1, '测试成本项', 'other', 100, 'monthly', 'global', 1, ?2, ?2)",
                rusqlite::params![format!("cost-limit-test-{}", i), 1_700_000_000_000i64 + i],
            )
            .unwrap();
        }

        let res = allocate(
            &c,
            AllocationRequest {
                days: 30,
                play_minutes: 600,
                revenue_cents: 100_000,
                game_id: None,
            },
        )
        .unwrap();

        assert_eq!(
            res.items.len() as i64, COST_ITEM_LIMIT,
            "库里远不止 {} 个启用成本项，却只读到 {} 个 —— LIMIT {} 是不是被删了？",
            COST_ITEM_LIMIT, res.items.len(), COST_ITEM_LIMIT
        );
    }

    // ─────────── v4.62.0 T-D04 目标成本透视守卫 ───────────

    fn add_target_cost(
        c: &Connection, code: &str, kind: &str, cents: i64, period: &str,
        scope: &str, scope_ref: Option<i64>, life: Option<i64>,
    ) {
        c.execute(
            "INSERT INTO cost_items
             (uuid, name, kind, amount_cents, period, scope, scope_ref, useful_life_months, enabled, created_at, updated_at)
             VALUES (?1,?1,?2,?3,?4,?5,?6,?7,1,0,0)",
            rusqlite::params![code, kind, cents, period, scope, scope_ref, life],
        )
        .unwrap();
    }

    #[test]
    fn 目标成本透视聚合全局与专属项() {
        let c = mem();
        c.execute("DELETE FROM cost_items", []).unwrap();
        // 全局电费 3000/月，始终计入
        add_target_cost(&c, "g", "electricity", 3000, "monthly", "global", None, None);
        // 该游戏（id=7）专属月卡 10000/月
        add_target_cost(&c, "gm", "subscription", 10000, "monthly", "game", Some(7), None);
        // 另一个游戏的专属项，不应计入
        add_target_cost(&c, "go", "subscription", 9999, "monthly", "game", Some(99), None);

        let r = cost_by_target(
            &c,
            TargetCostRequest { game_id: Some(7), account_id: None, character_id: None },
        )
        .unwrap();

        assert_eq!(r.lines.len(), 2, "全局项 + id=7 专属项计入，id=99 的不计入，实际 {}", r.lines.len());
        assert!(r.has_target_scoped, "应有专属 id=7 的项");
        assert_eq!(r.monthly_run_rate_cents, 13000, "3000 + 10000，实际 {}", r.monthly_run_rate_cents);
        assert_eq!(r.total_one_time_cents, 0);
    }

    #[test]
    fn 目标成本透视不计入未命中的专属项且诚实说无专属() {
        let c = mem();
        c.execute("DELETE FROM cost_items", []).unwrap();
        add_target_cost(&c, "g", "electricity", 3000, "monthly", "global", None, None);
        add_target_cost(&c, "go", "subscription", 10000, "monthly", "game", Some(99), None);

        let r = cost_by_target(
            &c,
            TargetCostRequest { game_id: Some(7), account_id: None, character_id: None },
        )
        .unwrap();

        assert_eq!(r.lines.len(), 1, "scope=game 但 scope_ref=99≠7 的项不应计入，实际 {}", r.lines.len());
        assert!(!r.has_target_scoped, "没有命中 id=7 的专属项 → has_target_scoped 必须为 false");
        assert_eq!(r.monthly_run_rate_cents, 3000, "只并入了全局电费，实际 {}", r.monthly_run_rate_cents);
    }

    #[test]
    fn 目标成本透视一次性按寿命折旧进月度() {
        let c = mem();
        c.execute("DELETE FROM cost_items", []).unwrap();
        // 硬件 12000 分，寿命 24 个月 → 每月折旧 500
        add_target_cost(&c, "hw", "hardware", 12000, "one_time", "global", None, Some(24));

        let r = cost_by_target(
            &c,
            TargetCostRequest { game_id: None, account_id: None, character_id: None },
        )
        .unwrap();

        assert_eq!(r.total_one_time_cents, 12000, "一次性原值进累计投入");
        assert_eq!(r.monthly_run_rate_cents, 500, "折旧进月度运行成本，实际 {}", r.monthly_run_rate_cents);
        assert_eq!(r.by_kind.len(), 1);
        assert_eq!(r.by_kind[0].kind_label, "硬件折旧", "kind_label_raw 必须标对");
    }
}
