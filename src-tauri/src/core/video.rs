// ★ v4.97.0（B3 本地 MV）：本地视频库
//
// ══════════════════════════════════════════════════════════════
// 存储纪律（与 gallery / music 同一族，docs/16 口径）：
//   · 元数据进 brickdeck.db（与业务库同库，随备份走）；
//   · 字节落 %LOCALAPPDATA%\com.brickdeck.app\video\<id>.<ext>，DB 只存相对文件名；
//   · 删除 = 软删行 + 删文件（与 gallery_remove 同口径，不做物理删行）。
//
// ★🔴 与本地音频的关键区别：播放不走 base64 data URL，走 Tauri asset 协议。
//   视频动辄几十上百 MB：data URL 会让内存膨胀 33%（4/3 倍），且 Chromium 对
//   data: 媒体不做 range 请求 —— 进度条拖不动、只能顺序缓冲。asset 协议
//   （http://asset.localhost/<路径>）由 WebView2 直接读盘，支持 range seek。
//   前端拿路径后调 convertFileSrc() 转换，本模块只负责把**绝对路径**给它。
//   ⚠️ 代价：asset 协议 scope 必须覆盖 video/ 目录（tauri.conf.json 已配
//   $APPLOCALDATA/**，只开应用自己的数据根，不开全盘 "**"）。
//
// ★🔴 导入也不走 IPC 传字节（v4.97.0 实测 tauri 2.11.5 的行为）：
//   Tauri v2 的 invoke 载荷整体 JSON.stringify，replacer 把 Uint8Array
//   Array.from 展开成**数字数组** —— 300MB 视频 = 上 GB JSON 字符串，必炸。
//   所以导入通道是「dialog 插件取路径 → 本模块 fs::copy 流式拷贝」，
//   字节永远不过 IPC。见 video_import_from_path。
//
// ★ 续播位置为什么进库：看了一半的视频是用户资产，清浏览器数据不该丢
//   （音乐把 pos 留 localStorage 是因为设置体量极小；视频进度同理但更珍贵）。
//   duration_secs 首次播放拿到元数据后回写；NULL = 还没播过，
//   界面显示"未知时长" —— 绝不显示 0 秒冒充已知。
//
// ★ 边界：只做**本地文件**。不抓取、不解析任何在线视频源
//   （B 站/腾讯/YouTube/抖音一律不做，见 docs/24 · B3）。
// ══════════════════════════════════════════════════════════════

use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

pub const VIDEO_DIR: &str = "video";

/// 允许的视频扩展名白名单（小写）。前端传原始扩展名，这里校验；
/// 不在表内的按 mp4 落盘（<video> 按内容嗅探码流，扩展名只影响极少数容器判断）。
const VIDEO_EXTS: &[&str] = &["mp4", "mkv", "webm", "mov", "m4v", "avi", "flv", "wmv", "ts", "3gp"];

fn app_data_dir() -> PathBuf {
    // ★ 必须与 data::db::resolve_db_path() 同目录（%LOCALAPPDATA%\com.brickdeck.app）。
    //   与 core::boot::dirs_path()（%LOCALAPPDATA%\BrickDeck，放 secrets/logs）不是一个口径。
    std::env::var("LOCALAPPDATA")
        .ok()
        .map(PathBuf::from)
        .map(|p| p.join("com.brickdeck.app"))
        .unwrap_or_else(|| PathBuf::from("."))
}

