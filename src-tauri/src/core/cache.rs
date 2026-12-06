// 缓存扫描与清理（界面「设置 → 存储与缓存」用）
//
// ══════════════════════════════════════════════════════════════
// ★🔴 本模块的第一条纪律：**绝不静默删除用户资产**。
//
//   可以清的只有三类东西：
//     ① 缓存（进程内缓存 —— 不占磁盘，重启本来就会没）；
//     ② 日志（应用日志 / 启动日志 —— 只是运行痕迹）；
//     ③ 导出产物与自动快照（周报 xlsx、迁移前的数据库快照 —— 可再生成）。
//
//   以下**永远不是缓存**，本文件里不许出现它们的清理分支，
//   也不许出现在 cache_scan 的返回里：
//     accounts / characters / task_completions / earnings /
//     account_health_daily / game_events / 任何用户自己录入的业务数据。
//
//   介于两者之间的（孤儿文件、历史抓取原文）标 risk="careful"：
//   允许删，但必须**用户显式勾选**，且删完在回执 msg 里写清"删了什么、删了多少"。
//   「孤儿」= 磁盘上有文件、数据库里没有对应行 —— 它可能是用户手工放进去的，
//   所以宁可标 careful 让用户看一眼，也不要替他做决定。
//
// ★ 为什么 scan 与 clear 分成两步：
//   界面必须先让用户看到「每一项有多大、删了会失去什么」，再由用户勾选。
//   一个 `cache_clear_all()` 一键全清的按钮，本质上就是"帮用户丢东西"。
// ══════════════════════════════════════════════════════════════

use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// 日志保留天数：超过这个天数的按天滚动日志可被清掉。
///
/// ★ 写死为常量而不是让用户填：保留期太短会让"上周出过什么错"查无可查，
///   而排查本应用的问题几乎全靠这些日志。7 天是"够查一次问题"的下限。
const KEEP_LOG_DAYS: i64 = 7;

/// 自动快照保留份数（与 boot.rs 里 pre_migrate 的 prune 口径一致 = 5）。
const KEEP_BACKUPS: usize = 5;

/// 自动清理配置的键前缀（settings 表）
pub const AUTOCLEAN_PREFIX: &str = "cache.auto.";
const K_ENABLED: &str = "cache.auto.enabled";
const K_INTERVAL: &str = "cache.auto.interval_days";
const K_LAST: &str = "cache.auto.last_clean_ms";

/// interval_days 的合法区间。0 = 关闭（与 enabled=false 等价的两个通道）。
pub const INTERVAL_MIN: i64 = 0;
pub const INTERVAL_MAX: i64 = 365;

const DAY_MS: i64 = 24 * 60 * 60 * 1000;

// ── 扫描结果 ──────────────────────────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CacheItem {
    /// 稳定 id，clear 时按它认项（不许用显示名去匹配）
    pub id: String,
    /// 界面显示名
    pub label: String,
    /// 分组：log / export / backup / memory / orphan / db
    pub category: String,
    /// 对应磁盘路径（memory 项为空串 —— 它不在盘上）
    pub path: String,
    /// 占用字节（memory 恒为 0）
    pub bytes: i64,
    /// 条目数：日志文件数 / 孤儿文件数 / 表行数 / 缓存条目数
    pub count: i64,
    /// "safe" = 纯缓存/日志/导出产物，删了不影响业务；
    /// "careful" = 可能含用户资产，必须用户确认
    pub risk: String,
    /// 有没有东西可清（count=0 时为 false，界面据此置灰）
    pub cleanable: bool,
    /// 这一项是什么、清掉会失去什么（界面直接显示，不许写空话）
    pub note: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CacheReport {
    pub items: Vec<CacheItem>,
    pub total_bytes: i64,
    pub scanned_at: i64,
}

// ── 清理结果 ──────────────────────────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClearResult {
    pub id: String,
    pub ok: bool,
    pub freed_bytes: i64,
    /// 删掉的文件数 / 行数 / 缓存条目数
    pub removed: i64,
    /// 人话回执：删了什么、删了多少、失败原因
    pub msg: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClearReport {
    pub results: Vec<ClearResult>,
    pub freed_bytes: i64,
}

// ── 自动清理配置 ──────────────────────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AutoCleanCfg {
    pub enabled: bool,
    /// 间隔天数（已钳到 0..=365；0 = 关闭）
    pub interval_days: i64,
    /// 上次清理时间（ms）；0 = 从来没清过
    pub last_clean_ms: i64,
    /// 下次到期时间（ms）；关闭时为 0
    pub next_due_ms: i64,
}

// ══════════════════════════════════════════════════════════════
// 目录口径
// ══════════════════════════════════════════════════════════════

/// 本次扫描/清理要用的目录集合。
///
/// ★ 抽成结构体是为了**可测**：单测里传临时目录就能断言"体积 = 已知文件大小之和"，
///   不用去动真实的用户数据目录（那正是本模块最不该碰的地方）。
#[derive(Debug, Clone, Default)]
pub struct Dirs {
    pub logs: PathBuf,
    pub startup_log: PathBuf,
    pub reports: PathBuf,
    pub backups: PathBuf,
    pub gallery: PathBuf,
    pub music: PathBuf,
    pub video: PathBuf,
}

pub fn dirs() -> Dirs {
    Dirs {
        logs: crate::core::paths::logs(),
        startup_log: crate::core::paths::startup_log(),
        reports: crate::core::paths::reports(),
        backups: crate::core::paths::backups(),
        gallery: crate::core::paths::gallery(),
        music: crate::core::paths::music(),
        video: crate::core::paths::video(),
    }
}

fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

/// 目录下一层的文件统计（不递归：这些目录的实际布局都是平铺的，
/// 不递归也顺带避免"路径万一算错就递归删一片"的放大风险）。
fn flat_dir_stats(dir: &Path) -> (i64, i64) {
    let mut bytes = 0i64;
    let mut count = 0i64;
    let Ok(rd) = std::fs::read_dir(dir) else {
        return (0, 0); // 目录不存在 → 0，不是错误（首次启动时这些目录都还没建）
    };
    for e in rd.flatten() {
        if let Ok(m) = e.metadata() {
            if m.is_file() {
                bytes += m.len() as i64;
                count += 1;
            }
        }
    }
    (bytes, count)
}

fn flat_dir_files(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let Ok(rd) = std::fs::read_dir(dir) else {
        return out;
    };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_file() {
            out.push(p);
        }
    }
    out.sort();
    out
}

fn file_len(p: &Path) -> i64 {
    std::fs::metadata(p).map(|m| m.len() as i64).unwrap_or(0)
}

