// 加密账号凭证 IPC
//
// ⚠️ 只做「本地台账的增删查 + 显式取明文」，不做任何游戏探测、不做任何输入模拟。
//
// ★ 安全分层（与 authcode 一脉相承，但更严）：
//   1. 列表接口永远只回脱敏视图（account 掩码 + password 恒打码），
//      明文密码**绝不**随列表接口流出；
//   2. 取明文必须显式调用 credential_reveal（界面对应「显示 / 复制」点击），
//      且明文用完即弃，不长期持有、不写日志、不进备份、不进 AI；
//   3. 存储介质是数据库密文 BLOB（DPAPI 加密），没有明文 password 列，绕过 R7 红线。
//
// ★ 命令清单（必须被前端用到，否则孤儿命令红线会红）：
//   credential_list / credential_save / credential_delete / credential_reveal

use rusqlite::Connection;
use std::sync::Mutex;
use tauri::State;

type Db = Mutex<Connection>;

use crate::core::credential::{CredentialReveal, CredentialView};

#[derive(Debug, Clone, serde::Deserialize)]
pub struct SaveCredentialReq {
    pub game_code: String,
    pub label: String,
    pub account: String,
    pub password: String,
}

/// 列出凭证（脱敏视图）。game_code 为空则列全部。
#[tauri::command]
pub fn credential_list(db: State<Db>, game_code: String) -> Result<Vec<CredentialView>, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    crate::core::credential::list(&conn, &game_code)
}

/// 新增或更新一条凭证（按 game_code + label 唯一 upsert）。返回更新后的全量列表。
#[tauri::command]
pub fn credential_save(db: State<Db>, req: SaveCredentialReq) -> Result<Vec<CredentialView>, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    crate::core::credential::upsert(&conn, &req.game_code, &req.label, &req.account, &req.password)?;
    crate::core::credential::list(&conn, &req.game_code).or_else(|_| crate::core::credential::list(&conn, ""))
}

/// 删除一条凭证。返回更新后的全量列表。
#[tauri::command]
pub fn credential_delete(db: State<Db>, id: i64) -> Result<Vec<CredentialView>, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    crate::core::credential::delete(&conn, id)?;
    crate::core::credential::list(&conn, "")
}

/// 显式取回明文（account + password）。仅用于界面上的「显示 / 复制」点击。
#[tauri::command]
pub fn credential_reveal(db: State<Db>, id: i64) -> Result<CredentialReveal, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    crate::core::credential::reveal(&conn, id)
}
