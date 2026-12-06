// 启动日志与降级处理
//
// ★ 存在的理由：上一版"窗口弹出就消失，什么反应都没有"——
//   因为 setup 里数据库失败就返回 Err，Tauri 直接退出，
//   而 Windows 上双击运行时控制台一闪而过，错误信息根本看不见。
//
// 本模块做两件事：
//   1. 启动全过程写日志文件，任何一步失败都留下证据
//   2. 数据库不可用时【降级到内存库】，让界面照常起来并显示错误条，
//      而不是直接闪退——用户至少能看到发生了什么

use std::fs::OpenOptions;
use std::io::Write;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

use rusqlite::Connection;
use tauri::Manager;

/// 全局启动日志（内存副本，界面可读）
static BOOT_LOG: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// 数据库是否降级为内存库（界面据此显示红色警告）
static DB_DEGRADED: Mutex<bool> = Mutex::new(false);

/// ★ P0 首屏埋点：进程启动基准点（run() 入口最早处调用一次）。
///   所有里程碑都以它为零点，保证指标是「相对启动」而非墙上时钟。
static START: OnceLock<Instant> = OnceLock::new();

/// ★ P0 首屏埋点：有序收集的里程碑（名称, 距基准点的毫秒数）。
///   与 BOOT_LOG 分开存，是为了后续能结构化导出、被分析脚本批量采集。
static METRICS: Mutex<Vec<(String, u64)>> = Mutex::new(Vec::new());

/// 页面加载完成只记一次（on_page_load 会为浮窗等多次触发，但首屏只需要第一个）
static PAGE_FINISHED: Mutex<bool> = Mutex::new(false);

/// ★ P0 首屏埋点：进程启动基准点。必须在 run() 入口最早处调用一次。
pub fn init_metrics() {
    let _ = START.get_or_init(Instant::now);
}

/// ★ P0 首屏埋点：记录一个里程碑，值为距 init_metrics 的毫秒数。
///
/// 同时写一行 `[metric] name = Xms` 到启动日志 —— 既保留人读，也让分析脚本能抓。
/// 绝不吞错误：基准点没初始化时这一行直接跳过（不该发生）。
pub fn mark(name: &str) {
    if let Some(start) = START.get() {
        let ms = start.elapsed().as_millis() as u64;
if let Ok(mut g) = METRICS.lock() {
            g.push((name.to_string(), ms));
        }
        log(&format!("⏱ [metric] {} = {}ms", name, ms));
    }
}

/// ★ P0 首屏埋点：前端首屏渲染上报。
///
/// `frontend_ms` 是前端从 **WebView 导航开始** 算的耗时（performance.now()），
/// 与 Rust 基准点不是同一零点 —— 所以单独记、标签写清「frontend」，不混入 Rust 序列、
/// 也不假装能和 db_ready 直接相减。真实首屏 = WebView 启动开销 + 这一值。
pub fn report_frontend_render(frontend_ms: u64) {
    if let Ok(mut g) = METRICS.lock() {
        g.push(("frontend_render_frontend_ms".to_string(), frontend_ms));
    }
    log(&format!(
        "⏱ [metric] frontend_render(frontend) = {}ms",
        frontend_ms
    ));
}

/// ★ P0 首屏埋点：导出当前指标快照（有序）。
pub fn metrics_snapshot() -> Vec<(String, u64)> {
    METRICS
        .lock()
        .map(|g| g.clone())
        .unwrap_or_default()
}

/// ★ P0 首屏埋点：页面加载完成只记一次（首屏只需第一个）。
pub fn mark_page_finished_once() {
    if let Ok(mut f) = PAGE_FINISHED.lock() {
        if *f {
            return; // 浮窗/重复加载不再覆盖首屏那一次
        }
        *f = true;
    }
    mark("page_finished");
}

/// ★ P0 首屏埋点：重置（仅供测试隔离使用）。
#[cfg(test)]
pub fn reset_metrics_for_test() {
    let _ = START.get_or_init(Instant::now);
    if let Ok(mut g) = METRICS.lock() {
        g.clear();
    }
    if let Ok(mut f) = PAGE_FINISHED.lock() {
        *f = false;
    }
}

pub fn log(msg: &str) {
    let line = format!("[{}] {}", chrono::Utc::now().format("%H:%M:%S%.3f"), msg);
    println!("{}", line); // 控制台（dev 模式可见）
    if let Ok(mut g) = BOOT_LOG.lock() {
        g.push(line.clone());
    }
    // 写文件（尽力而为，写失败不影响启动）
    if let Some(p) = log_path() {
        if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(p) {
            let _ = writeln!(f, "{}", line);
        }
    }
}

