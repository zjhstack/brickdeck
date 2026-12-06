// v3 Phase1 残余：账本快照
// 聚合现有记账数据（account_health_daily.revenue_cents + cost_items），生成一份可导出快照。
// 成本口径与 overview_cmd 一致：启用成本项按周期归一为每日后，乘以有数据的天数。
// 纯只读聚合；导出由前端复制到剪贴板，不引入文件对话框依赖。
//
// ══════════════════════════════════════════════════════════════
// ★ v4.61.1「T-CAL-02 收口」—— 本页**不再按 status 过滤账号**
// ══════════════════════════════════════════════════════════════
//
// 改之前这里有一处**页内自相矛盾**（比跨页不一致更难发现）：
//   · `total_income` / `total_minutes` / `day_count` 三条查询**不过滤** status；
//   · 而「按账号」明细那条 **`AND a.status='active'`**。
//   于是同一屏上「顶部合计含停用账号、下面的明细不含」，
//   把明细那一列加起来 ≠ 顶部那个数。用户看到只会以为数据坏了。
//
// 定稿口径（继承 `roi.rs` 的 v4.2.0 定稿，全产品一份）：
//   **金额 / 时长 / 任务数 / 回本类一律不过滤 status。**
//   · 停用账号花掉的投入是真实花掉的钱，它的历史收益是真实拿到手的钱；
//   · 若把它们排除，把亏钱的号停掉就会让「回本进度」看起来变快 —— 那是自欺。
//
// 代价是单号均值会被不干活的号拖低，所以沿用 `roi.rs` 的披露纪律：
//   **把被计入的非在用账号显式报出来**（`non_active_accounts` /
//   `non_active_income` / `non_active_minutes`），由界面说明。
//   宁可把口径写在脸上，也不要让它藏在 SQL 里。
//
// ⚠️ 跨模块一致性由测试 `账本快照_与ROI和日报三条链口径一致` 守住 ——
//    它同时比对 ledger_snapshot / roi_report / health::revenue_by_date 三个数，
//    任何一处再按 status 过滤都会当场红。
use rusqlite::Connection;
use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
pub struct SnapAccount {
    pub account_id: i64,
    pub label: String,
    /// 账号状态（active|idle|warn|banned）。界面据此标注非在用行 ——
    /// 光报一个数不说是谁贡献的，等于把口径又藏回去了。
    pub status: String,
    pub income_cents: i64,
    pub minutes: i64,
    pub tasks_done: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct SnapRecent {
    pub date: String,
    pub account: String,
    pub revenue_cents: i64,
    pub minutes: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct LedgerSnapshot {
    pub generated_at: i64,
    pub game_id: i64,
    pub total_income: i64,
    pub total_cost: i64,
    pub total_net: i64,
    pub total_minutes: i64,
    /// ★ v4.61.1 披露字段：总额里含多少个非在用账号、它们贡献了多少。
    ///   计入是对的（真实花掉/拿到的钱），但必须说出来 —— 否则用户会拿总额
    ///   去除以在用账号数当「单号产出」，被不干活的号拖低还不明所以。
    pub non_active_accounts: i64,
    pub non_active_income: i64,
    pub non_active_minutes: i64,
    pub accounts: Vec<SnapAccount>,
    pub recent: Vec<SnapRecent>,
}

fn daily_cost(conn: &Connection) -> i64 {
    let mut sum: i64 = 0;
    if let Ok(mut stmt) = conn.prepare("SELECT amount_cents, period FROM cost_items WHERE enabled=1") {
        if let Ok(rows) = stmt.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?))) {
            for row in rows.flatten() {
                let (c, p) = row;
                sum += match p.as_str() {
                    "daily" => c,
                    "weekly" => c / 7,
                    "monthly" => c / 30,
                    "yearly" => c / 365,
                    _ => c,
                };
            }
        }
    }
    sum
}

