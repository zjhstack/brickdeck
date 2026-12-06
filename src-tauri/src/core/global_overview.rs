// 全局总览：跨游戏横向汇总（v4.29.0）
//
// ★ 为什么需要它：
//   全站是「单游戏视角」—— 顶部选一款游戏，所有面板都绑 game_id。
//   13 款游戏下，用户没有一个「跨游戏横向对比 / 今天该主攻哪款」的视图。
//   本模块只做**只读聚合**：把每款游戏的账号数、任务完成、近 7 天收益、
//   汇率是否登记、额度余量并列出来，供「全局总览」面板一眼看清。
//
// ★ 诚实纪律（与 overview_cmd 同源）：
//   - 没有数据就是 0 / null，绝不为了"好看"填假数字；
//   - 收益一律来自 account_health_daily.revenue_cents（与 overview_cmd 同口径，
//     两个页面绝不能算成两个数）；
//   - 汇率只报"有没有登记 / 多久没更新"，不做任何行情推断或收益预测。
//
// ⚠️ 零输入：本模块只有 SELECT，不含任何写操作。

use rusqlite::Connection;
use serde::Serialize;

/// 单款游戏的横向指标
#[derive(Debug, Clone, Serialize)]
pub struct GameOverview {
    pub game_id: i64,
    pub code: String,
    pub name_cn: String,
    pub risk_level: String,
    pub base_currency: String,
    /// 启用中的账号数
    pub accounts: i64,
    /// 在册的日常+周常任务模板数（archived_at IS NULL）
    pub tasks_total: i64,
    /// 今日已完成的日常任务数（cycle_key = 今天）
    pub done_today: i64,
    /// 近 7 天收益（分）—— 来自 account_health_daily，与 overview_cmd 同口径
    pub revenue_cents_7d: i64,
    /// 近 7 天活跃时长（分钟）
    pub active_minutes_7d: i64,
    /// 最近一次有收益的日期（YYYY-MM-DD）；从未记录为 null
    pub last_revenue_date: Option<String>,
    /// 该游戏基准通货在汇率台账里是否已有登记
    pub has_rate: bool,
    /// 最近一次汇率登记距今的天数；未登记为 null
    pub rate_age_days: Option<i64>,
    /// 最近一条健康记录里的额度已用 / 上限（多数游戏无此概念 → null）
    pub quota_used: Option<i64>,
    pub quota_limit: Option<i64>,
    /// 近 7 天是否有收益或时长（false = 这款游戏目前处于"没动"状态）
    pub has_activity: bool,
}

/// 全局总览结果
#[derive(Debug, Clone, Serialize)]
pub struct GlobalOverview {
    pub today: String,
    pub from_date: String,
    pub games: Vec<GameOverview>,
    /// 全部游戏近 7 天收益合计（分）
    pub total_revenue_cents_7d: i64,
    /// 近 7 天有活动的游戏数
    pub games_with_activity: i64,
    /// 近 7 天无活动的游戏数
    pub games_idle: i64,
}

fn q_i64(conn: &Connection, sql: &str, p: &[&dyn rusqlite::ToSql]) -> i64 {
    conn.query_row(sql, p, |r| r.get::<_, i64>(0)).unwrap_or(0)
}

fn q_opt_i64(conn: &Connection, sql: &str, p: &[&dyn rusqlite::ToSql]) -> Option<i64> {
    conn.query_row(sql, p, |r| r.get::<_, Option<i64>>(0))
        .ok()
        .flatten()
}

fn q_opt_str(conn: &Connection, sql: &str, p: &[&dyn rusqlite::ToSql]) -> Option<String> {
    conn.query_row(sql, p, |r| r.get::<_, Option<String>>(0))
        .ok()
        .flatten()
}