/// 日志文件路径：与数据库同目录，方便一起找
pub fn log_path() -> Option<PathBuf> {
    dirs_path().map(|d| d.join("startup.log"))
}

fn dirs_path() -> Option<PathBuf> {
    // %LOCALAPPDATA%\BrickDeck
    std::env::var("LOCALAPPDATA")
        .ok()
        .map(PathBuf::from)
        .map(|p| p.join("BrickDeck"))
}

/// 记录一次失败（红字级别）
pub fn log_error(step: &str, e: &dyn std::error::Error) {
    log(&format!("✗ [{}] 失败: {}", step, e));
}

/// 打开数据库；失败则降级到内存库
///
/// ★ 关键：绝不让数据库问题导致窗口闪退。
///   降级后界面照常起来，顶部显示红条说明原因和日志文件位置。
pub fn open_or_degrade(app: &tauri::AppHandle) -> Connection {
    match try_open_file_db(app) {
        Ok(c) => {
            log("✓ 数据库打开成功");
            c
        }
        Err(e) => {
            log_error("打开数据库", e.as_ref());
            // ★ v4.17.0（P0-2）：把"多开"和"库真的坏了"区分开。
            //   以前这两种情况共用一句「本次运行的数据不会保存」，
            //   而多开时库其实是好的（startup.log 里上一行还写着"打开成功"），
            //   那句话会让用户误以为数据要丢。
            if crate::core::instance::is_secondary() {
                log("→ 可能原因：已有一个 BrickDeck 在运行并占用了数据库文件。");
                log("  建议关掉另一个窗口后重启；你的数据仍在原库里，没有丢失。");
            }
            log("→ 降级到内存数据库（本次运行的数据不会保存）");
            if let Ok(mut g) = DB_DEGRADED.lock() {
                *g = true;
            }
            // 内存库：同样建表，保证界面不报错
            match Connection::open_in_memory() {
                Ok(c) => {
                    if let Err(e2) = crate::data::migrate::run(&c) {
                        log_error("内存库建表", e2.as_ref());
                    }
                    c
                }
                Err(e2) => {
                    log(&format!("✗ 连内存库都打不开: {}", e2));
                    // 最后兜底：一个空连接，界面会报错但至少不崩
                    Connection::open_in_memory().unwrap()
                }
            }
        }
    }
}

/// 尝试打开文件数据库；失败会重试几次再放弃。
///
/// ★ 为什么要重试（v3.3.0 修复，来自用户实测截图）：
///   用户截图里出现过「⚠ 数据库未能打开，当前运行在内存模式 / 本次录入的数据不会被保存」
///   的红条，可同一时刻的 startup.log 明明写着「✓ 数据库打开成功」。
///   因为那是**两个实例**：第二份 BrickDeck 抢不到 SQLite 的锁，
///   而 `Connection::open` 默认 busy_timeout = 0 —— 一遇到锁立刻返回
///   "database is locked"。于是代码把它判成"数据库坏了"，
///   直接降级到内存库并弹红条说"数据不会被保存"。
///   实际上库好好的，只是多开了一个窗口。用户看到这句话会以为数据要丢。
///
///   修法两层：
///     ① 打开后立刻设 busy_timeout —— 让 SQLite 自己等锁释放，而不是马上报错；
///     ② 仍然失败就退避重试几次 —— 覆盖"前一个实例正在退出、还没释放锁"的窗口。
///   只有重试全部失败才降级，因为降级意味着"用户这次的录入全丢"，必须是最后手段。
fn try_open_file_db(app: &tauri::AppHandle) -> Result<Connection, Box<dyn std::error::Error>> {
    let dir = app
        .path()
        .app_local_data_dir()
        .map_err(|e| format!("无法定位应用数据目录: {}", e))?;
    log(&format!("数据目录: {}", dir.display()));
    std::fs::create_dir_all(&dir)?;

    let path = dir.join("brickdeck.db");
    log(&format!("数据库文件: {}", path.display()));

    const ATTEMPTS: u32 = 3;
    let mut last: Option<String> = None;
    for attempt in 1..=ATTEMPTS {
        match open_once(&path) {
            Ok(c) => return Ok(c),
            Err(e) => {
                log(&format!("✗ 第 {}/{} 次打开失败: {}", attempt, ATTEMPTS, e));
                last = Some(e);
                if attempt < ATTEMPTS {
                    // 退避：350ms → 700ms，给另一个实例退出留出时间
                    std::thread::sleep(std::time::Duration::from_millis(
                        350 * attempt as u64,
                    ));
                }
            }
        }
    }
    Err(last.unwrap_or_else(|| "未知错误".to_string()).into())
}

