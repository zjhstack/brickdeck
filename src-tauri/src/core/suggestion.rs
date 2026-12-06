// v3 E 节 智能建议引擎 —— 零 AI 本地规则实现
//
// ⚠️ 红线 R5：AI 只当插件不能当地基。本模块是纯本地规则，
//    离线、无网络、无 AI 时完全可用；AI 润色由 ai 模块负责，本模块不依赖它。
// ⚠️ 红线 R6：绝不为用户编造收益预期数字，也不使用任何承诺性话术。
// ⚠️ 本模块只做只读查询，绝不向游戏发送输入、绝不读取游戏内存。

use rusqlite::Connection;
use serde_json::{json, Value};

const CONF_HIGH: &str = "high";
const CONF_MEDIUM: &str = "medium";
const CONF_LOW: &str = "low";

/// 生成「现在最该做什么」的一条建议（本地规则，无 AI 依赖）。
///
/// 按优先级从高到低评估一组规则，命中即返回第一条可行建议。
/// 任何规则数据缺失都不会 panic（一律 ok()/unwrap_or），保证离线可用。
pub fn build_suggestion(conn: &Connection, today: &str, game_id: i64, account_id: i64) -> Value {
    let now_ms = chrono::Utc::now().timestamp_millis();

    // 1) 进行中场次 + 连续在线时长（风控提醒，仅本地统计）
    if let Some(r) = conn
        .query_row(
            "SELECT s.started_at, a.label
             FROM play_sessions s
             LEFT JOIN accounts a ON a.id = s.account_id
             WHERE s.ended_at IS NULL
             ORDER BY s.started_at DESC LIMIT 1",
            [],
            |row| {
                Ok(json!({
                    "started_at": row.get::<_, i64>(0)?,
                    "account": row.get::<_, Option<String>>(1)?,
                }))
            },
        )
        .ok()
    {
        let started = r["started_at"].as_i64().unwrap_or(0);
        let elapsed_min = ((now_ms - started) / 60000).max(0);
        if elapsed_min >= 120 {
            let who = r["account"]
                .as_str()
                .filter(|s| !s.is_empty())
                .unwrap_or("当前账号");
            return json!({
                "text": format!(
                    "{} 已连续在线约 {} 小时，建议休息一下，降低账号风控风险",
                    who,
                    elapsed_min / 60
                ),
                "confidence": CONF_HIGH,
                "basis": vec![
                    format!("进行中场次已持续 {} 分钟（起始 {}）", elapsed_min, started),
                    "连续在线过久是账号异常的常见诱因（仅本地统计，不读取游戏进程）".to_string(),
                ],
            });
        }
    }

    // 2) 即将到期的冷却（提示去刷）
    if let Some((label, reset_at)) = conn
        .query_row(
            "SELECT label, reset_at FROM character_cooldowns
             WHERE reset_at IS NOT NULL AND reset_at > ?1
               AND reset_at <= ?1 + 3600000
             ORDER BY reset_at ASC LIMIT 1",
            rusqlite::params![now_ms],
            |row| Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?)),
        )
        .ok()
    {
        let in_min = ((reset_at - now_ms) / 60000).max(1);
        return json!({
            "text": format!("「{}」将在约 {} 分钟后重置，可以准备去刷", label, in_min),
            "confidence": CONF_HIGH,
            "basis": vec![
                format!("冷却「{}」剩余约 {} 分钟", label, in_min),
                "重置后即可再次获取对应产出".to_string(),
            ],
        });
    }

    // 3) 今日任务未完成（与 overview_cmd 同口径：account_health_daily）
    let tasks_total: i64 = conn
        .query_row(
            "SELECT COALESCE(SUM(tasks_total),0) FROM account_health_daily WHERE date = ?1",
            rusqlite::params![today],
            |row| row.get(0),
        )
        .unwrap_or(0);
    let tasks_done: i64 = conn
        .query_row(
            "SELECT COALESCE(SUM(tasks_done),0) FROM account_health_daily WHERE date = ?1",
            rusqlite::params![today],
            |row| row.get(0),
        )
        .unwrap_or(0);
    let left = (tasks_total - tasks_done).max(0);
    if left > 0 {
        return json!({
            "text": format!("今日还有 {} 项任务未完成，先清掉再收摊", left),
            "confidence": CONF_MEDIUM,
            "basis": vec![
                format!("今日任务模板已完成 {} / {}", tasks_done, tasks_total),
                "遗漏每日任务会拉低当日净收益统计".to_string(),
            ],
        });
    }

    // 4) 时薪低于成本线
    let net_cents: i64 = conn
        .query_row(
            "SELECT COALESCE(SUM(revenue_cents),0) - COALESCE(SUM(cost_cents),0)
             FROM account_health_daily WHERE date = ?1",
            rusqlite::params![today],
            |row| row.get(0),
        )
        .unwrap_or(0);
    let minutes: i64 = conn
        .query_row(
            "SELECT COALESCE(SUM(active_minutes),0) FROM account_health_daily WHERE date = ?1",
            rusqlite::params![today],
            |row| row.get(0),
        )
        .unwrap_or(0);
    let cost_per_day: i64 = conn
        .query_row(
            "SELECT COALESCE(SUM(CASE period
                WHEN 'daily' THEN amount_cents
                WHEN 'weekly' THEN amount_cents / 7
                WHEN 'monthly' THEN amount_cents / 30
                WHEN 'yearly' THEN amount_cents / 365
                ELSE amount_cents END), 0)
             FROM cost_items WHERE enabled = 1",
            [],
            |row| row.get(0),
        )
        .unwrap_or(0);
    if minutes > 0 && cost_per_day > 0 {
        let hourly = net_cents * 60 / minutes;
        let cost_hourly = cost_per_day * 60 / minutes;
        if hourly < cost_hourly {
            return json!({
                "text": "当前时薪低于今日成本线，考虑切换到更高收益的角色或收摊",
                "confidence": CONF_MEDIUM,
                "basis": vec![
                    format!("今日时薪约 {} 分/时，成本线约 {} 分/时", hourly, cost_hourly),
                    "时薪长期低于成本线等于在亏本养号".to_string(),
                ],
            });
        }
    }

    // 5) 即将截止的活动/事件（7 日内）
    let events_soon: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM game_events
             WHERE (end_at IS NOT NULL AND end_at <= ?1 AND end_at >= ?2)
                OR (claim_end_at IS NOT NULL AND claim_end_at <= ?1 AND claim_end_at >= ?2)",
            rusqlite::params![now_ms + 7 * 86400_000, now_ms],
            |row| row.get(0),
        )
        .unwrap_or(0);
    if events_soon > 0 {
        return json!({
            "text": format!("有 {} 个活动/事件将在 7 天内截止，记得及时领取", events_soon),
            "confidence": CONF_MEDIUM,
            "basis": vec![format!("{} 个活动的结束/领取截止在 7 日内", events_soon)],
        });
    }

    // 6) 兜底：一切正常
    let _ = (game_id, account_id);
    json!({
        "text": "当前节奏正常，按计划推进即可；记得随时补记产出与冷却",
        "confidence": CONF_LOW,
        "basis": vec![
            "未触发任何高优先级提醒规则",
            "本地规则将持续监控在线时长、冷却、待办与收益",
        ],
    })
}
