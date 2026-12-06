// ★ v4.144.0：榜单联网预热后台化
//
// ══════════════════════════════════════════════════════════════
// 为什么需要它（用户实测反馈）
// ──────────────────────────────────────────────────────────────
//  v4.143.0 把 Apple RSS + Magnatune 的联网 ensure_fresh 直接塞进了
//  `list_music_charts` 这个同步 IPC，且全程持有主 DB 的 Mutex<Connection>。
//  实测后果（2026-11-15）：
//   ① **首开音乐板块卡住数分钟**：Apple songs(12s) + 2.5s 节流 +
//      music-videos(12s + 失败退避 5s + 重试 12s)，再叠加 Magnatune 四类
//      清单各 15s 超时 + 1.5s 节流 + 失败 3s 退避重试 —— 串行最坏 ~3 分钟，
//      前端 await 一直挂着，界面像死机。
//   ② **切歌卡死**：切歌路径 playTrack → get_music_track_path /
//      record_music_play 都要拿同一把 DB 锁；上面那几分钟里锁被联网占着，
//      这些 IPC 全部排队饿死 → 播完一首切下一首时界面卡住。
//
// 修法（本模块）：
//   - 联网只在**后台线程 + 独立 DB 连接**上做（WAL 模式支持并发读写），
//     绝不占用主 Mutex<Connection>；主命令退化成纯读本地快照 → 秒开。
//   - 全局 AtomicBool 去重：同时只跑一次预热，重复 kickoff 直接返回。
//   - RAII guard 保证 panic 也能复位标志，不会永久卡住后续刷新。
//   - 拉完 emit `charts-updated`，前端监听后重新 loadCharts 显示新数据。
//   - 三态纪律不变：拉取失败只是不发成功事件，旧快照原样保留，绝不删数据造空榜。
// ══════════════════════════════════════════════════════════════

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use rusqlite::Connection;
use tauri::{AppHandle, Emitter, Manager};

use super::{external_charts, magnatune};

/// 前端监听此事件，收到后重新拉榜单快照。
pub const CHARTS_UPDATED_EVENT: &str = "charts-updated";

/// 全局去重标志：true = 已有一个后台刷新在跑。
static REFRESHING: AtomicBool = AtomicBool::new(false);

/// 保证极端情况下（线程 panic）也能把 REFRESHING 复位，避免永久卡死。
struct RefreshGuard;
impl Drop for RefreshGuard {
    fn drop(&mut self) {
        REFRESHING.store(false, Ordering::SeqCst);
    }
}

/// 事件载荷：只发 "ok / changed" 两个布尔，前端不解析细节，收到即重拉。
/// 用扁平字段而非 struct，避免前端再维护一套类型契约。
#[derive(Clone, serde::Serialize)]
pub struct ChartsUpdated {
    pub ok: bool,
    /// ★ v4.161.0：本次刷新**真的写入**了新的快照数据。
    ///   只有 changed=true 时才 emit —— 否则会形成
    ///   「emit → 前端 loadCharts → list_music_charts → kickoff → emit → …」
    ///   的无界回环（每次都新建线程 + SQLite 连接）。
    pub changed: bool,
}

/// 快照"版本号"：外部榜最新批次时间 + Magnatune 最新批次时间。
///
/// 用来判断"这次刷新到底有没有写进新数据"：
/// 6 小时新鲜期内的空跑（什么都没拉）前后版本号完全相同 → 不 emit → 回环断开。
fn snapshot_version(conn: &Connection) -> (i64, i64) {
    let a: i64 = conn
        .query_row(
            "SELECT COALESCE(MAX(fetched_at), 0) FROM chart_snapshots",
            [],
            |r| r.get(0),
        )
        .unwrap_or(0);
    let b: i64 = conn
        .query_row(
            "SELECT COALESCE(MAX(batch_at), 0) FROM magnatune_snapshots",
            [],
            |r| r.get(0),
        )
        .unwrap_or(0);
    (a, b)
}

/// 定位真库路径。与 boot.rs::try_open_file_db 用同一个 app_local_data_dir，
/// 保证独立连接指向的正是主连接那一份库（降级到内存库时这里会打开一个空文件库，
/// 拉取失败也被 emit 的 ok=false 吞掉，不影响任何主流程）。
fn db_path(app: &AppHandle) -> Option<PathBuf> {
    app.path()
        .app_local_data_dir()
        .ok()
        .map(|d| d.join("brickdeck.db"))
}

