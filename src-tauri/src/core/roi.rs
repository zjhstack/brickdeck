// v3 Phase1 残余：ROI / 盈亏平衡
// 数据口径与 overview_cmd 一致：收益来自 account_health_daily.revenue_cents，
// 成本来自 cost_items（启用项按周期归一为每日后求和）。base_cents 为用户设置的初始投入。
// 纯只读分析 + 一个可写的基线设置，不触发任何游戏内操作。
//
// ══════════════════════════════════════════════════════════════
// ★ v4.2.0「T-CAL-02」口径定稿 —— 本页**不再按 status 过滤账号**
// ══════════════════════════════════════════════════════════════
//
// 改之前：本函数 `WHERE a.game_id=?1 AND a.status='active'`，
//   而收益序列的来源 `health::revenue_by_date` **不过滤 status**。
//   于是「自动日报」和「ROI」两页对停用账号给出两个数，
//   而界面上都不会说自己是哪一种 —— 属于本项目的经典缺陷类型
//   「后端算得出来，但口径没写出来，两边悄悄不一致」。
//
// 定稿口径（**金额 / 时长 / 任务数 / 回本 类一律不过滤 status**）：
//   · 停用账号花掉的投入是**真实花掉的钱**；它的历史收益是**真实拿到手的钱**。
//   · 若把它们排除，把亏钱的号停掉就会让"回本进度"看起来变快 —— 那是自欺。
//   · 所以 `rows` 与 `total_*` 都含全部账号，两页从此一致。
//
// 代价是单号均值会被不干活的号拖低，所以**必须把被包含进来的非在用账号显式报出来**
//   （`non_active_accounts` / `non_active_income` / `non_active_minutes`），
//   由界面说明。这就是本项目的通行纪律：宁可把口径写在脸上，也不要让它藏在 SQL 里。
//
// ⚠️ 反面教训（已写进 SKILL 与文档）：本项目曾三次"把设计当成缺陷"。
//    这一次的判据是：**先查另一条链（health::revenue_by_date）是怎么做的**，
//    发现是两处不一致，而不是"过滤 status 一定错"。结论是统一到不过滤。
use rusqlite::Connection;
use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
pub struct RoiRow {
    pub account_id: i64,
    pub label: String,
    /// 账号状态 active|idle|warn|banned —— 界面要能标出非在用的行
    pub status: String,
    pub income_cents: i64,
    pub minutes: i64,
    pub tasks_done: i64,
    pub base_cents: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct RoiReport {
    pub period: String,
    pub days: i64,
    pub rows: Vec<RoiRow>,
    // ── 全部账号（含 idle/warn/banned）—— 见文件头口径说明
    pub total_income: i64,
    pub total_minutes: i64,
    pub total_cost: i64,
    pub total_tasks: i64,
    // ── 口径披露：被计入的「非在用」账号有多少、贡献了多少
    pub active_accounts: i64,
    pub non_active_accounts: i64,
    pub non_active_income: i64,
    pub non_active_minutes: i64,
}

/// 每日成本：复用 overview_cmd 的归一逻辑（启用成本项 → 每日成本求和）
///
/// ★ pub(crate)：`core::trend` 的净收益曲线**必须**和 ROI 页用同一个成本口径，
///   否则「趋势」与「ROI」两页会算出两个数（本项目明令禁止）。
pub(crate) fn daily_cost(conn: &Connection) -> i64 {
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

/// 周期 → (起始日期, 天数)；"all" 返回 (占位, 0)
fn date_range(period: &str) -> (String, i64) {
    let n = match period {
        "7d" => 7,
        "30d" => 30,
        _ => 0,
    };
    if n == 0 {
        return ("1970-01-01".to_string(), 0);
    }
    let today = chrono::Local::now().date_naive();
    let start = today - chrono::Duration::days(n - 1);
    (start.format("%Y-%m-%d").to_string(), n)
}

pub fn roi_report(conn: &Connection, game_id: i64, period: &str) -> Result<RoiReport, String> {
    let (start_date, days) = date_range(period);
    let day_filter = if days == 0 {
        String::new()
    } else {
        format!(" AND h.date >= '{start_date}'")
    };

    let mut stmt = conn
        .prepare(&format!(
            "SELECT a.id, a.label, a.status,
                    COALESCE(SUM(h.revenue_cents),0),
                    COALESCE(SUM(h.active_minutes),0),
                    COALESCE(SUM(h.tasks_done),0)
             FROM accounts a
             LEFT JOIN account_health_daily h ON h.account_id = a.id {day}
             WHERE a.game_id = ?1
             GROUP BY a.id, a.label, a.status
             ORDER BY a.label",
            day = day_filter
        ))
        .map_err(|e| e.to_string())?;

    let mut rows: Vec<RoiRow> = stmt
        .query_map(rusqlite::params![game_id], |r| {
            Ok(RoiRow {
                account_id: r.get(0)?,
                label: r.get(1)?,
                status: r.get(2)?,
                income_cents: r.get(3)?,
                minutes: r.get(4)?,
                tasks_done: r.get(5)?,
                base_cents: 0,
            })
        })
        .map_err(|e| e.to_string())?
        .filter_map(Result::ok)
        .collect();

    // 基线（初始投入）
    for row in rows.iter_mut() {
        row.base_cents = conn
            .query_row(
                "SELECT COALESCE(base_cents,0) FROM roi_baseline WHERE account_id=?1",
                rusqlite::params![row.account_id],
                |r| r.get::<_, i64>(0),
            )
            .unwrap_or(0);
    }

    let total_income: i64 = rows.iter().map(|r| r.income_cents).sum();
    let total_minutes: i64 = rows.iter().map(|r| r.minutes).sum();
    let total_tasks: i64 = rows.iter().map(|r| r.tasks_done).sum();

    // ── 口径披露：非在用账号（idle/warn/banned）也被计入了上面的总额。
    //    逐个累加而不是让前端做减法（`total − active`）：减法一旦和别处的口径
    //    漂移就会出现"总额对不上分解"的怪象，而这种错不会报错。
    let active_accounts = rows.iter().filter(|r| r.status == "active").count() as i64;
    let non_active_accounts = rows.len() as i64 - active_accounts;
    let non_active_income: i64 = rows.iter().filter(|r| r.status != "active").map(|r| r.income_cents).sum();
    let non_active_minutes: i64 = rows.iter().filter(|r| r.status != "active").map(|r| r.minutes).sum();

    let daily = daily_cost(conn);
    let effective_days = if days == 0 {
        conn.query_row(
            "SELECT COUNT(DISTINCT h.date) FROM account_health_daily h \
             JOIN accounts a ON a.id=h.account_id WHERE a.game_id=?1",
            rusqlite::params![game_id],
            |r| r.get::<_, i64>(0),
        )
        .unwrap_or(0)
    } else {
        days
    };
    let total_cost = daily * effective_days.max(1);

    Ok(RoiReport {
        period: period.to_string(),
        days: effective_days,
        rows,
        total_income,
        total_minutes,
        total_cost,
        total_tasks,
        active_accounts,
        non_active_accounts,
        non_active_income,
        non_active_minutes,
    })
}

pub fn set_baseline(conn: &Connection, account_id: i64, base_cents: i64) -> Result<(), String> {
    conn.execute(
        "INSERT INTO roi_baseline(account_id, base_cents, updated_at) VALUES(?1,?2,?3)
         ON CONFLICT(account_id) DO UPDATE SET base_cents=?2, updated_at=?3",
        rusqlite::params![account_id, base_cents, chrono::Local::now().timestamp_millis()],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mem() -> Connection {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch("PRAGMA foreign_keys = ON;").unwrap();
        crate::data::migrate::run(&c).unwrap();
        c
    }

    /// ★ 造一个**全新的空游戏**并在它上面做断言。
    ///   不能拿种子里的 1 号游戏用 —— 种子里已经有账号和健康记录，
    ///   `rows.len()` 会跟着种子行数变，测试就会莫名其妙地红（已实测踩到）。
    fn fresh_game(c: &Connection, code: &str) -> i64 {
        c.execute(
            "INSERT INTO games (uuid, code, name_cn, created_at, updated_at)
             VALUES (?1, ?2, 'ROI 测试用游戏', 1, 1)",
            rusqlite::params![format!("g-{}", code), code],
        )
        .unwrap();
        c.last_insert_rowid()
    }

    /// 造一个账号，返回 id。status 用 'active' / 'idle' / 'banned'
    fn account(c: &Connection, g: i64, label: &str, status: &str) -> i64 {
        c.execute(
            "INSERT INTO accounts (uuid, game_id, label, status, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, 1, 1)",
            rusqlite::params![format!("acc-roi-{}", label), g, label, status],
        )
        .unwrap();
        c.last_insert_rowid()
    }

    fn health(c: &Connection, acc: i64, date: &str, revenue: i64, minutes: i64) {
        c.execute(
            "INSERT INTO account_health_daily
                 (account_id, date, active_minutes, tasks_done, tasks_total,
                  revenue_cents, created_at)
             VALUES (?1, ?2, ?3, 1, 1, ?4, 1)",
            rusqlite::params![acc, date, minutes, revenue],
        )
        .unwrap();
    }

    /// ★ v4.2.0「T-CAL-02」的守卫：**停用账号的金额与时长必须计入 ROI 总额**。
    ///
    /// 为什么必须真建库真插数：这条逻辑全在 SQL 里（`WHERE a.game_id=?1` 有没有多带一句
    /// `AND a.status='active'`）。只测纯函数永远测不到它 —— 本项目 v4.1.0 就因为
    /// 「纯函数测试全绿但 SQL 列名写错」翻过一次车。
    ///
    /// 变异验证（已做过）：把 SQL 改回 `AND a.status='active'`，
    /// 本测试立刻红在 `total_income` 上（少了停用账号那 50000 分）。
    #[test]
    fn 停用账号的收益与时长都计入ROI总额() {
        let c = mem();
        let g = fresh_game(&c, "roi-a");
        let a1 = account(&c, g, "在用号", "active");
        let a2 = account(&c, g, "已停号", "idle");

        health(&c, a1, "2024-05-01", 10_000, 60);
        health(&c, a2, "2024-05-01", 50_000, 300);

        let r = roi_report(&c, g, "all").unwrap();

        assert_eq!(r.rows.len(), 2, "两行都要在 —— 少一行说明又按 status 过滤了");
        assert_eq!(
            r.total_income, 60_000,
            "总额必须含停用账号的 50000；只有 10000 说明 `AND a.status='active'` 又回来了"
        );
        assert_eq!(r.total_minutes, 360, "时长同理：60 + 300");

        assert_eq!(r.active_accounts, 1);
        assert_eq!(r.non_active_accounts, 1);
        assert_eq!(r.non_active_income, 50_000, "披露字段要等于被计入的那部分");
        assert_eq!(r.non_active_minutes, 300);

        // ★ 总额必须等于逐行之和（行集与汇总不能各算各的）
        let sum_rows: i64 = r.rows.iter().map(|x| x.income_cents).sum();
        assert_eq!(sum_rows, r.total_income, "total_income 必须等于 rows 逐行相加");
    }

    /// 全是在用账号时，披露字段应为 0 —— 不能凭空报出"非在用"。
    #[test]
    fn 全是在用账号时不报非在用() {
        let c = mem();
        let g = fresh_game(&c, "roi-b");
        let a1 = account(&c, g, "号一", "active");
        let a2 = account(&c, g, "号二", "active");
        health(&c, a1, "2024-05-01", 1_000, 30);
        health(&c, a2, "2024-05-01", 2_000, 45);

        let r = roi_report(&c, g, "all").unwrap();
        assert_eq!(r.active_accounts, 2);
        assert_eq!(r.non_active_accounts, 0);
        assert_eq!(r.non_active_income, 0);
        assert_eq!(r.non_active_minutes, 0);
        assert_eq!(r.total_income, 3_000);
    }

    /// banned（封禁）也算"非在用"并计入总额 —— status 是四态，不是布尔。
    #[test]
    fn 封禁账号同样计入总额() {
        let c = mem();
        let g = fresh_game(&c, "roi-c");
        let a1 = account(&c, g, "被封号", "banned");
        health(&c, a1, "2024-05-01", 7_777, 90);

        let r = roi_report(&c, g, "all").unwrap();
        assert_eq!(r.total_income, 7_777);
        assert_eq!(r.rows[0].status, "banned", "行里要带状态，界面才能标出来");
        assert_eq!(r.non_active_accounts, 1);
    }

    /// 别的游戏的账号不能混进来（game_id 过滤不能被顺手删掉）。
    #[test]
    fn 不混入其他游戏的账号() {
        let c = mem();
        let g1 = fresh_game(&c, "roi-d1");
        let g2 = fresh_game(&c, "roi-d2");

        let a1 = account(&c, g1, "本游戏号", "active");
        let a2 = account(&c, g2, "别游戏号", "active");
        health(&c, a1, "2024-05-01", 1_000, 10);
        health(&c, a2, "2024-05-01", 9_999_999, 999);

        let r = roi_report(&c, g1, "all").unwrap();
        assert_eq!(r.rows.len(), 1, "只应有本游戏的 1 个账号");
        assert_eq!(r.total_income, 1_000, "别游戏的收益不得混入");
    }
}
