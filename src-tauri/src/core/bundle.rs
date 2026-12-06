// T-DATA-11 整机迁移包（v4.135.0 · A5）
//
// ★ 为什么要有这个模块（先讲清楚与既有能力的关系，避免又造一个半成品）：
//   · create_backup     只复制 brickdeck.db（VACUUM INTO 一致性快照），媒体字节一个不带；
//   · export_data       只导 9 张表的 CSV/JSON，不是整机数据；
//   · M7 换机包（前端） 把画廊图 + 歌单字节包成 base64 JSON，走浏览器默认下载目录，
//                       不含完整 .db / 视频 / 有声书，也没有清单与校验。
//   → 真正缺的是「一个能自选位置、能校验、能把库与四类字节一起带走的整机包」。
//
// ★ 三条硬纪律：
//   ① **不自动上传**：只写用户自己选的本机/网盘同步目录，不联网、不调任何云 API；
//   ② **不许把包装进数据根自己里面**：否则递归复制会把包自己也复制进去，越滚越大；
//   ③ **导入先校验再动手**：manifest 缺字段 / db 不是 SQLite / 文件数或字节数对不上，一律拒绝，
//      绝不「先覆盖再说」。覆盖前自动做安全备份，媒体旧目录 rename 保留而不是删除。
//
// ★ 为什么是目录树而不是单文件 zip：视频/有声书可能几十 GB，打成单文件 zip
//   又慢又容易半途失败；目录树可以直接放网盘/U 盘、断点续拷，零新增依赖。

use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

use crate::core::{backup, paths, version};