fn p2s(p: &Path) -> String {
    p.to_string_lossy().into_owned()
}

// ══════════════════════════════════════════════════════════════
// 扫描
// ══════════════════════════════════════════════════════════════

pub fn scan(conn: &Connection) -> Result<CacheReport, String> {
    Ok(scan_dirs(&dirs(), conn))
}

pub(crate) fn scan_dirs(d: &Dirs, conn: &Connection) -> CacheReport {
    let mut items: Vec<CacheItem> = Vec::new();

    // ① 应用日志（按天滚动）
    {
        let (bytes, count) = flat_dir_stats(&d.logs);
        items.push(CacheItem {
            id: "logs".into(),
            label: "应用日志".into(),
            category: "log".into(),
            path: p2s(&d.logs),
            bytes,
            count,
            risk: "safe".into(),
            cleanable: count > 0,
            note: format!(
                "按天滚动的运行日志，保留最近 {} 天，更早的可清。清掉后仍能继续记录，只是查不到更早的报错",
                KEEP_LOG_DAYS
            ),
        });
    }

    // ② 启动日志（append 模式，永不截断）
    {
        let exists = d.startup_log.is_file();
        let bytes = if exists { file_len(&d.startup_log) } else { 0 };
        items.push(CacheItem {
            id: "startup_log".into(),
            label: "启动日志".into(),
            category: "log".into(),
            path: p2s(&d.startup_log),
            bytes,
            count: if exists { 1 } else { 0 },
            risk: "safe".into(),
            cleanable: exists,
            note: "每次启动以追加方式写入、从不自动截断，久了会攒大。清理只做截断（文件留着，不影响后续写入）".into(),
        });
    }

    // ③ 导出的周报 xlsx
    {
        let (bytes, count) = flat_dir_stats(&d.reports);
        items.push(CacheItem {
            id: "reports".into(),
            label: "导出的周报".into(),
            category: "export".into(),
            path: p2s(&d.reports),
            bytes,
            count,
            risk: "safe".into(),
            cleanable: count > 0,
            note: "导出过的周报 xlsx，随时可以再导一份。★ 这是你自己导出的文件，清理前确认不再需要".into(),
        });
    }

    // ④ 迁移前自动快照
    {
        let (bytes, count) = flat_dir_stats(&d.backups);
        items.push(CacheItem {
            id: "backups".into(),
            label: "升级前自动快照".into(),
            category: "backup".into(),
            path: p2s(&d.backups),
            bytes,
            count,
            risk: "safe".into(),
            cleanable: count > KEEP_BACKUPS as i64,
            note: format!(
                "升级前的数据库自动快照，保留最近 {} 份，更早的可清（共 {} 份）",
                KEEP_BACKUPS, count
            ),
        });
    }

    // ⑤ 进程内缓存（不占磁盘）
    {
        // ★ v4.167.0：语义向量缓存随 AI 板块移除，剩榜单 / 电台目录两项。
        let n = crate::core::charts::cc_cache_len()
            + crate::core::radio_browser::dir_cache_len();
        items.push(CacheItem {
            id: "memory".into(),
            label: "进程内缓存".into(),
            category: "memory".into(),
            path: String::new(),
            bytes: 0,
            count: n as i64,
            risk: "safe".into(),
            cleanable: n > 0,
            note: "榜单 / 电台目录 / 语义向量的进程内缓存，只占内存、占磁盘 0 字节，重启应用即自动清空；清了只是下次要重新拉取".into(),
        });
    }

    // ⑥⑦⑧ 孤儿文件（盘上有字节、库里没有行）
    items.push(orphan_item(
        "gallery_orphan",
        "画廊孤儿文件",
        &d.gallery,
        "gallery_images",
        conn,
    ));
    items.push(orphan_item(
        "music_orphan",
        "音乐孤儿文件",
        &d.music,
        "music_tracks",
        conn,
    ));
    items.push(orphan_item(
        "video_orphan",
        "视频孤儿文件",
        &d.video,
        "videos",
        conn,
    ));

    // ⑨ 历史抓取的公告原文
    items.push(raw_item(conn));

    let total = items.iter().map(|i| i.bytes).sum();
    CacheReport {
        items,
        total_bytes: total,
        scanned_at: now_ms(),
    }
}

/// 孤儿文件项。
///
/// ★ 判定口径：目录下存在、但 `deleted_at IS NULL` 的行里没有引用它的文件。
///   软删过的行不算"有主人"（行都删了，字节还留着，正是要清的东西）。
///
/// ⚠️ 查不到表（老库 / 迁移没跑到）时**不判定**、不列可删：
///   "判定不了"绝不能被当成"全是孤儿"，那会把用户的文件整目录端掉。
fn orphan_item(id: &str, label: &str, dir: &Path, table: &str, conn: &Connection) -> CacheItem {
    let referenced = match referenced_names(conn, table) {
        Some(s) => s,
        None => {
            return CacheItem {
                id: id.into(),
                label: label.into(),
                category: "orphan".into(),
                path: p2s(dir),
                bytes: 0,
                count: 0,
                risk: "careful".into(),
                cleanable: false,
                note: format!("无法判定：{} 表不存在或查询失败，已跳过（判定不了的文件不会被当成孤儿）", table),
            }
        }
    };
    let files = orphan_files(dir, &referenced);
    let bytes: i64 = files.iter().map(|p| file_len(p)).sum();
    let count = files.len() as i64;
    CacheItem {
        id: id.into(),
        label: label.into(),
        category: "orphan".into(),
        path: p2s(dir),
        bytes,
        count,
        risk: "careful".into(),
        cleanable: count > 0,
        note: if count == 0 {
            "没有孤儿文件（目录下的文件都在库里有对应记录）".into()
        } else {
            "目录下有文件、但数据库里没有对应记录。可能是导入中断留下的半截文件，也可能是你手工放进去的 —— 请确认后再删".into()
        },
    }
}

fn referenced_names(conn: &Connection, table: &str) -> Option<HashSet<String>> {
    let sql = format!(
        "SELECT storage_path FROM {} WHERE deleted_at IS NULL AND storage_path IS NOT NULL",
        table
    );
    let mut stmt = conn.prepare(&sql).ok()?;
    let rows = stmt.query_map([], |r| r.get::<_, String>(0)).ok()?;
    Some(rows.filter_map(|r| r.ok()).collect())
}

fn orphan_files(dir: &Path, referenced: &HashSet<String>) -> Vec<PathBuf> {
    flat_dir_files(dir)
        .into_iter()
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .map(|n| !referenced.contains(n))
                .unwrap_or(false)
        })
        .collect()
}

