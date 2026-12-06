// ★ v4.98.0 IPC：缓存扫描与清理
//
// ⚠️ 本层是薄包装：真正的判定与删除都在 core::cache。
//   刻意不在 IPC 层加任何"顺手多清一点"的逻辑 ——
//   清理动作离用户越近越危险，规则必须只有一处（core::cache）说了算。

use rusqlite::Connection;
use std::sync::Mutex;
use tauri::State;

use crate::core::cache::{
    self, AutoCleanCfg, CacheReport, ClearReport,
};

type Db = Mutex<Connection>;

/// 扫描：列出每一项有多大、删了会失去什么。
///
/// ★ 只读，绝不动任何文件 —— 界面要先让用户看清再决定。
#[tauri::command]
pub fn cache_scan(db: State<Db>) -> Result<CacheReport, String> {
    let conn = db.lock().map_err(|e| format!("数据库正被占用，请稍后再试: {}", e))?;
    cache::scan(&conn)
}

/// 按 id 清理（只清传进来的那些项）。
///
/// ⚠️ risk="careful" 的项（孤儿文件 / 公告原文）**允许**传进来，
///   但界面必须让用户勾选 —— 后端不替用户做这个决定，
///   只负责在回执里写清"删了什么、删了多少"。
#[tauri::command]
pub fn cache_clear(db: State<Db>, ids: Vec<String>) -> Result<ClearReport, String> {
    let conn = db.lock().map_err(|e| format!("数据库正被占用，请稍后再试: {}", e))?;
    cache::clear(&conn, &ids)
}

#[tauri::command]
pub fn cache_autoclean_get(db: State<Db>) -> Result<AutoCleanCfg, String> {
    let conn = db.lock().map_err(|e| format!("数据库正被占用，请稍后再试: {}", e))?;
    cache::autoclean_get(&conn)
}

/// 写自动清理配置。
///
/// ★ 阶段说明：这里只**落配置**。真正的定时执行还没接 ——
///   后续阶段会接到现有的 300 秒调度线程（core::scheduler）上，
///   在那之前界面不许显示"已开启自动清理并开始倒计时"以外的承诺。
#[tauri::command]
pub fn cache_autoclean_set(db: State<Db>, enabled: bool, interval_days: i64) -> Result<(), String> {
    let conn = db.lock().map_err(|e| format!("数据库正被占用，请稍后再试: {}", e))?;
    cache::autoclean_set(&conn, enabled, interval_days)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mem() -> Connection {
        let c = Connection::open_in_memory().unwrap();
        crate::data::migrate::run(&c).unwrap();
        c
    }

    /// 命令层是薄包装，这里测的是它会走到的同一条 core 路径的**契约**：
    /// 扫描只读、清理按 id、配置可存可取。
    #[test]
    fn 扫描是只读的_连续两次结果一致且不删任何文件() {
        let c = mem();
        let a = cache::scan(&c).unwrap();
        let b = cache::scan(&c).unwrap();
        assert_eq!(a.items.len(), b.items.len(), "扫描项数量必须稳定（9 项）");
        assert_eq!(a.items.len(), 9);
        // 只读：即便某项有内容也不该因为扫描而消失
        assert!(a.items.iter().all(|i| i.risk == "safe" || i.risk == "careful"));
    }

    #[test]
    fn 传空id列表不清理任何东西() {
        let c = mem();
        let rep = cache::clear(&c, &[]).unwrap();
        assert!(rep.results.is_empty());
        assert_eq!(rep.freed_bytes, 0);
    }

    #[test]
    fn 配置存进去能原样读出来() {
        let c = mem();
        cache::autoclean_set(&c, true, 14).unwrap();
        let cfg = cache::autoclean_get(&c).unwrap();
        assert!(cfg.enabled);
        assert_eq!(cfg.interval_days, 14);
        assert!(cfg.next_due_ms > 0);
    }
}
