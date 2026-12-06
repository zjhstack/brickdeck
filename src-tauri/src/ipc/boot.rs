// ★ v4.99.0（P0 首屏埋点）：前端首屏渲染上报。
//
// 前端在第一次把主界面渲染出来后，调用本命令把「从 WebView 导航开始算的渲染耗时」报上来。
// 后端只做记录，不依赖这个值做任何启动决策 —— 它纯粹是观测数据，用于性能验收。
//
// ⚠️ 零网络、零业务副作用：这条命令绝不碰游戏数据、不写业务表，只追到 boot 模块的指标里。

use tauri::State;
use std::sync::Mutex;

use rusqlite::Connection;

type Db = Mutex<Connection>;

#[tauri::command]
pub fn report_frontend_render(db: State<Db>, frontend_ms: u64) -> Result<(), String> {
    // db 参数仅为沿用本项目的统一命令签名（State<Db>）；本命令不读库。
    let _ = db;
    crate::core::boot::report_frontend_render(frontend_ms);
    Ok(())
}
