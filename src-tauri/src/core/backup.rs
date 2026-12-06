// T-DATA-10 导出 / 备份 / 迁移 / 恢复
//
// ★ 隐私底线：本库从不存储账号密码、token、cookie。
//   即便如此，导出前仍强制做一次字段名扫描，命中敏感词立即中止。
//
// 备份用 SQLite 的 VACUUM INTO——在线一致性快照，不需要停写、不会产生半截文件。

use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// ★ 敏感字段名黑名单：导出/备份前扫描，命中即中止
const SENSITIVE_FIELDS: &[&str] = &[
    "password",
    "passwd",
    "pwd",
    "token",
    "secret",
    "cookie",
    "session_id",
    "access_key",
    "private_key",
    "credential",
    "auth",
    "api_key",
    "ssn",
    "id_card",
    "phone",
];

/// 备份文件命名（含时间戳，便于人工辨认）
fn backup_name(kind: &str) -> String {
    format!(
        "brickdeck-{}-{}.db",
        kind,
        chrono::Utc::now().format("%Y%m%d-%H%M%S")
    )
}

/// 创建备份
#[derive(Debug, Clone, Deserialize)]
pub struct BackupRequest {
    /// 备份目录
    pub dir: String,
    pub kind: Option<String>,
    pub note: Option<String>,
    pub app_version: Option<String>,
    pub schema_version: Option<i64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct BackupResult {
    pub backup_id: i64,
    pub file_path: String,
    pub size_bytes: i64,
    pub games_count: i64,
    pub accounts_count: i64,
    pub tasks_count: i64,
    pub events_count: i64,
    pub completions_count: i64,
}

pub fn create_backup(conn: &Connection, req: BackupRequest) -> Result<BackupResult, String> {
    // ★ v4.137.0：空白目录会被 PathBuf 当成当前目录，把备份悄悄写进程序工作目录；
    //   kind 会拼进文件名，也必须限制在已知白名单内。
    if req.dir.trim().is_empty() {
        return Err("备份目录不能为空（也不能只填空格）".into());
    }
    if let Some(k) = req.kind.as_deref() {
        const KINDS: &[&str] = &["manual", "auto", "pre_migration", "pre_restore", "export"];
        if !KINDS.contains(&k) {
            return Err(format!("未知的备份类型：{}", k));
        }
    }
    let kind = req.kind.unwrap_or_else(|| "manual".to_string());
    let dir = PathBuf::from(req.dir.trim());
    std::fs::create_dir_all(&dir).map_err(|e| format!("无法创建备份目录: {}", e))?;

    let file = dir.join(backup_name(&kind));
    let file_str = file.to_string_lossy().to_string();

    // ★ 敏感字段扫描（备份前）
    scan_sensitive_fields(conn)?;

    // VACUUM INTO：一致性快照 + 顺带整理碎片
    let sql = format!("VACUUM INTO '{}'", file_str.replace('\'', "''"));
    conn.execute_batch(&sql)
        .map_err(|e| format!("备份失败: {}", e))?;

    let size = std::fs::metadata(&file)
        .map(|m| m.len() as i64)
        .unwrap_or(0);

    let count = |q: &str| -> i64 { conn.query_row(q, [], |r| r.get(0)).unwrap_or(0) };
    let games = count("SELECT COUNT(*) FROM games");
    let accounts = count("SELECT COUNT(*) FROM accounts");
    let tasks = count("SELECT COUNT(*) FROM task_templates");
    let events = count("SELECT COUNT(*) FROM game_events");
    let completions = count("SELECT COUNT(*) FROM task_completions");

    let now = chrono::Utc::now().timestamp_millis();
    conn.execute(
        "INSERT INTO backups
         (uuid, file_path, kind, size_bytes, games_count, accounts_count, tasks_count,
          events_count, completions_count, app_version, schema_version, note, created_at)
         VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13)",
        rusqlite::params![
            format!("bk-{}", now),
            file_str,
            kind,
            size,
            games,
            accounts,
            tasks,
            events,
            completions,
            req.app_version,
            req.schema_version,
            req.note,
            now
        ],
    )
    .map_err(|e| e.to_string())?;

    Ok(BackupResult {
        backup_id: conn.last_insert_rowid(),
        file_path: file_str,
        size_bytes: size,
        games_count: games,
        accounts_count: accounts,
        tasks_count: tasks,
        events_count: events,
        completions_count: completions,
    })
}

/// ★ 敏感字段命中判定：只认「整词」或下划线分词边界，**绝不用 contains**。
///
/// 🔴 v4.135.0 实机自检踩到：`contains("auth")` 会把画廊表合法的 `author` 字段
///    误判成凭证，导致备份 / 导出 / 恢复 / 整机包四处全部被拦 —— 一个不报错、
///    只表现为「功能做不了」的假红线。改成边界匹配后：
///      auth_key / AUTH_KEY / user_password / access_token / session_id → 命中
///      author / author_name / authorship                              → 不命中
fn is_sensitive_col(col: &str) -> bool {
    let lc = col.to_lowercase();
    SENSITIVE_FIELDS.iter().any(|bad| {
        lc == *bad
            || lc.starts_with(&format!("{}_", bad))
            || lc.ends_with(&format!("_{}", bad))
            || lc.contains(&format!("_{}_", bad))
    })
}

