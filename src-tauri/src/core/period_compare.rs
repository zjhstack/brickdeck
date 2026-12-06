//! ★ v4.121.0：周 / 月环比对比卡片（本周 vs 上周、本月 vs 上月）
//!
//! ## 与既有 `ledger_compare`（T-A11）的分工 —— 别重复造轮子，也别混用
//!
//! | | `ledger_compare` | 本模块 |
//! |---|---|---|
//! | 窗口 | **滚动 N 天**（近 N 天 vs 之前等长 N 天） | **日历对齐**的周 / 月 |
//! | 指标 | 收益 / 成本 / 净收益 / 时长 | 收益 / 时长 / **完成率** |
//! | 范围 | `game_id` 必填（单游戏） | `game_id` 可为 None（**全部游戏合计**） |
//! | 展示 | 账本快照页的表格 | 卡片（一眼看懂增减） |
//!
//! 两者刻意并存：`ledger_compare` 回答「最近这 30 天比前 30 天如何」，
//! 本模块回答「**这一周**比**上一周**如何 / **这个月**比**上个月**如何」——
//! 后者是搬砖用户真正会问的口径（周常、月卡都按自然周月走）。
//!
//! ## 口径铁律（四条，改之前先读）
//!
//! 1. **完成率分母为 0 → `None`**，绝不编造 0%。
//!    `tasks_total = 0` 的窗口完成率无意义，补 0 会被读成「那周全没干」。
//! 2. **上一周期无基线（0）→ 环比 `None`**，绝不返回 NaN / 假 0。
//!    除数为 0 时给 0.0 会被读成「持平」，实际是「无从比较」。
//! 3. **完成率的环比用「百分点」差（pt），不是百分比变化**。
//!    50% → 75% 是 **+25pt**，不是 +50%（后者是把百分比再当基数除一遍，会翻倍夸大）。
//! 4. **两窗等长对齐**：本周只到周三，就只比上周的周一~周三，
//!    绝不拿「整周」比「半周」（那会得出「本周暴跌」的假结论）。
//!    月同理：今天 3/31，上月只比到 2/28（夹到月末，**不是** 2/31）。
//!
//! ## 红线
//! 本模块**纯只读**（只有 SELECT），不写库、不触碰任何游戏进程。

use chrono::{Datelike, Duration, Local, NaiveDate};
use rusqlite::Connection;
use serde::Serialize;

