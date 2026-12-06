// ★ v4.128.0：本地有声书库
//
// ══════════════════════════════════════════════════════════════
// 存储纪律（与 video / music / gallery 同一族，docs/16 口径）：
//   · 元数据进 brickdeck.db（与业务库同库，随备份走）；
//   · 本地音频字节落 %LOCALAPPDATA%\com.brickdeck.app\audiobook\<book_id>\<n>.<ext>，
//     DB 只存相对文件名；
//   · 删除 = 软删行 + 删文件（与 video_remove 同口径）。
//
// ★🔴 导入也不走 IPC 传字节（与 video 同一理由）：
//   Tauri v2 的 invoke 载荷整体 JSON.stringify 会把大文件展开成数字数组，必炸。
//   所以导入通道是「dialog 取**文件夹路径** → 本模块递归扫描 + fs::copy」，
//   字节永远不过 IPC。
//
// ★ 播放走 Tauri asset 协议（与 video 同口径）：本地章节 convertFileSrc(绝对路径)，
//   远程章节（LibriVox）直接把 url 交给 <audio src>。asset 协议由 WebView2 直接读盘，
//   支持 range seek，进度条拖得动。scope 已开 $APPLOCALDATA/**（见 tauri.conf.json）。
//
// ★ LibriVox 远程书：只存 url 与元数据，不抓取、不破解、不绕过任何限制。
//   archive.org 在本机被封，在线音频不可达 —— 界面按网络可达性优雅降级，
//   不可达时只显示 url、不强行播放（绝不编造"已下载"）。
//
// ★ 续播位置 position_ms 进库（与 video 同口径）：听了一半是有声书资产，
//   清浏览器数据不该丢。duration_ms 首次拿到元数据后回写；NULL = 还没播过，
//   界面显示"未知时长" —— 绝不显示 0 冒充已知。
// ══════════════════════════════════════════════════════════════

use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

pub const AUDIOBOOK_DIR: &str = "audiobook";

/// 允许的音频扩展名白名单（小写）。前端 dialog 过滤器与之对应。
const AUDIO_EXTS: &[&str] = &[
    "mp3", "m4a", "m4b", "aac", "ogg", "oga", "opus", "wav", "flac", "wma", "webm",
];

/// LibriVox 抓取响应体上限（字节）。目录/详情都是 JSON，4 MiB 足够，超限按截断处理。
const LV_MAX_BODY_BYTES: usize = 4 * 1024 * 1024;

/// 单个文件导入上限（字节）。与 video 同口径：系统盘（C:）通常不富裕，
/// 无声塞进一个几十 GB 的原盘会把整台机器拖死。
pub const MAX_IMPORT_BYTES: u64 = 2 * 1024 * 1024 * 1024;

fn app_data_dir() -> PathBuf {
    // ★ 必须与 data::db::resolve_db_path() 同目录（%LOCALAPPDATA%\com.brickdeck.app）。
    std::env::var("LOCALAPPDATA")
        .ok()
        .map(PathBuf::from)
        .map(|p| p.join("com.brickdeck.app"))
        .unwrap_or_else(|| PathBuf::from("."))
}

pub fn audiobook_dir() -> PathBuf {
    let d = app_data_dir().join(AUDIOBOOK_DIR);
    let _ = std::fs::create_dir_all(&d);
    d
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// 规范化扩展名：白名单内返回规范写法，否则回落 mp3。
pub fn norm_audio_ext(ext: &str) -> String {
    let e = ext.trim().trim_start_matches('.').to_lowercase();
    if AUDIO_EXTS.contains(&e.as_str()) {
        e
    } else {
        "mp3".to_string()
    }
}

fn mime_for_audio(ext: &str) -> &'static str {
    match ext {
        "m4a" | "m4b" => "audio/mp4",
        "aac" => "audio/aac",
        "ogg" | "oga" => "audio/ogg",
        "opus" => "audio/opus",
        "wav" => "audio/wav",
        "flac" => "audio/flac",
        "wma" => "audio/x-ms-wma",
        "webm" => "audio/webm",
        _ => "audio/mpeg",
    }
}

// ── 行结构 ────────────────────────────────────────────────────

#[derive(Debug, Clone, Serialize)]
pub struct AudiobookRow {
    pub id: String,
    pub title: String,
    pub author: Option<String>,
    pub source: String,
    pub url: Option<String>,
    pub cover_url: Option<String>,
    pub description: Option<String>,
    pub language: Option<String>,
    pub librivox_id: Option<String>,
    pub chapter_count: i64,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct ChapterRow {
    pub id: String,
    pub book_id: String,
    pub title: String,
    pub index_no: i64,
    /// 本地文件相对文件名（source='local'）；远程为 null
    pub local_path: Option<String>,
    /// 远程章节直链（source='librivox'）；本地为 null
    pub url: Option<String>,
    /// 续播位置（毫秒）
    pub position_ms: i64,
    /// 总时长（毫秒）。null = 还没播过、没拿到元数据（界面显示"未知时长"）
    pub duration_ms: Option<i64>,
    pub mime: String,
}

// ── 查询 ──────────────────────────────────────────────────────

const BOOK_COLS: &str =
    "id, title, author, source, url, cover_url, description, language, librivox_id, created_at, updated_at";

fn book_map(r: &rusqlite::Row<'_>) -> rusqlite::Result<AudiobookRow> {
    let id: String = r.get(0)?;
    Ok(AudiobookRow {
        id: id.clone(),
        title: r.get(1)?,
        author: r.get(2)?,
        source: r.get(3)?,
        url: r.get(4)?,
        cover_url: r.get(5)?,
        description: r.get(6)?,
        language: r.get(7)?,
        librivox_id: r.get(8)?,
        chapter_count: 0,
        created_at: r.get(9)?,
        updated_at: r.get(10)?,
    })
}

pub fn book_list(conn: &Connection) -> Result<Vec<AudiobookRow>, String> {
    let mut stmt = conn
        .prepare(&format!(
            "SELECT {BOOK_COLS} FROM audiobooks WHERE deleted_at IS NULL ORDER BY created_at DESC"
        ))
        .map_err(|e| e.to_string())?;
    let mut rows = stmt
        .query_map([], book_map)
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;
    // 章节数单独算（避免 JOIN 把书重复 N 行）
    for b in &mut rows {
        b.chapter_count = conn
            .query_row(
                "SELECT COUNT(*) FROM audiobook_chapters WHERE book_id=?1 AND deleted_at IS NULL",
                [b.id.clone()],
                |r| r.get(0),
            )
            .unwrap_or(0);
    }
    Ok(rows)
}

pub fn book_get(conn: &Connection, id: &str) -> Result<AudiobookRow, String> {
    let mut b = conn
        .query_row(
            &format!("SELECT {BOOK_COLS} FROM audiobooks WHERE id=?1 AND deleted_at IS NULL"),
            [id],
            book_map,
        )
        .map_err(|e| format!("有声书不存在 {}: {}", id, e))?;
    b.chapter_count = conn
        .query_row(
            "SELECT COUNT(*) FROM audiobook_chapters WHERE book_id=?1 AND deleted_at IS NULL",
            [id],
            |r| r.get(0),
        )
        .unwrap_or(0);
    Ok(b)
}

pub fn book_chapters(conn: &Connection, book_id: &str) -> Result<Vec<ChapterRow>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT id, book_id, title, index_no, local_path, url, position_ms, duration_ms, mime \
             FROM audiobook_chapters WHERE book_id=?1 AND deleted_at IS NULL \
             ORDER BY index_no ASC, id ASC",
        )
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([book_id], |r| {
            Ok(ChapterRow {
                id: r.get(0)?,
                book_id: r.get(1)?,
                title: r.get(2)?,
                index_no: r.get(3)?,
                local_path: r.get(4)?,
                url: r.get(5)?,
                position_ms: r.get(6)?,
                duration_ms: r.get(7)?,
                mime: r.get(8)?,
            })
        })
        .map_err(|e| e.to_string())?;
    rows.collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string())
}

