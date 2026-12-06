// ★ v4.93.0（M4）：电台 ICY 元数据 IPC
//
// ⚠️ 只读「当前在播曲名」，不录制、不下载、不缓存音频。
//    连上读到第一块元数据就断开（详见 core/radio.rs 的边界说明）。
//    SSRF 守卫复用 core::web::is_public_http —— 用户给的 url 一律先验公网。

use crate::core::radio::{self, NowPlaying};
// ★ v4.95.0（B4）：Radio Browser 在线电台目录。同样只读 GET + SSRF 守卫；
//   只认 lastcheckok=1（不靠探活），全镜像失败返回 Err 让界面显示"取不到"。
use crate::core::radio_browser::{self, RadioQuery, RadioDirResult};

/// 取某个音频流「现在在播什么」。
/// 返回 Ok(None) = 这条流不带 ICY 元数据（不是错误，界面应静默不显示）。
/// ★ v4.132.0（A2）：返回结构体 `{ artist, title }`，不再是一条未拆分的字符串。
/// ★ v4.149.0（首开卡顿根因修复）：改 async + spawn_blocking。
///   旧版是同步命令，内部 reqwest::blocking 连 ICY 流最多 6s，直接冻结 UI 主线程。
///   现在联网在阻塞线程池执行，主线程立即释放。
#[tauri::command]
pub async fn get_radio_now_playing(url: String) -> Result<Option<NowPlaying>, String> {
    tauri::async_runtime::spawn_blocking(move || radio::icy_now_playing(&url))
        .await
        .map_err(|e| format!("电台元数据线程异常: {}", e))?
}

/// 拉取在线电台目录（Radio Browser，多镜像轮询 + 进程内 10 分钟缓存）。
/// `req` 全部字段可选：传 `{}` = 按投票数取前 60 个。
/// 全镜像失败 → Err(各镜像原因)，界面显示"在线目录取不到"并回落内置源库。
/// ★ v4.149.0（首开卡顿根因修复）：这是「第一次点音乐板块就卡死」的真凶。
///   音乐面板挂载即调用它；旧版同步命令内 7 镜像并发阻塞联网最坏 6s，冻结主线程，
///   且 10 分钟缓存命中后就不卡 —— 完全吻合用户「只有第一次卡」的描述。
///   改为 async + spawn_blocking 后主线程不再被占。
#[tauri::command]
pub async fn radio_directory(req: RadioQuery) -> Result<RadioDirResult, String> {
    tauri::async_runtime::spawn_blocking(move || radio_browser::fetch_directory(&req))
        .await
        .map_err(|e| format!("在线电台目录线程异常: {}", e))?
}
