// v3.2.0：净收益曲线 + 回本曲线
//
// ★ 为什么做这个（补的是「趋势与报表」页实际缺的两条线）：
//   该页此前只有**汇率走势**曲线和**今日账号对比**柱状图——都没有时间维度上的
//   收益曲线。于是"这 30 天是越赚越多还是越做越少"没人答得上来；
//   ROI 页虽然给了回本百分比，却是个孤立数字，看不出"第几天回的本、斜率如何"。
//
// ★ 口径（关键：不另立一套，与已有页面同源）
//   - 收益：`account_health_daily.revenue_cents`，按日期 GROUP BY
//     （复用 `core::health::revenue_by_date`，与「自动日报」页同一条 SQL）
//   - 成本：`cost_items` 启用项按周期归一为每日，**直接复用 `core::roi::daily_cost`**
//     —— 保证「趋势」页与「ROI」页不会算出两个数
//   - 净收益 = 当日收益 − 每日成本；累计净收益 = 逐日累加
//   - 回本：累计净收益 ≥ 用户设定的初始投入（`roi_baseline.base_cents` 之和）
//
// ★ 铁律遵守（两条，都是本项目反复强调的）
//   1. **缺数据不补 0**：只输出数据库里真实存在的日期。没有记录的日子既不出现、
//      也不按 0 计入均值——补 0 会被误读成"那天白干了"。
//      因此成本按「有记录的天」摊，与 `roi_report` 的 `all` 周期同口径。
//   2. **没设基线就不编造回本日**：`has_baseline=false` / `payback_date=None`，
//      由前端提示"先去设初始投入"，而不是拿 0 当分母算出个 100% 或无穷大。
//
// ✅ 曾经的既有分歧（v4.2.0 已解决，此处保留结论以便追溯，不要再改回去）：
//   本模块（`net_trend`）与收益序列的来源 `health::revenue_by_date` 都**不**按
//   `a.status` 过滤，而 `roi_report` 曾按 `a.status='active'` 过滤 ——
//   也就是说「自动日报」与「ROI」两页对停用账号本来会给出两个数，
//   而界面上都不会说自己是哪一种。
//   v4.2.0「T-CAL-02」定稿：**金额 / 时长 / 任务数 / 回本类一律不过滤 status**，
//   `roi_report` 已改为同口径，并新增了 `non_active_*` 字段把被计入的部分显式报出来。
//   （比率 / 均值类若要用，必须自己明确只算 active，不能拿总额直接相除。）
//   本模块的取法与此一致，理由见 `net_trend` 内基线查询处的注释。
//
// ★ 红线：本模块**纯只读**（只有 SELECT），不写库、不触碰任何游戏进程。

use rusqlite::Connection;
use serde::Serialize;

use crate::core::{health, roi};