pub fn ledger_snapshot(conn: &Connection, game_id: i64) -> Result<LedgerSnapshot, String> {
    let total_income: i64 = conn
        .query_row(
            "SELECT COALESCE(SUM(h.revenue_cents),0) FROM account_health_daily h \
             JOIN accounts a ON a.id=h.account_id WHERE a.game_id=?1",
            rusqlite::params![game_id],
            |r| r.get(0),
        )
        .unwrap_or(0);
    let total_minutes: i64 = conn
        .query_row(
            "SELECT COALESCE(SUM(h.active_minutes),0) FROM account_health_daily h \
             JOIN accounts a ON a.id=h.account_id WHERE a.game_id=?1",
            rusqlite::params![game_id],
            |r| r.get(0),
        )
        .unwrap_or(0);

    let day_count: i64 = conn
        .query_row(
            "SELECT COUNT(DISTINCT h.date) FROM account_health_daily h \
             JOIN accounts a ON a.id=h.account_id WHERE a.game_id=?1",
            rusqlite::params![game_id],
            |r| r.get(0),
        )
        .unwrap_or(0);
    let total_cost = daily_cost(conn) * day_count.max(1);
    let total_net = (total_income - total_cost).max(0);

    let mut stmt = conn
        .prepare(
            // ★ v4.61.1：去掉 `AND a.status='active'` —— 同一函数的 total_* 本来就不过滤，
            //   两边不一致会让「明细合计 ≠ 顶部合计」。口径与 roi_report 对齐：都不过滤。
            "SELECT a.id, a.label, a.status,
                    COALESCE(SUM(h.revenue_cents),0),
                    COALESCE(SUM(h.active_minutes),0),
                    COALESCE(SUM(h.tasks_done),0)
             FROM accounts a
             LEFT JOIN account_health_daily h ON h.account_id=a.id
             WHERE a.game_id=?1
             GROUP BY a.id, a.label, a.status ORDER BY a.label",
        )
        .map_err(|e| e.to_string())?;
    let accounts: Vec<SnapAccount> = stmt
        .query_map(rusqlite::params![game_id], |r| {
            Ok(SnapAccount {
                account_id: r.get(0)?,
                label: r.get(1)?,
                status: r.get(2)?,
                income_cents: r.get(3)?,
                minutes: r.get(4)?,
                tasks_done: r.get(5)?,
            })
        })
        .map_err(|e| e.to_string())?
        .filter_map(Result::ok)
        .collect();

    // 披露：总额里有多少来自非在用账号（写法与 roi.rs 一致，便于对照）
    let non_active_accounts = accounts.iter().filter(|a| a.status != "active").count() as i64;
    let non_active_income: i64 = accounts
        .iter()
        .filter(|a| a.status != "active")
        .map(|a| a.income_cents)
        .sum();
    let non_active_minutes: i64 = accounts
        .iter()
        .filter(|a| a.status != "active")
        .map(|a| a.minutes)
        .sum();

    let mut rstmt = conn
        .prepare(
            "SELECT h.date, a.label, h.revenue_cents, h.active_minutes
             FROM account_health_daily h JOIN accounts a ON a.id=h.account_id
             WHERE a.game_id=?1 ORDER BY h.date DESC LIMIT 20",
        )
        .map_err(|e| e.to_string())?;
    let recent: Vec<SnapRecent> = rstmt
        .query_map(rusqlite::params![game_id], |r| {
            Ok(SnapRecent {
                date: r.get(0)?,
                account: r.get(1)?,
                revenue_cents: r.get(2)?,
                minutes: r.get(3)?,
            })
        })
        .map_err(|e| e.to_string())?
        .filter_map(Result::ok)
        .collect();

    Ok(LedgerSnapshot {
        generated_at: chrono::Local::now().timestamp_millis(),
        game_id,
        total_income,
        total_cost,
        total_net,
        total_minutes,
        non_active_accounts,
        non_active_income,
        non_active_minutes,
        accounts,
        recent,
    })
}

