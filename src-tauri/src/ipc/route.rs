// v3 Phase1 残余：路线计算器 IPC 命令
use std::sync::Mutex;
use rusqlite::Connection;
use crate::core::route::{
    RouteEdgeInput, RouteGraph, RouteImportResult, RouteNodeInput, RouteResult, RouteSheet,
    RouteStats,
};
use tauri::State;

type Db = Mutex<Connection>;

/// ★ v4.85.0 P1-4：按**节点名**整批导入地点表 + 边表（端点写名字，后端解析成 id）。
/// 每行可带 `game_code`（P1-4 两张表的第一列），留空即归到当前游戏。
#[tauri::command]
pub fn route_import(
    db: State<Db>,
    game_id: i64,
    nodes: Vec<RouteNodeInput>,
    edges: Vec<RouteEdgeInput>,
) -> Result<RouteImportResult, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    crate::core::route::import_sheet(&conn, game_id, &nodes, &edges)
}

/// ★ v4.85.0：导出当前游戏的整张表（地点表 + 边表）。导入通道的另一半——拿得回来才敢录。
#[tauri::command]
pub fn route_export(db: State<Db>, game_id: i64) -> Result<RouteSheet, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    crate::core::route::export_sheet(&conn, game_id)
}

/// ★ v4.85.0：图自检（孤立地点 / 连通分量）。录完图断在哪，直接摆出来。
#[tauri::command]
pub fn route_stats(db: State<Db>, game_id: i64) -> Result<RouteStats, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    crate::core::route::route_stats(&conn, game_id)
}

/// ★ v4.85.0：显式载入**示例环线**（仅演示最短路径算法，非真实地图数据，可一键清除）。
#[tauri::command]
pub fn route_load_demo(db: State<Db>, game_id: i64) -> Result<RouteImportResult, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    crate::core::route::load_demo(&conn, game_id)
}

/// ★ v4.85.0：清除本程序生成的示例地点（uuid 带示例前缀的行，用户录入的节点不受影响）。
#[tauri::command]
pub fn route_clear_demo(db: State<Db>, game_id: i64) -> Result<usize, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    crate::core::route::clear_demo(&conn, game_id)
}

#[tauri::command]
pub fn route_graph(db: State<Db>, game_id: i64) -> Result<RouteGraph, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    crate::core::route::route_graph(&conn, game_id)
}

#[tauri::command]
pub fn add_route_node(db: State<Db>, game_id: i64, name: String, note: Option<String>) -> Result<i64, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    crate::core::route::add_route_node(&conn, game_id, &name, note.as_deref())
}

#[tauri::command]
pub fn add_route_edge(
    db: State<Db>,
    game_id: i64,
    from_id: i64,
    to_id: i64,
    cost: f64,
    note: Option<String>,
) -> Result<(), String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    crate::core::route::add_route_edge(&conn, game_id, from_id, to_id, cost, note.as_deref())
}

#[tauri::command]
pub fn del_route_node(db: State<Db>, id: i64) -> Result<(), String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    crate::core::route::del_route_node(&conn, id)
}
#[tauri::command]
pub fn del_route_edge(db: State<Db>, id: i64) -> Result<(), String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    crate::core::route::del_route_edge(&conn, id)
}

/// 重命名地点 / 改备注。本体在 core::route::update_route_node。
#[tauri::command]
pub fn update_route_node(db: State<Db>, id: i64, name: String, note: Option<String>) -> Result<(), String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    crate::core::route::update_route_node(&conn, id, &name, note.as_deref())
}

/// 改一条连接的代价 / 备注。本体在 core::route::update_route_edge。
#[tauri::command]
pub fn update_route_edge(db: State<Db>, id: i64, cost: f64, note: Option<String>) -> Result<(), String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    crate::core::route::update_route_edge(&conn, id, cost, note.as_deref())
}

#[tauri::command]
pub fn shortest_route(db: State<Db>, game_id: i64, from_id: i64, to_id: i64) -> Result<RouteResult, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    crate::core::route::shortest_route(&conn, game_id, from_id, to_id)
}
