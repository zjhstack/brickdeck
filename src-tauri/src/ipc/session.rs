// T-A01 场次计时器 IPC
// 提供 start / stop / query 三个命令，支持手动、热键两种启停方式。
// （焦点自动启停已按红线删除：T-CORE-02 因自动化越界被删除。）

use rusqlite::{Connection, OptionalExtension};
use std::sync::Mutex;
use tauri::State;

use crate::core::health;

type Db = Mutex<Connection>;

/// 启动一场游戏时段
#[tauri::command]
pub fn start_session(
    db: State<'_, Db>,
    account_id: i64,
    character_id: Option<i64>,
    source: Option<String>,
) -> Result<serde_json::Value, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    let now = chrono::Utc::now().timestamp_millis();
    let uuid = uuid::Uuid::new_v4().to_string();
    let source = source.unwrap_or_else(|| "manual".to_string());

    conn.execute(
        "INSERT INTO play_sessions (uuid, account_id, character_id, started_at, source, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        rusqlite::params![uuid, account_id, character_id, now, source, now],
    )
    .map_err(|e| e.to_string())?;

    let id = conn.last_insert_rowid();

    Ok(serde_json::json!({
        "session_id": id,
        "uuid": uuid,
        "started_at": now,
    }))
}

/// 停止当前进行中的时段（如有多条未结束，全部停止）
#[tauri::command]
pub fn stop_session(
    db: State<'_, Db>,
    session_id: Option<i64>,
) -> Result<serde_json::Value, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    let now = chrono::Utc::now().timestamp_millis();

    // ★ v4.20.0 收益录入闭环：停止时段后，按 session 重算它归属那天的收益唯一真源
    //   （若该场次已填过收益，停止后才会真正进入 ROI/账本/净收益）。
    let ids: Vec<i64> = if let Some(id) = session_id {
        vec![id]
    } else {
        let mut stmt = conn
            .prepare("SELECT id FROM play_sessions WHERE ended_at IS NULL")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |r| r.get::<_, i64>(0))
            .map_err(|e| e.to_string())?;
        let collected: Vec<i64> = rows
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?;
        collected
    };
    let affected = if let Some(id) = session_id {
        conn.execute(
            "UPDATE play_sessions
             SET ended_at = ?1,
                 duration_min = CAST((?1 - started_at) / 60000 AS INTEGER)
             WHERE id = ?2 AND ended_at IS NULL",
            rusqlite::params![now, id],
        )
        .map_err(|e| e.to_string())?
    } else {
        // 不指定 id 时：停止所有未结束时段
        conn.execute(
            "UPDATE play_sessions
             SET ended_at = ?1,
                 duration_min = CAST((?1 - started_at) / 60000 AS INTEGER)
             WHERE ended_at IS NULL",
            [now],
        )
        .map_err(|e| e.to_string())?
    };
    for id in &ids {
        // 重算失败不应阻断"停止"本身（收益已记在 play_sessions，下次录入会再触发）
        let _ = health::reconcile_session_revenue(&conn, *id);
    }

    Ok(serde_json::json!({
        "stopped_count": affected,
        "ended_at": now,
    }))
}

/// 查询当前进行中的时段（供前端每秒刷新）
#[tauri::command]
pub fn get_current_session(db: State<'_, Db>) -> Result<Option<serde_json::Value>, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    let now = chrono::Utc::now().timestamp_millis();

    let row = conn
        .query_row(
            "SELECT s.id, s.uuid, s.account_id, s.character_id,
                    a.label AS account_label,
                    COALESCE(c.name, '') AS character_name,
                    s.started_at, s.source
             FROM play_sessions s
             JOIN accounts a ON a.id = s.account_id
             LEFT JOIN characters c ON c.id = s.character_id
             WHERE s.ended_at IS NULL
             ORDER BY s.started_at DESC
             LIMIT 1",
            [],
            |r| {
                let started_at: i64 = r.get(6)?;
                let elapsed_ms = now - started_at;
                let elapsed_min = elapsed_ms / 60000;
                let elapsed_sec = (elapsed_ms % 60000) / 1000;
                Ok(serde_json::json!({
                    "session_id": r.get::<_, i64>(0)?,
                    "uuid": r.get::<_, String>(1)?,
                    "account_id": r.get::<_, i64>(2)?,
                    "character_id": r.get::<_, Option<i64>>(3)?,
                    "account_label": r.get::<_, String>(4)?,
                    "character_name": r.get::<_, String>(5)?,
                    "started_at": started_at,
                    "source": r.get::<_, String>(7)?,
                    "elapsed_ms": elapsed_ms,
                    "elapsed_min": elapsed_min,
                    "elapsed_sec": elapsed_sec,
                }))
            },
        )
        .optional()
        .map_err(|e| e.to_string())?;

    Ok(row)
}