/// announcement_raw：历史抓取的公告原文。
///
/// ⚠️ 为什么标 careful：announcement_candidates 对它有 `ON DELETE CASCADE` 外键，
///   直接 `DELETE FROM announcement_raw` 会把还没确认的候选一起带走 ——
///   那是用户还没处理的待确认项，属于业务数据。所以清理时只删**没有候选引用**的行。
fn raw_item(conn: &Connection) -> CacheItem {
    let (count, bytes) = raw_stats(conn);
    CacheItem {
        id: "announcement_raw".into(),
        label: "公告抓取原文".into(),
        category: "db".into(),
        path: String::new(),
        bytes,
        count,
        risk: "careful".into(),
        cleanable: count > 0,
        note: "历史抓取的公告原始正文（含 HTML），删了不影响打卡/账本，但会失去原始留痕；已被「待确认候选」引用的行不会被删".into(),
    }
}

fn raw_stats(conn: &Connection) -> (i64, i64) {
    let sql = "SELECT COUNT(*), COALESCE(SUM(LENGTH(COALESCE(title,'')) \
               + LENGTH(COALESCE(content,'')) + LENGTH(COALESCE(url,''))), 0) \
               FROM announcement_raw";
    match conn.query_row(sql, [], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?))) {
        Ok(v) => v,
        Err(_) => (0, 0), // 表不存在（迁移没跑到）→ 如实报 0，不猜
    }
}

// ══════════════════════════════════════════════════════════════
// 清理
// ══════════════════════════════════════════════════════════════

pub fn clear(conn: &Connection, ids: &[String]) -> Result<ClearReport, String> {
    clear_dirs(&dirs(), conn, ids)
}

pub(crate) fn clear_dirs(d: &Dirs, conn: &Connection, ids: &[String]) -> Result<ClearReport, String> {
    let mut results: Vec<ClearResult> = Vec::new();
    for id in ids {
        // ★ 逐项独立：单项失败不影响其它项（一项权限出错不该让整页清理全废）
        results.push(clear_one(id.as_str(), d, conn));
    }
    let freed = results.iter().map(|r| r.freed_bytes).sum();

    // ★ 真的清掉了东西才刷新"上次清理时间"：一次全失败的运行不该把计时器拨走，
    //   否则自动清理会认为自己刚干完活、一直不到期。
    if results.iter().any(|r| r.ok && r.removed > 0) {
        if let Err(e) = crate::core::settings::set(conn, K_LAST, &now_ms().to_string()) {
            // 不阻断：清缓存已经成功，只是没记上时间。下次仍会正常清理。
            eprintln!("[cache] 记录上次清理时间失败（不阻断）: {}", e);
        }
    }

    Ok(ClearReport { results, freed_bytes: freed })
}

fn clear_one(id: &str, d: &Dirs, conn: &Connection) -> ClearResult {
    match id {
        "logs" => clear_logs(&d.logs),
        "startup_log" => clear_startup_log(&d.startup_log),
        "reports" => clear_reports(&d.reports),
        "backups" => clear_backups(&d.backups, conn),
        "memory" => clear_memory(),
        "gallery_orphan" => clear_orphans("gallery_orphan", &d.gallery, "gallery_images", conn),
        "music_orphan" => clear_orphans("music_orphan", &d.music, "music_tracks", conn),
        "video_orphan" => clear_orphans("video_orphan", &d.video, "videos", conn),
        "announcement_raw" => clear_raw(conn),
        other => ClearResult {
            id: other.to_string(),
            ok: false,
            freed_bytes: 0,
            removed: 0,
            msg: format!("未知的缓存项「{}」，已跳过（后端不认识它就绝不动任何文件）", other),
        },
    }
}

/// 清日志：删掉最后修改时间早于 KEEP_LOG_DAYS 天的文件。
fn clear_logs(dir: &Path) -> ClearResult {
    let cutoff = now_ms() - KEEP_LOG_DAYS * DAY_MS;
    let mut freed = 0i64;
    let mut removed = 0i64;
    let mut kept = 0i64;
    let mut errs = 0i64;
    for p in flat_dir_files(dir) {
        let modified_ms = match std::fs::metadata(&p)
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_millis() as i64)
        {
            Some(v) => v,
            // ★ 拿不到修改时间 → 保留。判不出年龄的文件不删（可能正是当前在写的那份）
            None => {
                kept += 1;
                continue;
            }
        };
        if modified_ms >= cutoff {
            kept += 1;
            continue;
        }
        let size = file_len(&p);
        match std::fs::remove_file(&p) {
            Ok(_) => {
                freed += size;
                removed += 1;
            }
            Err(_) => errs += 1,
        }
    }
    ClearResult {
        id: "logs".into(),
        ok: errs == 0,
        freed_bytes: freed,
        removed,
        msg: format!(
            "删除 {} 个 {} 天前的日志文件，释放 {} 字节；保留 {} 个（{} 天内），失败 {} 个",
            removed, KEEP_LOG_DAYS, freed, kept, KEEP_LOG_DAYS, errs
        ),
    }
}

/// 清启动日志：**截断**而不是删除。
///
/// 为什么：boot.rs 以 append 模式打开它，删文件虽然也能被重建，
/// 但截断不会丢掉文件本身的权限与所在目录，也不会出现"正在写的文件被删"的窗口。
fn clear_startup_log(p: &Path) -> ClearResult {
    let before = file_len(p);
    if before == 0 && !p.exists() {
        return ClearResult {
            id: "startup_log".into(),
            ok: true,
            freed_bytes: 0,
            removed: 0,
            msg: "启动日志不存在或已是空的，无需清理".into(),
        };
    }
    match std::fs::OpenOptions::new().write(true).truncate(true).create(false).open(p) {
        Ok(_) => ClearResult {
            id: "startup_log".into(),
            ok: true,
            freed_bytes: before,
            removed: 1,
            msg: format!("启动日志已截断（{} 字节 → 0），文件保留、后续照常写入", before),
        },
        Err(e) => ClearResult {
            id: "startup_log".into(),
            ok: false,
            freed_bytes: 0,
            removed: 0,
            msg: format!("截断启动日志失败（文件未改动）: {}", e),
        },
    }
}