pub fn chapter_get(conn: &Connection, id: &str) -> Result<ChapterRow, String> {
    conn.query_row(
        "SELECT id, book_id, title, index_no, local_path, url, position_ms, duration_ms, mime \
         FROM audiobook_chapters WHERE id=?1 AND deleted_at IS NULL",
        [id],
        |r| {
            Ok(ChapterRow {
                id: r.get(0)?,
                book_id: r.get(1)?,
                title: r.get(2)?,
                index_no: r.get(3)?,
                local_path: r.get(4)?,
                url: r.get(5)?,
                position_ms: r.get(6)?,
                duration_ms: r.get(7)?,
                mime: r.get(8)?,
            })
        },
    )
    .map_err(|e| format!("章节不存在 {}: {}", id, e))
}

// ── 本地导入 ──────────────────────────────────────────────────

/// 从**本机文件夹**导入有声书（v4.128.0 起的主导入通道）。
///
/// ★ 为什么有这条而不是 IPC 传字节：见文件头。dialog 插件给文件夹路径，
///   这里递归扫描音频文件、按自然顺序编号、fs::copy 流式拷贝进 audiobook/<book_id>/。
///
/// 失败分类（每条都对应界面上的一句人话）：
///   · 路径不存在 / 不是目录 / 目录里没有任何音频文件 → 拒绝，不建行
///   · 单个文件超过 max_bytes → 拒绝整个导入（不拷贝、不建行）
///   · 拷贝写一半失败（磁盘满）→ 清掉半截书目录 + 已建行，不留下孤儿字节
pub fn import_audiobook_folder(
    conn: &Connection,
    folder: &str,
    max_bytes: u64,
) -> Result<AudiobookRow, String> {
    let root = std::path::Path::new(folder.trim());
    if !root.exists() {
        return Err(format!("文件夹不存在：{}", folder));
    }
    if !root.is_dir() {
        return Err(format!("这不是一个文件夹：{}", folder));
    }

    // 递归收集音频文件（相对路径，用于自然排序）
    let mut files: Vec<PathBuf> = Vec::new();
    collect_audio(root, root, &mut files)?;
    files.sort_by(|a, b| natural_cmp(&a.to_string_lossy(), &b.to_string_lossy()));
    if files.is_empty() {
        return Err(format!(
            "这个文件夹里没有找到音频文件（支持 {} 等格式）",
            AUDIO_EXTS.join(" / ")
        ));
    }

    let book_id = format!("ab{}", uuid::Uuid::new_v4().simple());
    let book_dir = audiobook_dir().join(&book_id);
    let _ = std::fs::create_dir_all(&book_dir);

    let now = now_ms();
    let title = root
        .file_name()
        .and_then(|s| s.to_str())
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .unwrap_or("未命名有声书")
        .to_string();

    // 先把书行建出来（失败可整体回滚）
    conn.execute(
        "INSERT INTO audiobooks \
         (id, title, author, source, url, cover_url, description, language, librivox_id, created_at, updated_at) \
         VALUES (?1,?2,NULL,'local',NULL,NULL,NULL,NULL,NULL,?3,?3)",
        rusqlite::params![book_id, title, now],
    )
    .map_err(|e| e.to_string())?;

    let mut copied: Vec<PathBuf> = Vec::new();
    let mut ok = true;
    let mut err_msg = String::new();
    for (i, rel) in files.iter().enumerate() {
        let abs = root.join(rel);
        let ext = abs
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("");
        match copy_one_chapter(conn, &book_id, &abs, i, ext, max_bytes, now) {
            Ok(_) => copied.push(book_dir.join(format!("{}.{}", i, norm_audio_ext(ext)))),
            Err(e) => {
                ok = false;
                err_msg = e;
                break;
            }
        }
    }

    if !ok {
        // 清理：删已建书行 + 章节行 + 已拷文件 + 书目录
        let _ = conn.execute("DELETE FROM audiobook_chapters WHERE book_id=?1", [book_id.clone()]);
        let _ = conn.execute("DELETE FROM audiobooks WHERE id=?1", [book_id.clone()]);
        for c in &copied {
            let _ = std::fs::remove_file(c);
        }
        let _ = std::fs::remove_dir_all(&book_dir);
        return Err(err_msg);
    }

    book_get(conn, &book_id)
}

