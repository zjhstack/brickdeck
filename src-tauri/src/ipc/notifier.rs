// ★ v4.36.0（M-E2 系统级提醒）IPC：读写系统通知开关 + 通道自检
//
// ★ 只做三件事，且都是"开关"和"自检"，没有任何会动游戏/动数据的能力：
//   1. notifier_get   —— 读当前开关（界面初始化时用它，不自己存一份）
//   2. notifier_set   —— 写开关（落 SQLite 的 settings 表 notify_cfg）
//   3. notifier_test  —— 立刻弹一条示例系统通知，返回中文自检回执
//
// ⚠️ 为什么开关必须落在后端、前端不能再存一份 localStorage：
//    真正弹通知的是**后端进程**（Rust → PowerShell → WinRT Toast），
//    前端那份 localStorage 后端根本读不到。两边各存一份，就会出现
//    "界面显示开、其实从来没弹过"—— 本项目最忌讳的"界面在说谎"。

use std::sync::Mutex;

use rusqlite::Connection;
use tauri::State;

use crate::core::notifier::{self, NotifySettings};

#[tauri::command]
pub fn notifier_get(db: State<'_, Mutex<Connection>>) -> Result<NotifySettings, String> {
    let conn = db.lock().map_err(|_| "数据库正被占用，请稍后再试".to_string())?;
    Ok(notifier::load(&conn))
}

#[tauri::command]
pub fn notifier_set(
    db: State<'_, Mutex<Connection>>,
    enabled: bool,
    sound: bool,
) -> Result<NotifySettings, String> {
    let conn = db.lock().map_err(|_| "数据库正被占用，请稍后再试".to_string())?;
    let s = NotifySettings { enabled, sound };
    notifier::save(&conn, &s).map_err(|e| format!("保存提醒设置失败: {}", e))?;
    Ok(s)
}

/// ★ 自检不碰数据库：它只过一遍通道、不落配置。
///   少拿一次 `State<Mutex<Connection>>` 就少一次锁争用，
///   也免掉"点个自检把配置写坏了"这种说不清的锅。
#[tauri::command]
pub fn notifier_test(enabled: bool, sound: bool) -> Result<String, String> {
    // ★ 自检不看开关：用户点它就是想看"到底弹不弹"，
    //   因为开关关着就什么都不做，那才是真的骗人。当前开关状态在回执里如实说。
    Ok(notifier::ping(enabled, sound))
}