#[derive(Debug, Clone, Serialize)]
pub struct TrendPoint {
    pub date: String,
    pub revenue_cents: i64,
    pub minutes: i64,
    /// 当日摊到的成本（= 每日成本，天天相同；这里逐日写出来，前端不必再算）
    pub cost_cents: i64,
    /// 当日净收益 = 收益 − 成本（可为负：那天收益不够抵成本）
    pub net_cents: i64,
    /// 累计净收益（从窗口内第一条记录起累加）
    pub cum_net_cents: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct Payback {
    /// 初始投入合计（roi_baseline 之和）
    pub baseline_cents: i64,
    /// 是否设过初始投入。false 时下面几项都无意义，前端必须据此留白
    pub has_baseline: bool,
    /// 累计净收益 / 基线 × 100。可为负（还倒亏），基线为 0 时固定 0
    pub progress_pct: f64,
    /// 还差多少才回本（已回本为 0）
    pub remaining_cents: i64,
    /// 首次跨过基线的日期；未回本或无基线时为 None
    pub payback_date: Option<String>,
    /// 从窗口内第一条记录算起，第几天回的本（1 起）；未回本为 None
    pub payback_days: Option<i64>,
    pub reached: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct NetTrend {
    pub from: String,
    pub to: String,
    /// 窗口内**有记录**的天数（不是日历天数——没记录的天不算）
    pub days: i64,
    /// 请求的日历窗口天数（`days<=0` 时为 0 表示全部历史）；用于前端提示"7 天里只记了 3 天"
    pub window_days: i64,
    pub points: Vec<TrendPoint>,
    pub daily_cost_cents: i64,
    pub total_revenue_cents: i64,
    pub total_cost_cents: i64,
    pub total_net_cents: i64,
    pub has_cost: bool,
    pub payback: Payback,
}

/// 单日完成率聚合点
#[derive(Debug, Clone, Serialize)]
pub struct CompletionDay {
    pub date: String,
    /// 当日各账号已完成任务数之和
    pub done: i64,
    /// 当日各账号任务总数之和
    pub total: i64,
    /// 完成率（0~100）。仅当 `total > 0` 的日期才进入序列
    pub rate: f64,
}

#[derive(Debug, Clone, Serialize)]
pub struct CompletionTrend {
    pub from: String,
    pub to: String,
    /// 窗口内**完成率有意义**（`total>0`）的天数
    pub days: i64,
    /// 请求的日历窗口天数；用于前端提示"7 天里只记了 3 天"
    pub window_days: i64,
    pub points: Vec<CompletionDay>,
    pub has_data: bool,
}

/// 按日期聚合的「任务完成率」趋势（近 N 天）。
///
/// ★ 口径铁律（与 `net_trend` 同源）：
///   1. **缺数据不补 0**：只输出数据库里 `tasks_total > 0` 的真实日期。
///      `tasks_total = 0` 的日期完成率无意义（不能当 0 画），整日排除。
///   2. 完成率 = 当日各账号 `tasks_done` 之和 ÷ `tasks_total` 之和（百分比）。
///   3. 不区分账号状态 —— 停用账号那天的打卡也是真实完成的，排除会虚降完成率。
///
/// ★ 红线：本函数**纯只读**（只有 SELECT），不写库、不触碰任何游戏进程。
pub fn completion_trend(
    conn: &Connection,
    game_id: Option<i64>,
    days: i64,
) -> Result<CompletionTrend, String> {
    // ★ 边界（v4.89.4）：days 是 IPC 传进来的任意 i64。
    //   days=i64::MIN 时下面的 `days - 1` 会**溢出**（debug 直接 panic）；
    //   days 极大时 chrono 的 Duration::days 越界同样 panic。
    //   统一夹到 [0, 3650]：0 及以下保持「全部历史」语义，上限 10 年。
    let days = days.clamp(0, 3650);
    let today = chrono::Local::now().date_naive();
    let to_date = today.format("%Y-%m-%d").to_string();
    let (from_date, calendar_days) = if days <= 0 {
        ("1970-01-01".to_string(), 0i64)
    } else {
        (
            (today - chrono::Duration::days(days - 1))
                .format("%Y-%m-%d")
                .to_string(),
            days,
        )
    };

    let mut stmt = conn
        .prepare(
            "SELECT ahd.date,
                    COALESCE(SUM(ahd.tasks_done), 0),
                    COALESCE(SUM(ahd.tasks_total), 0)
               FROM account_health_daily ahd
               JOIN accounts a ON a.id = ahd.account_id
              WHERE (?1 IS NULL OR a.game_id = ?1)
                AND ahd.date BETWEEN ?2 AND ?3
              GROUP BY ahd.date
              ORDER BY ahd.date ASC",
        )
        .map_err(|e| format!("准备完成率查询失败: {}", e))?;

    let rows = stmt
        .query_map(rusqlite::params![game_id, from_date, to_date], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, i64>(2)?,
            ))
        })
        .map_err(|e| format!("读取完成率失败: {}", e))?;

    let mut points: Vec<CompletionDay> = Vec::new();
    for row in rows {
        let (date, done, total) = row.map_err(|e| format!("遍历完成率行失败: {}", e))?;
        // ★ total=0 的日期完成率无意义，不能当 0 画 —— 排除（不补 0）
        if total > 0 {
            points.push(CompletionDay {
                date,
                done,
                total,
                rate: done as f64 / total as f64 * 100.0,
            });
        }
    }

    let has_data = !points.is_empty();
    Ok(CompletionTrend {
        from: from_date,
        to: to_date,
        days: points.len() as i64,
        window_days: calendar_days,
        points,
        has_data,
    })
}