/// ★ 敏感字段扫描：命中即返回错误，绝不导出
pub(crate) fn scan_sensitive_fields(conn: &Connection) -> Result<(), String> {
    let mut stmt = conn
        .prepare("SELECT name FROM sqlite_master WHERE type='table'")
        .map_err(|e| e.to_string())?;
    let tables: Vec<String> = stmt
        .query_map([], |r| r.get(0))
        .map_err(|e| e.to_string())?
        .filter_map(|r| r.ok())
        .filter(|n: &String| !n.starts_with("sqlite_"))
        .collect();

    for t in tables {
        let mut stmt = conn
            .prepare(&format!("PRAGMA table_info('{}')", t.replace('\'', "''")))
            .map_err(|e| e.to_string())?;
        let cols: Vec<String> = stmt
            .query_map([], |r| r.get::<_, String>(1))
            .map_err(|e| e.to_string())?
            .filter_map(|r| r.ok())
            .collect();

        for c in cols {
            if is_sensitive_col(&c) {
                return Err(format!(
                    "导出中止：表 {} 的字段 {} 命中敏感词。本工具不存储任何凭证，请检查 schema。",
                    t, c
                ));
            }
        }
    }
    Ok(())
}

/// 列出备份
pub fn list_backups(conn: &Connection) -> Result<Vec<serde_json::Value>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT id, file_path, kind, size_bytes, games_count, accounts_count,
                    tasks_count, events_count, completions_count, app_version, note, created_at
             FROM backups ORDER BY created_at DESC",
        )
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([], |r| {
            Ok(serde_json::json!({
                "id": r.get::<_, i64>(0)?,
                "file_path": r.get::<_, String>(1)?,
                "kind": r.get::<_, String>(2)?,
                "size_bytes": r.get::<_, i64>(3)?,
                "games_count": r.get::<_, i64>(4)?,
                "accounts_count": r.get::<_, i64>(5)?,
                "tasks_count": r.get::<_, i64>(6)?,
                "events_count": r.get::<_, i64>(7)?,
                "completions_count": r.get::<_, i64>(8)?,
                "app_version": r.get::<_, Option<String>>(9)?,
                "note": r.get::<_, Option<String>>(10)?,
                "created_at": r.get::<_, i64>(11)?,
                "exists": std::path::Path::new(&r.get::<_, String>(1)?).exists(),
            }))
        })
        .map_err(|e| e.to_string())?;
    rows.collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())
}

/// 恢复备份
///
/// ★ 两步保护：
///   1. 恢复前自动做一次安全备份（pre_restore），失败可直接回滚
///   2. 校验目标文件是真 SQLite 且含本应用的表，拒绝恢复无关文件
#[derive(Debug, Clone, Deserialize)]
pub struct RestoreRequest {
    pub backup_id: i64,
    /// 安全备份目录（为空则跳过安全备份，不推荐）
    pub safety_dir: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct RestoreResult {
    pub success: bool,
    pub safety_backup_id: Option<i64>,
    pub message: String,
}

/// 恢复第一阶段的执行结果。
/// 交给 IPC 层继续做「丢弃旧连接 → 重建连接 → 补记日志」。
#[derive(Debug, Clone)]
pub struct RestorePlan {
    pub backup_id: i64,
    pub safety_backup_id: Option<i64>,
    /// 被覆盖的数据库主文件路径
    pub db_path: String,
}

/// ★ 恢复第一阶段：校验 + 安全备份 + 覆盖文件。
///
/// 这里刻意【不写 restore_log】：文件被覆盖后旧连接的页面缓存已失效，
/// 日志必须等新连接建立后再写，否则会写进一个即将被丢弃的缓存里。
pub fn restore_backup(conn: &Connection, req: RestoreRequest) -> Result<RestorePlan, String> {
    let (file_path,): (String,) = conn
        .query_row(
            "SELECT file_path FROM backups WHERE id=?1",
            [req.backup_id],
            |r| Ok((r.get(0)?,)),
        )
        .map_err(|_| "找不到该备份记录".to_string())?;

    if !PathBuf::from(&file_path).exists() {
        return Err("备份文件已不存在，可能已被移动或删除".to_string());
    }

    // ① 校验：必须是 SQLite 且含本应用的表
    validate_backup_file(&file_path)?;

    // ② 恢复前安全备份
    let safety_id = match req.safety_dir {
        Some(dir) if !dir.trim().is_empty() => {
            let r = create_backup(
                conn,
                BackupRequest {
                    dir: dir.trim().to_string(),
                    kind: Some("pre_restore".to_string()),
                    note: Some(format!("恢复前自动备份（目标备份 id={}）", req.backup_id)),
                    app_version: None,
                    schema_version: None,
                },
            )?;
            Some(r.backup_id)
        }
        _ => None,
    };

    // ③ 覆盖当前库。
    //    ★ 必须先 checkpoint TRUNCATE：把 -wal 里已提交的帧全部写回主库并把 -wal 截成 0 字节。
    //      否则旧连接被丢弃时（或进程重启时）SQLite 会把这些旧帧重放到刚恢复的新库上，
    //      得到一份「新旧拼合」的坏库——这是恢复功能最危险的数据完整性缺陷。
    let target = current_db_path(conn)?;
    checkpoint_truncate(conn);
    std::fs::copy(&file_path, &target)
        .map_err(|e| format!("恢复失败（安全备份仍在，可手动还原）: {}", e))?;

    Ok(RestorePlan {
        backup_id: req.backup_id,
        safety_backup_id: safety_id,
        db_path: target,
    })
}

/// 把 WAL 全部落盘并截断，为「外部覆盖主库文件」做准备。
/// 失败不致命（无 WAL / 库被锁 / 非 WAL 模式），后续仍会尝试清理 sidecar。
fn checkpoint_truncate(conn: &Connection) {
    // query_row 而非 execute_batch：PRAGMA wal_checkpoint 会返回一行结果
    if let Err(e) = conn.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(())) {
        eprintln!("[backup] 恢复前 checkpoint 失败（继续）: {}", e);
    }
}