/// 允许打包的媒体目录白名单（对应 core::paths 的四个目录）
pub const MEDIA_DIRS: &[&str] = &["gallery", "music", "video", "audiobook"];
const MANIFEST_FILE: &str = "manifest.json";
const DB_FILE: &str = "brickdeck.db";
const SCHEMA: i64 = 1;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct BundleDirStat {
    pub name: String,
    pub file_count: i64,
    pub size_bytes: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BundleManifest {
    pub schema: i64,
    pub app_version: String,
    pub created_at: i64,
    pub db_file: String,
    pub db_size_bytes: i64,
    pub media: Vec<BundleDirStat>,
    pub total_bytes: i64,
    pub note: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct BundleExportRequest {
    /// 用户自选的目标目录（在其下新建 brickdeck-bundle-<时间戳> 子目录）
    pub dir: String,
    /// 要带走的媒体目录名，只能是 MEDIA_DIRS 里的
    pub media: Vec<String>,
    pub note: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct BundleExportResult {
    pub path: String,
    pub manifest: BundleManifest,
    pub total_bytes: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct BundleInspectResult {
    pub manifest: BundleManifest,
    /// 校验中发现的问题；非空时**禁止导入**
    pub problems: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct BundleImportRequest {
    /// 整机包目录（含 manifest.json）
    pub path: String,
    /// 恢复前安全备份目录；不填则用 paths::backups()
    pub safety_dir: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct BundleImportPlan {
    pub db_path: String,
    pub safety_backup_id: Option<i64>,
    pub renamed: Vec<String>,
    pub media: Vec<String>,
    /// ★ v4.137.0：媒体目录恢复过程中的非致命失败，导入后必须如实告诉用户。
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct BundleImportResult {
    pub success: bool,
    pub message: String,
    pub safety_backup_id: Option<i64>,
    pub renamed: Vec<String>,
    pub media: Vec<String>,
}

// ── 路径工具 ────────────────────────────────────────────────

fn norm(p: &Path) -> String {
    std::fs::canonicalize(p)
        .unwrap_or_else(|_| p.to_path_buf())
        .to_string_lossy()
        .replace('\\', "/")
        .to_lowercase()
}

/// child 与 parent 相同、或在 parent 之内（含不存在的 child，用字面量兜底）
fn same_or_inside(child: &Path, parent: &Path) -> bool {
    let c = norm(child);
    let p = norm(parent);
    c == p || c.starts_with(&format!("{}/", p.trim_end_matches('/')))
}

fn media_src(name: &str) -> PathBuf {
    match name {
        "gallery" => paths::gallery(),
        "music" => paths::music(),
        "video" => paths::video(),
        "audiobook" => paths::data_root()
            .map(|r| r.join("audiobook"))
            .unwrap_or_default(),
        _ => PathBuf::new(),
    }
}

/// 递归统计目录（不复制）。目录不存在按 0 处理，不报错 —— 没导过视频是合法状态。
fn dir_stats(src: &Path) -> Result<(i64, i64), String> {
    if !src.is_dir() {
        return Ok((0, 0));
    }
    let mut files = 0i64;
    let mut bytes = 0i64;
    for e in std::fs::read_dir(src).map_err(|e| format!("读取目录失败 {}: {}", src.display(), e))? {
        let e = e.map_err(|e| e.to_string())?;
        let meta = e.metadata().map_err(|e| e.to_string())?;
        if meta.is_dir() {
            let (n, b) = dir_stats(&e.path())?;
            files += n;
            bytes += b;
        } else if meta.is_file() {
            files += 1;
            bytes += meta.len() as i64;
        }
    }
    Ok((files, bytes))
}

/// 递归复制目录，返回 (文件数, 字节数)。字节走 fs::copy，绝不经 IPC。
fn copy_tree(src: &Path, dst: &Path) -> Result<(i64, i64), String> {
    std::fs::create_dir_all(dst).map_err(|e| format!("创建目录失败 {}: {}", dst.display(), e))?;
    let mut files = 0i64;
    let mut bytes = 0i64;
    for e in std::fs::read_dir(src).map_err(|e| format!("读取目录失败 {}: {}", src.display(), e))? {
        let e = e.map_err(|e| e.to_string())?;
        let meta = e.metadata().map_err(|e| e.to_string())?;
        let target = dst.join(e.file_name());
        if meta.is_dir() {
            let (n, b) = copy_tree(&e.path(), &target)?;
            files += n;
            bytes += b;
        } else if meta.is_file() {
            let src_file = e.path();
            std::fs::copy(&src_file, &target)
                .map_err(|err| format!("复制文件失败 {}: {}", src_file.display(), err))?;
            files += 1;
            bytes += meta.len() as i64;
        }
    }
    Ok((files, bytes))
}

/// 导出前估算：四个媒体目录各有多少文件/字节（供界面如实显示体积）
pub fn bundle_estimate() -> Vec<BundleDirStat> {
    MEDIA_DIRS
        .iter()
        .map(|name| {
            let (n, b) = dir_stats(&media_src(name)).unwrap_or((0, 0));
            BundleDirStat {
                name: (*name).to_string(),
                file_count: n,
                size_bytes: b,
            }
        })
        .collect()
}

fn selected_media(req: &[String]) -> Result<Vec<String>, String> {
    let mut out: Vec<String> = Vec::new();
    for m in req {
        if !MEDIA_DIRS.contains(&m.as_str()) {
            return Err(format!("不允许的媒体目录：{}", m));
        }
        if !out.contains(m) {
            out.push(m.clone());
        }
    }
    Ok(out)
}

fn sqlite_header_ok(path: &Path) -> bool {
    use std::io::Read;
    let mut f = match std::fs::File::open(path) {
        Ok(f) => f,
        Err(_) => return false,
    };
    let mut buf = [0u8; 16];
    if f.read_exact(&mut buf).is_err() {
        return false;
    }
    &buf[..15] == b"SQLite format 3"
}

// ── 导出 ────────────────────────────────────────────────────

pub fn export_bundle(conn: &Connection, req: BundleExportRequest) -> Result<BundleExportResult, String> {
    if req.dir.trim().is_empty() {
        return Err("请先选择导出目录".to_string());
    }
    let media = selected_media(&req.media)?;
    let target_root = PathBuf::from(&req.dir);
    std::fs::create_dir_all(&target_root)
        .map_err(|e| format!("无法创建导出目录: {}", e))?;

    // 🔴 纪律②：包装进数据根自己里面 = 递归复制自己，必须拒绝。
    //    注意 data_root() 取不到时返回空 Path，此时不能把任何路径判成"在里面"。
    if let Some(root) = paths::data_root() {
        if same_or_inside(&target_root, &root) {
            return Err("导出目录不能是应用数据目录本身或其子目录（会把备份包自己再复制一遍）".to_string());
        }
    }

    // 敏感字段扫描与 create_backup 同口径
    backup::scan_sensitive_fields(conn)?;

    let stamp = chrono::Utc::now().format("%Y%m%d-%H%M%S");
    let mut bundle = target_root.join(format!("brickdeck-bundle-{}", stamp));
    let mut seq = 2;
    while bundle.exists() {
        bundle = target_root.join(format!("brickdeck-bundle-{}-{}", stamp, seq));
        seq += 1;
    }
    std::fs::create_dir_all(&bundle).map_err(|e| format!("无法创建包目录: {}", e))?;

    // 中途失败：只清理本次新建的包目录，绝不碰用户目录里原有文件
    let result = (|| -> Result<BundleExportResult, String> {
        // ① DB 一致性快照（VACUUM INTO 在线快照，不需要停写）
        let db_file = bundle.join(DB_FILE);
        let db_str = db_file.to_string_lossy().to_string();
        let sql = format!("VACUUM INTO '{}'", db_str.replace('\'', "''"));
        conn.execute_batch(&sql).map_err(|e| format!("数据库快照失败: {}", e))?;
        let db_size = std::fs::metadata(&db_file).map(|m| m.len() as i64).unwrap_or(0);

        // ② 媒体字节（目录树，逐文件 copy）
        let mut stats: Vec<BundleDirStat> = Vec::new();
        for name in &media {
            let src = media_src(name);
            let dst = bundle.join("media").join(name);
            let (n, b) = if src.is_dir() {
                copy_tree(&src, &dst)?
            } else {
                (0, 0)
            };
            stats.push(BundleDirStat {
                name: name.clone(),
                file_count: n,
                size_bytes: b,
            });
        }

        let total = db_size + stats.iter().map(|s| s.size_bytes).sum::<i64>();
        let manifest = BundleManifest {
            schema: SCHEMA,
            app_version: version::CURRENT_VERSION.to_string(),
            created_at: chrono::Utc::now().timestamp_millis(),
            db_file: DB_FILE.to_string(),
            db_size_bytes: db_size,
            media: stats,
            total_bytes: total,
            note: req.note,
        };
        std::fs::write(
            bundle.join(MANIFEST_FILE),
            serde_json::to_string_pretty(&manifest).map_err(|e| e.to_string())?,
        )
        .map_err(|e| format!("写入清单失败: {}", e))?;

        Ok(BundleExportResult {
            path: bundle.to_string_lossy().to_string(),
            total_bytes: total,
            manifest,
        })
    })();

    if result.is_err() {
        let _ = std::fs::remove_dir_all(&bundle);
    }
    result
}

// ── 校验 ────────────────────────────────────────────────────

pub fn inspect_bundle(path: &str) -> Result<BundleInspectResult, String> {
    let root = PathBuf::from(path);
    let mf = root.join(MANIFEST_FILE);
    let raw = std::fs::read_to_string(&mf)
        .map_err(|_| "这不是整机包：目录里没有 manifest.json".to_string())?;
    let manifest: BundleManifest =
        serde_json::from_str(&raw).map_err(|e| format!("清单格式损坏：{}", e))?;
    if manifest.schema != SCHEMA {
        return Err(format!(
            "整机包清单版本不匹配（包内 {}，本程序支持 {}）",
            manifest.schema, SCHEMA
        ));
    }

    let mut problems: Vec<String> = Vec::new();
    let db_file = root.join(&manifest.db_file);
    if !db_file.is_file() {
        problems.push("缺少数据库快照 brickdeck.db".to_string());
    } else {
        if !sqlite_header_ok(&db_file) {
            problems.push("数据库快照不是有效的 SQLite 文件".to_string());
        }
        let size = std::fs::metadata(&db_file).map(|m| m.len() as i64).unwrap_or(-1);
        if size != manifest.db_size_bytes {
            problems.push(format!(
                "数据库快照大小与清单不符（清单 {} B，实际 {} B）",
                manifest.db_size_bytes, size
            ));
        }
    }

    for s in &manifest.media {
        if !MEDIA_DIRS.contains(&s.name.as_str()) {
            problems.push(format!("清单含未知媒体目录：{}", s.name));
            continue;
        }
        let d = root.join("media").join(&s.name);
        if !d.is_dir() {
            problems.push(format!("缺少媒体目录：{}", s.name));
            continue;
        }
        let (n, b) = dir_stats(&d)?;
        if n != s.file_count || b != s.size_bytes {
            problems.push(format!(
                "媒体目录 {} 与清单不符（清单 {} 个/{} B，实际 {} 个/{} B）",
                s.name, s.file_count, s.size_bytes, n, b
            ));
        }
    }

    Ok(BundleInspectResult { manifest, problems })
}

// ── 导入 ────────────────────────────────────────────────────

pub fn import_bundle(conn: &Connection, req: BundleImportRequest) -> Result<BundleImportPlan, String> {
    let root = PathBuf::from(&req.path);
    let inspect = inspect_bundle(&req.path)?;
    if !inspect.problems.is_empty() {
        return Err(format!(
            "整机包校验未通过，已中止导入（未改动任何数据）：{}",
            inspect.problems.join("；")
        ));
    }

    // 🔴 覆盖前自动安全备份（与 restore_backup 同口径）
    let safety_dir = req
        .safety_dir
        .filter(|d| !d.trim().is_empty())
        .unwrap_or_else(|| paths::backups().to_string_lossy().to_string());
    let safety = backup::create_backup(
        conn,
        backup::BackupRequest {
            dir: safety_dir,
            kind: Some("pre_restore".to_string()),
            note: Some("整机包导入前自动备份".to_string()),
            app_version: None,
            schema_version: None,
        },
    )?;

    // WAL 全部落盘再覆盖主库，避免旧帧重放污染新库。
    // 与 backup::checkpoint_truncate 同口径；失败不致命，但必须留下痕迹。
    if let Err(e) = conn.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(())) {
        eprintln!("[bundle] 导入前 checkpoint 失败（继续）: {}", e);
    }
    let target: String = conn
        .query_row("PRAGMA database_list", [], |r| r.get::<_, String>(2))
        .map_err(|e| format!("无法确定当前数据库路径: {}", e))?;
    std::fs::copy(root.join(&inspect.manifest.db_file), &target)
        .map_err(|e| format!("覆盖数据库失败（安全备份仍在）: {}", e))?;

    // 媒体旧目录 rename 保留（不删除！），再把包内目录复制回原位
    let stamp = chrono::Utc::now().format("%Y%m%d-%H%M%S");
    let mut renamed: Vec<String> = Vec::new();
    let mut media: Vec<String> = Vec::new();
    let mut warnings: Vec<String> = Vec::new();
    if let Some(data_root) = paths::data_root() {
        for s in &inspect.manifest.media {
            let live = data_root.join(&s.name);
            if live.is_dir() {
                let backup_dir = data_root.join(format!("{}.pre-restore-{}", s.name, stamp));
                // ★ v4.137.0：走到这里主库已经被覆盖。媒体步骤再返回 Err 会让 IPC 层
                //   直接退出、跳过「换 DB 连接」——磁盘是新库，进程却还握着旧句柄。
                //   改成累计警告，保证一定走到换连接，并把未恢复的类目如实回显。
                match std::fs::rename(&live, &backup_dir) {
                    Ok(_) => renamed.push(backup_dir.to_string_lossy().to_string()),
                    Err(e) => {
                        warnings.push(format!(
                            "媒体目录 {} 保留失败：{}（该类目未改动，旧文件仍在）",
                            s.name, e
                        ));
                        continue;
                    }
                }
            }
            let src = root.join("media").join(&s.name);
            match copy_tree(&src, &live) {
                Ok(_) => media.push(s.name.clone()),
                Err(e) => warnings.push(format!(
                    "媒体目录 {} 复制失败：{}（数据库已恢复，旧目录可在 *.pre-restore-* 找回）",
                    s.name, e
                )),
            }
        }
    }

    Ok(BundleImportPlan {
        db_path: target,
        safety_backup_id: Some(safety.backup_id),
        renamed,
        media,
        warnings,
    })
}

// ══════════════ 单测 ══════════════════════════════════════
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 白名单之外一律拒绝() {
        assert!(selected_media(&["gallery".into(), "music".into()]).is_ok());
        assert!(selected_media(&["EBWebView".into()]).is_err());
        assert!(selected_media(&["../secrets".into()]).is_err());
    }

    #[test]
    fn 重名目录去重不重复复制() {
        let v = selected_media(&["music".into(), "music".into(), "video".into()]).unwrap();
        assert_eq!(v, vec!["music", "video"]);
    }

    #[test]
    fn 数据根自身与其子目录都会被判为内部() {
        let root = Path::new("C:/Users/x/AppData/Local/com.brickdeck.app");
        assert!(same_or_inside(root, root));
        assert!(same_or_inside(&root.join("backups"), root));
        assert!(same_or_inside(&root.join("video/mv"), root));
        assert!(!same_or_inside(Path::new("D:/Backup"), root));
    }

    #[test]
    fn 目录统计递归且空目录为零() {
        let d = std::env::temp_dir().join(format!("bd_bundle_stats_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("sub")).unwrap();
        std::fs::write(d.join("a.bin"), b"12345").unwrap();
        std::fs::write(d.join("sub/b.bin"), b"abc").unwrap();
        let (n, b) = dir_stats(&d).unwrap();
        assert_eq!(n, 2);
        assert_eq!(b, 8);
        let (n0, b0) = dir_stats(&d.join("nope")).unwrap();
        assert_eq!((n0, b0), (0, 0));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn 清单版本不匹配必须拒绝() {
        let d = std::env::temp_dir().join(format!("bd_bundle_man_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let m = BundleManifest {
            schema: 999,
            app_version: "9.9.9".into(),
            created_at: 0,
            db_file: DB_FILE.into(),
            db_size_bytes: 0,
            media: vec![],
            total_bytes: 0,
            note: None,
        };
        std::fs::write(d.join(MANIFEST_FILE), serde_json::to_string(&m).unwrap()).unwrap();
        assert!(inspect_bundle(&d.to_string_lossy()).is_err());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn 缺少清单的目录不是整机包() {
        let d = std::env::temp_dir().join(format!("bd_bundle_noman_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        assert!(inspect_bundle(&d.to_string_lossy())
            .unwrap_err()
            .contains("没有 manifest.json"));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn 清单损坏或缺少数据库会列出问题而不是静默通过() {
        let d = std::env::temp_dir().join(format!("bd_bundle_bad_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let m = BundleManifest {
            schema: SCHEMA,
            app_version: version::CURRENT_VERSION.into(),
            created_at: 0,
            db_file: DB_FILE.into(),
            db_size_bytes: 4096,
            media: vec![BundleDirStat {
                name: "gallery".into(),
                file_count: 3,
                size_bytes: 100,
            }],
            total_bytes: 4196,
            note: None,
        };
        std::fs::write(d.join(MANIFEST_FILE), serde_json::to_string(&m).unwrap()).unwrap();
        let r = inspect_bundle(&d.to_string_lossy()).unwrap();
        assert!(r.problems.iter().any(|p| p.contains("缺少数据库快照")));
        assert!(r.problems.iter().any(|p| p.contains("缺少媒体目录")));
        let _ = std::fs::remove_dir_all(&d);
    }
}