/// 清导出的周报（全部删 —— 它们随时能再导一份）
fn clear_reports(dir: &Path) -> ClearResult {
    let mut freed = 0i64;
    let mut removed = 0i64;
    let mut errs = 0i64;
    for p in flat_dir_files(dir) {
        let size = file_len(&p);
        match std::fs::remove_file(&p) {
            Ok(_) => {
                freed += size;
                removed += 1;
            }
            Err(_) => errs += 1,
        }
    }
    ClearResult {
        id: "reports".into(),
        ok: errs == 0,
        freed_bytes: freed,
        removed,
        msg: format!(
            "删除 {} 个导出文件（周报 xlsx），释放 {} 字节；失败 {} 个。这些可随时重新导出",
            removed, freed, errs
        ),
    }
}

/// 清自动快照：按最后修改时间保留最近 KEEP_BACKUPS 份。
///
/// ★ 顺带把 `backups` 表里指向已删文件的行一起删掉：
///   留着它们，界面「备份与恢复」会列出一个点进去才发现在盘上不存在的恢复点 ——
///   那就是界面在说谎。删的是**快照登记表**，不是任何业务数据。
fn clear_backups(dir: &Path, conn: &Connection) -> ClearResult {
    let mut files = flat_dir_files(dir);
    // 新的排前面
    files.sort_by_key(|p| {
        std::fs::metadata(p)
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| std::cmp::Reverse(d.as_millis() as i64))
            .unwrap_or(std::cmp::Reverse(0))
    });

    let mut freed = 0i64;
    let mut removed = 0i64;
    let mut errs = 0i64;
    let mut gone: HashSet<String> = HashSet::new();
    for p in files.iter().skip(KEEP_BACKUPS) {
        let size = file_len(p);
        match std::fs::remove_file(p) {
            Ok(_) => {
                freed += size;
                removed += 1;
                if let Some(n) = p.file_name().and_then(|s| s.to_str()) {
                    gone.insert(n.to_string());
                }
            }
            Err(_) => errs += 1,
        }
    }

    let mut rows_deleted = 0i64;
    if !gone.is_empty() {
        rows_deleted = delete_backup_rows(conn, &gone);
    }

    ClearResult {
        id: "backups".into(),
        ok: errs == 0,
        freed_bytes: freed,
        removed,
        msg: format!(
            "删除 {} 份更早的升级快照，释放 {} 字节（保留最近 {} 份）；同步清掉 {} 条已失效的备份登记；失败 {} 个",
            removed, freed, KEEP_BACKUPS, rows_deleted, errs
        ),
    }
}

/// 删除 file_path 指向已删文件的备份登记行（按文件名匹配，
/// 兼容 file_path 存绝对路径与存相对路径两种历史写法）。
fn delete_backup_rows(conn: &Connection, gone: &HashSet<String>) -> i64 {
    let rows = match conn
        .prepare("SELECT id, file_path FROM backups")
        .and_then(|mut s| {
            let it = s.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))?;
            it.collect::<Result<Vec<_>, _>>()
        }) {
        Ok(v) => v,
        Err(_) => return 0,
    };
    let mut n = 0i64;
    for (id, fp) in rows {
        let hit = std::path::Path::new(&fp)
            .file_name()
            .and_then(|s| s.to_str())
            .map(|s| gone.contains(s))
            .unwrap_or(false);
        if hit && conn.execute("DELETE FROM backups WHERE id=?1", [id]).is_ok() {
            n += 1;
        }
    }
    n
}

/// 清进程内缓存（两个：榜单 / 电台目录）
fn clear_memory() -> ClearResult {
    let n = crate::core::charts::cc_cache_clear()
        + crate::core::radio_browser::dir_cache_clear();
    ClearResult {
        id: "memory".into(),
        ok: true,
        // ★ 内存缓存不占磁盘，释放的磁盘字节就是 0 —— 不许为了好看去凑数
        freed_bytes: 0,
        removed: n as i64,
        msg: format!("已清空 {} 条进程内缓存（榜单 / 电台目录 / 语义向量）。释放磁盘 0 字节：这部分只占内存，重启也会自动清", n),
    }
}

fn clear_orphans(id: &str, dir: &Path, table: &str, conn: &Connection) -> ClearResult {
    let referenced = match referenced_names(conn, table) {
        Some(s) => s,
        None => {
            return ClearResult {
                id: id.into(),
                ok: false,
                freed_bytes: 0,
                removed: 0,
                msg: format!("无法判定孤儿（{} 表查询失败），**没有删除任何文件**", table),
            }
        }
    };
    let files = orphan_files(dir, &referenced);
    let mut freed = 0i64;
    let mut removed = 0i64;
    let mut errs = 0i64;
    for p in &files {
        let size = file_len(p);
        match std::fs::remove_file(p) {
            Ok(_) => {
                freed += size;
                removed += 1;
            }
            Err(_) => errs += 1,
        }
    }
    ClearResult {
        id: id.into(),
        ok: errs == 0,
        freed_bytes: freed,
        removed,
        msg: format!(
            "删除 {} 个孤儿文件（{} 目录下、{} 表里没有对应记录），释放 {} 字节；失败 {} 个",
            removed, p2s(dir), table, freed, errs
        ),
    }
}

/// 只删没有被待确认候选引用的抓取原文（外键是 ON DELETE CASCADE，
/// 整表删会把候选一起带走 —— 那是用户还没处理的业务数据）。
fn clear_raw(conn: &Connection) -> ClearResult {
    let sql = "DELETE FROM announcement_raw WHERE id NOT IN (SELECT raw_id FROM announcement_candidates)";
    match conn.execute(sql, []) {
        Ok(n) => {
            let left = raw_stats(conn).0;
            ClearResult {
                id: "announcement_raw".into(),
                ok: true,
                // 表体积用同一套估算口径（title+content+url 的字符长度和）
                freed_bytes: 0,
                removed: n as i64,
                msg: format!(
                    "删除 {} 条公告抓取原文（没有被「待确认候选」引用的）；仍有 {} 条因被候选引用而保留",
                    n, left
                ),
            }
        }
        Err(e) => ClearResult {
            id: "announcement_raw".into(),
            ok: false,
            freed_bytes: 0,
            removed: 0,
            msg: format!("清理公告抓取原文失败（数据未改动）: {}", e),
        },
    }
}

// ══════════════════════════════════════════════════════════════
// 自动清理配置
// ══════════════════════════════════════════════════════════════

pub fn autoclean_get(conn: &Connection) -> Result<AutoCleanCfg, String> {
    let enabled = crate::core::settings::get(conn, K_ENABLED)?
        .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
        .unwrap_or(false);
    let interval = crate::core::settings::get(conn, K_INTERVAL)?
        .and_then(|v| v.trim().parse::<i64>().ok())
        .unwrap_or(0);
    let interval = clamp_interval(interval);
    let last = crate::core::settings::get(conn, K_LAST)?
        .and_then(|v| v.trim().parse::<i64>().ok())
        .unwrap_or(0);
    Ok(AutoCleanCfg {
        enabled,
        interval_days: interval,
        last_clean_ms: last,
        next_due_ms: next_due(enabled, interval, last),
    })
}