pub fn video_dir() -> PathBuf {
    let d = app_data_dir().join(VIDEO_DIR);
    let _ = std::fs::create_dir_all(&d);
    d
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// 规范化扩展名：白名单内返回规范写法，否则回落 mp4。
pub fn norm_ext(ext: &str) -> String {
    let e = ext.trim().trim_start_matches('.').to_lowercase();
    if VIDEO_EXTS.contains(&e.as_str()) {
        e
    } else {
        "mp4".to_string()
    }
}

// ── 行结构 ────────────────────────────────────────────────────

#[derive(Debug, Clone, Serialize)]
pub struct VideoRow {
    pub id: String,
    pub title: String,
    pub mime: String,
    pub size_bytes: i64,
    /// 总时长（秒）。None = 还没播过、没拿到元数据（界面显示"未知时长"）。
    pub duration_secs: Option<f64>,
    /// 续播位置（秒）
    pub position_secs: f64,
    pub favorite: bool,
    pub created_at: i64,
    pub updated_at: i64,
}

// ── 入参结构（snake_case，与前端 invoke 透传一致） ──────────────

#[derive(Debug, Clone, Deserialize)]
pub struct UpdateVideo {
    pub id: String,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub favorite: Option<bool>,
}

// ── 查询 ──────────────────────────────────────────────────────

const COLS: &str = "id, title, mime, size_bytes, duration_secs, position_secs, favorite, created_at, updated_at";

fn row_map(r: &rusqlite::Row<'_>) -> rusqlite::Result<VideoRow> {
    Ok(VideoRow {
        id: r.get(0)?,
        title: r.get(1)?,
        mime: r.get(2)?,
        size_bytes: r.get(3)?,
        duration_secs: r.get(4)?,
        position_secs: r.get(5)?,
        favorite: r.get::<_, i64>(6)? != 0,
        created_at: r.get(7)?,
        updated_at: r.get(8)?,
    })
}

pub fn video_list(conn: &Connection) -> Result<Vec<VideoRow>, String> {
    let mut stmt = conn
        .prepare(&format!(
            "SELECT {} FROM videos WHERE deleted_at IS NULL ORDER BY created_at DESC",
            COLS
        ))
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([], row_map)
        .map_err(|e| e.to_string())?;
    rows.collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string())
}

pub fn video_get(conn: &Connection, id: &str) -> Result<VideoRow, String> {
    conn.query_row(
        &format!("SELECT {} FROM videos WHERE id=?1 AND deleted_at IS NULL", COLS),
        [id],
        row_map,
    )
    .map_err(|e| format!("视频不存在 {}: {}", id, e))
}

// ── 写入 ──────────────────────────────────────────────────────

/// 🔴 导入大小上限（字节）。dialog 选中的文件先 fs::copy 流式拷进 video/，
///   单个文件超过 2 GiB 直接拒绝 —— 用户机的系统盘（C:）通常不富裕，
///   无声塞进一个 40GB 原盘会把整台机器拖死。上限在 IPC 层以常量传入，
///   单测里可传小值做变异。
pub const MAX_IMPORT_BYTES: u64 = 2 * 1024 * 1024 * 1024;

/// 从**本机路径**导入视频（v4.97.0 起的主导入通道）。
///
/// ★ 为什么有这条而不是 IPC 传字节：见文件头。dialog 插件给路径，
///   这里 fs::copy 流式拷贝（不整文件读进内存），落盘 + 入库。
///
/// 失败分类（每条都对应界面上的一句人话）：
///   · 路径不存在 / 是目录 / 空文件 → 拒绝，不建行
///   · 超过 max_bytes → 拒绝，不拷贝
///   · 拷贝写一半失败（磁盘满）→ 清掉半截文件，不留下孤儿字节
pub fn video_import_from_path(
    conn: &Connection,
    path: &str,
    max_bytes: u64,
) -> Result<VideoRow, String> {
    let p = std::path::Path::new(path.trim());
    if !p.exists() {
        return Err(format!("文件不存在：{}", path));
    }
    let meta = std::fs::metadata(p).map_err(|e| format!("读不了这个文件：{}（{}）", path, e))?;
    if !meta.is_file() {
        return Err(format!("这不是一个文件（是文件夹？）：{}", path));
    }
    if meta.len() == 0 {
        return Err(format!("文件是空的（0 字节）：{}", path));
    }
    if meta.len() > max_bytes {
        return Err(format!(
            "文件太大：{:.1} GiB，上限 {:.0} GiB。可以先用视频工具裁小，或换个小一点的片段。",
            meta.len() as f64 / (1024.0 * 1024.0 * 1024.0),
            max_bytes as f64 / (1024.0 * 1024.0 * 1024.0)
        ));
    }
    let id = format!("v{}", uuid::Uuid::new_v4().simple());
    let ext = p
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("");
    let fname = format!("{}.{}", id, norm_ext(ext));
    let dst = video_dir().join(&fname);
    if let Err(e) = std::fs::copy(p, &dst) {
        // 拷贝失败（磁盘满 / 权限）可能已写了半截 —— 清掉，不留在 video/ 里占地方
        let _ = std::fs::remove_file(&dst);
        return Err(format!("拷贝视频文件失败：{}（{}）", path, e));
    }
    let title = p
        .file_stem()
        .and_then(|s| s.to_str())
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .unwrap_or("未命名视频")
        .to_string();
    let mime = mime_for_ext(norm_ext(ext).as_str());
    let now = now_ms();
    let size = meta.len() as i64;
    if let Err(e) = insert_video_row(conn, &id, &title, &fname, mime, size, now) {
        let _ = std::fs::remove_file(&dst);
        return Err(format!("写入视频记录失败: {}", e));
    }
    video_get(conn, &id)
}