/// 一个时间窗内的四项聚合
#[derive(Debug, Clone, Serialize)]
pub struct PeriodMetric {
    pub income_cents: i64,
    pub minutes: i64,
    pub tasks_done: i64,
    pub tasks_total: i64,
    /// 完成率（0~100）。`tasks_total = 0` 时为 **None**（不编造 0）
    pub completion_rate: Option<f64>,
    /// 窗口内有记录的天数（不是日历天数）
    pub days_with_data: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct PeriodWindow {
    pub label: String,
    pub start: String,
    pub end: String,
    pub m: PeriodMetric,
}

/// 三项指标的环比。
/// ★ 全部是 `Option`：**没有可比基线时为 None**，由前端显示「—」而不是 0 或 NaN。
#[derive(Debug, Clone, Serialize)]
pub struct PeriodDelta {
    /// 收益环比百分比；上期为 0 时 None
    pub income_pct: Option<f64>,
    /// 时长环比百分比；上期为 0 时 None
    pub minutes_pct: Option<f64>,
    /// 完成率环比**百分点**差（如 +25.0 表示 50% → 75%）；任一窗口无完成率时 None
    pub completion_pt: Option<f64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct PeriodCompare {
    /// "week" | "month"
    pub unit: String,
    pub current: PeriodWindow,
    pub previous: PeriodWindow,
    pub delta: PeriodDelta,
    /// 上一周期有没有任何数据。false 时前端应明说「上期无数据，暂不可比」
    pub prev_has_data: bool,
}

fn fmt(d: NaiveDate) -> String {
    d.format("%Y-%m-%d").to_string()
}

/// 某年某月的最后一天（28/29/30/31）
fn last_day_of_month(y: i32, m: u32) -> u32 {
    let (ny, nm) = if m == 12 { (y + 1, 1) } else { (y, m + 1) };
    NaiveDate::from_ymd_opt(ny, nm, 1)
        .and_then(|d| d.pred_opt())
        .map(|d| d.day())
        .unwrap_or(28)
}

/// 周窗口：ISO 周，周一起算。
/// 返回 (本周起, 本周止, 上周起, 上周止)，**两窗等长**。
fn week_bounds(today: NaiveDate) -> (NaiveDate, NaiveDate, NaiveDate, NaiveDate) {
    let offset = today.weekday().num_days_from_monday() as i64; // 周一=0
    let cur_start = today - Duration::days(offset);
    let cur_end = today;
    // ★ 上周严格平移 7 天 ⇒ 长度与本周一致（本周只到周三，上周也只到上周三）
    let prev_start = cur_start - Duration::days(7);
    let prev_end = cur_end - Duration::days(7);
    (cur_start, cur_end, prev_start, prev_end)
}

/// 月窗口：本月 1 号 ~ 今天；上月 1 号 ~ 上月「同日」（超过月末则夹到月末）。
fn month_bounds(today: NaiveDate) -> (NaiveDate, NaiveDate, NaiveDate, NaiveDate) {
    let cur_start = NaiveDate::from_ymd_opt(today.year(), today.month(), 1).unwrap_or(today);
    let cur_end = today;

    let (py, pm) = if today.month() == 1 {
        (today.year() - 1, 12)
    } else {
        (today.year(), today.month() - 1)
    };
    let prev_start = NaiveDate::from_ymd_opt(py, pm, 1).unwrap_or(cur_start);
    let prev_day = today.day().min(last_day_of_month(py, pm));
    let prev_end = NaiveDate::from_ymd_opt(py, pm, prev_day).unwrap_or(prev_start);
    (cur_start, cur_end, prev_start, prev_end)
}

/// 单窗口聚合。`game_id = None` 表示全部游戏合计。
fn period_metric(
    conn: &Connection,
    game_id: Option<i64>,
    start: &str,
    end: &str,
) -> Result<PeriodMetric, String> {
    let (income, minutes, done, total, days) = conn
        .query_row(
            "SELECT COALESCE(SUM(h.revenue_cents),0),
                    COALESCE(SUM(h.active_minutes),0),
                    COALESCE(SUM(h.tasks_done),0),
                    COALESCE(SUM(h.tasks_total),0),
                    COUNT(DISTINCT h.date)
               FROM account_health_daily h
               JOIN accounts a ON a.id = h.account_id
              WHERE (?1 IS NULL OR a.game_id = ?1)
                AND h.date >= ?2 AND h.date <= ?3",
            rusqlite::params![game_id, start, end],
            |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, i64>(2)?,
                    r.get::<_, i64>(3)?,
                    r.get::<_, i64>(4)?,
                ))
            },
        )
        .map_err(|e| format!("读取周期聚合失败: {}", e))?;

    Ok(PeriodMetric {
        income_cents: income,
        minutes,
        tasks_done: done,
        tasks_total: total,
        // ★ 分母为 0 时不编造 0%
        completion_rate: if total > 0 {
            Some(done as f64 / total as f64 * 100.0)
        } else {
            None
        },
        days_with_data: days,
    })
}

/// 环比百分比。★ 上期为 0 时返回 None（「无从比较」），不是 0.0
fn pct(cur: i64, prev: i64) -> Option<f64> {
    if prev == 0 {
        None
    } else {
        Some((cur as f64 - prev as f64) / prev as f64 * 100.0)
    }
}