/// 拷贝单个章节文件并建章节行。已拷文件由调用方负责清理（失败时）。
fn copy_one_chapter(
    conn: &Connection,
    book_id: &str,
    src: &std::path::Path,
    index: usize,
    ext: &str,
    max_bytes: u64,
    now: i64,
) -> Result<(), String> {
    let meta = std::fs::metadata(src).map_err(|e| format!("读不了这个文件：{}（{}）", src.display(), e))?;
    if !meta.is_file() {
        return Err(format!("这不是一个文件：{}", src.display()));
    }
    if meta.len() == 0 {
        return Err(format!("文件是空的（0 字节）：{}", src.display()));
    }
    if meta.len() > max_bytes {
        return Err(format!(
            "文件太大：{:.1} GiB，上限 {:.0} GiB。可以裁小或换个小一点的片段。",
            meta.len() as f64 / (1024.0 * 1024.0 * 1024.0),
            max_bytes as f64 / (1024.0 * 1024.0 * 1024.0)
        ));
    }
    let fname = format!("{}.{}", index, norm_audio_ext(ext));
    let dst = audiobook_dir().join(book_id).join(&fname);
    if let Err(e) = std::fs::copy(src, &dst) {
        return Err(format!("拷贝音频文件失败：{}（{}）", src.display(), e));
    }
    let chapter_id = format!("abc{}", uuid::Uuid::new_v4().simple());
    let title = src
        .file_stem()
        .and_then(|s| s.to_str())
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .unwrap_or("未命名章节")
        .to_string();
    conn.execute(
        "INSERT INTO audiobook_chapters \
         (id, book_id, title, index_no, local_path, url, position_ms, duration_ms, mime, created_at, updated_at) \
         VALUES (?1,?2,?3,?4,?5,NULL,0,NULL,?6,?7,?7)",
        rusqlite::params![
            chapter_id,
            book_id,
            title,
            index as i64,
            format!("{}/{}", book_id, fname),
            mime_for_audio(norm_audio_ext(ext).as_str()),
            now
        ],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

/// 递归收集音频文件（保留相对 root 的路径，用于自然排序）
fn collect_audio(root: &std::path::Path, dir: &std::path::Path, out: &mut Vec<PathBuf>) -> Result<(), String> {
    let entries = std::fs::read_dir(dir).map_err(|e| format!("读不了文件夹：{}（{}）", dir.display(), e))?;
    for e in entries {
        let e = e.map_err(|e| e.to_string())?;
        let p = e.path();
        if p.is_dir() {
            // 跳过隐藏目录（如 .git / .cache），避免把无关文件扫进来
            if e.file_name().to_string_lossy().starts_with('.') {
                continue;
            }
            collect_audio(root, &p, out)?;
        } else if let Some(ext) = p.extension().and_then(|x| x.to_str()) {
            if AUDIO_EXTS.contains(&ext.to_lowercase().as_str()) {
                out.push(p.strip_prefix(root).unwrap_or(&p).to_path_buf());
            }
        }
    }
    Ok(())
}

/// 删除：软删书 + 软删章节 + 删本地文件（文件删不掉也只软删 —— 行没了界面就归零）。
pub fn remove_audiobook(conn: &Connection, id: &str) -> Result<(), String> {
    let paths: Vec<Option<String>> = conn
        .prepare("SELECT local_path FROM audiobook_chapters WHERE book_id=?1 AND deleted_at IS NULL")
        .map_err(|e| e.to_string())?
        .query_map([id], |r| r.get(0))
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;
    let now = now_ms();
    conn.execute(
        "UPDATE audiobook_chapters SET deleted_at=?1, updated_at=?1 WHERE book_id=?2 AND deleted_at IS NULL",
        rusqlite::params![now, id],
    )
    .map_err(|e| e.to_string())?;
    conn.execute(
        "UPDATE audiobooks SET deleted_at=?1, updated_at=?1 WHERE id=?2",
        rusqlite::params![now, id],
    )
    .map_err(|e| e.to_string())?;
    for sp in paths.into_iter().flatten() {
        let _ = std::fs::remove_file(audiobook_dir().join(&sp));
    }
    // 章节文件删完，清掉空的书目录（嵌套在 audiobook/<book_id>/，不留孤儿目录）
    let _ = std::fs::remove_dir_all(audiobook_dir().join(id));
    Ok(())
}

pub fn rename_audiobook(conn: &Connection, id: &str, title: &str) -> Result<(), String> {
    let t = title.trim();
    if t.is_empty() {
        return Err("有声书标题不能为空".into());
    }
    let hit: bool = conn
        .query_row(
            "SELECT 1 FROM audiobooks WHERE id=?1 AND deleted_at IS NULL",
            [id],
            |_| Ok(()),
        )
        .is_ok();
    if !hit {
        return Err(format!("有声书不存在或已删除：{}", id));
    }
    conn.execute(
        "UPDATE audiobooks SET title=?1, updated_at=?2 WHERE id=?3 AND deleted_at IS NULL",
        rusqlite::params![t, now_ms(), id],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

/// 回写续播位置（顺带在首次拿到时长时回写 duration）。
/// position 夹到 >= 0；超过已知时长时截到时长（进度条不该能拖出总长外）。
pub fn set_chapter_position(
    conn: &Connection,
    chapter_id: &str,
    position_ms: i64,
    duration_ms: Option<i64>,
) -> Result<(), String> {
    let dur = match duration_ms {
        Some(d) if d > 0 => Some(d),
        _ => None,
    };
    let existing: Option<Option<i64>> = conn
        .query_row(
            "SELECT duration_ms FROM audiobook_chapters WHERE id=?1 AND deleted_at IS NULL",
            [chapter_id],
            |r| r.get(0),
        )
        .ok();
    let Some(existing_dur) = existing else {
        return Err(format!("章节不存在或已删除：{}", chapter_id));
    };
    let final_dur = dur.or(existing_dur);
    let mut pos = if position_ms > 0 { position_ms } else { 0 };
    if let Some(d) = final_dur {
        if pos > d {
            pos = d;
        }
    }
    conn.execute(
        "UPDATE audiobook_chapters SET position_ms=?1, duration_ms=COALESCE(?2, duration_ms), updated_at=?3 \
         WHERE id=?4 AND deleted_at IS NULL",
        rusqlite::params![pos, final_dur, now_ms(), chapter_id],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

// ── 播放流水记账（★ v4.145.0）────────────────────────────────
//
// 与 music_plays（0051）同构：每播一笔插一行，不拍平成计数器。
// 只统计本机「真的开始播了」的事实，不联网、不缓存音频字节。

/// 流水表行数上限（与 music_plays 的 PLAYS_MAX_ROWS 同口径）。
const PLAYS_MAX_ROWS: i64 = 50_000;

/// 收听统计结果（按书或按章聚合）。
#[derive(Debug, Clone, Serialize)]
pub struct AudiobookPlayStats {
    pub total_plays: i64,
    pub last_played_at: i64,
    /// 近 7 日播放次数
    pub plays_last7: i64,
    /// 前 7 日播放次数（8~14 天前）
    pub plays_prev7: i64,
}

/// 记一笔播放。前端在「真的开始播了」时调用（不是加入书架时）。
/// 章节不存在/已删 → Err（宁可不记，也不造一条指向空气的流水）。
pub fn record_play(conn: &Connection, chapter_id: &str, source: &str) -> Result<(), String> {
    let id = chapter_id.trim();
    if id.is_empty() {
        return Err("章节 id 为空".into());
    }
    let book_id: Option<String> = conn
        .query_row(
            "SELECT book_id FROM audiobook_chapters WHERE id=?1 AND deleted_at IS NULL",
            [id],
            |r| r.get(0),
        )
        .ok();
    let Some(book_id) = book_id else {
        return Err(format!("章节不存在或已删除：{}", id));
    };
    let src = match source.trim() {
        "auto" => "auto",
        _ => "user",
    };
    conn.execute(
        "INSERT INTO audiobook_plays (book_id, chapter_id, played_at, source) VALUES (?1,?2,?3,?4)",
        rusqlite::params![book_id, id, now_ms(), src],
    )
    .map_err(|e| format!("记录有声书播放失败: {}", e))?;
    prune_plays(conn);
    // ★ v4.161.0：**不再**在这里二次写 media_plays。
    //   与音乐侧同一条病根：前端在 AudiobookPanel 里已经用 recordMediaPlay
    //   写过统一流水（带真实的续播位置），后端再写一次会用
    //   position_secs=0 / duration_secs=0 覆盖掉 —— media_plays 的去重策略是
    //   「同 (kind,item_id) 30 分钟内 → UPDATE 原行」，于是续播位置被抹平。
    //   现在唯一写入方是前端（它才知道续播位置），后端只管 audiobook_plays。
    //   ⚠️ 若将来后端需要补写统一流水，必须带上真实 position_secs，不能写 0。
    Ok(())
}

/// 保留策略：超出行上限就删最旧（与 music_plays 同规则）。
fn prune_plays(conn: &Connection) {
    let Ok(n) = conn.query_row("SELECT COUNT(*) FROM audiobook_plays", [], |r| r.get::<_, i64>(0)) else {
        return;
    };
    if n <= PLAYS_MAX_ROWS {
        return;
    }
    let excess = n - PLAYS_MAX_ROWS;
    let _ = conn.execute(
        "DELETE FROM audiobook_plays WHERE id IN
         (SELECT id FROM audiobook_plays ORDER BY played_at ASC, id ASC LIMIT ?1)",
        [excess],
    );
}

/// 收听统计。`book_id` 传 Some 按书聚合，None 按全部聚合。
/// scope 参数：'book' 按书 / 'chapter' 按章 / 'all' 全部（相应对 book_id 或 chapter_id 过滤）。
pub fn play_stats(conn: &Connection, scope: &str, id: Option<&str>) -> Result<AudiobookPlayStats, String> {
    let now = now_ms();
    let day7 = 7 * 24 * 3600 * 1000i64;
    // ★ 阈值是本机计算出的整数，直接嵌进 SQL（无外部输入，无注入风险）；
    //   只有过滤用的 id 走绑定参数 ?1。这样无论有无 WHERE，占位符编号都连续，
    //   不会再出现「SQL 期望 ?1..?4 但只传了 3 个」的 Wrong number of parameters。
    let since7 = now - day7;
    let since14 = now - 2 * day7;
    let (where_clause, id_bind): (String, Option<&str>) = match scope {
        "book" if id.is_some() => ("WHERE book_id=?1".into(), id),
        "chapter" if id.is_some() => ("WHERE chapter_id=?1".into(), id),
        _ => (String::new(), None),
    };
    let sql = format!(
        "SELECT COUNT(*), COALESCE(MAX(played_at),0),
                SUM(CASE WHEN played_at >= {since7} THEN 1 ELSE 0 END),
                SUM(CASE WHEN played_at >= {since14} AND played_at < {since7} THEN 1 ELSE 0 END)
         FROM audiobook_plays {}",
        where_clause
    );
    let (total, last, l7, p7) = if let Some(v) = id_bind {
        conn.query_row(&sql, [v], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, Option<i64>>(2)?.unwrap_or(0),
                r.get::<_, Option<i64>>(3)?.unwrap_or(0),
            ))
        })
    } else {
        conn.query_row(&sql, [], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, Option<i64>>(2)?.unwrap_or(0),
                r.get::<_, Option<i64>>(3)?.unwrap_or(0),
            ))
        })
    }
    .map_err(|e| format!("收听统计失败: {}", e))?;
    Ok(AudiobookPlayStats {
        total_plays: total,
        last_played_at: last,
        plays_last7: l7,
        plays_prev7: p7,
    })
}

