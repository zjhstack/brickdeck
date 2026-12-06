// 前端日志通道（诊断）
//
// ★ 为什么需要它：release 版是 `windows_subsystem = "windows"`，**没有控制台**，
//   WebView2 里的 JS 出错、或者"前端根本没跑起来"，从外面完全看不出来 ——
//   现象只有一句"界面没反应"。把前端的关键节点写进启动日志，
//   `%LOCALAPPDATA%\BrickDeck\startup.log` 就成了唯一能同时看到前后端的窗口。
//
// 边界：**只写日志，不返回任何数据、不读数据库、不碰窗口**。
//      它是排查通道，不是业务能力（红线 R1/R2/R3 不受影响）。

/// 前端把一行文本写进启动日志（前缀 `[UI]`，便于和后台日志区分）
#[tauri::command]
pub fn ui_log(msg: String) {
    crate::core::boot::log(&format!("[UI] {}", msg));
}
