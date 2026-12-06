// 物价台账 IPC
//
// ⚠️ 只做手工记录的增删改查。不自动抓价。

use crate::core::price;
use std::sync::Mutex;
use tauri::State;

type Db = Mutex<rusqlite::Connection>;

#[tauri::command]
pub fn list_price_items(db: State<Db>, game_id: i64) -> Result<Vec<serde_json::Value>, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    price::list_price_items(&conn, game_id)
}

/// ★ v4.26.0 A2：物价录入的候选道具清单（来自 A1 编号表，杜绝自由文本碎片化）。
///
/// 返回项带 `priceable` 这个**事实断言**：false 的项界面要明说"登记为不可折钱"，
/// 不能让用户以为录了价就一定会出现在收益里。
#[tauri::command]
pub fn list_price_catalog(
    db: State<Db>,
    game_id: i64,
) -> Result<Vec<price::PriceCatalogItem>, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    price::price_catalog(&conn, game_id)
}

#[tauri::command]
pub fn list_prices(
    db: State<Db>,
    game_id: i64,
    item_code: String,
) -> Result<Vec<price::PriceRow>, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    price::list_prices(&conn, game_id, &item_code)
}

#[tauri::command]
pub fn add_price(db: State<Db>, req: price::AddPrice) -> Result<i64, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    price::add_price(&conn, &req)
}

#[tauri::command]
pub fn delete_price(db: State<Db>, id: i64) -> Result<(), String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    price::delete_price(&conn, id)
}

/// 更新一条物价记录（价格 / 备注 / 观察时间）。本体在 core::price::update_price。
#[tauri::command]
pub fn update_price(db: State<Db>, id: i64, req: price::UpdatePrice) -> Result<(), String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    price::update_price(&conn, id, &req)
}