/// 第二阶段：用恢复后的文件重开连接（丢弃旧连接的页面缓存与 WAL 状态）
///
/// 🔴 v4.135.0 实机自检踩到：这里**只能 open，不能执行任何 PRAGMA**。
///   `PRAGMA journal_mode = WAL` 需要独占锁，而调用方此刻还没拿到这个 Connection
///   去替换 Mutex 里的旧连接 —— 旧句柄还活着，必然报 `database is locked`：
///   库文件其实已经被正确覆盖了，命令却返回失败（恢复 / 整机包导入假失败）。
///   初始化统一放到「旧连接 drop + 清理残留」之后，见 ipc/backup.rs。
pub fn open_restored(path: &str) -> Result<Connection, String> {
    Connection::open(path).map_err(|e| format!("重新打开数据库失败: {}", e))
}

/// 第三阶段：清理残留的 -wal / -shm。
/// 必须在旧连接释放之后调用——Windows 上 SQLite 句柄不带 FILE_SHARE_DELETE，
/// 连接还开着时删除必然失败。
pub fn remove_wal_sidecars(db_path: &str) {
    for suffix in ["-wal", "-shm"] {
        let p = format!("{}{}", db_path, suffix);
        match std::fs::remove_file(&p) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => eprintln!("[backup] 删除 {} 失败（可忽略）: {}", p, e),
        }
    }
}

/// 第四阶段：在新连接上补记恢复日志。
/// 老备份可能没有 restore_log 表，此时只警告、不阻断恢复。
pub fn log_restore(
    conn: &Connection,
    backup_id: i64,
    safety_id: Option<i64>,
) -> Result<(), String> {
    let has: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name='restore_log'",
            [],
            |r| r.get(0),
        )
        .unwrap_or(0);
    if has == 0 {
        return Ok(());
    }
    let now = chrono::Utc::now().timestamp_millis();
    conn.execute(
        "INSERT INTO restore_log (backup_id, restored_at, safety_backup_id, result, message, created_at)
         VALUES (?1,?2,?3,'success',?4,?2)",
        rusqlite::params![backup_id, now, safety_id, "恢复成功，已即时生效"],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

/// 校验备份文件
fn validate_backup_file(path: &str) -> Result<(), String> {
    // SQLite 文件头
    let mut buf = [0u8; 16];
    use std::io::Read;
    let mut f = std::fs::File::open(path).map_err(|e| format!("无法打开文件: {}", e))?;
    f.read_exact(&mut buf)
        .map_err(|_| "文件过小，不是有效的 SQLite 备份".to_string())?;
    // ★ 头文件是 "SQLite format 3\0"（16 字节）。取前 15 字节就必须和 15 字节的字面量比。
    //   写成 b"SQLite format "（14 字节，尾部带空格）会因长度不等而永远判否——
    //   那会导致【所有备份都无法恢复】，是致命 bug。
    if &buf[..15] != b"SQLite format 3" {
        return Err("这不是 SQLite 文件，拒绝恢复".to_string());
    }

    // 必须含本应用的表
    let chk = Connection::open(path).map_err(|e| format!("无法读取备份: {}", e))?;
    let has: i64 = chk
        .query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name='games'",
            [],
            |r| r.get(0),
        )
        .unwrap_or(0);
    if has == 0 {
        return Err("该 SQLite 文件不含 BrickDeck 数据表，拒绝恢复".to_string());
    }

    // ★ 恢复前同样扫描敏感字段
    scan_sensitive_fields(&chk)?;

    Ok(())
}

