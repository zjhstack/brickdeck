// 通用任务打卡栏核心逻辑（纯函数，作用于 &Connection，不碰 Tauri）
//
// ★ 与 core::checkin_board 的分工：
//   · checkin_board：游戏板块打卡，提交必须带 game_id + 角色名/账号（搬砖场景）。
//   · task_check：任意场景的按天打卡。任务项由用户自由添加/编辑/删除/排序，
//     不绑游戏、不写角色数据，只记「某任务在某本地日期是否完成」。
//
// ★ 诚实红线：这里只是本地台账；不联网、不读内存、不向任何应用发送输入。
//   日期由前端按本地时区生成（YYYY-MM-DD），后端只做格式校验，避免 UTC 错位。

use chrono::Local;
use rusqlite::Connection;
use serde::Deserialize;
use std::collections::BTreeMap;

fn now_ms() -> i64 {
    Local::now().timestamp_millis()
}

#[derive(Debug, Clone, Deserialize)]
pub struct SaveItemReq {
    pub id: Option<i64>,
    pub title: String,
    pub note: Option<String>,
    pub sort_order: i64,
    pub archived: bool,
}

/// 只接受 YYYY-MM-DD；拒绝其它形态，防止脏键污染打卡记录。
fn valid_day(day: &str) -> Result<(), String> {
    let b = day.as_bytes();
    if b.len() != 10 || b[4] != b'-' || b[7] != b'-' {
        return Err(format!("日期格式应为 YYYY-MM-DD，收到：{}", day));
    }
    if b.iter().enumerate().any(|(i, c)| i != 4 && i != 7 && !c.is_ascii_digit()) {
        return Err(format!("日期格式应为 YYYY-MM-DD，收到：{}", day));
    }
    Ok(())
}

fn day_offset(n: i64) -> String {
    (Local::now() - chrono::Duration::days(n))
        .format("%Y-%m-%d")
        .to_string()
}

// ── 任务项增删改排序 ──

pub fn save_item(conn: &Connection, req: &SaveItemReq) -> Result<i64, String> {
    let title = req.title.trim();
    if title.is_empty() {
        return Err("任务名称不能为空".to_string());
    }
    if title.len() > 120 {
        return Err("任务名称最多 120 字".to_string());
    }
    let now = now_ms();
    let note = req.note.as_ref().map(|s| s.trim()).filter(|s| !s.is_empty());
    match req.id {
        Some(id) => {
            let exists: i64 = conn
                .query_row("SELECT COUNT(*) FROM task_check_items WHERE id=?1", [id], |r| r.get(0))
                .map_err(|e| e.to_string())?;
            if exists == 0 {
                return Err(format!("任务 id={} 不存在", id));
            }
            // ★ 排序保护：编辑只改文案/归档态，不覆盖既有 sort_order。
            conn.execute(
                "UPDATE task_check_items SET title=?1, note=?2, archived=?3, updated_at=?4 WHERE id=?5",
                rusqlite::params![title, note, req.archived as i64, now, id],
            )
            .map_err(|e| e.to_string())?;
            Ok(id)
        }
        None => {
            let next: i64 = conn
                .query_row("SELECT COALESCE(MAX(sort_order),0)+1 FROM task_check_items", [], |r| r.get(0))
                .map_err(|e| e.to_string())?;
            conn.execute(
                "INSERT INTO task_check_items (title, note, sort_order, archived, created_at, updated_at) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?5)",
                rusqlite::params![title, note, next, req.archived as i64, now],
            )
            .map_err(|e| e.to_string())?;
            Ok(conn.last_insert_rowid())
        }
    }
}

/// 真删任务项，并清掉它的打卡流水（避免留下孤儿日志）。
pub fn delete_item(conn: &Connection, id: i64) -> Result<bool, String> {
    conn.execute("DELETE FROM task_check_logs WHERE item_id=?1", [id])
        .map_err(|e| e.to_string())?;
    let n = conn
        .execute("DELETE FROM task_check_items WHERE id=?1", [id])
        .map_err(|e| e.to_string())?;
    Ok(n > 0)
}

/// 前端拖拽后的全序提交。只落 sort_order，不动文案/归档/打卡。
pub fn reorder_items(conn: &Connection, ids: &[i64]) -> Result<usize, String> {
    let now = now_ms();
    let mut n = 0usize;
    for (i, id) in ids.iter().enumerate() {
        n += conn
            .execute(
                "UPDATE task_check_items SET sort_order=?1, updated_at=?2 WHERE id=?3",
                rusqlite::params![i as i64 + 1, now, id],
            )
            .map_err(|e| e.to_string())?;
    }
    Ok(n)
}