/// 跨游戏聚合。`today` 形如 `2026-09-30`。
pub fn global_overview(conn: &Connection, today: &str) -> Result<GlobalOverview, String> {
    let today_date = chrono::NaiveDate::parse_from_str(today, "%Y-%m-%d")
        .map_err(|e| format!("日期格式应为 YYYY-MM-DD：{e}"))?;
    let from_date = (today_date - chrono::Duration::days(6))
        .format("%Y-%m-%d")
        .to_string();
    let now_ms = chrono::Utc::now().timestamp_millis();

    let mut stmt = conn
        .prepare("SELECT id, code, name_cn, risk_level, base_currency FROM games ORDER BY id")
        .map_err(|e| e.to_string())?;
    let base_rows: Vec<(i64, String, String, String, String)> = stmt
        .query_map([], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, Option<String>>(3)?.unwrap_or_default(),
                r.get::<_, Option<String>>(4)?.unwrap_or_default(),
            ))
        })
        .map_err(|e| e.to_string())?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(|e| e.to_string())?;

    let mut games: Vec<GameOverview> = Vec::with_capacity(base_rows.len());
    for (gid, code, name_cn, risk_level, base_currency) in base_rows {
        let accounts = q_i64(
            conn,
            "SELECT COUNT(*) FROM accounts WHERE game_id=?1 AND status='active'",
            &[&gid],
        );
        let tasks_total = q_i64(
            conn,
            "SELECT COUNT(*) FROM task_templates
              WHERE game_id=?1 AND archived_at IS NULL AND cycle IN ('daily','weekly')",
            &[&gid],
        );
        let done_today = q_i64(
            conn,
            "SELECT COUNT(*) FROM task_completions tc
               JOIN task_templates t ON t.id = tc.template_id
              WHERE t.game_id=?1 AND tc.cycle_key=?2",
            &[&gid, &today],
        );
        let revenue_cents_7d = q_i64(
            conn,
            "SELECT COALESCE(SUM(h.revenue_cents),0) FROM account_health_daily h
               JOIN accounts a ON a.id = h.account_id
              WHERE a.game_id=?1 AND h.date>=?2 AND h.date<=?3",
            &[&gid, &from_date, &today],
        );
        let active_minutes_7d = q_i64(
            conn,
            "SELECT COALESCE(SUM(h.active_minutes),0) FROM account_health_daily h
               JOIN accounts a ON a.id = h.account_id
              WHERE a.game_id=?1 AND h.date>=?2 AND h.date<=?3",
            &[&gid, &from_date, &today],
        );
        let last_revenue_date = q_opt_str(
            conn,
            "SELECT MAX(h.date) FROM account_health_daily h
               JOIN accounts a ON a.id = h.account_id
              WHERE a.game_id=?1 AND h.revenue_cents>0",
            &[&gid],
        );

        // 汇率：只报「有没有 / 多久没更新」，不做行情推断
        let rate_cnt = q_i64(
            conn,
            "SELECT COUNT(*) FROM exchange_rates WHERE game_id=?1 AND currency_code=?2",
            &[&gid, &base_currency],
        );
        let has_rate = rate_cnt > 0;
        let rate_last_ms = q_opt_i64(
            conn,
            "SELECT MAX(observed_at) FROM exchange_rates WHERE game_id=?1 AND currency_code=?2",
            &[&gid, &base_currency],
        );
        let rate_age_days = rate_last_ms.map(|ms| (now_ms - ms).max(0) / 86_400_000);

        // 额度：取最近一条有 quota_limit 的健康记录（多数游戏无此概念）
        let (quota_used, quota_limit) = conn
            .query_row(
                "SELECT h.quota_used, h.quota_limit FROM account_health_daily h
                   JOIN accounts a ON a.id = h.account_id
                  WHERE a.game_id=?1 AND h.quota_limit IS NOT NULL
                  ORDER BY h.date DESC LIMIT 1",
                [&gid],
                |r| {
                    Ok((
                        r.get::<_, Option<i64>>(0)?,
                        r.get::<_, Option<i64>>(1)?,
                    ))
                },
            )
            .unwrap_or((None, None));

        let has_activity = revenue_cents_7d > 0 || active_minutes_7d > 0;
        games.push(GameOverview {
            game_id: gid,
            code,
            name_cn,
            risk_level,
            base_currency,
            accounts,
            tasks_total,
            done_today,
            revenue_cents_7d,
            active_minutes_7d,
            last_revenue_date,
            has_rate,
            rate_age_days,
            quota_used,
            quota_limit,
            has_activity,
        });
    }

    let total_revenue_cents_7d = games.iter().map(|g| g.revenue_cents_7d).sum();
    let games_with_activity = games.iter().filter(|g| g.has_activity).count() as i64;
    let games_idle = games.len() as i64 - games_with_activity;

    Ok(GlobalOverview {
        today: today.to_string(),
        from_date,
        games,
        total_revenue_cents_7d,
        games_with_activity,
        games_idle,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::migrate;

    fn db() -> Connection {
        let c = Connection::open_in_memory().unwrap();
        migrate::run(&c).unwrap();
        c
    }

    /// 31 款游戏都必须出现在全局总览里，且字段类型可序列化
    #[test]
    fn 覆盖全部游戏且字段完整() {
        let c = db();
        let o = global_overview(&c, "2026-09-30").unwrap();
        assert_eq!(
            o.games.len(),
            28,
            "应有 28 款游戏（v4.74.0 新增 wowf/ro3/lom/bdo/la；v4.90.1 搬砖图鉴复核后新增 cs2/wf/yy16/dnd/tlbb/eve/df）"
        );
        assert_eq!(o.from_date, "2026-09-24", "7 天窗口起点应为 today-6");
        for g in &o.games {
            // 诚实空态：没有账号/收益时必须为 0，而不是造一个数
            assert!(g.accounts >= 0 && g.tasks_total >= 0);
            assert!(!g.code.is_empty() && !g.name_cn.is_empty());
        }
        // 历次新增的游戏都必须在列
        assert!(o.games.iter().any(|g| g.code == "dhxy2"));
        assert!(o.games.iter().any(|g| g.code == "tx3"));
        assert!(o.games.iter().any(|g| g.code == "aion2g"));
        assert!(o.games.iter().any(|g| g.code == "msg"));
        assert!(o.games.iter().any(|g| g.code == "mscw"));
        assert!(o.games.iter().any(|g| g.code == "wowf"));
        assert!(o.games.iter().any(|g| g.code == "ro3"));
        assert!(o.games.iter().any(|g| g.code == "lom"));
        assert!(o.games.iter().any(|g| g.code == "bdo"));
        assert!(o.games.iter().any(|g| g.code == "la"));
        // ★ v4.90.1 搬砖图鉴复核后保留的 7 款（另有 4 款因搬不了砖已被移除）
        for code in ["cs2", "wf", "yy16", "dnd", "tlbb", "eve", "df"] {
            assert!(
                o.games.iter().any(|g| g.code == code),
                "v4.90.1 新增游戏 {code} 必须出现在全局总览"
            );
        }
        // ★ v4.90.1 移除的 4 款必须真的不在了（防止清理种子被门控跳过）
        for code in ["dota2", "tf2", "rust", "td2"] {
            assert!(
                !o.games.iter().any(|g| g.code == code),
                "v4.90.1 判定搬不了砖的 {code} 必须已从库中移除"
            );
        }
    }

    /// 无数据的游戏 = 0 / null，绝不编造
    #[test]
    fn 无数据的游戏保持诚实空态() {
        let c = db();
        let o = global_overview(&c, "2026-09-30").unwrap();
        let idle: Vec<_> = o.games.iter().filter(|g| !g.has_activity).collect();
        assert!(!idle.is_empty(), "全新库里必然有游戏处于未活动状态");
        for g in idle {
            assert_eq!(g.revenue_cents_7d, 0);
            assert!(g.rate_age_days.is_none());
        }
    }

    /// 口径一致性：总收益必须等于各游戏之和（防止两个页面算成两个数）
    #[test]
    fn 合计等于各游戏之和() {
        let c = db();
        let o = global_overview(&c, "2026-09-30").unwrap();
        let sum: i64 = o.games.iter().map(|g| g.revenue_cents_7d).sum();
        assert_eq!(o.total_revenue_cents_7d, sum);
        assert_eq!(
            o.games_with_activity + o.games_idle,
            o.games.len() as i64,
            "有活动 + 无活动 必须等于游戏总数"
        );
    }
}