/// 取本地章节的绝对路径（前端 convertFileSrc 用）。
/// 文件不在盘上 → Err，界面显示"文件不见了"而不是黑屏播放器。
pub fn chapter_local_path(conn: &Connection, chapter_id: &str) -> Result<String, String> {
    let storage: Option<String> = conn
        .query_row(
            "SELECT local_path FROM audiobook_chapters WHERE id=?1 AND deleted_at IS NULL",
            [chapter_id],
            |r| r.get(0),
        )
        .map_err(|e| format!("章节不存在 {}: {}", chapter_id, e))?;
    let Some(sp) = storage else {
        return Err("该章节是远程书章节，没有本地文件".into());
    };
    let path = audiobook_dir().join(&sp);
    if !path.is_file() {
        return Err(format!(
            "音频文件不在盘上（{}）—— 可能被外部移动或删除了，可以删掉这条记录重新导入",
            path.display()
        ));
    }
    Ok(path.to_string_lossy().into_owned())
}

// ── LibriVox 目录（只读增强；在线音频不可达时只存 url 降级） ──────────

/// 目录搜索结果条目（精简，够书架卡片展示 + 导入用）
#[derive(Debug, Clone, Serialize)]
pub struct LibriVoxSearchItem {
    pub librivox_id: String,
    pub title: String,
    pub author: String,
    pub language: Option<String>,
    pub url_librivox: Option<String>,
    pub cover_url: Option<String>,
    pub totaltime: Option<String>,
    pub description: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct LibriVoxImportReq {
    pub librivox_id: String,
    /// 允许用户手动确认标题/作者（目录页已给，但这里允许覆盖，避免脏数据进库）
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub author: Option<String>,
}

/// 安全抓取：先过 SSRF 闸（拒绝内网/非 http），再发 GET（只读、带浏览器 UA），限量读。
fn fetch_text(url: &str) -> Result<String, String> {
    crate::core::web::is_public_http(url).map_err(|e| format!("拒绝抓取该网址：{}", e))?;
    let client = reqwest::blocking::Client::builder()
        .timeout(std::time::Duration::from_secs(20))
        .build()
        .map_err(|e| format!("初始化网络客户端失败: {}", e))?;
    let resp = client
        .get(url)
        .header(
            reqwest::header::USER_AGENT,
            "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/120.0 Safari/537.36",
        )
        .send()
        .map_err(|e| {
            if e.is_timeout() {
                "LibriVox 请求超时".to_string()
            } else if e.is_connect() {
                "连不上 LibriVox".to_string()
            } else {
                format!("LibriVox 网络请求失败: {}", e)
            }
        })?;
    if !resp.status().is_success() {
        return Err(format!("LibriVox 返回 HTTP {}", resp.status().as_u16()));
    }
    use std::io::Read;
    let mut buf: Vec<u8> = Vec::new();
    resp.take(LV_MAX_BODY_BYTES as u64)
        .read_to_end(&mut buf)
        .map_err(|e| format!("读取响应失败：{}", e))?;
    Ok(String::from_utf8_lossy(&buf).into_owned())
}

/// 目录搜索（只返回元数据，不下载任何音频）。
pub fn librivox_search(query: &str, limit: u32) -> Result<Vec<LibriVoxSearchItem>, String> {
    let limit = limit.clamp(1, 50) as usize;
    let q = query.trim();
    let url = if q.is_empty() {
        format!("https://librivox.org/api/feed/audiobooks/?format=json&limit={}", limit)
    } else {
        format!(
            "https://librivox.org/api/feed/audiobooks/?format=json&limit={}&search={}",
            limit,
            urlencode(q)
        )
    };
    let body = fetch_text(&url)?;
    parse_catalog(&body)
}

/// 解析目录响应（也用于单测：喂静态 JSON 即可，不联网）。
pub fn parse_catalog(body: &str) -> Result<Vec<LibriVoxSearchItem>, String> {
    #[derive(Deserialize)]
    struct Api {
        #[serde(default)]
        results: Vec<ApiBook>,
    }
    #[derive(Deserialize)]
    struct ApiBook {
        id: i64,
        #[serde(default)]
        title: String,
        #[serde(default)]
        authors: Vec<ApiAuthor>,
        #[serde(default)]
        language: Option<String>,
        #[serde(default, rename = "url_librivox")]
        url_librivox: Option<String>,
        #[serde(default, rename = "cover_image")]
        cover_image: Option<String>,
        #[serde(default, rename = "totaltime")]
        totaltime: Option<String>,
        #[serde(default)]
        description: Option<String>,
    }
    #[derive(Deserialize)]
    struct ApiAuthor {
        #[serde(default, rename = "first_name")]
        first_name: Option<String>,
        #[serde(default, rename = "last_name")]
        last_name: Option<String>,
    }
    let api: Api = serde_json::from_str(body).map_err(|e| format!("解析 LibriVox 目录失败: {}", e))?;
    let items = api
        .results
        .into_iter()
        .map(|b| {
            let author = b
                .authors
                .iter()
                .map(|a| {
                    [a.first_name.as_deref(), a.last_name.as_deref()]
                        .iter()
                        .filter_map(|x| *x)
                        .filter(|s| !s.is_empty())
                        .collect::<Vec<_>>()
                        .join(" ")
                })
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join(", ");
            let author = if author.is_empty() {
                "佚名".to_string()
            } else {
                author
            };
            LibriVoxSearchItem {
                librivox_id: b.id.to_string(),
                title: b.title,
                author,
                language: b.language,
                url_librivox: b.url_librivox,
                cover_url: b.cover_image,
                totaltime: b.totaltime,
                description: b.description,
            }
        })
        .collect();
    Ok(items)
}

/// 从 LibriVox 详情导入一本书（只存 url + 元数据；不下载音频，因为 archive.org 在本机被封）。
pub fn librivox_import(conn: &Connection, req: LibriVoxImportReq) -> Result<AudiobookRow, String> {
    let id = req.librivox_id.trim();
    if id.is_empty() {
        return Err("librivox_id 不能为空".into());
    }
    let url = format!(
        "https://librivox.org/api/feed/audiobooks/{}/?format=json&extend=1",
        id
    );
    let body = fetch_text(&url)?;
    let detail = parse_detail(&body)?;
    if detail.sections.is_empty() {
        return Err("这本有声书在 LibriVox 上没有可用的章节音频（没有 sections）".into());
    }

    let now = now_ms();
    let book_id = format!("abl{}", uuid::Uuid::new_v4().simple());
    let title = req
        .title
        .clone()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(detail.title.clone());
    let author = req
        .author
        .clone()
        .filter(|s| !s.trim().is_empty())
        .or(Some(detail.author.clone()));
    conn.execute(
        "INSERT INTO audiobooks \
         (id, title, author, source, url, cover_url, description, language, librivox_id, created_at, updated_at) \
         VALUES (?1,?2,?3,'librivox',?4,?5,?6,?7,?8,?9,?9)",
        rusqlite::params![
            book_id,
            title,
            author,
            detail.url_librivox,
            detail.cover_image,
            detail.description,
            detail.language,
            id,
            now
        ],
    )
    .map_err(|e| e.to_string())?;

    for (i, sec) in detail.sections.into_iter().enumerate() {
        let chapter_id = format!("abc{}", uuid::Uuid::new_v4().simple());
        conn.execute(
            "INSERT INTO audiobook_chapters \
             (id, book_id, title, index_no, local_path, url, position_ms, duration_ms, mime, created_at, updated_at) \
             VALUES (?1,?2,?3,?4,NULL,?5,0,?6,'audio/mpeg',?7,?7)",
            rusqlite::params![
                chapter_id,
                book_id,
                sec.title,
                i as i64,
                sec.mp3,
                sec.length_ms,
                now
            ],
        )
        .map_err(|e| e.to_string())?;
    }

    book_get(conn, &book_id)
}

/// LibriVox 详情（extend=1）的结构
pub struct LvDetail {
    pub title: String,
    pub author: String,
    pub url_librivox: Option<String>,
    pub cover_image: Option<String>,
    pub description: Option<String>,
    pub language: Option<String>,
    pub sections: Vec<LvSection>,
}

pub struct LvSection {
    title: String,
    mp3: Option<String>,
    length_ms: Option<i64>,
}

/// 解析详情响应（extend=1）。section 的 mp3 为空的直接跳过（archive.org 封了也照样存，
/// 但空 url 的章节存了也播不了，不如不建）。
pub fn parse_detail(body: &str) -> Result<LvDetail, String> {
    #[derive(Deserialize)]
    struct Api {
        #[serde(default)]
        results: Vec<ApiBook>,
    }
    #[derive(Deserialize)]
    struct ApiBook {
        #[serde(default)]
        title: String,
        #[serde(default)]
        authors: Vec<ApiAuthor>,
        #[serde(default)]
        language: Option<String>,
        #[serde(default, rename = "url_librivox")]
        url_librivox: Option<String>,
        #[serde(default, rename = "cover_image")]
        cover_image: Option<String>,
        #[serde(default)]
        description: Option<String>,
        #[serde(default)]
        sections: Vec<ApiSection>,
    }
    #[derive(Deserialize)]
    struct ApiAuthor {
        #[serde(default, rename = "first_name")]
        first_name: Option<String>,
        #[serde(default, rename = "last_name")]
        last_name: Option<String>,
    }
    #[derive(Deserialize)]
    struct ApiSection {
        #[serde(default)]
        title: String,
        #[serde(default)]
        mp3: Option<String>,
        #[serde(default)]
        length: Option<String>,
    }
    let api: Api = serde_json::from_str(body).map_err(|e| format!("解析 LibriVox 详情失败: {}", e))?;
    let book = api.results.into_iter().next().ok_or("LibriVox 详情里没有这本书")?;
    let author = book
        .authors
        .iter()
        .map(|a| {
            [a.first_name.as_deref(), a.last_name.as_deref()]
                .iter()
                .filter_map(|x| *x)
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join(" ")
        })
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(", ");
    let author = if author.is_empty() {
        "佚名".to_string()
    } else {
        author
    };
    let sections = book
        .sections
        .into_iter()
        .filter_map(|s| {
            let mp3 = s.mp3.filter(|u| !u.trim().is_empty());
            mp3.map(|u| LvSection {
                title: if s.title.trim().is_empty() {
                    "未命名章节".to_string()
                } else {
                    s.title.trim().to_string()
                },
                mp3: Some(u),
                length_ms: s.length.as_deref().and_then(parse_hms_to_ms),
            })
        })
        .collect();
    Ok(LvDetail {
        title: book.title,
        author,
        url_librivox: book.url_librivox,
        cover_image: book.cover_image,
        description: book.description,
        language: book.language,
        sections,
    })
}

/// "3:21:00" / "00:30:00" → 毫秒
pub fn parse_hms_to_ms(s: &str) -> Option<i64> {
    let parts: Vec<&str> = s.trim().split(':').collect();
    if parts.is_empty() || parts.len() > 3 {
        return None;
    }
    let mut ms: i64 = 0;
    // 从右往左：秒、分、时
    for (i, p) in parts.iter().rev().enumerate() {
        let v: f64 = p.trim().parse().ok()?;
        let unit = match i {
            0 => 1000,        // 秒
            1 => 60_000,      // 分
            2 => 3_600_000,   // 时
            _ => return None,
        };
        ms += (v * unit as f64) as i64;
    }
    Some(ms)
}

/// 极简 URL 编码（只编码空格与少量特殊字符），用于拼 LibriVox 搜索参数。
fn urlencode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            'A'..='Z' | 'a'..='z' | '0'..='9' | '-' | '_' | '.' | '~' => out.push(c),
            ' ' => out.push('+'),
            _ => {
                for b in c.to_string().as_bytes() {
                    out.push_str(&format!("%{:02X}", b));
                }
            }
        }
    }
    out
}