// ── 同比 / 环比对比（T-A11 补齐）──
// 纯只读：对比「近 N 天 / 上一周期(环比) / 去年同期(同比)」三个时间窗的
// 收益 / 成本 / 净收益 / 时长，并给出百分比变化。成本口径与原快照一致
// （daily_cost × 有数据的天数，空窗 cost=0）。
#[derive(Debug, Clone, Serialize)]
pub struct LedgerPeriod {
    pub start: String,
    pub end: String,
    pub income_cents: i64,
    pub cost_cents: i64,
    pub net_cents: i64,
    pub minutes: i64,
    pub days_with_data: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct LedgerDelta {
    pub income_pct: f64,
    pub cost_pct: f64,
    pub net_pct: f64,
    pub minutes_pct: f64,
}

#[derive(Debug, Clone, Serialize)]
pub struct LedgerCompare {
    pub game_id: i64,
    pub days: i64,
    pub current: LedgerPeriod,
    pub previous: LedgerPeriod,
    pub year_ago: LedgerPeriod,
    pub mom: LedgerDelta, // 环比：current vs previous
    pub yoy: LedgerDelta, // 同比：current vs year_ago
}

fn build_period(conn: &Connection, game_id: i64, daily: i64, s: &str, e: &str) -> LedgerPeriod {
    let (inc, mins, dwd) = period_agg(conn, game_id, s, e);
    LedgerPeriod {
        start: s.to_string(),
        end: e.to_string(),
        income_cents: inc,
        cost_cents: daily * dwd, // 空窗 dwd=0 → cost=0（与快照一致，不强行 max(1)）
        net_cents: inc - daily * dwd,
        minutes: mins,
        days_with_data: dwd,
    }
}

fn period_agg(conn: &Connection, game_id: i64, start: &str, end: &str) -> (i64, i64, i64) {
    let income: i64 = conn
        .query_row(
            "SELECT COALESCE(SUM(h.revenue_cents),0) FROM account_health_daily h \
             JOIN accounts a ON a.id=h.account_id WHERE a.game_id=?1 AND h.date>=?2 AND h.date<=?3",
            rusqlite::params![game_id, start, end],
            |r| r.get(0),
        )
        .unwrap_or(0);
    let minutes: i64 = conn
        .query_row(
            "SELECT COALESCE(SUM(h.active_minutes),0) FROM account_health_daily h \
             JOIN accounts a ON a.id=h.account_id WHERE a.game_id=?1 AND h.date>=?2 AND h.date<=?3",
            rusqlite::params![game_id, start, end],
            |r| r.get(0),
        )
        .unwrap_or(0);
    let days_with_data: i64 = conn
        .query_row(
            "SELECT COUNT(DISTINCT h.date) FROM account_health_daily h \
             JOIN accounts a ON a.id=h.account_id WHERE a.game_id=?1 AND h.date>=?2 AND h.date<=?3",
            rusqlite::params![game_id, start, end],
            |r| r.get(0),
        )
        .unwrap_or(0);
    (income, minutes, days_with_data)
}

fn pct(cur: i64, prev: i64) -> f64 {
    if prev == 0 {
        0.0
    } else {
        (cur as f64 - prev as f64) / prev as f64 * 100.0
    }
}

pub fn ledger_compare(conn: &Connection, game_id: i64, days: i64) -> Result<LedgerCompare, String> {
    // ★ 边界（v4.89.4）：下限 1 早已有，补上限 3650（10 年）——
    //   否则极大 days 会让 Duration::days 越界 panic，界面直接崩。
    let days = days.clamp(1, 3650);
    let today = chrono::Local::now().date_naive();
    let fmt = |d: chrono::NaiveDate| d.format("%Y-%m-%d").to_string();
    let end = today;
    let start = today - chrono::Duration::days(days - 1);
    let prev_end = start - chrono::Duration::days(1);
    let prev_start = prev_end - chrono::Duration::days(days - 1);
    let ya_end = today - chrono::Duration::days(365);
    let ya_start = ya_end - chrono::Duration::days(days - 1);

    let daily = daily_cost(conn);
    let current = build_period(conn, game_id, daily, &fmt(start), &fmt(end));
    let previous = build_period(conn, game_id, daily, &fmt(prev_start), &fmt(prev_end));
    let year_ago = build_period(conn, game_id, daily, &fmt(ya_start), &fmt(ya_end));

    // 先算 delta（引用尚未移动的本地变量），再整体 move 进结构体
    let mom = LedgerDelta {
        income_pct: pct(current.income_cents, previous.income_cents),
        cost_pct: pct(current.cost_cents, previous.cost_cents),
        net_pct: pct(current.net_cents, previous.net_cents),
        minutes_pct: pct(current.minutes, previous.minutes),
    };
    let yoy = LedgerDelta {
        income_pct: pct(current.income_cents, year_ago.income_cents),
        cost_pct: pct(current.cost_cents, year_ago.cost_cents),
        net_pct: pct(current.net_cents, year_ago.net_cents),
        minutes_pct: pct(current.minutes, year_ago.minutes),
    };

    Ok(LedgerCompare {
        game_id,
        days,
        current,
        previous,
        year_ago,
        mom,
        yoy,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::{health, roi};
    use rusqlite::params;

    fn mem() -> Connection {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch("PRAGMA foreign_keys = ON;").unwrap();
        crate::data::migrate::run(&c).unwrap();
        c
    }

    fn add_account(c: &Connection, game_id: i64) -> i64 {
        c.execute(
            "INSERT INTO accounts (uuid, game_id, label, created_at, updated_at) VALUES (?1,?2,'t-acct',1,1)",
            params![format!("u{}", game_id), game_id],
        )
        .unwrap();
        c.last_insert_rowid()
    }

    /// 造一个独立游戏（避免与种子里的真实游戏数据互相干扰）
    fn fresh_game(c: &Connection, code: &str) -> i64 {
        c.execute(
            "INSERT INTO games (uuid, code, name_cn, created_at, updated_at)
             VALUES (?1, ?2, '账本测试用游戏', 1, 1)",
            params![format!("g-{}", code), code],
        )
        .unwrap();
        c.last_insert_rowid()
    }

    /// 造一个账号，status 用 'active' / 'idle' / 'warn' / 'banned'
    fn account(c: &Connection, g: i64, label: &str, status: &str) -> i64 {
        c.execute(
            "INSERT INTO accounts (uuid, game_id, label, status, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, 1, 1)",
            params![format!("acc-ledger-{}", label), g, label, status],
        )
        .unwrap();
        c.last_insert_rowid()
    }

    /// ★ v4.61.1「T-CAL-02 收口」守卫之一：**页内自洽**。
    ///
    /// 本页曾经自相矛盾：顶部 `total_income` 不过滤 status，而「按账号」明细
    /// 却带着 `AND a.status='active'` —— 于是把明细那一列加起来 ≠ 顶部那个数。
    /// 用户看到只会以为数据坏了，而且这种不一致**不报错、不崩、不留日志**。
    ///
    /// 为什么必须真建库真插数：这段逻辑全在 SQL 里（WHERE 后面多没多一句），
    /// 只测纯函数永远测不到。本项目 v4.1.0 就因为「纯函数测试全绿但 SQL 列名写错」翻过车。
    ///
    /// 变异验证（已做过）：把明细那条 SQL 改回 `AND a.status='active'`，
    /// 本测试立刻红在第 2 条断言（明细合计 10000 vs 顶部 60000）。
    #[test]
    fn 账本快照_分账号明细合计必须等于顶部总额() {
        let c = mem();
        let g = fresh_game(&c, "ldg-a");
        let a1 = account(&c, g, "在用号", "active");
        let a2 = account(&c, g, "已停号", "idle");

        add_health(&c, a1, "2024-05-01", 10_000, 60);
        add_health(&c, a2, "2024-05-01", 50_000, 300);

        let s = ledger_snapshot(&c, g).unwrap();

        assert_eq!(s.accounts.len(), 2, "两个账号都要出现在明细里 —— 少一个说明又按 status 过滤了");
        let sum_income: i64 = s.accounts.iter().map(|a| a.income_cents).sum();
        let sum_minutes: i64 = s.accounts.iter().map(|a| a.minutes).sum();
        assert_eq!(
            sum_income, s.total_income,
            "明细合计必须等于顶部总额；不等说明两边口径又分叉了"
        );
        assert_eq!(sum_minutes, s.total_minutes, "时长同理");

        assert_eq!(s.total_income, 60_000, "总额要含停用账号的 50000");
        assert_eq!(s.total_minutes, 360, "60 + 300");

        // 披露字段：计入是对的，但必须说出来
        assert_eq!(s.non_active_accounts, 1);
        assert_eq!(s.non_active_income, 50_000, "披露字段要等于被计入的那部分");
        assert_eq!(s.non_active_minutes, 300);

        // 明细里必须带上 status，界面才有可能把非在用行标出来
        let stopped = s.accounts.iter().find(|a| a.account_id == a2).unwrap();
        assert_eq!(stopped.status, "idle", "明细要回 status，否则界面标不出哪行是停用的");
    }

    /// ★ v4.61.1：**跨模块口径一致**守卫（本条是 T-CAL-02 真正的收口）。
    ///
    /// 同一个游戏的钱，三条链必须给出同一个总数：
    ///   ① `ledger_snapshot`（账本快照）· ② `roi_report`（ROI）· ③ `health::revenue_by_date`（自动日报）
    /// 三处各自写 SQL，任何一处再按 `a.status` 过滤都会当场红。
    ///
    /// 为什么不用正则扫 SQL 做守卫：**正则读不懂 SQL 的语义**（`SELECT a.status` 是取列、
    /// `WHERE a.status='active'` 才是过滤，两者字面几乎一样）。本项目已经吃过一次
    /// 「度量与基线不同源」的亏，所以这里用**真行为**做判据，而不是文本模式。
    #[test]
    fn 账本快照_与ROI和日报三条链口径一致() {
        let c = mem();
        let g = fresh_game(&c, "ldg-b");
        let a1 = account(&c, g, "在用号", "active");
        let a2 = account(&c, g, "已停号", "idle");
        let a3 = account(&c, g, "封禁号", "banned");

        add_health(&c, a1, "2024-05-01", 10_000, 60);
        add_health(&c, a2, "2024-05-02", 50_000, 300);
        add_health(&c, a3, "2024-05-03", 7_000, 42);

        let expected_income = 67_000;
        let expected_minutes = 402;

        let snap = ledger_snapshot(&c, g).unwrap();
        let roi = roi::roi_report(&c, g, "all").unwrap();
        let daily = health::revenue_by_date(&c, "2000-01-01", "2999-12-31", Some(g)).unwrap();
        let daily_income: i64 = daily.iter().map(|r| r.1).sum();
        let daily_minutes: i64 = daily.iter().map(|r| r.2).sum();

        assert_eq!(snap.total_income, expected_income, "账本快照：三个号的钱都要算");
        assert_eq!(roi.total_income, expected_income, "ROI：三个号的钱都要算");
        assert_eq!(daily_income, expected_income, "自动日报：三个号的钱都要算");

        assert_eq!(snap.total_minutes, expected_minutes, "账本快照时长口径");
        assert_eq!(roi.total_minutes, expected_minutes, "ROI 时长口径");
        assert_eq!(daily_minutes, expected_minutes, "日报时长口径");

        // 三条链两两相等（写成显式断言，红了能一眼看出是哪两条分叉）
        assert_eq!(snap.total_income, roi.total_income, "账本快照 vs ROI 分叉了");
        assert_eq!(snap.total_income, daily_income, "账本快照 vs 自动日报分叉了");
        assert_eq!(roi.total_income, daily_income, "ROI vs 自动日报分叉了");

        // 两个非在用号都要被披露出来（active 只有 1 个）
        assert_eq!(snap.non_active_accounts, 2, "两个非在用号都要计入并披露");
        assert_eq!(snap.non_active_income, 57_000);
    }

    fn add_health(c: &Connection, account_id: i64, date: &str, revenue: i64, minutes: i64) {
        c.execute(
            "INSERT INTO account_health_daily (account_id, date, active_minutes, tasks_done, revenue_cents, created_at) \
             VALUES (?1,?2,?3,0,?4,1)",
            params![account_id, date, minutes, revenue],
        )
        .unwrap();
    }

    #[test]
    fn ledger_compare_分窗与百分比正确() {
        let c = mem();
        let gid: i64 = c
            .query_row("SELECT id FROM games WHERE code='zsx'", [], |r| r.get(0))
            .unwrap();
        let aid = add_account(&c, gid);
        let today = chrono::Local::now().date_naive();
        let d = |n: i64| (today - chrono::Duration::days(n)).format("%Y-%m-%d").to_string();

        // 当前窗（近 30 天）：today-5
        add_health(&c, aid, &d(5), 10000, 60);
        // 上一周期（30~59 天前）：today-40
        add_health(&c, aid, &d(40), 5000, 30);
        // 去年同期（365~394 天前）：today-370
        add_health(&c, aid, &d(370), 2000, 12);

        let r = ledger_compare(&c, gid, 30).unwrap();
        assert_eq!(r.current.income_cents, 10000, "current 应包含近 30 天");
        assert_eq!(r.previous.income_cents, 5000, "previous 应为上一周期");
        assert_eq!(r.year_ago.income_cents, 2000, "year_ago 应为去年同期");
        assert_eq!(r.current.minutes, 60);
        assert_eq!(r.previous.minutes, 30);
        // 无成本项时成本=0，净收益==收益
        assert_eq!(r.current.cost_cents, 0);
        assert_eq!(r.current.net_cents, 10000);
        // 环比百分比：(10000-5000)/5000*100 = 100
        assert!(
            (r.mom.income_pct - 100.0).abs() < 1e-6,
            "mom.income_pct 应为 100, got {}",
            r.mom.income_pct
        );
        // 同比百分比：(10000-2000)/2000*100 = 400
        assert!(
            (r.yoy.income_pct - 400.0).abs() < 1e-6,
            "yoy.income_pct 应为 400, got {}",
            r.yoy.income_pct
        );
    }

    #[test]
    fn ledger_compare_空窗不报错() {
        let c = mem();
        let gid: i64 = c
            .query_row("SELECT id FROM games WHERE code='zsx'", [], |r| r.get(0))
            .unwrap();
        let r = ledger_compare(&c, gid, 30).unwrap();
        assert_eq!(r.current.income_cents, 0);
        assert_eq!(r.mom.income_pct, 0.0); // 除数为 0 → 0，不返回 NaN
        assert_eq!(r.yoy.income_pct, 0.0);
    }
}