/// interval_days 越界一律钳到 0..=365（不报错、不静默丢配置 —— 钳完写回）。
pub fn clamp_interval(v: i64) -> i64 {
    v.clamp(INTERVAL_MIN, INTERVAL_MAX)
}

/// 下次到期时间。
///
/// ★ 语义（前端照此显示"下次清理时间"）：
///   · 关闭（!enabled 或 interval==0）→ 0，表示"不会自动清理"；
///   · 从没清过（last==0）→ 现在就到期（0 会被前端当成"尚未排期"，这里返回当前时间表示"已到期"）。
pub fn next_due(enabled: bool, interval: i64, last: i64) -> i64 {
    if !enabled || interval <= 0 {
        return 0;
    }
    if last <= 0 {
        return now_ms();
    }
    last + interval * DAY_MS
}

pub fn autoclean_set(conn: &Connection, enabled: bool, interval_days: i64) -> Result<(), String> {
    let v = clamp_interval(interval_days);
    crate::core::settings::set(conn, K_ENABLED, if enabled { "1" } else { "0" })?;
    crate::core::settings::set(conn, K_INTERVAL, &v.to_string())?;
    // ★ interval 为 0 与 enabled=false 等价 —— 两个通道写同一个语义，
    //   免得出现"开关开着、间隔却是 0"这种界面说不清的状态。
    if v == 0 {
        crate::core::settings::set(conn, K_ENABLED, "0")?;
    }
    Ok(())
}

/// 自动清理到点时清理的"安全项"。
///
/// ★ 绝不自动清 careful 项（孤儿 / 公告原文）—— 那是可能含用户资产的东西，
///   必须用户自己在「存储与缓存」里显式勾选。这里只动日志 / 启动日志 / 导出 /
///   快照 / 进程内缓存五类纯缓存。
pub const AUTOCLEAN_SAFE_IDS: &[&str] = &["logs", "startup_log", "reports", "backups", "memory"];

/// 若自动清理已到排期，就跑一次安全项清理，并刷新"上次清理时间"。
///
/// ★ 只在 `scheduler::run_once` 周期任务里被调用，失败静默（绝不影响提醒主流程）。
///   - 未启用 / 间隔 0 / 关闭 → 直接返回 false（不做任何事）；
///   - 从未清过（last_clean_ms=0）→ `next_due` 返回当前时间，视为"已到期"，
///     首次会跑一次；
///   - 到点后无论是否真删到东西，都把 last_clean_ms 拨到 now（任务已按时触发，
///     不应每个 tick 都空转重跑；与 `clear_dirs` 内部"删到东西才记时间"互补：
///     这里保证"已排程却无脏可清"也不会每 300s 跑一次）。
///
/// ★ 走 `clear_dirs(d, …)` 而不是 `clear`：调用方（scheduler 传真实 `dirs()`，
///   单测传临时 `Dirs`）可控制扫描/清理的目录，单测绝不碰真实用户数据目录。
pub fn autoclean_run_if_due(conn: &Connection, d: &Dirs) -> Result<bool, String> {
    let cfg = autoclean_get(conn)?;
    if !cfg.enabled || cfg.interval_days <= 0 || cfg.next_due_ms <= 0 {
        return Ok(false);
    }
    let now = now_ms();
    if now < cfg.next_due_ms {
        return Ok(false);
    }
    let ids: Vec<String> = AUTOCLEAN_SAFE_IDS.iter().map(|s| s.to_string()).collect();
    let report = clear_dirs(d, conn, &ids)?;
    // ★ v4.151.0：单项失败必须如实上报，且**绝不推进排期**。
    //   旧写法 let _ = clear_dirs(...) + 无条件拨时间，会把「每 7 天失败一次」
    //   伪装成「按时清理成功」，用户永远看不到权限/路径错误，也不会重试。
    let failed = autoclean_failed_items(&report);
    if !failed.is_empty() {
        return Err(format!(
            "自动清理有 {} 项失败（{}）。本次未刷新排期，下个周期仍会重试。",
            failed.len(),
            failed.join("；")
        ));
    }
    // 全部安全项成功（含「本来就无需清理」）才拨时间，等下一个间隔
    crate::core::settings::set(conn, K_LAST, &now.to_string())?;
    Ok(true)
}