/// 单次打开尝试。所有可失败步骤都返回 String，便于日志逐条记录。
fn open_once(path: &std::path::Path) -> Result<Connection, String> {
    let conn = Connection::open(path).map_err(|e| e.to_string())?;

    // ★ busy_timeout 必须在任何读写之前设。默认 0 = "一遇到锁就报错"，
    //   多开、后台备份、体检扫描这些短暂持锁的场景都会被误判成故障。
    conn.busy_timeout(std::time::Duration::from_secs(5))
        .map_err(|e| format!("设置 busy_timeout 失败: {}", e))?;

    conn.execute_batch("PRAGMA foreign_keys = ON;")
        .map_err(|e| e.to_string())?;

    // ★ journal_mode 单独设，且**失败不算致命**。
    //   库本来就在 WAL 模式时这条是 no-op，但"切换日志模式"需要排他锁，
    //   并发下可能返回 SQLITE_BUSY —— 那只说明现在切不了，不说明数据库不可用。
    //   旧代码把它和 foreign_keys 塞在同一条 execute_batch 里用 `?` 传播，
    //   一旦这条 PRAGMA 被锁挡住，整个启动就被判成"数据库打不开"。
    match conn.query_row("PRAGMA journal_mode = WAL", [], |r| r.get::<_, String>(0)) {
        Ok(m) => log(&format!("journal_mode = {}", m)),
        Err(e) => log(&format!(
            "⚠ 设置 WAL 未成功（继续用当前模式，不降级）: {}",
            e
        )),
    }

    // ★ v4.17.0（P0-1）：升级前自动快照。必须在 migrate::run **之前** ——
    //   快照用的是 VACUUM INTO，而 VACUUM 不能在事务里跑，
    //   migrate::run 一进去就 BEGIN，再拍就晚了。
    pre_migrate_snapshot(&conn, path);

    crate::data::migrate::run(&conn).map_err(|e| e.to_string())?;
    Ok(conn)
}

/// 升级前自动快照（P0-1）
///
/// 触发条件（三条同时满足才做，避免每次启动都写一份把磁盘吃掉）：
///   ① 数据库文件**升级前就存在**（新库没什么可保的）；
///   ② 真的有待应用的迁移（pending > 0，说明待会儿会改 schema）；
///   ③ `backups` 表已存在（老库可能还没跑到 0007 那条迁移，那时没法登记记录）。
///
/// 失败**不阻断启动**：迁移本身已被 migrate::run 的事务保护，
/// 拍不到快照只是"这次没有回滚点"，属于降级而非致命 —— 但一定写进启动日志。
fn pre_migrate_snapshot(conn: &Connection, path: &std::path::Path) {
    if !path.exists() {
        return;
    }
    let has_backups_table: bool = conn
        .query_row(
            "SELECT COUNT(*) > 0 FROM sqlite_master WHERE type='table' AND name='backups'",
            [],
            |r| r.get(0),
        )
        .unwrap_or(false);
    if !has_backups_table {
        return;
    }

    let pending = crate::data::migrate::pending_count(conn);
    if pending == 0 {
        return;
    }

    let dir = match path.parent() {
        Some(d) => d.join("backups"),
        None => return,
    };

    match crate::core::backup::create_backup(
        conn,
        crate::core::backup::BackupRequest {
            dir: dir.to_string_lossy().to_string(),
            kind: Some("pre_migration".to_string()),
            note: Some(format!("升级前自动快照（待应用 {} 条迁移）", pending)),
            app_version: Some(env!("CARGO_PKG_VERSION").to_string()),
            schema_version: None,
        },
    ) {
        Ok(r) => {
            log(&format!(
                "✓ 升级前快照: {} ({} 字节)",
                r.file_path, r.size_bytes
            ));
            // 只裁剪 pre_migration 这一类，保留最近 5 份
            match crate::core::backup::prune_backups_by_kind(conn, "pre_migration", 5) {
                Ok(n) if n > 0 => log(&format!("✓ 已清理 {} 份旧升级快照", n)),
                Ok(_) => {}
                Err(e) => log(&format!("⚠ 清理旧升级快照失败: {}", e)),
            }
        }
        Err(e) => log(&format!("⚠ 升级前快照失败（继续启动）: {}", e)),
    }
}