/// 扩展名 → MIME（只覆盖白名单内的容器；认不出来的按 mp4 报，
/// <video> 实际按内容嗅探码流，MIME 只影响加载前的类型提示）。
fn mime_for_ext(ext: &str) -> &'static str {
    match ext {
        "mp4" | "m4v" => "video/mp4",
        "mkv" => "video/x-matroska",
        "webm" => "video/webm",
        "mov" => "video/quicktime",
        "avi" => "video/x-msvideo",
        "flv" => "video/x-flv",
        "wmv" => "video/x-ms-wmv",
        "ts" => "video/mp2t",
        "3gp" => "video/3gpp",
        _ => "video/mp4",
    }
}

/// 插入一行（写盘已由调用方完成）。抽出来是为了「拷贝/写盘」与「入库」两步之间
/// 的清理逻辑只有一份：行没进库就删文件，不留孤儿字节。
fn insert_video_row(
    conn: &Connection,
    id: &str,
    title: &str,
    fname: &str,
    mime: &str,
    size: i64,
    now: i64,
) -> Result<(), rusqlite::Error> {
    conn.execute(
        "INSERT INTO videos \
         (id, title, storage_path, mime, size_bytes, duration_secs, position_secs, favorite, \
          source, created_at, updated_at, deleted_at) \
         VALUES (?1,?2,?3,?4,?5,NULL,0,0,'local',?6,?6,NULL)",
        rusqlite::params![id, title, fname, mime, size, now],
    )?;
    Ok(())
}

/// 删除：软删行 + 删文件（文件删不掉也只软删 —— 行没了界面就归零，不留死引用）。
pub fn video_remove(conn: &Connection, id: &str) -> Result<(), String> {
    let storage: Option<String> = conn
        .query_row(
            "SELECT storage_path FROM videos WHERE id=?1 AND deleted_at IS NULL",
            [id],
            |r| r.get(0),
        )
        .map_err(|e| format!("视频不存在 {}: {}", id, e))?;
    conn.execute(
        "UPDATE videos SET deleted_at=?1, updated_at=?1 WHERE id=?2",
        rusqlite::params![now_ms(), id],
    )
    .map_err(|e| e.to_string())?;
    if let Some(sp) = storage {
        let _ = std::fs::remove_file(video_dir().join(&sp));
    }
    Ok(())
}