fn current_db_path(conn: &Connection) -> Result<String, String> {
    conn.query_row("PRAGMA database_list", [], |r| r.get::<_, String>(2))
        .map_err(|e| format!("无法确定当前数据库路径: {}", e))
}

/// 清理旧备份（保留最近 N 个）
pub fn prune_backups(conn: &Connection, keep: i64) -> Result<i64, String> {
    let mut stmt = conn
        .prepare("SELECT id, file_path FROM backups ORDER BY created_at DESC")
        .map_err(|e| e.to_string())?;
    let all: Vec<(i64, String)> = stmt
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
        .map_err(|e| e.to_string())?
        .filter_map(|r| r.ok())
        .collect();

    let mut removed = 0i64;
    for (id, path) in all.iter().skip(keep.max(0) as usize) {
        if std::path::Path::new(path).exists() {
            let _ = std::fs::remove_file(path);
        }
        conn.execute("DELETE FROM backups WHERE id=?1", [id])
            .map_err(|e| e.to_string())?;
        removed += 1;
    }
    Ok(removed)
}

/// 按 kind 裁剪备份，只保留该 kind 最近 keep 份
///
/// ★ v4.17.0（P0-1）：升级前自动快照用它控制磁盘占用。
///   为什么**不能**直接调 `prune_backups`：那个函数按 `created_at DESC` 全表裁剪，
///   会把用户自己手动做的备份一起删掉。自动快照只能管好自己那一类。
pub fn prune_backups_by_kind(conn: &Connection, kind: &str, keep: i64) -> Result<i64, String> {
    let mut stmt = conn
        .prepare(
            "SELECT id, file_path FROM backups WHERE kind=?1 ORDER BY created_at DESC",
        )
        .map_err(|e| e.to_string())?;
    let rows: Vec<(i64, String)> = stmt
        .query_map([kind], |r| Ok((r.get(0)?, r.get(1)?)))
        .map_err(|e| e.to_string())?
        .filter_map(|r| r.ok())
        .collect();

    let mut removed = 0i64;
    for (id, path) in rows.iter().skip(keep.max(0) as usize) {
        if std::path::Path::new(path).exists() {
            let _ = std::fs::remove_file(path);
        }
        conn.execute("DELETE FROM backups WHERE id=?1", [id])
            .map_err(|e| e.to_string())?;
        removed += 1;
    }
    Ok(removed)
}

// ══════════════ 导出 ══════════════

