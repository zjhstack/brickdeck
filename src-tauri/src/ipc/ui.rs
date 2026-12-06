// T-UI-12 IPC：快捷键与只读浮窗
//
// ⚠️ 热键只监听不回放；浮窗强制 click-through。

use rusqlite::Connection;
use std::sync::Mutex;
use tauri::State;

use crate::core::hotkey::{self, UpdateHotkey};
use crate::core::overlay::{self, UpdateOverlay};

type Db = Mutex<Connection>;

#[tauri::command]
pub fn list_hotkeys(db: State<Db>) -> Result<Vec<hotkey::Hotkey>, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    hotkey::list_hotkeys(&conn).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn update_hotkey(db: State<Db>, req: UpdateHotkey) -> Result<(), String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    hotkey::update_hotkey(&conn, req).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn validate_hotkey(combo: String) -> bool {
    hotkey::is_valid_combo(&combo)
}

#[tauri::command]
pub fn emergency_stop_cmd(db: State<Db>) -> Result<serde_json::Value, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    hotkey::emergency_stop(&conn).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn recent_hotkey_log(
    db: State<Db>,
    limit: Option<i64>,
) -> Result<Vec<serde_json::Value>, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    hotkey::recent_triggers(&conn, limit.unwrap_or(20)).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn get_overlay_config(db: State<Db>) -> Result<overlay::OverlayConfig, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    overlay::get_config(&conn).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn update_overlay_config(db: State<Db>, req: UpdateOverlay) -> Result<(), String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    // ★ 更新后强制复位穿透开关
    overlay::update_config(&conn, req).map_err(|e| e.to_string())?;
    overlay::enforce_click_through(&conn).map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
pub fn get_hud_data(db: State<Db>, today: String) -> Result<serde_json::Value, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    overlay::hud_data(&conn, &today).map_err(|e| e.to_string())
}

/// 今日总览：一屏看清"今天赚了多少、还差多少、有什么要注意的"
///
/// ★ 为什么单独做一个聚合命令，而不是让前端拼多个 IPC：
///   口径必须唯一。前端拼的话，同一份数据在不同地方可能算成两个数，
///   用户一旦发现对不上，就会不信任整个系统。
#[tauri::command]
pub fn overview_cmd(db: State<Db>, today: String) -> Result<serde_json::Value, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    Ok(overview_json(&conn, &today))
}

/// 全局总览：跨游戏横向汇总（v4.29.0）
///
/// ★ 为什么单独做一个命令：全站是「单游戏视角」，本命令提供唯一的
///   跨游戏对照口径（账号数 / 今日完成 / 近 7 天收益 / 汇率状态 / 额度）。
///   只读聚合，零输入；无数据的游戏返回 0 / null，绝不编造。
#[tauri::command]
pub fn global_overview_cmd(db: State<Db>, today: String) -> Result<serde_json::Value, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    let o = crate::core::global_overview::global_overview(&conn, &today)?;
    serde_json::to_value(o).map_err(|e| e.to_string())
}