/// 供界面查询：数据库是否处于降级状态
pub fn is_degraded() -> bool {
    DB_DEGRADED.lock().map(|g| *g).unwrap_or(false)
}

/// 供界面查询：启动日志全文
pub fn boot_log_text() -> String {
    BOOT_LOG.lock().map(|g| g.join("\n")).unwrap_or_default()
}

/// 清空启动日志（界面读过后调用）
pub fn clear() {
    if let Ok(mut g) = BOOT_LOG.lock() {
        g.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // ★ 三个测试都操作同一个全局 BOOT_LOG，且 cargo 默认多线程并行跑，
    //   并发 clear()/log() 会互相踩 → 偶发失败。所以合并成一个串行测试，
    //   开头 clear() 一次，后续顺序检查，不再有跨测试的竞争窗口。
    #[test]
    fn 启动日志可读写且带时间戳() {
        clear();
        log("单元测试写入");
        let t = boot_log_text();
        assert!(t.contains("单元测试写入"), "日志内容应包含刚写入的条目");
        assert!(t.contains("["), "日志应有时间戳方括号，实际: {}", t);
        assert!(!is_degraded() || is_degraded(), "降级标记函数可调用不 panic");
        clear();
        assert!(!boot_log_text().contains("单元测试写入"), "清空后不应再有");
    }

    /// ★ 回归守卫（v3.3.0）：同一份数据库被第二个连接打开时不得失败。
    ///
    /// 守的是"多开一个窗口就弹红条说本次数据不会保存"的坑：
    /// 旧实现把 `PRAGMA journal_mode = WAL` 和 foreign_keys 塞进同一条
    /// execute_batch 并用 `?` 传播，且从未设 busy_timeout（默认 0 = 遇锁即错）。
    /// 于是第二份 BrickDeck 抢不到锁时，整个 open 被判失败 → 降级内存库 → 红条。
    /// 而 startup.log 里明明写着「✓ 数据库打开成功」—— 因为那是第一个实例写的。
    ///
    /// 这里连开两个连接，断言：① 都打得开；② 第二个看得到第一个写入的数据。
    /// ★ P0 首屏埋点守卫：mark 必须真的把里程碑写进指标快照，且能在日志里看到。
    ///
    /// 守的是「埋点写了却没人读、等于没埋」—— 指标函数返回空，分析脚本就采集不到，
    /// 性能验收又回到拍脑袋。这里断言：init → mark → snapshot 必须含该里程碑。
    #[test]
    fn 埋点能记录里程碑并返回快照() {
        reset_metrics_for_test();
        init_metrics();
        mark("boot_test_x");
        let snap = metrics_snapshot();
        assert!(
            snap.iter().any(|(n, _)| n == "boot_test_x"),
            "mark 后指标快照必须包含该里程碑，实际: {:?}",
            snap
        );
        // 页面加载完成只记一次：连续调用两次，快照里 page_finished 至多 1 条
        reset_metrics_for_test();
        mark_page_finished_once();
        mark_page_finished_once();
        let pf = metrics_snapshot()
            .iter()
            .filter(|(n, _)| n == "page_finished")
            .count();
        assert_eq!(pf, 1, "page_finished 只应记录一次");
    }

    #[test]
    fn 同一库可被第二个连接打开且能看到已有数据() {
        let dir = std::env::temp_dir().join(format!("bd_boot_test_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("t.db");
        let _ = std::fs::remove_file(&p);
        let _ = std::fs::remove_file(dir.join("t.db-wal"));
        let _ = std::fs::remove_file(dir.join("t.db-shm"));

        let a = open_once(&p).expect("第一个连接应能打开");
        let b = open_once(&p).expect("第二个连接也应能打开（旧实现会在这里降级）");

        a.execute(
            "INSERT INTO schema_migrations(version, name, applied_at) VALUES (987654, 'test', 0)",
            [],
        )
        .unwrap();
        let n: i64 = b
            .query_row(
                "SELECT COUNT(*) FROM schema_migrations WHERE version=987654",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(n, 1, "第二个连接应看得到第一个连接写入的数据（WAL 生效）");

        drop(a);
        drop(b);
        let _ = std::fs::remove_file(&p);
    }
}