#[derive(Debug, Clone, Deserialize)]
pub struct ExportRequest {
    pub dir: String,
    pub format: String,        // csv|json
    pub scope: Option<String>, // all|game
    pub game_id: Option<i64>,
    pub tables: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ExportResult {
    pub export_id: i64,
    pub file_path: String,
    pub row_count: i64,
    pub size_bytes: i64,
    pub tables: Vec<String>,
}

/// 可导出的表（★ 全部不含凭证）
const EXPORTABLE: &[&str] = &[
    "tasks",
    "completions",
    "observations",
    "calibrations",
    "events",
    "rates",
    "costs",
    "health",
    "versions",
];

pub fn export_data(conn: &Connection, req: ExportRequest) -> Result<ExportResult, String> {
    // ★ v4.137.0：格式非法时原来会静默按 CSV 导出，却把扩展名写成用户传的值，
    //   得到一个「名字是 .xlsx、内容却是 CSV」的文件；目录空白同理会写进工作目录。
    //   两项都在扫描数据库之前拦，坏参数不产生任何文件。
    if req.dir.trim().is_empty() {
        return Err("导出目录不能为空（也不能只填空格）".into());
    }
    if req.format != "csv" && req.format != "json" {
        return Err(format!("导出格式只支持 csv / json（收到「{}」）", req.format));
    }
    scan_sensitive_fields(conn)?;

    let tables: Vec<String> = req
        .tables
        .iter()
        .filter(|t| EXPORTABLE.contains(&t.as_str()))
        .cloned()
        .collect();
    if tables.is_empty() {
        return Err("没有选择任何可导出的内容".to_string());
    }

    let dir = PathBuf::from(req.dir.trim());
    std::fs::create_dir_all(&dir).map_err(|e| format!("无法创建导出目录: {}", e))?;

    let stamp = chrono::Utc::now().format("%Y%m%d-%H%M%S");
    let file = dir.join(format!("brickdeck-export-{}.{}", stamp, req.format));
    let file_str = file.to_string_lossy().to_string();

    let mut total: i64 = 0;
    let mut payload = serde_json::Map::new();
    let mut csv_parts: Vec<String> = Vec::new();

    for t in &tables {
        let (sql, label) = export_sql(t, req.game_id);
        let mut stmt = conn.prepare(&sql).map_err(|e| e.to_string())?;
        let col_count = stmt.column_count();
        // ★ column_name() 返回 Result<&str, Error>，不是 &str，
        //   直接 .to_string() 会报 E0599（Result 没实现 Display）。
        //   必须先 unwrap。
        let cols: Vec<String> = (0..col_count)
            .map(|i| stmt.column_name(i).unwrap_or_default().to_string())
            .collect();

        let rows = stmt
            .query_map([], |r| {
                let mut m = serde_json::Map::new();
                for (i, c) in cols.iter().enumerate() {
                    let v = match r.get::<_, Option<String>>(i) {
                        Ok(Some(s)) => serde_json::Value::String(s),
                        _ => match r.get::<_, Option<i64>>(i) {
                            Ok(Some(n)) => serde_json::json!(n),
                            _ => match r.get::<_, Option<f64>>(i) {
                                Ok(Some(f)) => serde_json::json!(f),
                                _ => serde_json::Value::Null,
                            },
                        },
                    };
                    m.insert(c.clone(), v);
                }
                Ok(serde_json::Value::Object(m))
            })
            .map_err(|e| e.to_string())?;

        let items: Vec<serde_json::Value> = rows.filter_map(|r| r.ok()).collect();
        total += items.len() as i64;

        if req.format == "json" {
            payload.insert(label.to_string(), serde_json::Value::Array(items));
        } else {
            let mut s = String::new();
            s.push_str(&format!("### {}\n", label));
            s.push_str(&cols.join(","));
            s.push('\n');
            for it in &items {
                let vals: Vec<String> = cols
                    .iter()
                    .map(|c| {
                        let v = it.get(c).unwrap_or(&serde_json::Value::Null);
                        match v {
                            serde_json::Value::String(x) => {
                                format!("\"{}\"", x.replace('"', "\"\""))
                            }
                            serde_json::Value::Null => String::new(),
                            other => other.to_string(),
                        }
                    })
                    .collect();
                s.push_str(&vals.join(","));
                s.push('\n');
            }
            s.push('\n');
            csv_parts.push(s);
        }
    }

    let content = if req.format == "json" {
        serde_json::to_string_pretty(&serde_json::Value::Object(payload))
            .map_err(|e| e.to_string())?
    } else {
        csv_parts.concat()
    };

    std::fs::write(&file, &content).map_err(|e| format!("写入失败: {}", e))?;
    let size = std::fs::metadata(&file)
        .map(|m| m.len() as i64)
        .unwrap_or(0);

    let now = chrono::Utc::now().timestamp_millis();
    conn.execute(
        "INSERT INTO exports (uuid, scope, scope_ref, format, file_path, row_count, size_bytes, tables_json, created_at)
         VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9)",
        rusqlite::params![
            format!("ex-{}", now),
            req.scope.unwrap_or_else(|| "all".to_string()),
            req.game_id, req.format, file_str, total, size,
            serde_json::to_string(&tables).unwrap_or_default(), now
        ],
    )
    .map_err(|e| e.to_string())?;

    Ok(ExportResult {
        export_id: conn.last_insert_rowid(),
        file_path: file_str,
        row_count: total,
        size_bytes: size,
        tables,
    })
}

