// 攻略库 IPC
//
// ⚠️ 只做文字资料的增删改查。没有任何一条命令能操作游戏。

use crate::core::guide;
use std::sync::Mutex;
use tauri::State;

type Db = Mutex<rusqlite::Connection>;

#[derive(Debug, Clone, serde::Serialize)]
pub struct CategoryView {
    pub code: String,
    pub label: String,
}

/// 分类与来源的可选值（前端不用写死，避免前后端不一致）
#[tauri::command]
pub fn guide_categories() -> Result<(Vec<CategoryView>, Vec<CategoryView>), String> {
    let cats = guide::CATEGORIES
        .iter()
        .map(|(c, l)| CategoryView { code: c.to_string(), label: l.to_string() })
        .collect();
    let srcs = guide::SOURCE_TYPES
        .iter()
        .map(|(c, l)| CategoryView { code: c.to_string(), label: l.to_string() })
        .collect();
    Ok((cats, srcs))
}

#[tauri::command]
pub fn list_guides(
    db: State<Db>,
    game_id: i64,
    category: Option<String>,
    source_type: Option<String>,
    confidence: Option<String>,
    keyword: Option<String>,
) -> Result<Vec<guide::GuideRow>, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    guide::list_guides(
        &conn,
        game_id,
        category.as_deref(),
        source_type.as_deref(),
        confidence.as_deref(),
        keyword.as_deref(),
    )
}

#[tauri::command]
pub fn save_guide(db: State<Db>, req: guide::SaveGuide) -> Result<i64, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    guide::save_guide(&conn, &req)
}

#[tauri::command]
pub fn delete_guide(db: State<Db>, id: i64) -> Result<(), String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    guide::delete_guide(&conn, id)
}

#[tauri::command]
pub fn guide_stats(db: State<Db>, game_id: i64) -> Result<guide::GuideStats, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    guide::stats(&conn, game_id)
}

// ───────────────────────── 游戏更新记录 ─────────────────────────

#[tauri::command]
pub fn list_game_updates(
    db: State<Db>,
    game_id: i64,
    keyword: Option<String>,
) -> Result<Vec<guide::UpdateRow>, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    guide::list_updates(&conn, game_id, keyword.as_deref())
}

#[tauri::command]
pub fn save_game_update(db: State<Db>, req: guide::SaveUpdate) -> Result<i64, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    guide::save_update(&conn, &req)
}

#[tauri::command]
pub fn delete_game_update(db: State<Db>, id: i64) -> Result<(), String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    guide::delete_update(&conn, id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 前端拿到的分类与后端白名单完全一致() {
        // ★ 防止前后端各写一套枚举，导致"界面上能选、后端拒绝"
        let (cats, srcs) = guide_categories().unwrap();
        assert_eq!(cats.len(), guide::CATEGORIES.len());
        assert_eq!(srcs.len(), guide::SOURCE_TYPES.len());
        for c in &cats {
            assert!(guide::is_valid_category(&c.code), "{} 不在白名单", c.code);
            assert!(!c.label.is_empty());
        }
        for s in &srcs {
            assert!(guide::is_valid_source(&s.code), "{} 不在白名单", s.code);
            assert!(!s.label.is_empty());
        }
    }

    #[test]
    fn 分类顺序稳定且装备地点排第一() {
        // 界面默认展示的第一个分类就是"装备搬取地点"（用户最关心的）
        let (cats, _) = guide_categories().unwrap();
        assert_eq!(cats.first().unwrap().code, "equip_spot");
    }
}