/// 自然排序比较（"ch2" < "ch10"，而非字典序的 "ch10" < "ch2"）。
pub fn natural_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let (mut i, mut j) = (0, 0);
    while i < a.len() && j < b.len() {
        let ca = a[i];
        let cb = b[j];
        let da = ca.is_ascii_digit();
        let db = cb.is_ascii_digit();
        if da && db {
            // 收集连续数字
            let (na, end_a) = take_digits(&a, i);
            let (nb, end_b) = take_digits(&b, j);
            // 先比数值（短的数值小，如 2 < 10），数值相同再比位数（"02" < "2" 保持原序）
            match na.cmp(&nb) {
                std::cmp::Ordering::Equal => {
                    // 数值相等时按原始数字串比较（"02" < "2" 保持直觉顺序），
                    // 不靠位数做武断的先后判定。
                    let ra: String = a[i..end_a].iter().collect();
                    let rb: String = b[j..end_b].iter().collect();
                    let c = ra.cmp(&rb);
                    if c != std::cmp::Ordering::Equal {
                        return c;
                    }
                }
                other => return other,
            }
            i = end_a;
            j = end_b;
        } else {
            match ca.cmp(&cb) {
                std::cmp::Ordering::Equal => {
                    i += 1;
                    j += 1;
                }
                other => return other,
            }
        }
    }
    a.len().cmp(&b.len())
}

