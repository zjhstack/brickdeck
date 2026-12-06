// T-UI-13 IPC：上手进度（★ v4.42.0）
//
// 只读查询，不写任何东西。

use rusqlite::Connection;
use std::sync::Mutex;
use tauri::State;

use crate::core::onboarding::{self, OnboardingStatus};

type Db = Mutex<Connection>;

#[tauri::command]
pub fn onboarding_status(db: State<Db>) -> Result<OnboardingStatus, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    Ok(onboarding::onboarding_status(&conn))
}