/// 触发一次后台榜单联网刷新。非阻塞：立刻返回，实际工作在后台线程。
/// - force=false：正常预热（各类 6 小时新鲜期内跳过）；
/// - force=true：手动刷新（跳过新鲜期，立刻重拉）。
/// 已有刷新在跑时直接返回，不排队、不阻塞调用方。
pub fn kickoff(app: &AppHandle, force: bool) {
    if REFRESHING
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        return; // 已有刷新在跑，去重跳过
    }
    let app = app.clone();
    let spawned = std::thread::Builder::new()
        .name("chart-prefetch".into())
        .spawn(move || {
            let _guard = RefreshGuard; // panic / 正常返回都会复位 REFRESHING
            let result = run(&app, force);
            // ★ v4.161.0：**只在真的写入了新快照时才通知前端**。
            //   旧版无条件 emit → 前端 loadCharts → list_music_charts → kickoff
            //   → 又一轮空跑 → 又 emit，形成无界回环：每次新建后台线程 + SQLite 连接，
            //   榜单区持续闪烁、CPU 持续占用。
            //   新鲜期内的空跑（什么都没拉到）→ changed=false → 不 emit → 回环断开。
            //   手动强制刷新（force=true）始终通知：用户点了刷新就该看到最终状态
            //   （含全源失败的错误态），它由按钮触发，不会形成回环。
            if result.changed || force {
                let _ = app.emit(CHARTS_UPDATED_EVENT, result);
            }
        });
    if spawned.is_err() {
        // 线程都起不来 → 复位标志，别把后续刷新永久锁死。
        REFRESHING.store(false, Ordering::SeqCst);
    }
}

fn run(app: &AppHandle, force: bool) -> ChartsUpdated {
    let path = match db_path(app) {
        Some(p) => p,
        None => return ChartsUpdated { ok: false, changed: false },
    };
    // 独立连接：设 busy_timeout，让 WAL 下的短写与主连接的其它 IPC 和平共存。
    let conn = match Connection::open(&path) {
        Ok(c) => c,
        Err(_) => return ChartsUpdated { ok: false, changed: false },
    };
    if conn.busy_timeout(Duration::from_secs(5)).is_err() {
        return ChartsUpdated { ok: false, changed: false };
    }

    // ★ v4.161.0：刷新前后比对快照版本号，判断"是否真的写进了新数据"。
    let before = snapshot_version(&conn);

    let a = if force {
        external_charts::refresh_now(&conn)
    } else {
        external_charts::ensure_fresh(&conn)
    };
    let m = if force {
        magnatune::refresh_now(&conn)
    } else {
        magnatune::ensure_fresh(&conn, false)
    };

    let after = snapshot_version(&conn);

    // 两边各管各的，只要有一边成功就算这次刷新有效；全失败也只是不发成功态，
    // 旧快照原样保留（三态纪律）。
    ChartsUpdated {
        ok: a.is_ok() || m.is_ok(),
        changed: after != before,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 事件名稳定_前端契约依赖它() {
        assert_eq!(CHARTS_UPDATED_EVENT, "charts-updated");
    }

    #[test]
    fn 载荷可序列化() {
        let j = serde_json::to_string(&ChartsUpdated { ok: true, changed: true }).unwrap();
        assert!(j.contains("\"ok\""));
        assert!(j.contains("\"changed\""));
    }

    /// ★ v4.161.0：回环断开的根据是「刷新前后快照版本号是否变化」。
    /// 空库 → 版本号恒为 (0,0)，任何刷新都不会让它变化 → changed=false → 不 emit。
    #[test]
    fn 空库的快照版本号恒为零() {
        let c = Connection::open_in_memory().unwrap();
        assert_eq!(snapshot_version(&c), (0, 0));
    }

    /// ★ v4.161.0：写入新快照后版本号必须变化 —— 否则 changed 永远为 false，
    /// 前端就再也收不到「数据到位」的通知了（那是另一种形式的界面在说谎）。
    #[test]
    fn 写入快照后版本号变化() {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch(
            "CREATE TABLE chart_snapshots (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                source TEXT NOT NULL, storefront TEXT NOT NULL, kind TEXT NOT NULL,
                fetched_at INTEGER NOT NULL, rank INTEGER NOT NULL, entry_id TEXT NOT NULL,
                title TEXT NOT NULL, artist TEXT NOT NULL DEFAULT '',
                detail_url TEXT NOT NULL DEFAULT '', image_url TEXT NOT NULL DEFAULT '',
                release_date TEXT NOT NULL DEFAULT '');
             CREATE TABLE magnatune_snapshots (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                batch_at INTEGER NOT NULL, list_code TEXT NOT NULL, rank INTEGER NOT NULL,
                track_key TEXT NOT NULL, title TEXT NOT NULL);",
        )
        .unwrap();
        let before = snapshot_version(&c);
        c.execute(
            "INSERT INTO chart_snapshots
             (source,storefront,kind,fetched_at,rank,entry_id,title) VALUES ('apple_rss','cn','songs',1000,1,'e1','曲')",
            [],
        )
        .unwrap();
        let after = snapshot_version(&c);
        assert_ne!(before, after, "写入新快照后版本号必须变化");
        assert_eq!(after.0, 1000);
    }
}