pub fn video_update(conn: &Connection, req: UpdateVideo) -> Result<(), String> {
    let now = now_ms();
    if let Some(title) = &req.title {
        let t = title.trim();
        if t.is_empty() {
            return Err("视频标题不能为空".into());
        }
        conn.execute(
            "UPDATE videos SET title=?1, updated_at=?2 WHERE id=?3 AND deleted_at IS NULL",
            rusqlite::params![t, now, req.id],
        )
        .map_err(|e| e.to_string())?;
    }
    if let Some(fav) = req.favorite {
        conn.execute(
            "UPDATE videos SET favorite=?1, updated_at=?2 WHERE id=?3 AND deleted_at IS NULL",
            rusqlite::params![if fav { 1 } else { 0 }, now, req.id],
        )
        .map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// 回写续播位置（顺带在首次拿到时长时回写 duration）。
/// position 夹到 >= 0；超过已知时长时截到时长（进度条不该能拖出总长外）。
pub fn video_set_progress(
    conn: &Connection,
    id: &str,
    position_secs: f64,
    duration_secs: Option<f64>,
) -> Result<(), String> {
    let dur = match duration_secs {
        Some(d) if d.is_finite() && d > 0.0 => Some(d),
        _ => None,
    };
    let existing: Option<Option<f64>> = conn
        .query_row(
            "SELECT duration_secs FROM videos WHERE id=?1 AND deleted_at IS NULL",
            [id],
            |r| r.get(0),
        )
        .ok();
    let Some(existing_dur) = existing else {
        return Err(format!("视频不存在或已删除：{}", id));
    };
    let final_dur = dur.or(existing_dur);
    let mut pos = if position_secs.is_finite() && position_secs > 0.0 { position_secs } else { 0.0 };
    if let Some(d) = final_dur {
        if pos > d {
            pos = d;
        }
    }
    conn.execute(
        "UPDATE videos SET position_secs=?1, duration_secs=COALESCE(?2, duration_secs), updated_at=?3 \
         WHERE id=?4 AND deleted_at IS NULL",
        rusqlite::params![pos, final_dur, now_ms(), id],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

/// 取视频文件的**绝对路径**（前端 convertFileSrc 用）。
/// 文件不在盘上（被外部删了）→ Err，界面显示"文件不见了"而不是黑屏播放器。
pub fn video_path(conn: &Connection, id: &str) -> Result<String, String> {
    let storage: String = conn
        .query_row(
            "SELECT storage_path FROM videos WHERE id=?1 AND deleted_at IS NULL",
            [id],
            |r| r.get(0),
        )
        .map_err(|e| format!("视频不存在 {}: {}", id, e))?;
    let path = video_dir().join(&storage);
    if !path.is_file() {
        return Err(format!(
            "视频文件不在盘上（{}）—— 可能被外部移动或删除了，可以删掉这条记录重新导入",
            path.display()
        ));
    }
    Ok(path.to_string_lossy().into_owned())
}

// ══════════════════════════════════════════════════════════════
// 单测：路径导入 → 读回 → 删除清文件 → 进度往返
// ⚠️ 全部走 video_import_from_path（生产通道）。早先的 video_add(Vec<u8>)
//    已删除：Tauri v2 的 invoke 载荷 JSON.stringify 会把 Uint8Array 展开成
//    数字数组，几百 MB 视频必炸，字节通道没有存在意义。
// ══════════════════════════════════════════════════════════════
#[cfg(test)]
mod tests {
    use super::*;

    fn mem() -> Connection {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch(include_str!("../data/migrations/0052_videos.sql")).unwrap();
        c
    }

    /// 写一个临时源文件并走**路径导入**（与生产通道完全一致）。
    /// 唯一性放在**目录名**上（brickdeck-ut-<uuid>/<stem>.<ext>），
    /// 文件名保持干净 —— 生产代码的标题取自 file_stem，测试断言才能对上。
    /// 返回 (row, 临时源文件路径) —— 调用方负责删源文件与视频行。
    fn add(c: &Connection, stem: &str, ext: &str, bytes: &[u8]) -> (VideoRow, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!("brickdeck-ut-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&dir).unwrap();
        let src = dir.join(format!("{}.{}", stem, ext));
        std::fs::write(&src, bytes).unwrap();
        let row = video_import_from_path(c, src.to_str().unwrap(), 8 * 1024 * 1024).unwrap();
        (row, src)
    }

    #[test]
    fn 从本机路径导入后能按路径读回且元数据入库() {
        let c = mem();
        let (row, src) = add(&c, "测试视频", "mp4", b"\x00\x01\x02fake-mp4-bytes");
        let _ = std::fs::remove_file(&src);
        // 标题取文件名主干（不猜内容、不联网）
        assert_eq!(row.title, "测试视频");
        assert_eq!(row.size_bytes, 17);
        assert_eq!(row.mime, "video/mp4");
        assert_eq!(row.duration_secs, None, "没播过不该有时长");
        assert_eq!(row.position_secs, 0.0);
        // 路径可读、内容一致
        let p = video_path(&c, &row.id).unwrap();
        assert!(p.ends_with(&format!("{}.mp4", row.id)), "实际 {}", p);
        assert_eq!(std::fs::read(&p).unwrap(), b"\x00\x01\x02fake-mp4-bytes");
        // 列表能读回
        let list = video_list(&c).unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].id, row.id);
        // 清理
        video_remove(&c, &row.id).unwrap();
        assert!(std::fs::metadata(&p).is_err(), "删除必须清掉文件");
    }

    #[test]
    fn 路径不存在_是目录_空文件都拒绝且不建行() {
        let c = mem();
        assert!(video_import_from_path(&c, "Z:\\nope\\not-here.mp4", 1 << 20).is_err(), "不存在的路径必须报错");
        assert!(video_import_from_path(&c, std::env::temp_dir().to_str().unwrap(), 1 << 20).is_err(), "目录必须报错");
        let empty = std::env::temp_dir().join(format!("brickdeck-ut-empty-{}.mp4", uuid::Uuid::new_v4().simple()));
        std::fs::write(&empty, b"").unwrap();
        let e = video_import_from_path(&c, empty.to_str().unwrap(), 1 << 20).unwrap_err();
        let _ = std::fs::remove_file(&empty);
        assert!(e.contains("空"), "0 字节要明说：{}", e);
        assert!(video_list(&c).unwrap().is_empty(), "失败的导入不该建行");
    }

    #[test]
    fn 超过大小上限直接拒绝_不拷贝不建行() {
        let c = mem();
        let src = std::env::temp_dir().join(format!(
            "brickdeck-ut-big-{}.mp4",
            uuid::Uuid::new_v4().simple()
        ));
        std::fs::write(&src, b"0123456789").unwrap();
        let e = video_import_from_path(&c, src.to_str().unwrap(), 4).unwrap_err();
        let _ = std::fs::remove_file(&src);
        assert!(e.contains("太大"), "超限要明说：{}", e);
        assert!(video_list(&c).unwrap().is_empty(), "超限不该建行");
    }

    #[test]
    fn 扩展名走白名单_不认识回落mp4() {
        let c = mem();
        let (a, sa) = add(&c, "A", "MKV", b"abc");
        let _ = std::fs::remove_file(&sa);
        assert!(video_path(&c, &a.id).unwrap().ends_with(".mkv"), "MKV 该落成 .mkv");
        assert_eq!(a.mime, "video/x-matroska", "mkv 的 MIME 要如实报");
        let (b, sb) = add(&c, "B", ".WebM", b"abc");
        let _ = std::fs::remove_file(&sb);
        assert!(video_path(&c, &b.id).unwrap().ends_with(".webm"), "大小写与点号都要容错");
        let (cc, sc) = add(&c, "C", "exe", b"abc");
        let _ = std::fs::remove_file(&sc);
        assert!(video_path(&c, &cc.id).unwrap().ends_with(".mp4"), "不在白名单回落 mp4");
        for id in [a.id, b.id, cc.id] {
            video_remove(&c, &id).unwrap();
        }
    }

    #[test]
    fn 删除后再取路径要报错_界面才能显示文件不见了() {
        let c = mem();
        let (row, src) = add(&c, "D", "mp4", b"abc");
        let _ = std::fs::remove_file(&src);
        video_remove(&c, &row.id).unwrap();
        let e = video_path(&c, &row.id).unwrap_err();
        assert!(e.contains("不存在"), "删除后取路径必须报错：{}", e);
        // 不存在的 id 同样报错而不是 panic
        assert!(video_path(&c, "nope").is_err());
        // 软删后列表归零
        assert!(video_list(&c).unwrap().is_empty());
    }

    #[test]
    fn 进度写入夹取并且时长只写一次() {
        let c = mem();
        let (row, src) = add(&c, "P", "mp4", b"abc");
        let _ = std::fs::remove_file(&src);
        let id = row.id.clone();
        // 首次带时长
        video_set_progress(&c, &id, 12.5, Some(100.0)).unwrap();
        let r = video_get(&c, &id).unwrap();
        assert_eq!(r.position_secs, 12.5);
        assert_eq!(r.duration_secs, Some(100.0));
        // 之后再传 None 不该把已有时长擦掉
        video_set_progress(&c, &id, 30.0, None).unwrap();
        let r = video_get(&c, &id).unwrap();
        assert_eq!(r.duration_secs, Some(100.0), "COALESCE 保住已有时长");
        assert_eq!(r.position_secs, 30.0);
        // 超过时长截到时长；负数/NaN 归零
        video_set_progress(&c, &id, 999.0, None).unwrap();
        assert_eq!(video_get(&c, &id).unwrap().position_secs, 100.0, "超出总长要截断");
        video_set_progress(&c, &id, -5.0, None).unwrap();
        assert_eq!(video_get(&c, &id).unwrap().position_secs, 0.0, "负数归零");
        video_set_progress(&c, &id, f64::NAN, None).unwrap();
        assert_eq!(video_get(&c, &id).unwrap().position_secs, 0.0, "NaN 归零");
        // 坏时长（0 / 负数 / inf）不该写进去
        video_set_progress(&c, &id, 5.0, Some(0.0)).unwrap();
        assert_eq!(video_get(&c, &id).unwrap().duration_secs, Some(100.0), "0 秒不是合法时长");
        // 不存在的视频 → Err
        assert!(video_set_progress(&c, "nope", 1.0, None).is_err());
        video_remove(&c, &id).unwrap();
    }

    #[test]
    fn 改名与收藏切换落库() {
        let c = mem();
        let (row, src) = add(&c, "旧名", "mp4", b"abc");
        let _ = std::fs::remove_file(&src);
        let id = row.id.clone();
        video_update(&c, UpdateVideo { id: id.clone(), title: Some("新名".into()), favorite: Some(true) }).unwrap();
        let r = video_get(&c, &id).unwrap();
        assert_eq!(r.title, "新名");
        assert!(r.favorite);
        // 空标题要报错（不许把标题改成空）
        assert!(video_update(&c, UpdateVideo { id: id.clone(), title: Some("  ".into()), favorite: None }).is_err());
        assert_eq!(video_get(&c, &id).unwrap().title, "新名", "失败的改名不该改坏数据");
        // 取消收藏
        video_update(&c, UpdateVideo { id: id.clone(), title: None, favorite: Some(false) }).unwrap();
        assert!(!video_get(&c, &id).unwrap().favorite);
        video_remove(&c, &id).unwrap();
    }

    #[test]
    fn 扩展名规范化是纯函数() {
        assert_eq!(norm_ext("mp4"), "mp4");
        assert_eq!(norm_ext(".MKV"), "mkv");
        assert_eq!(norm_ext("  webm "), "webm");
        assert_eq!(norm_ext(""), "mp4");
        assert_eq!(norm_ext("../../etc/passwd"), "mp4", "路径穿越字符不在白名单 → 回落");
        assert_eq!(norm_ext("mp4;rm -rf"), "mp4");
    }

    #[test]
    fn mime映射覆盖白名单全部容器() {
        for (ext, mime) in [
            ("mp4", "video/mp4"),
            ("m4v", "video/mp4"),
            ("mkv", "video/x-matroska"),
            ("webm", "video/webm"),
            ("mov", "video/quicktime"),
            ("avi", "video/x-msvideo"),
            ("flv", "video/x-flv"),
            ("wmv", "video/x-ms-wmv"),
            ("ts", "video/mp2t"),
            ("3gp", "video/3gpp"),
        ] {
            assert_eq!(mime_for_ext(ext), mime, "{} 的 MIME 映射错了", ext);
        }
        assert_eq!(mime_for_ext("鬼知道"), "video/mp4", "白名单外回落 mp4");
    }
}