/// 「今日总览」的聚合结果 → JSON。**纯函数，不碰 Tauri 状态**，所以可被单测钉死契约。
///
/// ★ 为什么必须抽出来（v4.3.1 的真实事故）：
///   前端 `SystemReminderPanel` 把这个命令的 `events_soon` 声明成了**数组**
///   并对它调 `.map()`，而这里返回的一直是**计数**（i64）。
///   结果是进这个页签必崩（`events.map is not a function`）→ 整个界面空白且不可交互。
///   类型契约不能只靠"两边各自写的 interface"，必须有一条测试能钉住它。
pub fn overview_json(conn: &rusqlite::Connection, today: &str) -> serde_json::Value {
    use crate::core::skill;

    let q1 = |sql: &str| -> i64 {
        conn.query_row(sql, [today], |r| r.get::<_, i64>(0))
            .unwrap_or(0)
    };

    let income =
        q1("SELECT COALESCE(SUM(revenue_cents),0) FROM account_health_daily WHERE date=?1");
    let minutes =
        q1("SELECT COALESCE(SUM(active_minutes),0) FROM account_health_daily WHERE date=?1");
    let done = q1("SELECT COALESCE(SUM(tasks_done),0) FROM account_health_daily WHERE date=?1");
    let total = q1("SELECT COALESCE(SUM(tasks_total),0) FROM account_health_daily WHERE date=?1");

    // 今日成本：复用技能引擎同一套口径，避免两个页面算成两个数
    let cost: i64 = conn
        .prepare("SELECT amount_cents, period FROM cost_items WHERE enabled=1")
        .and_then(|mut s| {
            s.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))
                .map(|rows| {
                    rows.flatten()
                        .map(|(c, p)| match p.as_str() {
                            "daily" => c,
                            "weekly" => c / 7,
                            "monthly" => c / 30,
                            "yearly" => c / 365,
                            _ => c,
                        })
                        .sum::<i64>()
                })
        })
        .unwrap_or(0);

    let net = (income - cost).max(0);
    // ★ 时薪：没记时长就算不出，返回 null 而不是 0。
    //   返回 0 会被误读成"今天白干"，那是假数据。
    let hourly = if minutes > 0 {
        Some(net * 60 / minutes)
    } else {
        None
    };

    let accounts_total: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM accounts WHERE status='active'",
            [],
            |r| r.get(0),
        )
        .unwrap_or(0);
    let accounts_active: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM account_health_daily WHERE date=?1 AND active_minutes>0",
            [&today],
            |r| r.get(0),
        )
        .unwrap_or(0);
    let characters_total: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM characters WHERE status='active'",
            [],
            |r| r.get(0),
        )
        .unwrap_or(0);

    // 进行中的时段
    let running = conn
        .query_row(
            "SELECT a.label, s.started_at FROM play_sessions s
             JOIN accounts a ON a.id=s.account_id
             WHERE s.ended_at IS NULL ORDER BY s.started_at DESC LIMIT 1",
            [],
            |r| {
                Ok(serde_json::json!({
                    "account": r.get::<_, String>(0)?,
                    "started_at": r.get::<_, i64>(1)?,
                    "elapsed_min": (chrono::Utc::now().timestamp_millis() - r.get::<_, i64>(1)?) / 60000,
                }))
            },
        )
        .ok();

    // 技能命中（提醒数）
    let skills: Vec<skill::SkillDef> = skill::builtin_skills();
    let alerts: Vec<skill::SkillHit> = skill::run_all(conn, &skills, today);

    // 待核实
    let stale: i64 = conn
        .query_row(
            "SELECT COALESCE(MAX(stale_count+expired_count+review_count+unknown_count),0)
               FROM staleness_scans",
            [],
            |r| r.get(0),
        )
        .unwrap_or(0);

    // 7 天内结束或截止领取的事件
    let soon_ms = chrono::Utc::now().timestamp_millis() + 7 * 86400_000;
    let events_soon: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM game_events
              WHERE (end_at IS NOT NULL AND end_at<=?1 AND end_at>=?2)
                 OR (claim_end_at IS NOT NULL AND claim_end_at<=?1 AND claim_end_at>=?2)",
            rusqlite::params![soon_ms, chrono::Utc::now().timestamp_millis()],
            |r| r.get(0),
        )
        .unwrap_or(0);

    let pending_outliers: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM outliers WHERE status='pending'",
            [],
            |r| r.get(0),
        )
        .unwrap_or(0);

    serde_json::json!({
        "today": today,
        "income_cents": income,
        "cost_cents": cost,
        "net_cents": net,
        "hourly_cents": hourly,
        "minutes": minutes,
        "tasks_done": done,
        "tasks_total": total,
        "accounts_total": accounts_total,
        "accounts_active": accounts_active,
        "characters_total": characters_total,
        "running": running,
        "alerts": alerts,
        "stale_count": stale,
        "events_soon": events_soon,
        "pending_outliers": pending_outliers,
    })
}