// ── 打卡状态 ──

/// done=true → upsert 一条完成记录；done=false → 删除该日记录（取消打卡）。
pub fn set_check(conn: &Connection, item_id: i64, day: &str, done: bool) -> Result<bool, String> {
    valid_day(day)?;
    let exists: i64 = conn
        .query_row("SELECT COUNT(*) FROM task_check_items WHERE id=?1", [item_id], |r| r.get(0))
        .map_err(|e| e.to_string())?;
    if exists == 0 {
        return Err(format!("任务 id={} 不存在", item_id));
    }
    if done {
        conn.execute(
            "INSERT INTO task_check_logs (item_id, day, done, created_at) VALUES (?1, ?2, 1, ?3) \
             ON CONFLICT(item_id, day) DO UPDATE SET done=1",
            rusqlite::params![item_id, day, now_ms()],
        )
        .map_err(|e| e.to_string())?;
    } else {
        conn.execute(
            "DELETE FROM task_check_logs WHERE item_id=?1 AND day=?2",
            rusqlite::params![item_id, day],
        )
        .map_err(|e| e.to_string())?;
    }
    Ok(true)
}

/// 一次取回整个看板：任务项 + 近 N 天日期轴 + 打卡矩阵 + 统计。
/// 前端只需一次 IPC，避免逐任务逐天查询导致渲染卡顿。
pub fn board(conn: &Connection, days: i64) -> Result<serde_json::Value, String> {
    let days = days.clamp(1, 31);
    let axis: Vec<String> = (0..days).map(day_offset).collect();

    let items: Vec<serde_json::Value> = {
        let mut stmt = conn
            .prepare("SELECT id, title, note, sort_order, archived, created_at FROM task_check_items ORDER BY sort_order, id")
            .map_err(|e| e.to_string())?;
        // 显式局部变量：让 MappedRows 在 stmt 之前 drop，避免尾表达式把借用拖到块末尾。
        let mapped = stmt
            .query_map([], |r| {
                Ok(serde_json::json!({
                    "id": r.get::<_, i64>(0)?,
                    "title": r.get::<_, String>(1)?,
                    "note": r.get::<_, Option<String>>(2)?,
                    "sort_order": r.get::<_, i64>(3)?,
                    "archived": r.get::<_, i64>(4)? != 0,
                    "created_at": r.get::<_, i64>(5)?,
                }))
            })
            .map_err(|e| e.to_string())?;
        let collected = mapped.collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string())?;
        collected
    };

    // matrix[item_id][day] = true。只查时间窗，不把历史全表拉进前端。
    let mut matrix: BTreeMap<String, BTreeMap<String, bool>> = BTreeMap::new();
    {
        // axis[0] = 今天，axis[last] = 最早一天；SQL 下界要用最早那天。
        let first = &axis[axis.len() - 1];
        let mut stmt = conn
            .prepare("SELECT item_id, day FROM task_check_logs WHERE done=1 AND day>=?1")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([first], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))
            .map_err(|e| e.to_string())?;
        for row in rows {
            let (id, day) = row.map_err(|e| e.to_string())?;
            matrix.entry(id.to_string()).or_default().insert(day, true);
        }
    }

    let active: Vec<&serde_json::Value> = items.iter().filter(|i| !i["archived"].as_bool().unwrap_or(false)).collect();
    let total = active.len();
    let done_on = |d: &str| -> usize {
        active
            .iter()
            .filter(|i| {
                let key = i["id"].as_i64().unwrap_or(0).to_string();
                matrix.get(&key).and_then(|m| m.get(d)).copied().unwrap_or(false)
            })
            .count()
    };

    let today_done = done_on(&axis[0]);
    let total_checks: usize = axis.iter().map(|d| done_on(d)).sum();
    let rate7 = if total == 0 {
        0
    } else {
        (((total_checks as f64) / ((total * axis.len()) as f64)) * 100.0).round() as i64
    };

    // 连续天数：今天未全做完不算断（从昨天起算），一旦某天没全做完即停。
    let mut streak = 0i64;
    let start = if total > 0 && today_done == total { 0 } else { 1 };
    for off in start..days {
        let d = &axis[off as usize];
        if total > 0 && done_on(d) == total {
            streak += 1;
        } else {
            break;
        }
    }

    Ok(serde_json::json!({
        "items": items,
        "days": axis,
        "matrix": matrix,
        "stats": {
            "today_done": today_done,
            "today_total": total,
            "rate": rate7,
            "streak": streak,
        }
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mem() -> Connection {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch(
            "CREATE TABLE task_check_items (
               id INTEGER PRIMARY KEY AUTOINCREMENT, title TEXT NOT NULL, note TEXT,
               sort_order INTEGER NOT NULL DEFAULT 0, archived INTEGER NOT NULL DEFAULT 0,
               created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL);
             CREATE TABLE task_check_logs (
               id INTEGER PRIMARY KEY AUTOINCREMENT, item_id INTEGER NOT NULL, day TEXT NOT NULL,
               done INTEGER NOT NULL DEFAULT 1, created_at INTEGER NOT NULL, UNIQUE(item_id, day));",
        )
        .unwrap();
        c
    }

    #[test]
    fn 任务增删改排序落库正确() {
        let c = mem();
        let a = save_item(&c, &SaveItemReq { id: None, title: " 读书 ".into(), note: None, sort_order: 0, archived: false }).unwrap();
        let b = save_item(&c, &SaveItemReq { id: None, title: "健身".into(), note: Some(" 30 分钟 ".into()), sort_order: 0, archived: false }).unwrap();
        assert_eq!(a, 1);
        assert_eq!(b, 2);
        let title: String = c.query_row("SELECT title FROM task_check_items WHERE id=1", [], |r| r.get(0)).unwrap();
        assert_eq!(title, "读书");

        reorder_items(&c, &[b, a]).unwrap();
        let order: Vec<i64> = {
            let mut s = c.prepare("SELECT id FROM task_check_items ORDER BY sort_order").unwrap();
            s.query_map([], |r| r.get::<_, i64>(0)).unwrap().map(|x| x.unwrap()).collect()
        };
        assert_eq!(order, vec![b, a]);

        // 编辑不得覆盖已有排序
        save_item(&c, &SaveItemReq { id: Some(b), title: "健身(改)".into(), note: None, sort_order: 0, archived: false }).unwrap();
        let so: i64 = c.query_row("SELECT sort_order FROM task_check_items WHERE id=?1", [b], |r| r.get(0)).unwrap();
        assert_eq!(so, 1);
        assert!(delete_item(&c, a).unwrap());
        let left: i64 = c.query_row("SELECT COUNT(*) FROM task_check_items", [], |r| r.get(0)).unwrap();
        assert_eq!(left, 1);
    }

    #[test]
    fn 打卡取消与归档统计口径() {
        let c = mem();
        let id = save_item(&c, &SaveItemReq { id: None, title: "背单词".into(), note: None, sort_order: 0, archived: false }).unwrap();
        let day = day_offset(0);
        assert!(set_check(&c, id, &day, true).unwrap());
        let b = board(&c, 7).unwrap();
        assert_eq!(b["stats"]["today_done"], 1);
        assert_eq!(b["stats"]["today_total"], 1);
        // 幂等：重复打卡不产生重复行
        set_check(&c, id, &day, true).unwrap();
        let n: i64 = c.query_row("SELECT COUNT(*) FROM task_check_logs", [], |r| r.get(0)).unwrap();
        assert_eq!(n, 1);
        // 取消打卡
        set_check(&c, id, &day, false).unwrap();
        let b2 = board(&c, 7).unwrap();
        assert_eq!(b2["stats"]["today_done"], 0);
        // 归档后不进今日清单，已完成率归零
        set_check(&c, id, &day, true).unwrap();
        save_item(&c, &SaveItemReq { id: Some(id), title: "背单词".into(), note: None, sort_order: 0, archived: true }).unwrap();
        let b3 = board(&c, 7).unwrap();
        assert_eq!(b3["stats"]["today_total"], 0);
        assert_eq!(b3["stats"]["today_done"], 0);
    }

    #[test]
    fn 非法日期与不存在任务被拒绝() {
        let c = mem();
        let id = save_item(&c, &SaveItemReq { id: None, title: "任务".into(), note: None, sort_order: 0, archived: false }).unwrap();
        assert!(set_check(&c, id, "2026/11/29", true).is_err());
        assert!(set_check(&c, 999, &day_offset(0), true).is_err());
        assert!(save_item(&c, &SaveItemReq { id: None, title: "  ".into(), note: None, sort_order: 0, archived: false }).is_err());
    }
}