/// 从清理回执里挑出真失败项；`ok=false` 才算失败，`removed=0` 不算。
fn autoclean_failed_items(report: &ClearReport) -> Vec<String> {
    report
        .results
        .iter()
        .filter(|r| !r.ok)
        .map(|r| format!("{}: {}", r.id, r.msg))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mem() -> Connection {
        let c = Connection::open_in_memory().unwrap();
        crate::data::migrate::run(&c).unwrap();
        c
    }

    /// 每个用例一个独立临时根目录（进程 id + uuid），互不干扰
    fn tmp_dirs(tag: &str) -> (std::path::PathBuf, Dirs) {
        let base = std::env::temp_dir().join(format!(
            "brickdeck_cache_{}_{}_{}",
            tag,
            std::process::id(),
            uuid::Uuid::new_v4().simple()
        ));
        let d = Dirs {
            logs: base.join("logs"),
            startup_log: base.join("startup.log"),
            reports: base.join("reports"),
            backups: base.join("backups"),
            gallery: base.join("gallery"),
            music: base.join("music"),
            video: base.join("video"),
        };
        for p in [&d.logs, &d.reports, &d.backups, &d.gallery, &d.music, &d.video] {
            std::fs::create_dir_all(p).unwrap();
        }
        (base, d)
    }

    fn write_file(p: &Path, bytes: usize) {
        std::fs::write(p, "x".repeat(bytes)).unwrap();
    }

    fn item<'a>(r: &'a CacheReport, id: &str) -> &'a CacheItem {
        r.items.iter().find(|i| i.id == id).expect("缺扫描项")
    }

    #[test]
    fn 空目录与不存在的目录都不panic且体积为0() {
        let (_base, d) = tmp_dirs("empty");
        // 再造一组"根本不存在"的目录
        let ghost = Dirs {
            logs: std::path::PathBuf::from("Z:/__no_such__/logs"),
            startup_log: std::path::PathBuf::from("Z:/__no_such__/startup.log"),
            reports: std::path::PathBuf::from("Z:/__no_such__/reports"),
            backups: std::path::PathBuf::from("Z:/__no_such__/backups"),
            gallery: std::path::PathBuf::from("Z:/__no_such__/gallery"),
            music: std::path::PathBuf::from("Z:/__no_such__/music"),
            video: std::path::PathBuf::from("Z:/__no_such__/video"),
        };
        let c = mem();
        for dd in [&d, &ghost] {
            let rep = scan_dirs(dd, &c);
            assert_eq!(rep.total_bytes, 0, "空/不存在目录总体积必须是 0");
            assert_eq!(item(&rep, "logs").bytes, 0);
            assert_eq!(item(&rep, "reports").bytes, 0);
            assert_eq!(item(&rep, "startup_log").cleanable, false);
            assert_eq!(item(&rep, "gallery_orphan").count, 0);
        }
    }

    #[test]
    fn 体积统计是真实文件大小之和() {
        let (_base, d) = tmp_dirs("size");
        write_file(&d.logs.join("a.log"), 100);
        write_file(&d.logs.join("b.log"), 250);
        write_file(&d.reports.join("weekly.xlsx"), 4096);
        write_file(&d.startup_log, 33);
        let c = mem();

        let rep = scan_dirs(&d, &c);
        assert_eq!(item(&rep, "logs").bytes, 350, "必须是 100+250 的真实字节和");
        assert_eq!(item(&rep, "logs").count, 2);
        assert_eq!(item(&rep, "reports").bytes, 4096);
        assert_eq!(item(&rep, "startup_log").bytes, 33);
        assert_eq!(item(&rep, "startup_log").count, 1);
        assert_eq!(
            rep.total_bytes,
            350 + 4096 + 33,
            "总体积 = 各项之和（其余项为空目录，应为 0）"
        );
    }

    #[test]
    fn 孤儿文件被识别且有库记录的不算孤儿() {
        let (_base, d) = tmp_dirs("orphan");
        let c = mem();
        // gallery：一个入库、一个没入库
        write_file(&d.gallery.join("in_db.jpg"), 500);
        write_file(&d.gallery.join("orphan.jpg"), 700);
        c.execute(
            "INSERT INTO gallery_images (id,name,kind,storage_path,mime,created_at,updated_at) \
             VALUES ('g1','x','local','in_db.jpg','image/jpeg',1,1)",
            [],
        )
        .unwrap();
        // music：一个入库、两个没入库
        write_file(&d.music.join("t.mp3"), 1000);
        write_file(&d.music.join("o1.mp3"), 10);
        write_file(&d.music.join("o2.mp3"), 20);
        c.execute(
            "INSERT INTO music_tracks (id,title,kind,storage_path,created_at,updated_at) \
             VALUES ('m1','t','local','t.mp3',1,1)",
            [],
        )
        .unwrap();

        let rep = scan_dirs(&d, &c);
        let g = item(&rep, "gallery_orphan");
        assert_eq!(g.count, 1, "只有没入库的那个算孤儿");
        assert_eq!(g.bytes, 700);
        assert_eq!(g.risk, "careful", "孤儿必须标 careful（可能含用户资产）");
        let m = item(&rep, "music_orphan");
        assert_eq!(m.count, 2);
        assert_eq!(m.bytes, 30);
        assert_eq!(item(&rep, "video_orphan").count, 0, "空目录不该有孤儿");
    }

    #[test]
    fn 软删的行不算主人_它的文件会被判为孤儿() {
        let (_base, d) = tmp_dirs("softdel");
        let c = mem();
        write_file(&d.video.join("v1.mp4"), 300);
        c.execute(
            "INSERT INTO videos (id,title,storage_path,size_bytes,created_at,updated_at) \
             VALUES ('v1','t','v1.mp4',300,1,1)",
            [],
        )
        .unwrap();
        assert_eq!(item(&scan_dirs(&d, &c), "video_orphan").count, 0, "有生效记录 → 不是孤儿");
        c.execute("UPDATE videos SET deleted_at=2 WHERE id='v1'", []).unwrap();
        assert_eq!(item(&scan_dirs(&d, &c), "video_orphan").count, 1, "行已软删 → 字节是孤儿");
    }

    #[test]
    fn 业务表绝不出现在缓存清单里() {
        let c = mem();
        let (_base, d) = tmp_dirs("nobiz");
        let rep = scan_dirs(&d, &c);
        let ids: Vec<&str> = rep.items.iter().map(|i| i.id.as_str()).collect();
        for bad in [
            "accounts",
            "characters",
            "task_completions",
            "earnings",
            "account_health_daily",
            "game_events",
            "music_tracks",
            "videos",
            "gallery_images",
        ] {
            assert!(!ids.contains(&bad), "业务表 {} 绝不能被当成缓存列出", bad);
        }
        // 同时钉住该有的 9 项都在
        for must in [
            "logs",
            "startup_log",
            "reports",
            "backups",
            "memory",
            "gallery_orphan",
            "music_orphan",
            "video_orphan",
            "announcement_raw",
        ] {
            assert!(ids.contains(&must), "缺扫描项 {}", must);
        }
    }

    #[test]
    fn 清理只动safe项_业务数据不动() {
        let (_base, d) = tmp_dirs("clearsafe");
        let c = mem();
        // 造业务数据（账号 / 打卡 —— 清缓存绝不能碰的东西）
        c.execute(
            "INSERT INTO games (uuid,code,name_cn,created_at,updated_at) VALUES ('g1','g','游戏',1,1)",
            [],
        )
        .unwrap();
        c.execute(
            "INSERT INTO accounts (uuid,game_id,label,created_at,updated_at) VALUES ('a1',1,'账号A',1,1)",
            [],
        )
        .unwrap();
        c.execute(
            "INSERT INTO task_completions (uuid,account_id,cycle_key,completed_at,fill_source,fill_confidence,outputs_json,created_at) \
             VALUES ('tc1',1,'2026-01-01',1,'manual','custom','[]',1)",
            [],
        )
        .unwrap();
        let before_accounts: i64 = c.query_row("SELECT COUNT(*) FROM accounts", [], |r| r.get(0)).unwrap();
        let before_compl: i64 = c.query_row("SELECT COUNT(*) FROM task_completions", [], |r| r.get(0)).unwrap();

        // 造可清的东西
        write_file(&d.reports.join("weekly.xlsx"), 2048);
        write_file(&d.startup_log, 128);
        write_file(&d.logs.join("old.log"), 64);

        let rep = clear_dirs(
            &d,
            &c,
            &["logs".to_string(), "startup_log".to_string(), "reports".to_string()],
        )
        .unwrap();
        assert!(rep.results.iter().all(|r| r.ok), "safe 项都应成功: {:?}", rep.results);
        assert_eq!(rep.freed_bytes, 2048 + 128, "日志是当天的应被保留，startup_log 截断 128");
        assert!(!d.reports.join("weekly.xlsx").exists(), "周报应被删掉");
        assert!(d.startup_log.exists(), "启动日志是截断不是删除");
        assert_eq!(file_len(&d.startup_log), 0);

        // ★ 业务表一条都没少
        assert_eq!(
            c.query_row("SELECT COUNT(*) FROM accounts", [], |r| r.get::<_, i64>(0)).unwrap(),
            before_accounts
        );
        assert_eq!(
            c.query_row("SELECT COUNT(*) FROM task_completions", [], |r| r.get::<_, i64>(0)).unwrap(),
            before_compl
        );
    }

    #[test]
    fn 清理孤儿只删没入库的文件() {
        let (_base, d) = tmp_dirs("clearorphan");
        let c = mem();
        write_file(&d.gallery.join("keep.jpg"), 100);
        write_file(&d.gallery.join("gone.jpg"), 200);
        c.execute(
            "INSERT INTO gallery_images (id,name,kind,storage_path,mime,created_at,updated_at) \
             VALUES ('g1','x','local','keep.jpg','image/jpeg',1,1)",
            [],
        )
        .unwrap();

        let rep = clear_dirs(&d, &c, &["gallery_orphan".to_string()]).unwrap();
        let r = &rep.results[0];
        assert!(r.ok);
        assert_eq!(r.removed, 1);
        assert_eq!(r.freed_bytes, 200);
        assert!(r.msg.contains("孤儿"), "回执必须写明删了什么: {}", r.msg);
        assert!(d.gallery.join("keep.jpg").exists(), "有库记录的文件绝不能被删");
        assert!(!d.gallery.join("gone.jpg").exists());
    }

    #[test]
    fn 单项失败不影响其它项() {
        let (_base, d) = tmp_dirs("partial");
        let c = mem();
        write_file(&d.reports.join("a.xlsx"), 10);
        let rep = clear_dirs(
            &d,
            &c,
            &[
                "no_such_item".to_string(),
                "reports".to_string(),
                "memory".to_string(),
            ],
        )
        .unwrap();
        assert_eq!(rep.results.len(), 3);
        assert!(!rep.results[0].ok, "未知项必须报失败，且不动任何文件");
        assert!(rep.results[0].msg.contains("未知"));
        assert!(rep.results[1].ok, "后面的项要照常执行");
        assert!(rep.results[2].ok, "内存缓存清理应成功");
        assert_eq!(rep.freed_bytes, 10);
    }

    #[test]
    fn 快照只保留最近五份并同步清掉失效登记() {
        let (_base, d) = tmp_dirs("backups");
        let c = mem();
        for i in 0..8 {
            let p = d.backups.join(format!("bk-{}.db", i));
            write_file(&p, 100);
            c.execute(
                "INSERT INTO backups (uuid,file_path,kind,created_at) VALUES (?1,?2,'pre_migration',?3)",
                rusqlite::params![format!("u{}", i), p.to_string_lossy(), 1000 + i],
            )
            .unwrap();
        }
        let rep = clear_dirs(&d, &c, &["backups".to_string()]).unwrap();
        let r = &rep.results[0];
        assert!(r.ok);
        assert_eq!(r.removed, 3, "8 份保留 5 份 → 删 3 份");
        assert_eq!(r.freed_bytes, 300);
        assert_eq!(
            c.query_row("SELECT COUNT(*) FROM backups", [], |x| x.get::<_, i64>(0)).unwrap(),
            5,
            "指向已删文件的登记行必须一起清掉，否则界面会列出不存在的恢复点"
        );
    }

    #[test]
    fn 公告原文只删没有被候选引用的行() {
        let c = mem();
        // 建一条源 + 一条游戏，满足外键
        c.execute(
            "INSERT INTO games (uuid,code,name_cn,created_at,updated_at) VALUES ('g1','g','游戏',1,1)",
            [],
        )
        .unwrap();
        c.execute(
            "INSERT INTO announcement_sources (uuid,game_id,name,url,created_at,updated_at) \
             VALUES ('s1',1,'s','http://x',1,1)",
            [],
        )
        .unwrap();
        for i in 0..3 {
            c.execute(
                "INSERT INTO announcement_raw (uuid,source_id,game_id,title,content,fetched_at) \
                 VALUES (?1,1,1,'t',?2,1)",
                rusqlite::params![format!("r{}", i), "x".repeat(1000)],
            )
            .unwrap();
        }
        // 第 1 条被候选引用 → 必须保留
        c.execute(
            "INSERT INTO announcement_candidates (uuid,raw_id,game_id,event_type,name,created_at) \
             VALUES ('c1',1,1,'activity','活动',1)",
            [],
        )
        .unwrap();

        let rep = scan_dirs(&Dirs::default(), &c);
        assert_eq!(item(&rep, "announcement_raw").count, 3);
        assert_eq!(item(&rep, "announcement_raw").risk, "careful");

        let out = clear_dirs(&Dirs::default(), &c, &["announcement_raw".to_string()]).unwrap();
        assert_eq!(out.results[0].removed, 2, "被候选引用的那一条必须留下");
        assert_eq!(
            c.query_row("SELECT COUNT(*) FROM announcement_raw", [], |x| x.get::<_, i64>(0)).unwrap(),
            1
        );
        assert_eq!(
            c.query_row("SELECT COUNT(*) FROM announcement_candidates", [], |x| x.get::<_, i64>(0)).unwrap(),
            1,
            "★ 候选是待确认的业务数据，绝不能被级联删掉"
        );
    }

    #[test]
    fn 清理成功后刷新上次清理时间() {
        let (_base, d) = tmp_dirs("stamp");
        let c = mem();
        write_file(&d.reports.join("a.xlsx"), 10);
        assert_eq!(
            crate::core::settings::get(&c, K_LAST).unwrap(),
            None,
            "初始没有清理时间"
        );
        clear_dirs(&d, &c, &["reports".to_string()]).unwrap();
        let last: i64 = crate::core::settings::get(&c, K_LAST)
            .unwrap()
            .unwrap()
            .parse()
            .unwrap();
        assert!(last > 0);
        // 全失败的一次清理不该把时间拨走
        crate::core::settings::set(&c, K_LAST, "123").unwrap();
        clear_dirs(&d, &c, &["no_such_item".to_string()]).unwrap();
        assert_eq!(
            crate::core::settings::get(&c, K_LAST).unwrap().unwrap(),
            "123",
            "一项都没清成功时不该刷新时间"
        );
    }

    #[test]
    fn 自动清理间隔越界被钳制() {
        let c = mem();
        autoclean_set(&c, true, -5).unwrap();
        assert_eq!(autoclean_get(&c).unwrap().interval_days, 0, "负数钳到 0");
        assert!(!autoclean_get(&c).unwrap().enabled, "间隔 0 = 关闭");

        autoclean_set(&c, true, 9999).unwrap();
        assert_eq!(autoclean_get(&c).unwrap().interval_days, INTERVAL_MAX);

        autoclean_set(&c, true, 7).unwrap();
        let cfg = autoclean_get(&c).unwrap();
        assert!(cfg.enabled);
        assert_eq!(cfg.interval_days, 7);
        assert_eq!(cfg.last_clean_ms, 0, "没清过时是 0");
        assert!(cfg.next_due_ms > 0, "从没清过 → 已到期");

        // 关掉开关 → 不排期
        autoclean_set(&c, false, 7).unwrap();
        assert_eq!(autoclean_get(&c).unwrap().next_due_ms, 0);
        assert!(!autoclean_get(&c).unwrap().enabled);
    }

    #[test]
    fn 下次到期时间等于上次清理加间隔() {
        let last = 1_700_000_000_000i64;
        assert_eq!(next_due(true, 7, last), last + 7 * DAY_MS);
        assert_eq!(next_due(false, 7, last), 0, "关闭 → 不排期");
        assert_eq!(next_due(true, 0, last), 0, "间隔 0 → 不排期");
    }

    #[test]
    fn 自动清理配置落在cacheauto前缀下且可被重置() {
        let c = mem();
        autoclean_set(&c, true, 3).unwrap();
        let rows = crate::core::settings::list(&c, Some(AUTOCLEAN_PREFIX)).unwrap();
        assert_eq!(rows.len(), 2, "enabled + interval_days 两行");
        assert!(rows.iter().all(|r| r.key.starts_with(AUTOCLEAN_PREFIX)));
        assert!(crate::core::settings::reset(&c, AUTOCLEAN_PREFIX).unwrap() >= 2);
        assert_eq!(autoclean_get(&c).unwrap().enabled, false, "重置后回到默认（关）");
    }

    #[test]
    fn 自动清理到点运行安全项且不碰careful项() {
        let (_base, d) = tmp_dirs("autorun");
        let c = mem();
        write_file(&d.reports.join("a.xlsx"), 10);
        write_file(&d.startup_log, 5);
        // 启用，间隔 7 天，从未清过（last=0）→ 已到期，应清
        autoclean_set(&c, true, 7).unwrap();
        assert_eq!(autoclean_get(&c).unwrap().last_clean_ms, 0);
        let ran = autoclean_run_if_due(&c, &d).unwrap();
        assert!(ran, "应已运行自动清理");
        assert!(!d.reports.join("a.xlsx").exists(), "安全项 reports 应被清");
        let last: i64 = crate::core::settings::get(&c, K_LAST)
            .unwrap()
            .unwrap()
            .parse()
            .unwrap();
        assert!(last > 0, "应刷新上次清理时间");
    }

    #[test]
    fn 自动清理失败项必须被挑出且不计入成功() {
        let ok = ClearResult { id: "logs".into(), ok: true, freed_bytes: 0, removed: 0, msg: String::new() };
        let noop = ClearResult { id: "reports".into(), ok: true, freed_bytes: 0, removed: 0, msg: "无脏可清".into() };
        let bad = ClearResult { id: "startup_log".into(), ok: false, freed_bytes: 0, removed: 0, msg: "权限不足".into() };
        let empty = ClearReport { results: vec![ok.clone(), noop.clone()], freed_bytes: 0 };
        assert!(autoclean_failed_items(&empty).is_empty(), "无需清理不等于失败");
        let mixed = ClearReport { results: vec![ok, noop, bad], freed_bytes: 0 };
        let f = autoclean_failed_items(&mixed);
        assert_eq!(f.len(), 1);
        assert!(f[0].contains("startup_log") && f[0].contains("权限不足"));
    }

    #[test]
    fn 自动清理单项失败时不推进排期() {
        let (_base, mut d) = tmp_dirs("autofail");
        // 把启动日志路径换成目录：OpenOptions 打开目录必失败 → clear_dirs 回执 ok=false
        std::fs::create_dir_all(&d.startup_log).unwrap();
        let c = mem();
        autoclean_set(&c, true, 7).unwrap();
        let r = autoclean_run_if_due(&c, &d);
        assert!(r.is_err(), "清理失败必须 Err，不能返回 Ok(true) 冒充成功");
        assert!(r.unwrap_err().contains("startup_log"));
        assert_eq!(
            crate::core::settings::get(&c, K_LAST).unwrap(),
            None,
            "失败时绝不推进排期，下个周期必须再试"
        );
    }

    #[test]
    fn 自动清理未启用不运行() {
        let (_base, d) = tmp_dirs("autonot");
        let c = mem();
        write_file(&d.reports.join("a.xlsx"), 10);
        // 默认就是关闭的
        let ran = autoclean_run_if_due(&c, &d).unwrap();
        assert!(!ran, "关闭状态不该运行");
        assert!(d.reports.join("a.xlsx").exists(), "文件不应被清");
    }

    #[test]
    fn 自动清理未到期不运行() {
        let (_base, d) = tmp_dirs("autowait");
        let c = mem();
        write_file(&d.reports.join("a.xlsx"), 10);
        autoclean_set(&c, true, 7).unwrap();
        // 先运行一次，把 last 拨到"现在"
        assert!(autoclean_run_if_due(&c, &d).unwrap());
        // 紧接着再调：now 还在同一瞬间，远未到 next_due（now+7天）→ 不该再跑
        let ran2 = autoclean_run_if_due(&c, &d).unwrap();
        assert!(!ran2, "未到期不该运行");
    }

    #[test]
    fn 内存缓存项体积恒为0且可被清() {
        let c = mem();
        let (_base, d) = tmp_dirs("mem");
        let rep = scan_dirs(&d, &c);
        let m = item(&rep, "memory");
        assert_eq!(m.bytes, 0, "内存缓存占磁盘 0 字节，不许凑数");
        assert!(m.note.contains("重启"), "note 必须说明重启即清: {}", m.note);
        assert!(m.count >= 0);
        let out = clear_dirs(&d, &c, &["memory".to_string()]).unwrap();
        assert!(out.results[0].ok);
        assert_eq!(out.results[0].freed_bytes, 0);
    }
}
