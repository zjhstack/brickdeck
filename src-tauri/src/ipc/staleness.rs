// T-TASK-08 IPC：数据过期扫描与版本绑定
// ⚠️ 扫描只做标记，绝不自动修改用户数据。

use rusqlite::Connection;
use std::sync::Mutex;
use tauri::State;

use crate::core::staleness::{self, ScanResult, VerifyRequest, VersionRequest};

type Db = Mutex<Connection>;

#[tauri::command]
pub fn scan_staleness(db: State<Db>, game_id: Option<i64>) -> Result<ScanResult, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    let r = staleness::scan(&conn, game_id).map_err(|e| e.to_string())?;
    // 存档快照
    let detail = serde_json::to_string(&r.items).ok();
    // ★ v4.49.2：这里原先写的是 `r.total` —— 而那个字段的真实含义是
    //   「**需要注意**的条数」，不是「扫到的条目总数」。
    //   列名 `total_items` 说的是后者，于是**每一行快照都存了一个名不副实的数**。
    //   同一个谎，换了一个地方（`AGENTS.md` §8.22）。
    //   ⇒ 现在写 `r.evaluated`（= attention + fresh，真正扫到的条目总数）。
    //
    //   顺带说明为什么这个 bug 一直没暴露：两个读这张表的地方
    //   （`core/skill.rs`、`ipc/ui.rs`）都只用四类计数之和，
    //   **从来没有人读过 `total_items`** —— 写错的列没人读，所以一直静默。
    let _ = conn.execute(
        "INSERT INTO staleness_scans
         (scanned_at, total_items, stale_count, expired_count, review_count, unknown_count, detail_json)
         VALUES (?1,?2,?3,?4,?5,?6,?7)",
        rusqlite::params![
            r.scanned_at,
            r.evaluated as i64,
            r.stale as i64,
            r.expired as i64,
            r.review as i64,
            r.unknown as i64,
            detail
        ],
    );
    Ok(r)
}

#[tauri::command]
pub fn verify_data(db: State<Db>, req: VerifyRequest) -> Result<i64, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    staleness::record_verification(&conn, req).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn record_game_version(db: State<Db>, req: VersionRequest) -> Result<i64, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    staleness::record_version(&conn, req).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn list_game_versions(db: State<Db>, game_id: i64) -> Result<Vec<serde_json::Value>, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    staleness::list_versions(&conn, game_id).map_err(|e| e.to_string())
}