/// 周 / 月环比对比。
///
/// - `game_id`：`None` = 全部游戏
/// - `unit`：只接受 `"week"` / `"month"`，其余**明确报错**（不猜、不静默回退）
pub fn period_compare(
    conn: &Connection,
    game_id: Option<i64>,
    unit: &str,
) -> Result<PeriodCompare, String> {
    let unit = match unit {
        "week" | "month" => unit.to_string(),
        other => return Err(format!("未知的对比单位：{}（只支持 week / month）", other)),
    };

    let today = Local::now().date_naive();
    let (cs, ce, ps, pe) = if unit == "week" {
        week_bounds(today)
    } else {
        month_bounds(today)
    };

    let cur_m = period_metric(conn, game_id, &fmt(cs), &fmt(ce))?;
    let prev_m = period_metric(conn, game_id, &fmt(ps), &fmt(pe))?;

    // ★ 完成率环比用「百分点」差，不是百分比变化（50→75 是 +25pt）
    let completion_pt = match (cur_m.completion_rate, prev_m.completion_rate) {
        (Some(c), Some(p)) => Some(c - p),
        _ => None,
    };

    let delta = PeriodDelta {
        income_pct: pct(cur_m.income_cents, prev_m.income_cents),
        minutes_pct: pct(cur_m.minutes, prev_m.minutes),
        completion_pt,
    };

    // 先取出来再用：下面 prev_m 会整体 move 进结构体，之后再读就编译不过
    let prev_has_data = prev_m.days_with_data > 0;

    Ok(PeriodCompare {
        unit: unit.clone(),
        current: PeriodWindow {
            label: if unit == "week" { "本周" } else { "本月" }.to_string(),
            start: fmt(cs),
            end: fmt(ce),
            m: cur_m,
        },
        previous: PeriodWindow {
            label: if unit == "week" { "上周" } else { "上月" }.to_string(),
            start: fmt(ps),
            end: fmt(pe),
            m: prev_m,
        },
        delta,
        prev_has_data,
    })
}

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

    fn game_id(c: &Connection, code: &str) -> i64 {
        c.query_row("SELECT id FROM games WHERE code=?1", params![code], |r| {
            r.get(0)
        })
        .unwrap()
    }

    fn add_account(c: &Connection, gid: i64, label: &str, uuid: &str) -> i64 {
        c.execute(
            "INSERT INTO accounts (uuid, game_id, label, status, created_at, updated_at)
             VALUES (?1,?2,?3,'active',1,1)",
            params![uuid, gid, label],
        )
        .unwrap();
        c.last_insert_rowid()
    }

    /// 写一条每日健康记录（收益 / 时长 / 完成数）
    fn add_health(c: &Connection, aid: i64, date: &str, revenue: i64, minutes: i64, done: i64, total: i64) {
        c.execute(
            "INSERT INTO account_health_daily
             (account_id, date, tasks_done, tasks_total, active_minutes, revenue_cents, created_at)
             VALUES (?1,?2,?3,?4,?5,?6,1)",
            params![aid, date, done, total, minutes, revenue],
        )
        .unwrap();
    }

    /// 相对今天的日期偏移（负数=过去）
    fn d(n: i64) -> String {
        (Local::now().date_naive() - Duration::days(n))
            .format("%Y-%m-%d")
            .to_string()
    }

    /// 今天是本周第几天（周一=0）
    fn off() -> i64 {
        Local::now().date_naive().weekday().num_days_from_monday() as i64
    }

    #[test]
    fn 周窗口两窗等长且上周严格平移7天() {
        // 直接验纯函数，不依赖"今天恰好是星期几"
        for offset in 0..7i64 {
            let base = Local::now().date_naive() - Duration::days(off()) + Duration::days(offset);
            let (cs, ce, ps, pe) = week_bounds(base);
            let cur_len = (ce - cs).num_days() + 1;
            let prev_len = (pe - ps).num_days() + 1;
            assert_eq!(cur_len, prev_len, "两窗必须等长（本周第 {} 天）", offset + 1);
            assert_eq!(cur_len, offset + 1, "周一起算：第 N 天窗口长度为 N");
            assert_eq!((cs - ps).num_days(), 7, "上周必须严格平移 7 天");
            assert_eq!((ce - pe).num_days(), 7);
        }
    }

    #[test]
    fn 月窗口上月同日且跨年与月末正确夹取() {
        // 3/31 → 上月应为 2/1 ~ 2/28（平年），不能是 2/31
        let t = NaiveDate::from_ymd_opt(2026, 3, 31).unwrap();
        let (cs, ce, ps, pe) = month_bounds(t);
        assert_eq!(fmt(cs), "2026-03-01");
        assert_eq!(fmt(ce), "2026-03-31");
        assert_eq!(fmt(ps), "2026-02-01");
        assert_eq!(fmt(pe), "2026-02-28", "2 月没有 31 号，必须夹到月末");

        // 1 月 → 上月是去年 12 月
        let t2 = NaiveDate::from_ymd_opt(2026, 1, 15).unwrap();
        let (_, _, ps2, pe2) = month_bounds(t2);
        assert_eq!(fmt(ps2), "2025-12-01");
        assert_eq!(fmt(pe2), "2025-12-15");
    }

    #[test]
    fn 完成率环比用百分点而不是百分比() {
        let c = mem();
        let gid = game_id(&c, "zsx");
        let aid = add_account(&c, gid, "A", "u-a");
        let o = off();
        // 本周：完成 30/40 = 75%
        add_health(&c, aid, &d(o), 0, 0, 30, 40);
        // 上周（严格 7 天前）：完成 20/40 = 50%
        add_health(&c, aid, &d(o + 7), 0, 0, 20, 40);

        let r = period_compare(&c, Some(gid), "week").unwrap();
        assert_eq!(r.current.m.tasks_done, 30, "本周只统计本周窗口内的记录");
        assert_eq!(r.previous.m.tasks_done, 20);
        assert!((r.current.m.completion_rate.unwrap() - 75.0).abs() < 1e-6);
        assert!((r.previous.m.completion_rate.unwrap() - 50.0).abs() < 1e-6);
        // ★ 50% → 75% 是 +25 个百分点，不是 +50%
        let pt = r.delta.completion_pt.expect("应给出百分点差");
        assert!((pt - 25.0).abs() < 1e-6, "应为 +25pt，实得 {}（若得 50 说明误用百分比变化）", pt);
    }

    #[test]
    fn 完成率分母为零时不编造零() {
        let c = mem();
        let gid = game_id(&c, "zsx");
        let aid = add_account(&c, gid, "A", "u-a");
        // 本周有任务但 total=0 ⇒ 完成率无意义
        add_health(&c, aid, &d(off()), 1000, 60, 0, 0);
        // 上周正常
        add_health(&c, aid, &d(off() + 7), 500, 30, 10, 20);

        let r = period_compare(&c, Some(gid), "week").unwrap();
        assert_eq!(r.current.m.completion_rate, None, "total=0 不得编造 0%");
        assert!((r.previous.m.completion_rate.unwrap() - 50.0).abs() < 1e-6);
        assert_eq!(r.delta.completion_pt, None, "任一窗口无完成率则不可比，不得给 0");
    }

    #[test]
    fn 上期无基线时环比为None而不是假零() {
        let c = mem();
        let gid = game_id(&c, "zsx");
        let aid = add_account(&c, gid, "A", "u-a");
        // 只有本周有收益，上周 0 ⇒ 收益环比无从比较
        add_health(&c, aid, &d(off()), 5000, 120, 10, 20);

        let r = period_compare(&c, Some(gid), "week").unwrap();
        assert_eq!(r.previous.m.income_cents, 0);
        assert_eq!(r.delta.income_pct, None, "上期为 0 时不得返回 0.0（会被读成持平）");
        assert_eq!(r.delta.minutes_pct, None);
        assert!(!r.prev_has_data, "上期确实没数据");
    }

    #[test]
    fn 收益与时长环比计算正确() {
        let c = mem();
        let gid = game_id(&c, "zsx");
        let aid = add_account(&c, gid, "A", "u-a");
        let o = off();
        add_health(&c, aid, &d(o), 15000, 180, 10, 20); // 本周 ¥150 / 180 分钟
        add_health(&c, aid, &d(o + 7), 10000, 120, 10, 20); // 上周 ¥100 / 120 分钟

        let r = period_compare(&c, Some(gid), "week").unwrap();
        assert_eq!(r.current.m.income_cents, 15000);
        assert_eq!(r.previous.m.income_cents, 10000);
        assert!((r.delta.income_pct.unwrap() - 50.0).abs() < 1e-6, "100→150 应 +50%");
        assert!((r.delta.minutes_pct.unwrap() - 50.0).abs() < 1e-6, "120→180 应 +50%");
    }

    #[test]
    fn 跨游戏合计与单游戏过滤() {
        let c = mem();
        let g1 = game_id(&c, "zsx");
        let g2 = game_id(&c, "ms");
        let a1 = add_account(&c, g1, "A1", "u-1");
        let a2 = add_account(&c, g2, "A2", "u-2");
        let o = off();
        add_health(&c, a1, &d(o), 10000, 60, 10, 20);
        add_health(&c, a2, &d(o), 5000, 30, 5, 10);

        let all = period_compare(&c, None, "week").unwrap();
        assert_eq!(all.current.m.income_cents, 15000, "不传 game_id 应合计全部游戏");

        let only = period_compare(&c, Some(g1), "week").unwrap();
        assert_eq!(only.current.m.income_cents, 10000, "只统计 zsx");
    }

    #[test]
    fn 未知单位明确报错不静默回退() {
        let c = mem();
        let r = period_compare(&c, None, "quarter");
        assert!(r.is_err(), "未知单位必须报错，不能偷偷当周或当月处理");
        assert!(r.unwrap_err().contains("week / month"));
    }

    #[test]
    fn 空库不panic且诚实留白() {
        let c = mem();
        let r = period_compare(&c, None, "week").unwrap();
        assert_eq!(r.current.m.income_cents, 0);
        assert_eq!(r.current.m.completion_rate, None, "空库不得编造 0%");
        assert_eq!(r.delta.income_pct, None);
        assert!(!r.prev_has_data);
        // 月也要能跑
        let m = period_compare(&c, None, "month").unwrap();
        assert_eq!(m.unit, "month");
    }
}
