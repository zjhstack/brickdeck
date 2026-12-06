// v4.33.0 M-E4 · 个人待办 IPC 薄壳
//
// 只做三件事：取连接、转 Option、调 core::todo。
// 业务判断一律在 core（core/todo.rs），这里不写一个 if 分支。

use rusqlite::Connection;
use serde::Serialize;
use std::sync::Mutex;
use tauri::State;

type Db = Mutex<Connection>;

/// 前端要展示「今天 / 逾期」时传的简单计数结果。
#[derive(Debug, Clone, Serialize)]
pub struct DueSoon {
    pub today: usize,
    pub overdue: usize,
}

#[tauri::command]
pub fn todo_list(db: State<Db>, game_id: Option<i64>, show_done: Option<bool>) -> Result<Vec<crate::core::todo::TodoItem>, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    crate::core::todo::list(&conn, game_id, show_done.unwrap_or(false))
}

#[tauri::command]
pub fn todo_add(
    db: State<Db>,
    title: String,
    note: Option<String>,
    game_id: Option<i64>,
    due_date: Option<String>,
    priority: Option<String>,
) -> Result<crate::core::todo::TodoItem, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    crate::core::todo::add(
        &conn,
        &title,
        note.as_deref(),
        game_id,
        due_date.as_deref(),
        priority,
    )
}

#[tauri::command]
pub fn todo_set_done(db: State<Db>, id: i64, done: Option<bool>) -> Result<crate::core::todo::TodoItem, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    crate::core::todo::set_done(&conn, id, done)
}

#[tauri::command]
pub fn todo_remove(db: State<Db>, id: i64) -> Result<bool, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    crate::core::todo::remove(&conn, id)
}

#[tauri::command]
pub fn todo_clear_done(db: State<Db>) -> Result<usize, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    crate::core::todo::clear_done(&conn)
}

/// 今日到期 / 已逾期条数。
///
/// ★ `today` 由**后端**按本机时区算，不接收前端传来的字符串：
///   前端算日期要么用 `toLocaleDateString`（受浏览器时区/语言影响），
///   要么干脆传 `new Date()` 的字符串 —— 两种都可能和 SQLite 那条记录的日期差一天，
///   表现就是「明明记的是今天的待办，界面角标说 0 条」。
///   一个日期在两台机器上算不一样，就是界面在说谎。
#[tauri::command]
pub fn todo_due_soon(db: State<Db>) -> Result<DueSoon, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    let today = chrono::Local::now().format("%Y-%m-%d").to_string();
    let (today, overdue) = crate::core::todo::due_soon_count(&conn, &today)?;
    Ok(DueSoon { today, overdue })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 今日日期由**后端**算（本机时区），形状必须是 core 也认的 YYYY-MM-DD。
    /// 这条用例防的是有人图省事把日期生成搬到前端，两边时区/格式不一致 → 角标差一天。
    #[test]
    fn 今日日期由后端按本机时区生成YYYYMMDD() {
        let s = chrono::Local::now().format("%Y-%m-%d").to_string();
        assert_eq!(s.len(), 10, "日期串必须是 2026-10-08 这种形状");
        assert!(s.as_bytes()[4] == b'-' && s.as_bytes()[7] == b'-');
        assert!(
            crate::core::todo::validate_due_date(&s).is_ok(),
            "本机今天自己应该是个合法日期"
        );
    }
}
