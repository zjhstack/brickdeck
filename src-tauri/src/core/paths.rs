// 应用路径解析（唯一口径）
//
// ★ 为什么要单独开一个模块（历史分裂，必须先讲清楚）：
//   本项目历史上出现过**两个数据根**，两者长期并存、各自手写，谁都没删：
//
//     数据根 A = %LOCALAPPDATA%\com.brickdeck.app
//        来自 Tauri 的 `app.path().app_local_data_dir()`（identifier 取自
//        tauri.conf.json = com.brickdeck.app）。
//        放：brickdeck.db、video/、music/、gallery/、logs/、backups/
//        —— 也就是「业务数据 + 媒体字节 + 应用日志」。
//        现存的等价手写实现分散在：data/db.rs、core/video.rs:42、core/gallery.rs:16、
//        core/log.rs:69。
//
//     数据根 B = %LOCALAPPDATA%\BrickDeck
//        来自 core::secrets::dir() / core::boot::dirs_path()（手工拼 LOCALAPPDATA）。
//        放：secrets.json、startup.log、reports/（周报 xlsx）
//        —— 也就是「凭证与启动/导出产物」。
//
//   为什么会分裂：早期 boot.rs 为了「数据库还没起来也要能写日志」，
//   自己拼了一个 LOCALAPPDATA\BrickDeck；后来 Tauri 提供了 app_local_data_dir()
//   （= com.brickdeck.app），新代码都走后者，但老的没迁。
//   代价是：做整机迁移/目录级备份时，只复制一个根会漏掉另一半。
//
//   ★ 本模块不负责合并这两个根（那是迁移工程，会动用户已有文件，
//     必须是一次显式的、可回滚的操作），只负责把两套口径**显式暴露**出来，
//     让调用方写清楚自己要的是哪一个，不再各拼各的。
//
// ⚠️ 取不到就返回空串，绝不编造路径（"界面在说谎"是本项目一级缺陷族：
//    宁可让界面显示"路径未知"，也不能显示一个看起来对、其实不存在的位置）。

use std::path::PathBuf;

/// 数据根 A 的目录名（Tauri identifier，与 tauri.conf.json 一致）
const IDENTIFIER: &str = "com.brickdeck.app";
/// 数据根 B 的目录名（历史遗留口径，见文件头）
const LEGACY_DIR: &str = "BrickDeck";

/// 数据库文件名（与 data::db::resolve_db_path() 一致）
const DB_FILE: &str = "brickdeck.db";

/// 数据根 A：%LOCALAPPDATA%\com.brickdeck.app
///
/// 非 Windows 回落到 $HOME/.local/share/com.brickdeck.app（与 core::log 同口径），
/// 取不到返回 None。
pub fn data_root() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        std::env::var("LOCALAPPDATA")
            .ok()
            .map(|p| PathBuf::from(p).join(IDENTIFIER))
    }
    #[cfg(not(windows))]
    {
        std::env::var("HOME")
            .ok()
            .map(|h| PathBuf::from(h).join(".local/share").join(IDENTIFIER))
    }
}

/// 数据根 B：%LOCALAPPDATA%\BrickDeck
///
/// ★ 与 core::secrets::dir() / core::boot::dirs_path() 同口径。
///   只放 secrets.json、startup.log、reports/。
pub fn legacy_root() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        std::env::var("LOCALAPPDATA")
            .ok()
            .map(|p| PathBuf::from(p).join(LEGACY_DIR))
    }
    #[cfg(not(windows))]
    {
        std::env::var("HOME")
            .ok()
            .map(|h| PathBuf::from(h).join(".local/share").join(LEGACY_DIR))
    }
}

fn under(root: Option<PathBuf>, child: &str) -> PathBuf {
    match root {
        Some(r) => r.join(child),
        None => PathBuf::new(),
    }
}

/// 数据库文件绝对路径（根 A）
pub fn db() -> PathBuf {
    under(data_root(), DB_FILE)
}

/// 迁移前自动快照目录（根 A）
pub fn backups() -> PathBuf {
    under(data_root(), "backups")
}

/// 本地视频字节目录（根 A，与 core::video::VIDEO_DIR 同名）
pub fn video() -> PathBuf {
    under(data_root(), "video")
}