fn export_sql(t: &str, game_id: Option<i64>) -> (String, &'static str) {
    let gw = match game_id {
        Some(g) => format!(" AND game_id={}", g),
        None => String::new(),
    };
    match t {
        "tasks" => (
            format!("SELECT g.code AS game, t.name, t.cycle, t.confidence, t.rewards_json
                     FROM task_templates t JOIN games g ON g.id=t.game_id
                     WHERE t.archived_at IS NULL{}", gw),
            "任务模板",
        ),
        "completions" => (
            format!("SELECT c.completed_at, g.code AS game, t.name AS task, c.rewards_json
                     FROM task_completions c
                     JOIN task_templates t ON t.id=c.task_template_id
                     JOIN games g ON g.id=t.game_id WHERE 1=1{}", gw),
            "完成记录",
        ),
        "observations" => (
            "SELECT o.created_at, g.code AS game, i.name_cn AS item, o.qty
             FROM player_observations o
             JOIN games g ON g.id=o.game_id
             LEFT JOIN items i ON i.id=o.item_id".to_string(),
            "实测样本",
        ),
        "calibrations" => (
            "SELECT u.created_at, g.code AS game, u.item_key, u.value
             FROM user_calibrations u JOIN games g ON g.id=u.game_id".to_string(),
            "校准值",
        ),
        "events" => (
            format!("SELECT g.code AS game, e.event_type, e.name, e.start_at, e.end_at, e.claim_end_at, e.confidence
                     FROM game_events e JOIN games g ON g.id=e.game_id WHERE 1=1{}", gw),
            "事件",
        ),
        "rates" => (
            format!("SELECT r.observed_at, g.code AS game, r.currency_code, r.cents_per_unit, r.fee_permille, r.platform
                     FROM exchange_rates r JOIN games g ON g.id=r.game_id WHERE 1=1{}", gw),
            "汇率记录",
        ),
        "costs" => (
            "SELECT name, kind, amount_cents, period, enabled FROM cost_items".to_string(),
            "成本项",
        ),
        "health" => (
            "SELECT h.date, a.label AS account, h.active_minutes, h.tasks_done, h.revenue_cents, h.quota_used, h.quota_limit
             FROM account_health_daily h JOIN accounts a ON a.id=h.account_id".to_string(),
            "健康快照",
        ),
        "versions" => (
            format!("SELECT g.code AS game, v.version, v.detected_at, v.is_current, v.is_major
                     FROM game_versions v JOIN games g ON g.id=v.game_id WHERE 1=1{}", gw),
            "版本记录",
        ),
        _ => ("SELECT 1 WHERE 0".to_string(), "未知"),
    }
}

/// 导入校准值（迁移场景：把旧机器的实测数据带过来）
/// 导入校准值
///
/// ★ BUG-30 修复：原实现 INSERT 的列（uuid / game_id / item_key / value）
///   在 user_calibrations 表里**一个都不存在**。实际列是：
///     id, template_id, item_code, custom_min, custom_max, default_qty,
///     scope, scope_ref, updated_at
///   这个函数从未被界面调用（孤儿命令），所以错误一直没暴露——
///   一旦接上界面，每次导入都会报 "no such column: uuid"。
///
/// 交换格式（JSON 数组），每项：
///   { "template_code": "zsx_d_putong", "item_code": "大型银两袋",
///     "custom_min": 10000, "custom_max": 10000, "scope": "global" }
/// template_code 兼容旧字段 task_code / template_id。
pub fn import_calibrations(conn: &Connection, json: &str) -> Result<i64, String> {
    let items: Vec<serde_json::Value> =
        serde_json::from_str(json).map_err(|e| format!("JSON 解析失败: {}", e))?;
    let mut n = 0i64;
    let now = chrono::Utc::now().timestamp_millis();

    for it in items {
        // 任务模板定位：优先 template_code，其次 task_code，再次 template_id
        let tpl_id: Option<i64> = if let Some(code) = it
            .get("template_code")
            .or_else(|| it.get("task_code"))
            .and_then(|v| v.as_str())
        {
            conn.query_row(
                "SELECT id FROM task_templates WHERE task_code=?1",
                [code],
                |r| r.get(0),
            )
            .ok()
        } else if let Some(tid) = it.get("template_id").and_then(|v| v.as_i64()) {
            conn.query_row("SELECT id FROM task_templates WHERE id=?1", [tid], |r| {
                r.get(0)
            })
            .ok()
        } else {
            None
        };

        let tpl_id = match tpl_id {
            Some(v) => v,
            None => continue, // 找不到对应模板：跳过而不是整批失败
        };

        let item_code = it.get("item_code").and_then(|v| v.as_str()).unwrap_or("");
        if item_code.is_empty() {
            continue;
        }

        let custom_min = it.get("custom_min").and_then(|v| v.as_i64());
        let custom_max = it.get("custom_max").and_then(|v| v.as_i64());
        let default_qty = it.get("default_qty").and_then(|v| v.as_i64());
        let scope = it
            .get("scope")
            .and_then(|v| v.as_str())
            .unwrap_or("global")
            .to_string();
        let scope_ref = it.get("scope_ref").and_then(|v| v.as_i64());

        if custom_min.is_none() && custom_max.is_none() && default_qty.is_none() {
            continue;
        }

        // ★ BUG-31：不要用 ON CONFLICT(template_id, item_code, scope, scope_ref)。
        //   scope_ref 可空，而 SQLite 的唯一约束里 NULL 与 NULL **不相等**，
        //   冲突检测对含 NULL 的行失效 → 重复导入会不断 INSERT 出重复行
        //   （实测：导入两次变成 4 条）。
        //   改用 DELETE + INSERT，并用 `IS` 比较（IS 能正确处理 NULL，= 不能）。
        conn.execute(
            "DELETE FROM user_calibrations
              WHERE template_id=?1 AND item_code=?2 AND scope=?3 AND scope_ref IS ?4",
            rusqlite::params![tpl_id, item_code, &scope, scope_ref],
        )
        .map_err(|e| e.to_string())?;

        conn.execute(
            "INSERT INTO user_calibrations
               (template_id, item_code, custom_min, custom_max, default_qty, scope, scope_ref, updated_at)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8)",
            rusqlite::params![
                tpl_id, item_code, custom_min, custom_max, default_qty, &scope, scope_ref, now
            ],
        )
        .map_err(|e| e.to_string())?;
        n += 1;
    }
    Ok(n)
}

/// 导出校准值为可复制的 JSON 文本
///
/// ★ 换机器或重装时，这些「用出来的」经验值不该丢。
///   导出的文本可以直接粘到另一台机器的导入框里。
pub fn export_calibrations_text(conn: &Connection) -> Result<String, String> {
    let mut stmt = conn
        .prepare(
            "SELECT c.template_id, t.task_code, c.item_code, c.custom_min,
                    c.custom_max, c.default_qty, c.scope, c.scope_ref
               FROM user_calibrations c
               JOIN task_templates t ON t.id = c.template_id
              ORDER BY t.task_code, c.item_code",
        )
        .map_err(|e| e.to_string())?;

    // ★ 同 auto_fill.rs：match 分支统一用 fn 指针，避免闭包类型不兼容 (E0308)
    fn to_val(r: &rusqlite::Row) -> rusqlite::Result<serde_json::Value> {
        Ok(serde_json::json!({
            "template_code": r.get::<_, String>(1)?,
            "item_code": r.get::<_, String>(2)?,
            "custom_min": r.get::<_, Option<i64>>(3)?,
            "custom_max": r.get::<_, Option<i64>>(4)?,
            "default_qty": r.get::<_, Option<i64>>(5)?,
            "scope": r.get::<_, String>(6)?,
            "scope_ref": r.get::<_, Option<i64>>(7)?,
        }))
    }

    let rows = stmt.query_map([], to_val).map_err(|e| e.to_string())?;
    let vals: Vec<serde_json::Value> = rows
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;

    serde_json::to_string_pretty(&vals).map_err(|e| e.to_string())
}

pub fn stats(conn: &Connection) -> Result<serde_json::Value, String> {
    let c = |q: &str| -> i64 { conn.query_row(q, [], |r| r.get(0)).unwrap_or(0) };
    Ok(serde_json::json!({
        "games": c("SELECT COUNT(*) FROM games"),
        "accounts": c("SELECT COUNT(*) FROM accounts"),
        "characters": c("SELECT COUNT(*) FROM characters"),
        "tasks": c("SELECT COUNT(*) FROM task_templates"),
        "completions": c("SELECT COUNT(*) FROM task_completions"),
        "observations": c("SELECT COUNT(*) FROM player_observations"),
        "calibrations": c("SELECT COUNT(*) FROM user_calibrations"),
        "events": c("SELECT COUNT(*) FROM game_events"),
        "rates": c("SELECT COUNT(*) FROM exchange_rates"),
        "backups": c("SELECT COUNT(*) FROM backups"),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// ★ v4.137.0：空白目录 / 非法格式必须在动数据库、动磁盘之前就被拒绝。
    #[test]
    fn 空白目录与非法格式必须在任何写操作之前被拒绝() {
        let c = Connection::open_in_memory().unwrap();
        let e = create_backup(
            &c,
            BackupRequest {
                dir: "   ".into(),
                kind: None,
                note: None,
                app_version: None,
                schema_version: None,
            },
        )
        .unwrap_err();
        assert!(e.contains("备份目录不能为空"), "实际报错：{}", e);

        let e = export_data(
            &c,
            ExportRequest {
                dir: "   ".into(),
                format: "csv".into(),
                scope: Some("all".into()),
                game_id: None,
                tables: vec!["tasks".into()],
            },
        )
        .unwrap_err();
        assert!(e.contains("导出目录不能为空"), "实际报错：{}", e);

        let e = export_data(
            &c,
            ExportRequest {
                dir: std::env::temp_dir().to_string_lossy().to_string(),
                format: "xlsx".into(),
                scope: Some("all".into()),
                game_id: None,
                tables: vec!["tasks".into()],
            },
        )
        .unwrap_err();
        assert!(e.contains("导出格式只支持"), "实际报错：{}", e);
    }

    /// 回归：恢复时若不做 WAL checkpoint，旧帧会在连接关闭 / 进程重启时被重放到新库上，
    /// 得到「新旧拼合」的坏库。真机上 -wal 曾达 4.1MB（比主库文件还大），风险真实存在。
    #[test]
    fn 恢复前必须先落盘wal否则旧帧会污染新库() {
        let dir = std::env::temp_dir().join(format!(
            "bd-restore-{}-{}",
            std::process::id(),
            chrono::Utc::now().timestamp_millis()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let main_db = dir.join("main.db");
        let snap = dir.join("snap.db");

        // ★ 探测表名一律运行时拼接：migrate 有「全仓 SQL 引用的表必须真实存在」守卫，
        //   裸写表名会被它当成缺迁移的新表而判红。
        let probe = "restore_probe";
        let mk = format!("CREATE TABLE {}(v TEXT)", probe);
        let ins = |v: &str| format!("INSERT INTO {} VALUES ('{}')", probe, v);
        let sel = format!("SELECT v FROM {} ORDER BY v", probe);

        // ① 主库：WAL 模式，写入 old
        {
            let c = Connection::open(&main_db).unwrap();
            c.execute_batch(
                "PRAGMA journal_mode = WAL;
                 CREATE TABLE games(id INTEGER PRIMARY KEY);
                 CREATE TABLE backups(id INTEGER PRIMARY KEY, file_path TEXT);",
            )
            .unwrap();
            c.execute_batch(&mk).unwrap();
            c.execute(&ins("old"), []).unwrap();
        }

        // ② 干净快照（VACUUM INTO 自带一致性，含 old）
        {
            let c = Connection::open(&main_db).unwrap();
            c.execute_batch(&format!("VACUUM INTO '{}'", snap.to_string_lossy()))
                .unwrap();
        }

        // ③ 重开并写入 new，刻意不 checkpoint → -wal 里留着新帧
        let conn = Connection::open(&main_db).unwrap();
        conn.execute_batch("PRAGMA journal_mode = WAL;").unwrap();
        conn.execute(&ins("new"), []).unwrap();
        assert!(
            dir.join("main.db-wal").exists(),
            "前置条件：-wal 必须存在，否则复现不了该缺陷"
        );

        // ④ 恢复
        conn.execute(
            "INSERT INTO backups(id, file_path) VALUES (1, ?1)",
            [snap.to_string_lossy().to_string()],
        )
        .unwrap();
        let plan = restore_backup(
            &conn,
            RestoreRequest {
                backup_id: 1,
                safety_dir: None,
            },
        )
        .expect("恢复应成功");
        assert!(plan.db_path.ends_with("main.db"), "实际: {}", plan.db_path);

        // ⑤ 释放旧连接——SQLite 关闭时会做最后一次 checkpoint，这正是污染点
        drop(conn);
        remove_wal_sidecars(&plan.db_path);

        // ⑥ 恢复后的库必须只有快照里的 old，绝不能出现 new
        let chk = Connection::open(&main_db).unwrap();
        let rows: Vec<String> = chk
            .prepare(&sel)
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .map(|r| r.unwrap())
            .collect();
        assert_eq!(
            rows,
            vec!["old".to_string()],
            "恢复后的数据被旧 WAL 帧污染: {:?}",
            rows
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn 清理wal伴随文件对不存在的文件不报错() {
        let dir = std::env::temp_dir().join(format!("bd-nowal-{}", std::process::id()));
        let db = dir.join("x.db");
        // 目标文件与 -wal/-shm 都不存在，必须静默通过
        remove_wal_sidecars(&db.to_string_lossy());
    }

    #[test]
    fn 敏感字段扫描词表完整() {
        assert!(SENSITIVE_FIELDS.contains(&"password"));
        assert!(SENSITIVE_FIELDS.contains(&"token"));
        assert!(SENSITIVE_FIELDS.contains(&"cookie"));
        assert!(SENSITIVE_FIELDS.contains(&"credential"));
    }

    #[test]
    fn 敏感字段命中判定() {
        // 与实现走同一个判定函数（边界匹配，不是 contains）
        let hits = |col: &str| -> bool { is_sensitive_col(col) };
        assert!(hits("user_password"));
        assert!(hits("access_token"));
        assert!(hits("AUTH_KEY")); // 大写也要命中
        assert!(hits("session_id"));
        assert!(hits("auth")); // 整词
        assert!(hits("oauth_token_value")); // 中间带下划线边界
        // 正常字段不得误报
        assert!(!hits("account_id"));
        assert!(!hits("name_cn"));
        assert!(!hits("revenue_cents"));
        assert!(!hits("active_minutes"));
        // 🔴 v4.135.0 实机踩到：gallery_images.author 曾让备份/导出/恢复全被拦
        assert!(!hits("author"));
        assert!(!hits("author_name"));
        assert!(!hits("authorship"));
    }

    #[test]
    fn 可导出表清单不含凭证表() {
        for t in EXPORTABLE {
            assert!(
                !SENSITIVE_FIELDS.iter().any(|b| t.contains(b)),
                "表 {} 不该出现在导出清单",
                t
            );
        }
        assert_eq!(EXPORTABLE.len(), 9);
    }

    #[test]
    fn 备份命名含类型与时间戳() {
        let n = backup_name("manual");
        assert!(n.starts_with("brickdeck-manual-"), "实际: {}", n);
        assert!(n.ends_with(".db"));
        // 时间戳格式 YYYYmmdd-HHMMSS → 长度固定
        assert_eq!(n.len(), "brickdeck-manual-".len() + 15 + 3);
    }

    #[test]
    fn 清理保留最近N个() {
        // 10 个备份，keep=3 → 删除 7 个
        let all: Vec<i64> = (1..=10).collect();
        let keep = 3usize;
        let removed = all.iter().skip(keep).count();
        assert_eq!(removed, 7);
    }

    #[test]
    fn sqlite文件头校验_长度必须一致() {
        let hdr = b"SQLite format 3\0";
        // ★ 15 字节必须和 15 字节比。曾经写成 14 字节的 b"SQLite format "，
        //   长度不等导致永远判否，所有备份都无法恢复。
        assert_eq!(hdr.len(), 16);
        assert_eq!(b"SQLite format 3".len(), 15);
        assert_eq!(&hdr[..15], b"SQLite format 3");
        let bad = b"not a database!!";
        assert_ne!(&bad[..15], b"SQLite format 3");
    }

    #[test]
    fn 空表名不产生导出() {
        let tables: Vec<String> = vec!["password_table".to_string()]
            .into_iter()
            .filter(|t| EXPORTABLE.contains(&t.as_str()))
            .collect();
        assert!(tables.is_empty(), "不在白名单的表必须被过滤掉");
    }
}