/// 净收益与回本趋势。
///
/// - `game_id`：`None` = 全部游戏
/// - `days`：窗口天数；`<= 0` = 全部历史
pub fn net_trend(conn: &Connection, game_id: Option<i64>, days: i64) -> Result<NetTrend, String> {
    let today = chrono::Local::now().date_naive();
    let to_date = today.format("%Y-%m-%d").to_string();
    let (from_date, calendar_days) = if days <= 0 {
        ("1970-01-01".to_string(), 0i64)
    } else {
        (
            (today - chrono::Duration::days(days - 1))
                .format("%Y-%m-%d")
                .to_string(),
            days,
        )
    };

    // 收益 + 时长序列（与「自动日报」页同一条 SQL）
    let rows = health::revenue_by_date(conn, &from_date, &to_date, game_id)
        .map_err(|e| format!("读取收益序列失败: {}", e))?;

    // 成本：★ 与 ROI 页同一个函数，绝不另算
    let daily = roi::daily_cost(conn);

    let mut points: Vec<TrendPoint> = Vec::with_capacity(rows.len());
    let mut cum: i64 = 0;
    for (date, revenue, minutes) in rows {
        let net = revenue - daily;
        cum += net;
        points.push(TrendPoint {
            date,
            revenue_cents: revenue,
            minutes,
            cost_cents: daily,
            net_cents: net,
            cum_net_cents: cum,
        });
    }

    let total_revenue: i64 = points.iter().map(|p| p.revenue_cents).sum();
    let total_cost: i64 = daily * points.len() as i64;
    let total_net: i64 = total_revenue - total_cost;

    // 基线：初始投入合计
    //
    // ★ 刻意**不按 a.status='active' 过滤**（v4.2.0 起 `roi_report` 也已同口径）：
    //   停用账号的投入是**真实花掉的钱**，它的历史收益也是**真实拿到手的钱**。
    //   若把停用账号排除在外，"把亏钱的号停掉"就会让回本进度看起来变快——
    //   那正是自欺。回本这件事必须把花过的和赚到的都算齐。
    //   这条是 v4.2.0「T-CAL-02」定稿的全产品口径：金额/时长/回本类不过滤 status；
    //   比率/均值类要用就自己明确只算 active，并把这层意思在界面上写出来。
    let baseline: i64 = conn
        .query_row(
            "SELECT COALESCE(SUM(b.base_cents), 0)
               FROM roi_baseline b
               JOIN accounts a ON a.id = b.account_id
              WHERE (?1 IS NULL OR a.game_id = ?1)",
            rusqlite::params![game_id],
            |r| r.get(0),
        )
        .map_err(|e| format!("读取初始投入失败: {}", e))?;

    // ★ 基线为「已设过」才谈回本：base_cents 全 0 与"没设过"都算没基线，
    //   因为拿 0 做分母会算出 inf，拿 0 当目标会得出"第一天就回本"的假结论。
    let has_baseline = baseline > 0;

    let (payback_date, payback_days, reached) = if has_baseline {
        match points.iter().position(|p| p.cum_net_cents >= baseline) {
            Some(i) => (Some(points[i].date.clone()), Some(i as i64 + 1), true),
            None => (None, None, false),
        }
    } else {
        (None, None, false)
    };

    let progress_pct = if has_baseline {
        cum as f64 / baseline as f64 * 100.0
    } else {
        0.0
    };
    let remaining = if has_baseline {
        (baseline - cum).max(0)
    } else {
        0
    };

    Ok(NetTrend {
        from: from_date,
        to: to_date,
        days: points.len() as i64,
        window_days: calendar_days,
        points,
        daily_cost_cents: daily,
        total_revenue_cents: total_revenue,
        total_cost_cents: total_cost,
        total_net_cents: total_net,
        has_cost: daily > 0,
        payback: Payback {
            baseline_cents: baseline,
            has_baseline,
            progress_pct,
            remaining_cents: remaining,
            payback_date,
            payback_days,
            reached,
        },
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

    fn add_account(c: &Connection, game_id: i64, label: &str, uuid: &str) -> i64 {
        c.execute(
            "INSERT INTO accounts (uuid, game_id, label, status, created_at, updated_at)
             VALUES (?1,?2,?3,'active',1,1)",
            params![uuid, game_id, label],
        )
        .unwrap();
        c.last_insert_rowid()
    }

    fn add_health(c: &Connection, account_id: i64, date: &str, revenue: i64, minutes: i64) {
        c.execute(
            "INSERT INTO account_health_daily (account_id, date, active_minutes, tasks_done, revenue_cents, created_at) \
             VALUES (?1,?2,?3,0,?4,1)",
            params![account_id, date, minutes, revenue],
        )
        .unwrap();
    }

    /// 加一条带任务完成数的每日健康记录（tasks_done / tasks_total）
    fn add_task_health(c: &Connection, account_id: i64, date: &str, done: i64, total: i64) {
        c.execute(
            "INSERT INTO account_health_daily (account_id, date, tasks_done, tasks_total, active_minutes, revenue_cents, created_at) \
             VALUES (?1,?2,?3,?4,0,0,1)",
            params![account_id, date, done, total],
        )
        .unwrap();
    }

    /// 加一条启用中的成本项（period: daily / weekly / monthly / yearly）
    fn add_cost(c: &Connection, amount_cents: i64, period: &str) {
        c.execute(
            "INSERT INTO cost_items (uuid, name, kind, amount_cents, period, scope, enabled, created_at, updated_at)
             VALUES (?1,'测试成本','other',?2,?3,'global',1,1,1)",
            params![format!("c-{}-{}", amount_cents, period), amount_cents, period],
        )
        .unwrap();
    }

    fn set_baseline(c: &Connection, account_id: i64, base: i64) {
        c.execute(
            "INSERT INTO roi_baseline (account_id, base_cents, updated_at) VALUES (?1,?2,1)",
            params![account_id, base],
        )
        .unwrap();
    }

    fn d(n: i64) -> String {
        (chrono::Local::now().date_naive() - chrono::Duration::days(n))
            .format("%Y-%m-%d")
            .to_string()
    }

    #[test]
    fn 空库返回空曲线且不panic() {
        let c = mem();
        let t = net_trend(&c, None, 30).unwrap();
        assert_eq!(t.days, 0);
        assert!(t.points.is_empty());
        assert_eq!(t.total_net_cents, 0);
        assert!(!t.has_cost);
        // ★ 没设基线时不得编造回本日
        assert!(!t.payback.has_baseline);
        assert_eq!(t.payback.payback_date, None);
        assert_eq!(t.payback.progress_pct, 0.0);
        assert!(!t.payback.reached);
    }

    #[test]
    fn 净收益按日扣除成本且累计正确() {
        let c = mem();
        let gid = game_id(&c, "zsx");
        let aid = add_account(&c, gid, "A", "u-a");
        add_cost(&c, 700, "weekly"); // 700/7 = 100/天

        add_health(&c, aid, &d(2), 1000, 10);
        add_health(&c, aid, &d(1), 2000, 20);
        add_health(&c, aid, &d(0), 3000, 30);

        let t = net_trend(&c, Some(gid), 30).unwrap();
        assert_eq!(t.daily_cost_cents, 100, "周成本 700 应归一为 100/天");
        assert_eq!(t.days, 3);
        assert_eq!(t.points.len(), 3);
        // 日期必须升序（前端折线按顺序连线）
        assert!(t.points[0].date < t.points[1].date);
        assert!(t.points[1].date < t.points[2].date);

        for p in &t.points {
            assert_eq!(p.cost_cents, 100);
            assert_eq!(p.net_cents, p.revenue_cents - 100);
        }
        // 累计：900 → 900+1900=2800 → 2800+2900=5700
        assert_eq!(t.points[0].cum_net_cents, 900);
        assert_eq!(t.points[1].cum_net_cents, 2800);
        assert_eq!(t.points[2].cum_net_cents, 5700);
        assert_eq!(
            t.points.last().unwrap().cum_net_cents,
            t.total_net_cents,
            "最后一点的累计必须等于总净收益"
        );

        assert_eq!(t.total_revenue_cents, 6000);
        assert_eq!(t.total_cost_cents, 300, "成本按有记录的天摊：100×3");
        assert_eq!(t.total_net_cents, 5700);
        assert!(t.has_cost);
        // ★ 与 ROI 页必须同口径——直接拿同一个函数对照，防止将来有人各改一边
        assert_eq!(t.daily_cost_cents, roi::daily_cost(&c));
    }

    #[test]
    fn 没有记录的日子不会补成0行() {
        let c = mem();
        let gid = game_id(&c, "zsx");
        let aid = add_account(&c, gid, "A", "u-a");
        // 只有 5 天前和今天有记录，中间 4 天是空的
        add_health(&c, aid, &d(5), 1000, 10);
        add_health(&c, aid, &d(0), 3000, 30);

        let t = net_trend(&c, Some(gid), 7).unwrap();
        assert_eq!(t.points.len(), 2, "缺口的日子不得补成 0 值行");
        assert_eq!(t.days, 2);
        assert_eq!(t.points[0].date, d(5));
        assert_eq!(t.points[1].date, d(0));
        // 成本也只算这两天，不能按日历 7 天摊
        assert_eq!(t.total_cost_cents, 0, "没成本项时为 0");
    }

    #[test]
    fn 未设基线时不编造回本日() {
        let c = mem();
        let gid = game_id(&c, "zsx");
        let aid = add_account(&c, gid, "A", "u-a");
        add_health(&c, aid, &d(1), 100000, 60);
        add_health(&c, aid, &d(0), 100000, 60);

        let t = net_trend(&c, Some(gid), 30).unwrap();
        assert_eq!(t.total_net_cents, 200000);
        // 赚得再多，没设初始投入也不能报"已回本"
        assert!(!t.payback.has_baseline);
        assert_eq!(t.payback.payback_date, None);
        assert_eq!(t.payback.payback_days, None);
        assert_eq!(t.payback.remaining_cents, 0);
        assert!(!t.payback.reached, "没基线就不能说已回本");
        assert_eq!(t.payback.progress_pct, 0.0, "基线为 0 时进度固定 0，不得除零");
    }

    #[test]
    fn 累计跨过基线时给出回本日与进度() {
        let c = mem();
        let gid = game_id(&c, "zsx");
        let aid = add_account(&c, gid, "A", "u-a");
        set_baseline(&c, aid, 1500);
        add_health(&c, aid, &d(2), 500, 10); // 累计 500
        add_health(&c, aid, &d(1), 400, 10); // 累计 900
        add_health(&c, aid, &d(0), 800, 10); // 累计 1700 ≥ 1500 → 第 3 天回本

        let t = net_trend(&c, Some(gid), 30).unwrap();
        assert!(t.payback.has_baseline);
        assert_eq!(t.payback.baseline_cents, 1500);
        assert_eq!(t.payback.payback_date, Some(d(0)));
        assert_eq!(t.payback.payback_days, Some(3));
        assert!(t.payback.reached);
        assert_eq!(t.payback.remaining_cents, 0);
        assert!((t.payback.progress_pct - 1700.0 / 1500.0 * 100.0).abs() < 1e-6);
    }

    #[test]
    fn 未回本时剩余为正且回本日为空() {
        let c = mem();
        let gid = game_id(&c, "zsx");
        let aid = add_account(&c, gid, "A", "u-a");
        set_baseline(&c, aid, 10000);
        add_health(&c, aid, &d(1), 2000, 20);
        add_health(&c, aid, &d(0), 3000, 20);

        let t = net_trend(&c, Some(gid), 30).unwrap();
        assert_eq!(t.total_net_cents, 5000);
        assert!(!t.payback.reached);
        assert_eq!(t.payback.remaining_cents, 5000);
        assert_eq!(t.payback.payback_date, None);
        assert_eq!(t.payback.payback_days, None);
        assert!((t.payback.progress_pct - 50.0).abs() < 1e-6);
    }

    #[test]
    fn 成本高于收益时净收益为负且进度为负() {
        let c = mem();
        let gid = game_id(&c, "zsx");
        let aid = add_account(&c, gid, "A", "u-a");
        set_baseline(&c, aid, 1000);
        add_cost(&c, 500, "daily");
        add_health(&c, aid, &d(1), 100, 5);
        add_health(&c, aid, &d(0), 200, 5);

        let t = net_trend(&c, Some(gid), 30).unwrap();
        assert_eq!(t.points[0].net_cents, -400);
        assert_eq!(t.points[1].net_cents, -300);
        assert_eq!(t.total_net_cents, -700, "负净收益必须如实呈现，不能截断为 0");
        assert_eq!(t.payback.progress_pct, -70.0);
        assert_eq!(t.payback.remaining_cents, 1700);
        assert!(!t.payback.reached);
    }

    #[test]
    fn game_id过滤只统计该游戏() {
        let c = mem();
        let g1 = game_id(&c, "zsx");
        let g2 = game_id(&c, "ms");
        let a1 = add_account(&c, g1, "A1", "u-1");
        let a2 = add_account(&c, g2, "A2", "u-2");
        set_baseline(&c, a1, 1000);
        set_baseline(&c, a2, 9000);
        add_health(&c, a1, &d(0), 1000, 10);
        add_health(&c, a2, &d(0), 5000, 10);

        let t1 = net_trend(&c, Some(g1), 30).unwrap();
        assert_eq!(t1.total_revenue_cents, 1000, "只能统计 zsx 的收益");
        assert_eq!(t1.payback.baseline_cents, 1000, "基线也只能统计 zsx 的账号");

        let all = net_trend(&c, None, 30).unwrap();
        assert_eq!(all.total_revenue_cents, 6000);
        assert_eq!(all.payback.baseline_cents, 10000);

        // ★ 合计口径必须可加：两个游戏分别跑再相加 == 不传 game_id
        let t2 = net_trend(&c, Some(g2), 30).unwrap();
        assert_eq!(
            t1.total_net_cents + t2.total_net_cents,
            all.total_net_cents,
            "分游戏净收益之和应等于总计（若有偏差说明过滤条件写歪了）"
        );
    }

    /// ★ 口径决策（v4.2.0「T-CAL-02」已定为**全产品口径**，别"顺手改成 active"）：
    ///
    /// 曾经：`health::revenue_by_date`（本模块取收益的 SQL）**不**按 status 过滤，
    /// 而 `roi_report` 按 `a.status='active'` 过滤 —— 也就是说「自动日报」与「ROI」
    /// 两页对停用账号本来就不一致。v4.2.0 已把 `roi_report` 统一到同一口径，
    /// 并新增 `non_active_*` 字段把"被计入的非在用账号"显式报出来。
    /// 全局规则：**金额 / 时长 / 任务数 / 回本类不过滤 status**；
    ///   比率 / 均值类要用就自己明确只算 active，并在界面上写出来。
    /// 理由：停用账号的投入是真实花掉的钱、历史收益是真实拿到手的钱；
    /// 排除它们会让"把亏钱的号停掉"看起来像"回本变快了"，属于自欺。
    /// 这条测试把这个决策钉死：谁要改口径，必须先改这里并说明理由。
    #[test]
    fn 停用账号的投入与历史收益都计入回本() {
        let c = mem();
        let gid = game_id(&c, "zsx");
        let act = add_account(&c, gid, "启用", "u-on");
        let dis = add_account(&c, gid, "停用", "u-off");
        c.execute("UPDATE accounts SET status='paused' WHERE id=?1", params![dis])
            .unwrap();
        set_baseline(&c, act, 1000);
        set_baseline(&c, dis, 5000);
        add_health(&c, act, &d(0), 800, 10);
        add_health(&c, dis, &d(0), 9000, 10);

        let t = net_trend(&c, Some(gid), 30).unwrap();
        assert_eq!(t.payback.baseline_cents, 6000, "停用账号的投入是花过的钱，必须算");
        assert_eq!(t.total_revenue_cents, 9800, "停用账号的历史收益也拿到手了，必须算");
        assert_eq!(t.total_net_cents, 9800);
        assert_eq!(t.payback.remaining_cents, 0);
        assert!(t.payback.reached, "9800 ≥ 6000，应判为已回本");
        // 与收益序列的来源保持一致（同一张表、同一条 SQL）
        let rows = health::revenue_by_date(&c, &t.from, &t.to, Some(gid)).unwrap();
        assert_eq!(
            rows.iter().map(|r| r.1).sum::<i64>(),
            t.total_revenue_cents,
            "本模块的收益合计必须等于 revenue_by_date 的合计（不许各算一套）"
        );
    }

    #[test]
    fn days为零表示全部历史() {
        let c = mem();
        let gid = game_id(&c, "zsx");
        let aid = add_account(&c, gid, "A", "u-a");
        add_health(&c, aid, &d(400), 1000, 10);
        add_health(&c, aid, &d(1), 2000, 10);

        let win = net_trend(&c, Some(gid), 30).unwrap();
        assert_eq!(win.days, 1, "近 30 天只应看到 1 天");
        let all = net_trend(&c, Some(gid), 0).unwrap();
        assert_eq!(all.days, 2, "days<=0 应统计全部历史");
        assert_eq!(all.total_revenue_cents, 3000);
    }

    // ── completion_trend（近 7 天完成任务率柱状图后端）──

    #[test]
    fn 完成率按日聚合且比率正确() {
        let c = mem();
        let gid = game_id(&c, "zsx");
        let aid = add_account(&c, gid, "A", "u-a");
        add_task_health(&c, aid, &d(2), 36, 48);
        add_task_health(&c, aid, &d(1), 48, 48);
        add_task_health(&c, aid, &d(0), 24, 48);

        let t = completion_trend(&c, Some(gid), 7).unwrap();
        assert!(t.has_data);
        assert_eq!(t.days, 3, "三天都应有有效完成率");
        assert_eq!(t.points.len(), 3);
        // 日期必须升序（柱状图按数组顺序排）
        assert!(t.points[0].date < t.points[1].date);
        assert!(t.points[1].date < t.points[2].date);
        // 36/48=75, 48/48=100, 24/48=50
        assert!((t.points[0].rate - 75.0).abs() < 1e-6);
        assert!((t.points[1].rate - 100.0).abs() < 1e-6);
        assert!((t.points[2].rate - 50.0).abs() < 1e-6);
    }

    #[test]
    fn total为零的日期不计入完成率() {
        let c = mem();
        let gid = game_id(&c, "zsx");
        let aid = add_account(&c, gid, "A", "u-a");
        add_task_health(&c, aid, &d(3), 0, 0); // 无意义日：total=0
        add_task_health(&c, aid, &d(0), 10, 20);

        let t = completion_trend(&c, Some(gid), 7).unwrap();
        assert_eq!(t.days, 1, "tasks_total=0 的那天不得计入序列");
        assert_eq!(t.points.len(), 1);
        assert!((t.points[0].rate - 50.0).abs() < 1e-6);
    }

    #[test]
    fn 空库完成率返回无数据不panic() {
        let c = mem();
        let t = completion_trend(&c, None, 7).unwrap();
        assert!(!t.has_data);
        assert_eq!(t.days, 0);
        assert!(t.points.is_empty(), "没数据不得补 0 值点");
    }

    /// ★ v4.89.4 边界：days 是 IPC 传来的任意 i64。
    ///   i64::MIN 会让 `days - 1` 溢出，极大值会让 chrono 的 Duration::days 越界 —— 两者都 panic。
    #[test]
    fn 完成率_days极端值不panic() {
        let c = mem();
        let gid = game_id(&c, "zsx");
        let aid = add_account(&c, gid, "A", "u-edge");
        add_task_health(&c, aid, &d(0), 10, 20);

        for bad in [i64::MIN, i64::MIN + 1, -1, 0, i64::MAX, i64::MAX - 1, 10_000_000] {
            let t = completion_trend(&c, Some(gid), bad);
            assert!(t.is_ok(), "days={} 不该 panic: {:?}", bad, t.err());
        }
        // 正常值仍然正确
        let t = completion_trend(&c, Some(gid), 7).unwrap();
        assert_eq!(t.points.len(), 1);
    }

    #[test]
    fn 完成率game_id过滤只统计该游戏() {
        let c = mem();
        let g1 = game_id(&c, "zsx");
        let g2 = game_id(&c, "ms");
        let a1 = add_account(&c, g1, "A1", "u-1");
        let a2 = add_account(&c, g2, "A2", "u-2");
        add_task_health(&c, a1, &d(0), 30, 40); // zsx 75%
        add_task_health(&c, a2, &d(0), 10, 20); // ms 50%

        let t1 = completion_trend(&c, Some(g1), 7).unwrap();
        assert_eq!(t1.days, 1);
        assert!((t1.points[0].rate - 75.0).abs() < 1e-6, "只能统计 zsx 的完成率");

        let all = completion_trend(&c, None, 7).unwrap();
        // 合并：done=40 total=60 → 66.67%
        assert_eq!(all.days, 1);
        assert!((all.points[0].rate - (40.0 / 60.0 * 100.0)).abs() < 1e-6);
    }
}