fn take_digits(chars: &[char], start: usize) -> (i64, usize) {
    let mut end = start;
    while end < chars.len() && chars[end].is_ascii_digit() {
        end += 1;
    }
    let s: String = chars[start..end].iter().collect();
    (s.parse().unwrap_or(0), end)
}

// ══════════════════════════════════════════════════════════════
// 单测：本地导入 → 读回 → 删除清文件 → 进度往返 → LibriVox 解析
// ⚠️ 全部走 import_audiobook_folder（生产通道）。
// ══════════════════════════════════════════════════════════════
#[cfg(test)]
mod tests {
    use super::*;

    fn mem() -> Connection {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch(include_str!("../data/migrations/0061_audiobooks.sql"))
            .unwrap();
        // ★ v4.145.0 / v4.150.0：播放流水与统一历史表（record_play 会写这两张）
        c.execute_batch(include_str!("../data/migrations/0067_audiobook_plays.sql"))
            .unwrap();
        c.execute_batch(include_str!("../data/migrations/0068_media_plays.sql"))
            .unwrap();
        c
    }

    /// 造一个临时源文件夹（带子目录与多个音频文件），返回 (文件夹路径, 连接)。
    /// 导入走 import_audiobook_folder（生产通道），连接由调用方持有并复用。
    fn make_source_folder() -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("brickdeck-ab-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn 从本机文件夹导入后章节自然排序且元数据入库() {
        let dir = make_source_folder();
        // 故意乱序的文件名（同一目录下），验证自然排序 ch2 < ch10 < intro
        std::fs::write(dir.join("ch10.mp3"), b"ten").unwrap();
        std::fs::write(dir.join("ch2.mp3"), b"two").unwrap();
        std::fs::write(dir.join("intro.mp3"), b"intro").unwrap();
        let c = mem();
        let row = import_audiobook_folder(&c, dir.to_str().unwrap(), 8 * 1024 * 1024).unwrap();
        assert_eq!(row.source, "local");
        assert_eq!(row.chapter_count, 3, "三个音频文件 = 三章");
        let chs = book_chapters(&c, &row.id).unwrap();
        // 自然排序：ch2(2) < ch10(10) < intro(无数字，按字典序最后)
        assert_eq!(chs[0].title, "ch2");
        assert_eq!(chs[1].title, "ch10");
        assert_eq!(chs[2].title, "intro");
        assert_eq!(chs[0].index_no, 0);
        assert_eq!(chs[1].index_no, 1);
        // 文件确实拷进了 audiobook/<book_id>/
        let p = chapter_local_path(&c, &chs[0].id).unwrap();
        assert!(std::path::Path::new(&p).is_file());
        // 清理
        remove_audiobook(&c, &row.id).unwrap();
        assert!(book_chapters(&c, &row.id).unwrap().is_empty());
        assert!(std::fs::metadata(&p).is_err(), "删除必须清掉文件");
    }