// ────────────────────────── 单元测试 ──────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    /// 守卫：`overview_cmd` 的**每个字段类型**都必须被钉死。
    ///
    /// ★ 为什么需要（v4.3.1 真实事故，用户报「点系统提醒后整个界面卡死/空白」）：
    ///   前端 SystemReminderPanel 把 `events_soon` 当成了**数组**并对它 `.map()`，
    ///   而这里一直返回**计数**。类型对不上，进那个页签必抛
    ///   `events.map is not a function` —— 而项目当时没有 ErrorBoundary，
    ///   于是整棵 React 树被卸载：内容全没了、按钮全点不动，
    ///   又因为「上次页签」存在 localStorage 里，重启还回到同一个页签继续崩。
    ///
    ///   前后端各写一个 interface 是**两份真源**，靠人眼对齐迟早会漂。
    ///   所以在这里把"后端到底给的是标量还是列表"写死成断言：
    ///   谁要把计数改成列表，必须先看到这条测试变红，再去改前端。
    #[test]
    fn 总览的每个字段都是标量或明确的容器_events_soon必须是数字() {
        let conn = Connection::open_in_memory().unwrap();
        crate::data::migrate::run(&conn).unwrap();

        let v = overview_json(&conn, "2026-09-24");

        // 计数类字段：必须是数字，**不是**数组 —— 前端只能拿它算数、不能迭代
        for k in [
            "events_soon",
            "stale_count",
            "pending_outliers",
            "tasks_done",
            "tasks_total",
            "accounts_total",
            "accounts_active",
            "characters_total",
            "income_cents",
            "cost_cents",
            "net_cents",
            "minutes",
        ] {
            let f = v.get(k).unwrap_or_else(|| panic!("总览少了字段 {}", k));
            assert!(
                f.is_i64() || f.is_u64(),
                "字段 {} 必须是数字（后端给的是计数），实际是 {}。\n\
                 → 前端若有地方对它 .map()/Array.isArray()，那一页必崩：\
                 进页签即 TypeError，整棵 React 树被卸载（内容空白、全部按钮失效）。",
                k,
                f
            );
        }

        // 可空标量：时薪没记时长时必须是 null，不能是 0（0 会被读成"今天白干"）
        assert!(
            v["hourly_cents"].is_null() || v["hourly_cents"].is_i64(),
            "hourly_cents 只能是 null 或数字"
        );

        // 明确的容器：数组，且元素形状固定
        assert!(v["alerts"].is_array(), "alerts 必须是数组");
        assert!(
            v["running"].is_null() || v["running"].is_object(),
            "running 只能是 null 或对象（没有进行中的时段就是 null）"
        );

        // today 是回显字符串
        assert_eq!(v["today"], serde_json::json!("2026-09-24"));
    }

    /// 反向守卫：`events_soon` 是"7 天内到期事件数"，必须随数据变化 ——
    /// 写死成 0 会让「系统提醒」永远说"没有提醒"，那是另一种说谎。
    #[test]
    fn 总览的events_soon随事件数据变化() {
        let conn = Connection::open_in_memory().unwrap();
        crate::data::migrate::run(&conn).unwrap();

        let now = chrono::Utc::now().timestamp_millis();
        let v0 = overview_json(&conn, "2026-09-24");
        let before = v0["events_soon"].as_i64().unwrap();

        // 塞一个 3 天后结束的事件
        conn.execute(
            "INSERT INTO game_events (uuid, game_id, event_type, name, start_at, end_at, confidence, created_at)
             VALUES ('ev-guard-1', 1, 'activity', '守卫用事件', ?1, ?2, 'confirmed', ?1)",
            rusqlite::params![now, now + 3 * 86400_000],
        )
        .unwrap();

        let v1 = overview_json(&conn, "2026-09-24");
        let after = v1["events_soon"].as_i64().unwrap();
        assert_eq!(after, before + 1, "7 天内到期的事件应被计入 events_soon");
    }
}