/// 本地音频字节目录（根 A，与 core::gallery::MUSIC_DIR 同名）
pub fn music() -> PathBuf {
    under(data_root(), "music")
}

/// 本地图片字节目录（根 A，与 core::gallery::GALLERY_DIR 同名）
pub fn gallery() -> PathBuf {
    under(data_root(), "gallery")
}

/// 结构化日志目录（根 A）
///
/// ★ 走 core::log::log_dir() 而不是自己拼：那里面还认 BRICKDECK_LOG_DIR 覆盖，
///   自己拼一份就会算出"日志在这、却去清另一个目录"。
pub fn logs() -> PathBuf {
    crate::core::log::log_dir().unwrap_or_else(|| under(data_root(), "logs"))
}

/// 启动日志文件（根 B，append 模式永不截断）
pub fn startup_log() -> PathBuf {
    under(legacy_root(), "startup.log")
}

/// 导出产物目录（根 B，周报 xlsx）
pub fn reports() -> PathBuf {
    under(legacy_root(), "reports")
}

/// 界面「设置 → 存储位置」展示用的一整套路径。
///
/// ★ 字段全部是**绝对路径字符串**；取不到就是空串，由界面如实显示"未知"，
///   绝不用 "." 或临时目录顶替。
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct AppPaths {
    /// 数据根 A（com.brickdeck.app）
    pub data_root: String,
    pub db: String,
    pub backups: String,
    pub reports: String,
    pub video: String,
    pub music: String,
    pub gallery: String,
    pub logs: String,
    pub startup_log: String,
}

pub fn app_paths() -> AppPaths {
    AppPaths {
        data_root: so(data_root()),
        db: s(db()),
        backups: s(backups()),
        reports: s(reports()),
        video: s(video()),
        music: s(music()),
        gallery: s(gallery()),
        logs: s(logs()),
        startup_log: s(startup_log()),
    }
}

/// Option 版：取不到就空串（绝不拿当前目录顶替）
fn so(p: Option<PathBuf>) -> String {
    s(p.unwrap_or_default())
}

fn s(p: PathBuf) -> String {
    if p.as_os_str().is_empty() {
        String::new()
    } else {
        p.to_string_lossy().into_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 数据库与媒体目录都在数据根A下() {
        let root = match data_root() {
            Some(r) => r,
            None => {
                // 没有 LOCALAPPDATA/HOME（极少见）：所有派生路径必须是空串，不能编造
                assert!(app_paths().data_root.is_empty());
                assert!(app_paths().db.is_empty());
                return;
            }
        };
        let p = app_paths();
        assert_eq!(p.db, root.join("brickdeck.db").to_string_lossy());
        assert_eq!(p.backups, root.join("backups").to_string_lossy());
        assert_eq!(p.video, root.join("video").to_string_lossy());
        assert_eq!(p.music, root.join("music").to_string_lossy());
        assert_eq!(p.gallery, root.join("gallery").to_string_lossy());
    }

    #[test]
    fn 启动日志与导出目录在数据根B下() {
        let legacy = match legacy_root() {
            Some(r) => r,
            None => {
                assert!(app_paths().startup_log.is_empty());
                return;
            }
        };
        let p = app_paths();
        assert_eq!(p.startup_log, legacy.join("startup.log").to_string_lossy());
        assert_eq!(p.reports, legacy.join("reports").to_string_lossy());
        // ★ 两个根必须不是同一个目录（否则说明口径被改混了）
        if let Some(a) = data_root() {
            assert_ne!(a.to_string_lossy(), legacy.to_string_lossy());
        }
    }

    #[test]
    fn 日志目录与core_log口径一致() {
        // core::log::log_dir 认 BRICKDECK_LOG_DIR；paths::logs() 必须跟着它走，
        // 否则"扫描到的日志目录"和"真正写日志的目录"会是两个地方。
        let a = crate::core::log::log_dir();
        let b = logs();
        match a {
            Some(d) => assert_eq!(d.to_string_lossy(), b.to_string_lossy()),
            None => assert!(!b.as_os_str().is_empty() || data_root().is_none()),
        }
    }
}