    #[test]
    fn 文件夹不存在_不是目录_无音频都拒绝且不建行() {
        let c = mem();
        // 不存在的路径
        assert!(import_audiobook_folder(&c, "Z:\\nope\\not-here", 1 << 20).is_err(), "不存在的路径必须报错");
        // 目录但无音频：用自己建的空目录（不依赖 temp_dir，temp_dir 本机可能有音频文件）
        let empty1 = std::env::temp_dir().join(format!("brickdeck-ab-empty1-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&empty1).unwrap();
        assert!(import_audiobook_folder(&c, empty1.to_str().unwrap(), 1 << 20).is_err(), "空目录必须报错");
        // 目录里只有非音频文件
        let empty2 = std::env::temp_dir().join(format!("brickdeck-ab-empty2-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&empty2).unwrap();
        std::fs::write(empty2.join("note.txt"), b"hi").unwrap();
        assert!(import_audiobook_folder(&c, empty2.to_str().unwrap(), 1 << 20).is_err(), "没有音频文件必须报错");
        assert!(book_list(&c).unwrap().is_empty(), "失败的导入不该建行");
    }

    #[test]
    fn 超过大小上限直接拒绝_不拷贝不建行() {
        let dir = std::env::temp_dir().join(format!("brickdeck-ab-big-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.mp3"), b"0123456789").unwrap();
        let c = mem();
        assert!(import_audiobook_folder(&c, dir.to_str().unwrap(), 4).is_err(), "超限必须拒绝");
        assert!(book_list(&c).unwrap().is_empty(), "超限不该建行");
    }

    #[test]
    fn 进度写入夹取并且时长只写一次() {
        let dir = std::env::temp_dir().join(format!("brickdeck-ab-p-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.mp3"), b"abc").unwrap();
        let c = mem();
        let row = import_audiobook_folder(&c, dir.to_str().unwrap(), 8 * 1024 * 1024).unwrap();
        let ch = &book_chapters(&c, &row.id).unwrap()[0];
        let cid = ch.id.clone();
        // 首次带时长（毫秒）
        set_chapter_position(&c, &cid, 12_500, Some(100_000)).unwrap();
        let r = chapter_get(&c, &cid).unwrap();
        assert_eq!(r.position_ms, 12_500);
        assert_eq!(r.duration_ms, Some(100_000));
        // 之后再传 None 不该把已有时长擦掉
        set_chapter_position(&c, &cid, 30_000, None).unwrap();
        let r = chapter_get(&c, &cid).unwrap();
        assert_eq!(r.duration_ms, Some(100_000), "COALESCE 保住已有时长");
        assert_eq!(r.position_ms, 30_000);
        // 超过时长截到时长
        set_chapter_position(&c, &cid, 999_000, None).unwrap();
        assert_eq!(chapter_get(&c, &cid).unwrap().position_ms, 100_000);
        // 负数/0 归零
        set_chapter_position(&c, &cid, -5, None).unwrap();
        assert_eq!(chapter_get(&c, &cid).unwrap().position_ms, 0);
        // 不存在的章节 → Err
        assert!(set_chapter_position(&c, "nope", 1, None).is_err());
        remove_audiobook(&c, &row.id).unwrap();
    }

    #[test]
    fn 改名落库且空标题报错() {
        let dir = std::env::temp_dir().join(format!("brickdeck-ab-r-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.mp3"), b"abc").unwrap();
        let c = mem();
        let row = import_audiobook_folder(&c, dir.to_str().unwrap(), 8 * 1024 * 1024).unwrap();
        assert!(rename_audiobook(&c, &row.id, "  ").is_err(), "空标题要报错");
        rename_audiobook(&c, &row.id, "新书名").unwrap();
        assert_eq!(book_get(&c, &row.id).unwrap().title, "新书名");
        assert!(rename_audiobook(&c, "nope", "x").is_err(), "不存在的书报错");
        remove_audiobook(&c, &row.id).unwrap();
    }

    #[test]
    fn 扩展名走白名单_大小写归一且回落mp3() {
        // 纯函数：已知扩展名小写归一，未知回落 mp3（防御性）
        assert_eq!(norm_audio_ext("M4B"), "m4b");
        assert_eq!(norm_audio_ext("Wav"), "wav");
        assert_eq!(norm_audio_ext("xyz"), "mp3", "白名单外回落 mp3");
        assert_eq!(norm_audio_ext(""), "mp3");
        // 导入通道只收白名单内扩展名：大写 M4B / wav 都能进，xyz 不入
        let dir = std::env::temp_dir().join(format!("brickdeck-ab-e-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("A.M4B"), b"abc").unwrap();
        std::fs::write(dir.join("B.wav"), b"abc").unwrap();
        std::fs::write(dir.join("C.xyz"), b"abc").unwrap();
        let c = mem();
        let row = import_audiobook_folder(&c, dir.to_str().unwrap(), 8 * 1024 * 1024).unwrap();
        let chs = book_chapters(&c, &row.id).unwrap();
        assert_eq!(chs.len(), 2, "只收白名单内扩展名，xyz 不收");
        assert!(chapter_local_path(&c, &chs[0].id).unwrap().ends_with(".m4b"));
        assert!(chapter_local_path(&c, &chs[1].id).unwrap().ends_with(".wav"));
        remove_audiobook(&c, &row.id).unwrap();
    }

    #[test]
    fn 自然排序是纯函数() {
        assert_eq!(natural_cmp("ch2", "ch10"), std::cmp::Ordering::Less);
        assert_eq!(natural_cmp("ch10", "ch2"), std::cmp::Ordering::Greater);
        assert_eq!(natural_cmp("a2", "a2"), std::cmp::Ordering::Equal);
        assert_eq!(natural_cmp("a02", "a2"), std::cmp::Ordering::Less, "位数不同保持原序");
        assert_eq!(natural_cmp("file1", "file10"), std::cmp::Ordering::Less);
        assert_eq!(natural_cmp("z", "a1"), std::cmp::Ordering::Greater);
    }

    #[test]
    fn hms解析与边界() {
        assert_eq!(parse_hms_to_ms("3:21:00"), Some(3 * 3_600_000 + 21 * 60_000));
        assert_eq!(parse_hms_to_ms("00:30:00"), Some(30 * 60_000));
        assert_eq!(parse_hms_to_ms("45"), Some(45_000));
        assert_eq!(parse_hms_to_ms(""), None);
        assert_eq!(parse_hms_to_ms("a:b:c:d"), None);
    }

    #[test]
    fn 目录解析出正确的书与作者() {
        let body = r#"{
          "total_results": 2,
          "results": [
            {"id": 111, "title": "Test Book", "authors": [{"first_name":"Jane","last_name":"Doe"}], "language":"English", "url_librivox":"https://librivox.org/x", "cover_image":"https://x/c.jpg", "totaltime":"1:00:00", "description":"hi"},
            {"id": 222, "title": "No Author", "authors": [], "language":"English"}
          ]
        }"#;
        let items = parse_catalog(body).unwrap();
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].title, "Test Book");
        assert_eq!(items[0].author, "Jane Doe");
        assert_eq!(items[0].librivox_id, "111");
        assert_eq!(items[0].totaltime.as_deref(), Some("1:00:00"));
        assert_eq!(items[1].author, "佚名", "无作者要填佚名");
    }

    #[test]
    fn 详情解析出章节并跳过空url() {
        let body = r#"{
          "results": [{
            "id": 111,
            "title": "Book",
            "authors": [{"first_name":"Jane","last_name":"Doe"}],
            "language":"English",
            "url_librivox":"https://librivox.org/x",
            "cover_image":"https://x/c.jpg",
            "description":"d",
            "sections": [
              {"title":"Ch 1","mp3":"https://archive.org/1.mp3","length":"00:30:00"},
              {"title":"Ch 2","mp3":"","length":"00:10:00"},
              {"title":"Ch 3","mp3":"https://archive.org/3.mp3","length":"01:00:00"}
            ]
          }]
        }"#;
        let d = parse_detail(body).unwrap();
        assert_eq!(d.title, "Book");
        assert_eq!(d.author, "Jane Doe");
        assert_eq!(d.sections.len(), 2, "空 url 的章节必须被跳过");
        assert_eq!(d.sections[0].length_ms, Some(30 * 60_000));
        assert_eq!(d.sections[1].length_ms, Some(60 * 60_000));
    }

    #[test]
    fn 目录搜索与导入只存url不下载() {
        // 这两个函数会真实联网，仅在显式环境变量触发时跑，避免 CI/单测误触外网。
        if std::env::var("BRICKDECK_LV_LIVE").is_err() {
            return;
        }
        let items = librivox_search("alice", 3).unwrap();
        assert!(!items.is_empty(), "LibriVox 应能搜到结果");
        let imported = librivox_import(
            &mem(),
            LibriVoxImportReq {
                librivox_id: items[0].librivox_id.clone(),
                title: None,
                author: None,
            },
        )
        .unwrap();
        assert_eq!(imported.source, "librivox");
        let chs = book_chapters(&mem(), &imported.id).unwrap();
        assert!(!chs.is_empty());
        for ch in &chs {
            assert!(ch.url.is_some(), "远程章节必须带 url");
            assert!(ch.local_path.is_none(), "远程章节不该有本地路径");
        }
    }
}
