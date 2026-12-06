// v3 I 节 安全自检 IPC 命令
use std::sync::Mutex;
use rusqlite::Connection;
use crate::core::selfcheck::{run_selfcheck, SelfCheckReport};
use tauri::State;

type Db = Mutex<Connection>;

#[tauri::command]
pub fn selfcheck(db: State<Db>) -> Result<SelfCheckReport, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    run_selfcheck(&conn)
}