/// 列出最近 N 场历史（已结束）
#[tauri::command]
pub fn list_sessions(
    db: State<'_, Db>,
    limit: Option<i64>,
) -> Result<Vec<serde_json::Value>, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    let limit = limit.unwrap_or(20);

    let mut stmt = conn
        .prepare(
            "SELECT s.id, s.uuid, s.account_id, s.character_id,
                    a.label AS account_label,
                    COALESCE(c.name, '') AS character_name,
                    s.started_at, s.ended_at, s.duration_min,
                    s.revenue_cents, s.source, s.note
             FROM play_sessions s
             JOIN accounts a ON a.id = s.account_id
             LEFT JOIN characters c ON c.id = s.character_id
             WHERE s.ended_at IS NOT NULL
             ORDER BY s.ended_at DESC
             LIMIT ?1",
        )
        .map_err(|e| e.to_string())?;

    let rows = stmt
        .query_map([limit], |r| {
            Ok(serde_json::json!({
                "session_id": r.get::<_, i64>(0)?,
                "uuid": r.get::<_, String>(1)?,
                "account_id": r.get::<_, i64>(2)?,
                "character_id": r.get::<_, Option<i64>>(3)?,
                "account_label": r.get::<_, String>(4)?,
                "character_name": r.get::<_, String>(5)?,
                "started_at": r.get::<_, i64>(6)?,
                "ended_at": r.get::<_, i64>(7)?,
                "duration_min": r.get::<_, Option<i64>>(8)?,
                "revenue_cents": r.get::<_, Option<i64>>(9)?,
                "source": r.get::<_, String>(10)?,
                "note": r.get::<_, Option<String>>(11)?,
            }))
        })
        .map_err(|e| e.to_string())?;

    rows.collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())
}

/// 更新场次收益与备注（结束后补录）
#[tauri::command]
pub fn update_session(
    db: State<'_, Db>,
    session_id: i64,
    revenue_cents: Option<i64>,
    note: Option<String>,
) -> Result<(), String> {
    let conn = db.lock().map_err(|e| e.to_string())?;

    conn.execute(
        "UPDATE play_sessions SET revenue_cents = ?1, note = ?2 WHERE id = ?3",
        rusqlite::params![revenue_cents, note, session_id],
    )
    .map_err(|e| e.to_string())?;

    // ★ v4.20.0 收益录入闭环：补录场次收益后，按 session 重算它归属那天的
    //   收益唯一真源，让 ROI / 账本 / 净收益 / 趋势 四个面板立刻反映这笔钱。
    let _ = health::reconcile_session_revenue(&conn, session_id);

    Ok(())
}

/// 删除一场时段（删误记的场次用）。
///
/// ★ 删前先取它的账号 + 本地日期，删完按那天重算收益真源 —— 否则带收益的场次
///   被删后，account_health_daily 里那天的累计收益还留着旧数，ROI / 账本会一直偏高
///   （正是本项目最忌讳的"数字说不清怎么来的"）。与 stop/update 的闭环同一条链。
#[tauri::command]
pub fn delete_session(db: State<'_, Db>, id: i64) -> Result<(), String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    let target = conn
        .query_row(
            "SELECT account_id,
                    date(CASE WHEN ended_at IS NULL THEN started_at ELSE ended_at END / 1000,
                         'unixepoch','localtime')
               FROM play_sessions WHERE id=?1",
            [id],
            |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)),
        )
        .optional()
        .map_err(|e| e.to_string())?;
    let changed = conn
        .execute("DELETE FROM play_sessions WHERE id=?1", rusqlite::params![id])
        .map_err(|e| e.to_string())?;
    if changed == 0 {
        return Err(format!("场次不存在（id={id}）"));
    }
    if let Some((account_id, date)) = target {
        let _ = health::reconcile_daily_revenue(&conn, account_id, &date);
    }
    Ok(())
}
