// v4.92.0 阶段 A（P0）：画廊存储迁移到 SQLite + 文件系统
//
// ⚠️ 边界（与 docs/16 一致）：
//   - 本地图：压缩后字节落 <LOCALAPPDATA>/BrickDeck/gallery/<id>.<ext>，DB 只存元数据 + 相对路径。
//   - 网络图：只存 source_url，**原图仍不落盘**（★ v4.136.0 A8）；
//     A8 起额外落一张 400px 缩略图 <id>_thumb.jpg 供网格显示，预览/下载仍走 source_url。
//   - 与业务库同库（brickdeck.db），统一备份；不再依赖 localStorage 的 5MB 天花板。
//   - 字节经 IPC 以 Vec<u8> 传入（前端 canvas 压缩后的原始字节），零额外依赖、不引 base64 解码。
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;

pub const GALLERY_DIR: &str = "gallery";
pub const MUSIC_DIR: &str = "music";

fn app_data_dir() -> PathBuf {
    // ★ 必须与 data::db::resolve_db_path() 同目录，不能跟 core::boot::dirs_path() 走。
    //   为什么：db.rs 用的是 Tauri 的 app_local_data_dir()，即
    //   %LOCALAPPDATA%\<identifier>\（identifier = com.brickdeck.app，见 tauri.conf.json）；
    //   而 boot::dirs_path() 是另一个口径（%LOCALAPPDATA%\BrickDeck，只放 secrets/logs）。
    //   两者不同！图片/音频字节必须和 brickdeck.db 在同一个数据根下，
    //   否则「库在一处、字节在另一处」，以后做整机迁移 / 目录级备份会漏掉字节。
    //   实测真库位置：%LOCALAPPDATA%\com.brickdeck.app\brickdeck.db。
    std::env::var("LOCALAPPDATA")
        .ok()
        .map(PathBuf::from)
        .map(|p| p.join("com.brickdeck.app"))
        .unwrap_or_else(|| PathBuf::from("."))
}

fn sub_dir(name: &str) -> PathBuf {
    let d = app_data_dir().join(name);
    let _ = std::fs::create_dir_all(&d);
    d
}

pub fn gallery_dir() -> PathBuf {
    sub_dir(GALLERY_DIR)
}
pub fn music_dir() -> PathBuf {
    sub_dir(MUSIC_DIR)
}

/// ★ v4.136.0（A8）：把 400px JPEG 缩略图字节落到 `gallery/<id>_thumb.jpg`。
/// 与本地图完全同一套命名与回退规则：写失败返回 None（缩略图不是主数据，不阻断保存）。
fn write_thumb(id: &str, bytes: Option<&[u8]>) -> Option<String> {
    let t = bytes?;
    if t.is_empty() {
        return None;
    }
    let fname = format!("{}_thumb.jpg", id);
    std::fs::write(gallery_dir().join(&fname), t)
        .ok()
        .map(|_| fname)
}

/// 标准 base64 编码（仅用于把磁盘字节包成 data URL 回传前端，零额外依赖）
pub fn b64_encode(input: &[u8]) -> String {
    const CHARS: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity((input.len() + 2) / 3 * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = *chunk.get(1).unwrap_or(&0) as u32;
        let b2 = *chunk.get(2).unwrap_or(&0) as u32;
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(CHARS[((n >> 18) & 63) as usize] as char);
        out.push(CHARS[((n >> 12) & 63) as usize] as char);
        out.push(if chunk.len() > 1 {
            CHARS[((n >> 6) & 63) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            CHARS[(n & 63) as usize] as char
        } else {
            '='
        });
    }
    out
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn ext_for_mime(mime: &str) -> &'static str {
    match mime {
        "image/png" => "png",
        "image/webp" => "webp",
        "image/gif" => "gif",
        _ => "jpg",
    }
}

// ── 行结构 ───────────────────────────────────────────────
#[derive(Debug, Clone, Serialize)]
pub struct GalleryImageRow {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub source_url: Option<String>,
    pub mime: String,
    pub tags: String,
    pub favorite: bool,
    pub width: Option<i64>,
    pub height: Option<i64>,
    pub size_bytes: Option<i64>,
    pub created_at: i64,
    pub updated_at: i64,
    /// ★ v4.104.0（G4）：软删除时间戳。None=在画廊里；Some=已进回收站（可恢复/彻底删除）。
    pub deleted_at: Option<i64>,
    /// ★ v4.114.0（G9）：作者（可空）。网络图过几个月就想起不来是谁画的，这是唯一的溯源线索之一。
    pub author: Option<String>,
    /// ★ v4.114.0（G9）：来源（站点名 / 出处，可空）。下载被跨域挡住时尤其有用。
    pub origin: Option<String>,
}

// ── 入参结构（snake_case，与前端 invoke 透传一致）───────────
#[derive(Debug, Clone, Deserialize)]
pub struct AddGalleryImage {
    pub id: String,
    pub name: String,
    pub kind: String,
    #[serde(default)]
    pub data: Option<Vec<u8>>, // 本地图字节（前端传入原始字节）
    /// ★ v4.109.0（G3）：网格缩略图字节（本地图，最大边 400px JPEG）。可空——老前端/网络图不带
    #[serde(default)]
    pub thumb: Option<Vec<u8>>,
    #[serde(default)]
    pub source_url: Option<String>,
    #[serde(default = "default_img_mime")]
    pub mime: String,
    #[serde(default)]
    pub tags: String, // JSON 数组字符串
    #[serde(default)]
    pub favorite: Option<bool>,
    #[serde(default)]
    pub width: Option<i64>,
    #[serde(default)]
    pub height: Option<i64>,
    #[serde(default)]
    pub size_bytes: Option<i64>,
    /// ★ v4.114.0（G9）：作者 / 来源，都可空（None 表示「没填」，不是空字符串）
    #[serde(default)]
    pub author: Option<String>,
    #[serde(default)]
    pub origin: Option<String>,
}

fn default_img_mime() -> String {
    "image/jpeg".to_string()
}

#[derive(Debug, Clone, Deserialize)]
pub struct UpdateGalleryImage {
    pub id: String,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub tags: Option<String>,
    #[serde(default)]
    pub favorite: Option<bool>,
    #[serde(default)]
    pub source_url: Option<String>,
    /// ★ v4.114.0（G9）：None=不动；Some("")=清空
    #[serde(default)]
    pub author: Option<String>,
    #[serde(default)]
    pub origin: Option<String>,
}

// ── 列表 / 增 / 改 / 删 / 取字节 ──────────────────────
/// 所有查询共用的列清单（含 deleted_at，保证行结构与 SELECT 顺序一致）。
const GALLERY_COLS: &str = "id, name, kind, source_url, mime, tags, favorite, width, height, \
     size_bytes, created_at, updated_at, deleted_at, author, origin";

fn map_gallery_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<GalleryImageRow> {
    Ok(GalleryImageRow {
        id: r.get(0)?,
        name: r.get(1)?,
        kind: r.get(2)?,
        source_url: r.get(3)?,
        mime: r.get(4)?,
        tags: r.get(5)?,
        favorite: r.get::<_, i64>(6)? != 0,
        width: r.get(7)?,
        height: r.get(8)?,
        size_bytes: r.get(9)?,
        created_at: r.get(10)?,
        updated_at: r.get(11)?,
        deleted_at: r.get(12)?,
        author: r.get(13)?,
        origin: r.get(14)?,
    })
}

pub fn gallery_list(conn: &Connection) -> Result<Vec<GalleryImageRow>, String> {
    let sql = format!(
        "SELECT {} FROM gallery_images WHERE deleted_at IS NULL ORDER BY created_at DESC",
        GALLERY_COLS
    );
    let mut stmt = conn.prepare(&sql).map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([], |r| map_gallery_row(r))
        .map_err(|e| e.to_string())?;
    rows.collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string())
}

/// ★ v4.104.0（G4）：回收站列表（deleted_at 非空的软删行），按删除时间倒序。
pub fn gallery_trash_list(conn: &Connection) -> Result<Vec<GalleryImageRow>, String> {
    let sql = format!(
        "SELECT {} FROM gallery_images WHERE deleted_at IS NOT NULL ORDER BY deleted_at DESC",
        GALLERY_COLS
    );
    let mut stmt = conn.prepare(&sql).map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([], |r| map_gallery_row(r))
        .map_err(|e| e.to_string())?;
    rows.collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string())
}

pub fn gallery_get(conn: &Connection, id: &str) -> Result<GalleryImageRow, String> {
    let sql = format!(
        "SELECT {} FROM gallery_images WHERE id=?1 AND deleted_at IS NULL",
        GALLERY_COLS
    );
    conn.query_row(&sql, [id], |r| map_gallery_row(r))
        .map_err(|e| format!("画廊图片不存在 {}: {}", id, e))
}

/// ★ v4.137.0：id 会被直接拼进 `<id>.jpg` / `<id>_thumb.jpg` 文件名。
///   含 `..` / 路径分隔符时会写到 gallery 目录之外，必须只放行安全字符。
fn safe_gallery_id(id: &str) -> Result<(), String> {
    let ok = !id.trim().is_empty()
        && id.len() <= 128
        && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-');
    if ok {
        Ok(())
    } else {
        Err("图片标识不合法：只能用字母、数字、下划线、连字符，且不超过 128 字符".into())
    }
}

pub fn gallery_add(conn: &Connection, req: AddGalleryImage) -> Result<GalleryImageRow, String> {
    // ★ v4.137.0：先校验 id，再查重，最后才写盘。
    //   旧顺序是「先写 <id>.jpg 再 INSERT」——同 id 重复导入会把旧图字节覆盖掉，
    //   然后才因为 UNIQUE 约束报错，等于一次失败操作毁掉了已有图片。
    safe_gallery_id(&req.id)?;
    let dup: bool = conn
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM gallery_images WHERE id=?1)",
            rusqlite::params![&req.id],
            |r| r.get(0),
        )
        .map_err(|e| e.to_string())?;
    if dup {
        return Err(format!("图片标识 {} 已存在（不会覆盖已有文件）", req.id));
    }
    let now = now_ms();
    let kind = if req.kind == "remote" { "remote" } else { "local" };
    let storage_path: Option<String>;
    let thumb_path: Option<String>;

    if kind == "local" {
        let data = req.data.ok_or("本地图缺少图像字节（data）")?;
        if data.is_empty() {
            return Err("本地图字节为空".into());
        }
        let ext = ext_for_mime(&req.mime);
        let fname = format!("{}.{}", req.id, ext);
        let path = gallery_dir().join(&fname);
        std::fs::write(&path, &data).map_err(|e| format!("写入图片文件失败: {}", e))?;
        storage_path = Some(fname);

        // ★ v4.109.0（G3）：缩略图可选。前端传了就落盘，没传（老前端/异常）就留 NULL，
        //   网格会回退取原图，行为与之前一致 —— 不因缺缩略图阻断导入。
        thumb_path = match req.thumb {
            Some(t) if !t.is_empty() => {
                let tfname = format!("{}_thumb.jpg", req.id);
                match std::fs::write(gallery_dir().join(&tfname), &t) {
                    Ok(_) => Some(tfname),
                    Err(_) => None, // 缩略图写失败不阻断主流程，回退原图
                }
            }
            _ => None,
        };
    } else {
        req.source_url
            .as_ref()
            .filter(|u| !u.is_empty())
            .ok_or("网络图缺少 source_url")?;
        // ★ v4.136.0（A8）：远程图也允许落 400px 缩略图，**原图依然不落盘**。
        //   storage_path 保持 NULL → 预览/下载/设背景继续走 source_url；
        //   多的只有 <id>_thumb.jpg 这一张小图，网格不必每次回源拉整张大图。
        //   缩略图字节是前端从「后端取回的同源 data URL」用 canvas 压出来的 ——
        //   直接拿跨域 URL 画进 canvas 会被 taint，toBlob 会抛 SecurityError。
        //   没传（老前端 / 取图失败）就留 NULL，网格回退 source_url，行为与 A8 之前一致。
        storage_path = None;
        thumb_path = write_thumb(&req.id, req.thumb.as_deref());
    }

    conn.execute(
        "INSERT INTO gallery_images \
         (id, name, kind, storage_path, thumb_path, source_url, mime, tags, favorite, width, height, size_bytes, created_at, updated_at, author, origin) \
         VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16)",
        rusqlite::params![
            req.id,
            req.name,
            kind,
            storage_path,
            thumb_path,
            req.source_url,
            req.mime,
            req.tags,
            if req.favorite.unwrap_or(false) { 1 } else { 0 },
            req.width,
            req.height,
            req.size_bytes,
            now,
            now,
            req.author,
            req.origin
        ],
    )
    .map_err(|e| e.to_string())?;
    gallery_get(conn, &req.id)
}

pub fn gallery_update(conn: &Connection, req: UpdateGalleryImage) -> Result<(), String> {
    let now = now_ms();
    if let Some(name) = &req.name {
        conn.execute(
            "UPDATE gallery_images SET name=?1, updated_at=?2 WHERE id=?3",
            rusqlite::params![name, now, req.id],
        )
        .map_err(|e| e.to_string())?;
    }
    if let Some(tags) = &req.tags {
        conn.execute(
            "UPDATE gallery_images SET tags=?1, updated_at=?2 WHERE id=?3",
            rusqlite::params![tags, now, req.id],
        )
        .map_err(|e| e.to_string())?;
    }
    if let Some(fav) = req.favorite {
        conn.execute(
            "UPDATE gallery_images SET favorite=?1, updated_at=?2 WHERE id=?3",
            rusqlite::params![if fav { 1 } else { 0 }, now, req.id],
        )
        .map_err(|e| e.to_string())?;
    }
    if let Some(url) = &req.source_url {
        conn.execute(
            "UPDATE gallery_images SET source_url=?1, updated_at=?2 WHERE id=?3",
            rusqlite::params![url, now, req.id],
        )
        .map_err(|e| e.to_string())?;
    }
    // ★ v4.114.0（G9）：作者 / 来源。None=不动（只改别的字段时不该把标注清空），
    //   Some("")=显式清空。与 tags 同一套语义。
    if let Some(author) = &req.author {
        conn.execute(
            "UPDATE gallery_images SET author=?1, updated_at=?2 WHERE id=?3",
            rusqlite::params![author, now, req.id],
        )
        .map_err(|e| e.to_string())?;
    }
    if let Some(origin) = &req.origin {
        conn.execute(
            "UPDATE gallery_images SET origin=?1, updated_at=?2 WHERE id=?3",
            rusqlite::params![origin, now, req.id],
        )
        .map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// 回收站子目录（gallery/trash/）。
///
/// ★ 为什么单独子目录而不是留在原位：cache 的孤儿扫描 `flat_dir_files` **不递归**，
///   只看 gallery/ 顶层的文件；把软删图移进 trash/ 子目录后，它既不会被当孤儿误清，
///   又能完整保留字节供恢复 —— 不碰 cache 的「软删行算孤儿」既有语义（那条测的是视频）。
fn trash_dir() -> PathBuf {
    let d = gallery_dir().join("trash");
    let _ = std::fs::create_dir_all(&d);
    d
}

/// 移动文件：先尝试 rename（同盘瞬时），失败退回 copy+remove（跨盘/占用）。
/// 返回是否成功（失败时不删源，避免"移动失败却把字节弄丢"）。
fn move_file(from: &std::path::Path, to: &std::path::Path) -> bool {
    if std::fs::rename(from, to).is_ok() {
        return true;
    }
    if std::fs::copy(from, to).is_ok() {
        let _ = std::fs::remove_file(from);
        return true;
    }
    false
}

/// ★ v4.136.0（A8）：把一行涉及的文件（原图 + 缩略图）从 from 移到 to。
/// 远程图只有缩略图、本地图通常两个都有、老数据可能一个都没有；
/// 文件缺失一律跳过 —— 缩略图不是主数据，不能因为它不在就拦住删除/恢复。
fn move_row_files(
    storage: Option<&str>,
    thumb: Option<&str>,
    from: &std::path::Path,
    to: &std::path::Path,
) {
    for name in [storage, thumb].into_iter().flatten() {
        if name.is_empty() {
            continue;
        }
        let src = from.join(name);
        if src.is_file() {
            let _ = move_file(&src, &to.join(name));
        }
    }
}

/// ★ v4.136.0（A8）：彻底删除时把两个文件在 gallery/ 与 trash/ 两处都清掉。
/// 只删「有名有姓」的文件，绝不盲清目录（会踩到别的并发操作）。
fn remove_row_files(storage: Option<&str>, thumb: Option<&str>) {
    for name in [storage, thumb].into_iter().flatten() {
        if name.is_empty() {
            continue;
        }
        let _ = std::fs::remove_file(trash_dir().join(name));
        let _ = std::fs::remove_file(gallery_dir().join(name));
    }
}

/// ★ v4.104.0（G4）：删除改为**软删除** —— 行打 deleted_at 标记、本地图字节移入
///   `gallery/trash/`（不删，支持恢复）。网络图无文件，只打标记。
///   此前是硬删（行 + 文件一起没），误删无法挽回。
pub fn gallery_remove(conn: &Connection, id: &str) -> Result<(), String> {
    let (storage, thumb): (Option<String>, Option<String>) = conn
        .query_row(
            "SELECT storage_path, thumb_path FROM gallery_images WHERE id=?1 AND deleted_at IS NULL",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .map_err(|e| format!("图片不存在 {}: {}", id, e))?;
    let now = now_ms();
    conn.execute(
        "UPDATE gallery_images SET deleted_at=?1, updated_at=?1 WHERE id=?2 AND deleted_at IS NULL",
        rusqlite::params![now, id],
    )
    .map_err(|e| e.to_string())?;
    // ★ A8：远程图也有 <id>_thumb.jpg 了，软删必须一并移进 trash/，
    //   否则删掉的网络图会在磁盘上留一个永远没人认领的孤儿文件。
    move_row_files(
        storage.as_deref(),
        thumb.as_deref(),
        &gallery_dir(),
        &trash_dir(),
    );
    Ok(())
}

/// ★ v4.104.0（G4）：从回收站恢复 —— 本地图字节从 trash/ 移回 gallery/，清掉 deleted_at。
/// 本地图字节若已丢失则**明确报错**（恢复出来也是破图，不如让用户选彻底删除），绝不静默给出破格。
pub fn gallery_restore(conn: &Connection, id: &str) -> Result<(), String> {
    let (storage, thumb): (Option<String>, Option<String>) = conn
        .query_row(
            "SELECT storage_path, thumb_path FROM gallery_images WHERE id=?1 AND deleted_at IS NOT NULL",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .map_err(|e| format!("回收站里没有这张图 {}: {}", id, e))?;
    if let Some(sp) = &storage {
        let t = trash_dir().join(sp);
        if !t.is_file() {
            return Err("图片文件已丢失，无法恢复（可改为「彻底删除」清掉这条记录）".into());
        }
    }
    // ★ A8：原图（若有）与缩略图一起移回；缩略图丢了不阻断恢复 ——
    //   它不是主数据，网格会自动回退 source_url / 原图。
    move_row_files(
        storage.as_deref(),
        thumb.as_deref(),
        &trash_dir(),
        &gallery_dir(),
    );
    conn.execute(
        "UPDATE gallery_images SET deleted_at=NULL, updated_at=?1 WHERE id=?2",
        rusqlite::params![now_ms(), id],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

/// ★ v4.104.0（G4）：彻底删除（只能删回收站里的）—— 删行 + 删回收站字节（兼容清掉遗留的 gallery/ 字节）。
pub fn gallery_purge(conn: &Connection, id: &str) -> Result<(), String> {
    let (storage, thumb): (Option<String>, Option<String>) = conn
        .query_row(
            "SELECT storage_path, thumb_path FROM gallery_images WHERE id=?1 AND deleted_at IS NOT NULL",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .map_err(|e| format!("回收站里没有这张图 {}: {}", id, e))?;
    conn.execute(
        "DELETE FROM gallery_images WHERE id=?1 AND deleted_at IS NOT NULL",
        [id],
    )
    .map_err(|e| e.to_string())?;
    // ★ A8：远程图的缩略图也要一起删，不留孤儿文件。
    remove_row_files(storage.as_deref(), thumb.as_deref());
    Ok(())
}

/// ★ v4.104.0（G4）：清空回收站 —— 删掉所有软删行及其字节，活跃图**绝不波及**。
/// 返回清掉的条数。
///
/// ⚠️ 只删「有行对应」的文件，**不盲目清空 trash/ 目录**：
///   盲清会把其它并发单测/进程正在回收站里的文件一起带走（跨会话互相踩）。
pub fn gallery_empty_trash(conn: &Connection) -> Result<usize, String> {
    // ★ v4.136.0（A8）：过滤条件不能再只认 storage_path —— 远程图没有原图，
    //   只有缩略图，只按 storage_path 过滤会把它的文件永久漏在磁盘上。
    let files: Vec<String> = {
        let mut stmt = conn
            .prepare(
                "SELECT storage_path, thumb_path FROM gallery_images \
                 WHERE deleted_at IS NOT NULL",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |r| {
                Ok((
                    r.get::<_, Option<String>>(0)?,
                    r.get::<_, Option<String>>(1)?,
                ))
            })
            .map_err(|e| e.to_string())?;
        let mut out = Vec::new();
        for row in rows.filter_map(|r| r.ok()) {
            for name in [row.0, row.1].into_iter().flatten() {
                if !name.is_empty() {
                    out.push(name);
                }
            }
        }
        out
    };
    let n = conn
        .execute("DELETE FROM gallery_images WHERE deleted_at IS NOT NULL", [])
        .map_err(|e| e.to_string())?;
    for f in &files {
        let _ = std::fs::remove_file(trash_dir().join(f));
        let _ = std::fs::remove_file(gallery_dir().join(f));
    }
    Ok(n)
}

/// 批量取本地图字节，包成 data URL 回传（远程图不入参，调用方直接用 source_url）。
/// 一次 IPC 拿回所有本地图，避免网格逐格回源。
pub fn gallery_data(conn: &Connection, ids: &[String]) -> HashMap<String, String> {
    let mut map = HashMap::new();
    for id in ids {
        if let Some(s) = gallery_data_one(conn, id) {
            map.insert(id.clone(), s);
        }
    }
    map
}

/// 单图懒取：只回传指定 id 的本地图 data URL，找不到 / 非本地图 / 文件缺失一律返回 None。
///
/// ★ v4.102.0（P3 画廊懒加载）：前端网格原来在打开画廊时调用 `gallery_data`
///   一次性取回**全部**本地图字节并包成 data URL —— 200 张 × ~300KB base64 等于
///   一个 60MB 级的 IPC 回包尖峰 + 一个巨型 JS 对象，且整页要等全部取回才显示。
///   改为前端用 IntersectionObserver「滚到才取」：每张图只在这里按需取一次。
///   返回 Option 而非 Result：单图失败不应中断其它图，调用方保留占位即可。
pub fn gallery_data_one(conn: &Connection, id: &str) -> Option<String> {
    let row: Result<(Option<String>, String), _> = conn.query_row(
        "SELECT storage_path, mime FROM gallery_images WHERE id=?1 AND deleted_at IS NULL",
        [id],
        |r| Ok((r.get(0)?, r.get(1)?)),
    );
    match row {
        Ok((Some(sp), mime)) => std::fs::read(gallery_dir().join(&sp))
            .ok()
            .map(|b| format!("data:{};base64,{}", mime, b64_encode(&b))),
        _ => None,
    }
}

/// ★ v4.109.0（G3）：单图**缩略图** data URL。网格用它显示。
///
/// 回退策略：缩略图优先；老图没有 thumb_path（NULL）、或缩略图文件丢失时，
/// 回退取原图（`gallery_data_one`）—— 显示效果不降级，只是省内存改成了「有余力才省」。
/// 绝不返回空：能出图就出图，出不了才 None（调用方保留占位）。
pub fn gallery_thumb_one(conn: &Connection, id: &str) -> Option<String> {
    let thumb: Result<Option<String>, _> = conn.query_row(
        "SELECT thumb_path FROM gallery_images WHERE id=?1 AND deleted_at IS NULL",
        [id],
        |r| r.get(0),
    );
    if let Ok(Some(tp)) = thumb {
        if !tp.is_empty() {
            if let Ok(bytes) = std::fs::read(gallery_dir().join(&tp)) {
                return Some(format!("data:image/jpeg;base64,{}", b64_encode(&bytes)));
            }
        }
    }
    // 回退：没有缩略图（老图/网络图缩略图缺失）→ 取原图
    gallery_data_one(conn, id)
}

// ══════════════════════════════════════════════════════════════
// ★ v4.136.0（A8）远程图缩略图
//
// 为什么必须在 Rust 侧取字节、不在前端 fetch：
//   ① CSP 是 `default-src 'self'`，前端跨域 fetch 直接被拦；
//   ② 就算能 fetch，跨域 <img> 画进 canvas 会被 taint → toBlob 抛 SecurityError，
//      根本压不出 JPEG。data: URL 同源，canvas 可正常导出。
// 只取字节、**绝不落原图**；调用方压成 400px 缩略图后另存 <id>_thumb.jpg。
// 失败一律返回带原因的 Err，绝不返回「看起来像成功」的占位内容。
// ══════════════════════════════════════════════════════════════

/// 单次取回的字节上限。缩略图只有几十 KB，超过 20MB 的基本不是图，
/// 且 base64 过 IPC 还会再涨 33%，必须提前掐掉。
pub const REMOTE_FETCH_MAX_BYTES: usize = 20 * 1024 * 1024;

/// 由魔数判图片类型。不能只信 Content-Type：图床常回 `application/octet-stream`，
/// 防盗链页甚至回 `text/html` + 200，只信头会把 HTML 错误页当图片存进去。
fn sniff_image_mime(b: &[u8]) -> Option<&'static str> {
    if b.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some("image/jpeg")
    } else if b.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]) {
        Some("image/png")
    } else if b.starts_with(b"GIF87a") || b.starts_with(b"GIF89a") {
        Some("image/gif")
    } else if b.len() >= 12 && &b[0..4] == b"RIFF" && &b[8..12] == b"WEBP" {
        Some("image/webp")
    } else if b.starts_with(b"BM") {
        Some("image/bmp")
    } else {
        None
    }
}

/// 取回远程图并包成**同源 data URL** 回前端（不落盘、不写库）。
pub fn fetch_remote_image(url: &str) -> Result<String, String> {
    // 复用全站唯一的公网地址校验：拒绝 file:/data: 与本机/内网，防 SSRF。
    crate::core::web::is_public_http(url)?;
    let ua = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 \
              (KHTML, like Gecko) Chrome/124.0.0.0 Safari/537.36";
    let client = reqwest::blocking::Client::builder()
        .user_agent(ua)
        .timeout(std::time::Duration::from_secs(15))
        .redirect(reqwest::redirect::Policy::limited(5))
        .build()
        .map_err(|e| format!("HTTP 客户端构建失败: {}", e))?;
    let resp = client
        .get(url.trim())
        .send()
        .map_err(|e| format!("远程图片下载失败: {}", e))?;
    if !resp.status().is_success() {
        return Err(format!("远程图片返回 HTTP {}", resp.status()));
    }
    if let Some(len) = resp.content_length() {
        if len > REMOTE_FETCH_MAX_BYTES as u64 {
            return Err(format!(
                "远程图片过大（{} MB，上限 {} MB）",
                len / 1024 / 1024,
                REMOTE_FETCH_MAX_BYTES / 1024 / 1024
            ));
        }
    }
    let bytes = resp
        .bytes()
        .map_err(|e| format!("读取远程图片失败: {}", e))?;
    if bytes.is_empty() {
        return Err("远程图片是空的（0 字节）".into());
    }
    if bytes.len() > REMOTE_FETCH_MAX_BYTES {
        return Err(format!(
            "远程图片超过 {} MB 上限",
            REMOTE_FETCH_MAX_BYTES / 1024 / 1024
        ));
    }
    let mime = sniff_image_mime(bytes.as_ref())
        .ok_or_else(|| "该地址返回的不是图片（可能是防盗链页或 HTML 错误页）".to_string())?;
    Ok(format!("data:{};base64,{}", mime, b64_encode(bytes.as_ref())))
}

/// 给**已存在的远程图**补写缩略图（只写缩略图，storage_path 保持 NULL）。
/// 只接受 kind='remote' 的活跃行：不给本地图、也不给回收站里的行误写文件。
pub fn gallery_set_remote_thumb(
    conn: &Connection,
    id: &str,
    jpeg: &[u8],
) -> Result<(), String> {
    // ★ v4.137.0：与 gallery_add 同一把 id 闸门，别让补缩略图这条旁路写出目录外。
    safe_gallery_id(id)?;
    if jpeg.is_empty() {
        return Err("缩略图字节为空".into());
    }
    let kind: String = conn
        .query_row(
            "SELECT kind FROM gallery_images WHERE id=?1 AND deleted_at IS NULL",
            [id],
            |r| r.get(0),
        )
        .map_err(|_| format!("找不到这张图（或已在回收站）：{}", id))?;
    if kind != "remote" {
        return Err("只有网络图需要补缩略图（本地图导入时已生成）".into());
    }
    let fname = format!("{}_thumb.jpg", id);
    std::fs::write(gallery_dir().join(&fname), jpeg)
        .map_err(|e| format!("写入缩略图失败: {}", e))?;
    conn.execute(
        "UPDATE gallery_images SET thumb_path=?1, updated_at=?2 WHERE id=?3 AND deleted_at IS NULL",
        rusqlite::params![fname, now_ms(), id],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

#[derive(Debug, Clone, Serialize)]
pub struct RemoteThumbTarget {
    pub id: String,
    pub name: String,
    pub source_url: String,
}

/// 列出「还没有缩略图」的远程图。这是**查出来的真实状态**，不是推测：
/// 界面拿它显示「N 张待补」+ 逐条失败原因，用户点按钮才逐张处理，绝不后台自动跑。
pub fn gallery_remote_missing_thumb(
    conn: &Connection,
) -> Result<Vec<RemoteThumbTarget>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT id, name, source_url FROM gallery_images \
             WHERE kind='remote' AND deleted_at IS NULL \
               AND (thumb_path IS NULL OR thumb_path='') \
               AND source_url IS NOT NULL AND source_url<>'' \
             ORDER BY created_at DESC",
        )
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([], |r| {
            Ok(RemoteThumbTarget {
                id: r.get(0)?,
                name: r.get(1)?,
                source_url: r.get(2)?,
            })
        })
        .map_err(|e| e.to_string())?;
    rows.collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())
}

// ══════════════════════════════════════════════════════════════
// 单测：本地图「写盘 → 读回 → 包 data URL」这条链必须真通（G1）。
// 为什么必须测：这条链断了的表现是「导入成功但格子全黑」，
// 而 localStorage 时代根本没有落盘这一步 —— 这是本轮新引入的失败面，必须有守卫。
// ══════════════════════════════════════════════════════════════
#[cfg(test)]
mod tests {
    use super::*;
    use rusqlite::Connection;

    /// ★ v4.137.0：路径穿越 / 空白 / 超长标识一律在写盘前拒绝。
    #[test]
    fn 图片标识含路径分隔符必须在写盘前被拒绝() {
        for bad in ["../escape", "a/b", "", "   ", "a b", &"x".repeat(200)] {
            assert!(safe_gallery_id(bad).is_err(), "该标识不该放行：{}", bad);
        }
        assert!(safe_gallery_id("g_20261112-ab12").is_ok());
    }

    /// ★ v4.137.0：失败的重名导入不许改动已有图片的一个字节。
    #[test]
    fn 重复标识不得覆盖已有图片字节() {
        let conn = mem();
        let id = format!("t_dup_{}", now_ms());
        add_local(&conn, &id, vec![1, 2, 3]);
        let before = gallery_data_one(&conn, &id).unwrap();
        assert!(gallery_add(
            &conn,
            AddGalleryImage {
                id: id.clone(),
                name: "重复导入".into(),
                kind: "local".into(),
                data: Some(vec![9, 9, 9]),
                thumb: None,
                source_url: None,
                mime: "image/jpeg".into(),
                tags: "[]".into(),
                favorite: None,
                width: Some(1),
                height: Some(1),
                size_bytes: Some(3),
                author: None,
                origin: None,
            },
        )
        .is_err());
        let after = gallery_data_one(&conn, &id).unwrap();
        assert_eq!(after, before, "失败的重名导入不许改动已有字节");
        let _ = gallery_purge(&conn, &id);
    }

    fn mem() -> Connection {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch(include_str!("../data/migrations/0048_gallery_music.sql"))
            .unwrap();
        // ★ v4.109.0（G3）：thumb_path 列在 0057，测试库必须跟真库同一 schema
        c.execute_batch(include_str!("../data/migrations/0057_gallery_thumb.sql"))
            .unwrap();
        // ★ v4.114.0（G9）：author / origin 列在 0058，同上
        c.execute_batch(include_str!("../data/migrations/0058_gallery_meta.sql"))
            .unwrap();
        c
    }

    /// 便捷：加一张本地图（字节落真实 gallery 目录；测试用唯一 id 前缀，跑完自行清理）
    fn add_local(conn: &Connection, id: &str, data: Vec<u8>) {
        gallery_add(
            conn,
            AddGalleryImage {
                id: id.into(),
                name: "t".into(),
                kind: "local".into(),
                data: Some(data.clone()),
                thumb: None,
                source_url: None,
                mime: "image/jpeg".into(),
                tags: "[]".into(),
                favorite: None,
                width: Some(1),
                height: Some(1),
                size_bytes: Some(data.len() as i64),
                author: None,
                origin: None,
            },
        )
        .unwrap();
    }

    #[test]
    fn 软删除进回收站_列表不可见_回收站可见_可恢复() {
        let conn = mem();
        let id = format!("t_trash_{}", now_ms());
        add_local(&conn, &id, vec![1, 2, 3, 4]);
        // 软删
        gallery_remove(&conn, &id).unwrap();
        assert!(
            gallery_list(&conn).unwrap().iter().all(|r| r.id != id),
            "软删后活跃列表不应再出现"
        );
        assert!(
            gallery_trash_list(&conn).unwrap().iter().any(|r| r.id == id),
            "回收站列表应能看到"
        );
        assert!(gallery_data_one(&conn, &id).is_none(), "软删后不供字节");
        // 恢复
        gallery_restore(&conn, &id).unwrap();
        assert!(
            gallery_list(&conn).unwrap().iter().any(|r| r.id == id),
            "恢复后应回到活跃列表"
        );
        assert!(
            gallery_trash_list(&conn).unwrap().iter().all(|r| r.id != id),
            "恢复后应离开回收站"
        );
        assert!(
            gallery_data_one(&conn, &id).is_some(),
            "恢复后字节应可用（文件已从 trash 移回）"
        );
        // 清理：软删 + 彻底删除
        gallery_remove(&conn, &id).unwrap();
        gallery_purge(&conn, &id).unwrap();
    }

    #[test]
    fn 彻底删除_行与回收站字节都清掉() {
        let conn = mem();
        let id = format!("t_purge_{}", now_ms());
        add_local(&conn, &id, vec![9, 9, 9]);
        let active = gallery_dir().join(format!("{}.jpg", id));
        let trashed = trash_dir().join(format!("{}.jpg", id));
        gallery_remove(&conn, &id).unwrap();
        assert!(!active.exists(), "软删后活跃目录不应再有该文件");
        assert!(trashed.exists(), "字节应移入回收站保留（用于恢复）");
        gallery_purge(&conn, &id).unwrap();
        assert!(
            gallery_trash_list(&conn).unwrap().iter().all(|r| r.id != id),
            "彻底删除后行应消失"
        );
        assert!(!trashed.exists(), "彻底删除后回收站字节也要清掉");
    }

    #[test]
    fn 清空回收站_只清软删项_活跃项不动() {
        let conn = mem();
        let keep = format!("t_keep_{}", now_ms());
        let gone = format!("t_gone_{}", now_ms());
        add_local(&conn, &keep, vec![1]);
        add_local(&conn, &gone, vec![2]);
        gallery_remove(&conn, &gone).unwrap();
        let n = gallery_empty_trash(&conn).unwrap();
        assert_eq!(n, 1, "只清掉 1 条软删项");
        assert!(
            gallery_list(&conn).unwrap().iter().any(|r| r.id == keep),
            "活跃项必须保留"
        );
        assert!(gallery_trash_list(&conn).unwrap().is_empty(), "回收站已空");
        // 清理 keep
        gallery_remove(&conn, &keep).unwrap();
        gallery_empty_trash(&conn).unwrap();
    }

    #[test]
    fn 本地图字节写盘后能批量读回并包成data_url() {
        let conn = mem();
        let id = format!("t_gallerytest_{}", now_ms());
        let data: Vec<u8> = vec![0, 1, 200, 255];
        let row = gallery_add(
            &conn,
            AddGalleryImage {
                id: id.clone(),
                name: "测试图".to_string(),
                kind: "local".to_string(),
                data: Some(data.clone()),
                thumb: None,
                source_url: None,
                mime: "image/jpeg".to_string(),
                tags: "[\"a\",\"b\"]".to_string(),
                favorite: Some(true),
                width: Some(1600),
                height: Some(900),
                size_bytes: Some(data.len() as i64),
                author: None,
                origin: None,
            },
        )
        .unwrap();
        assert_eq!(row.kind, "local");
        assert!(row.favorite);
        assert_eq!(row.tags, "[\"a\",\"b\"]");

        // 批量取：必须能按 id 取回 data URL
        let map = gallery_data(&conn, &[id.clone()]);
        assert_eq!(
            map.get(&id).map(|s| s.as_str()),
            Some(format!("data:image/jpeg;base64,{}", b64_encode(&data)).as_str())
        );

        // 清理：软删 → 彻底删除（把回收站字节也清掉，别把测试文件留在真实目录）
        gallery_remove(&conn, &id).unwrap();
        assert!(gallery_get(&conn, &id).is_err());
        gallery_purge(&conn, &id).unwrap();
    }

    #[test]
    fn 单图懒取_gallery_data_one_命中返回data_url_缺失返回none() {
        let conn = mem();
        let id = format!("t_galleryone_{}", now_ms());
        let data: Vec<u8> = vec![9, 8, 7, 6, 5];
        gallery_add(
            &conn,
            AddGalleryImage {
                id: id.clone(),
                name: "懒取图".to_string(),
                kind: "local".to_string(),
                data: Some(data.clone()),
                thumb: None,
                source_url: None,
                mime: "image/jpeg".to_string(),
                tags: "[]".to_string(),
                favorite: None,
                width: Some(100),
                height: Some(100),
                size_bytes: Some(data.len() as i64),
                author: None,
                origin: None,
            },
        )
        .unwrap();
        // 命中：必须返回与批量一致的 data URL
        let one = gallery_data_one(&conn, &id);
        assert_eq!(
            one.as_deref(),
            Some(format!("data:image/jpeg;base64,{}", b64_encode(&data)).as_str())
        );
        // 未删时批量取也应对得上（确保两个函数同源）
        assert_eq!(gallery_data(&conn, &[id.clone()]).get(&id), one.as_ref());
        // 缺失 id：必须返回 None，绝不抛错（单图失败不应阻断整页）
        assert!(gallery_data_one(&conn, "不存在的id").is_none());
        // 删除后再取：必须 None
        gallery_remove(&conn, &id).unwrap();
        assert!(gallery_data_one(&conn, &id).is_none());
        gallery_purge(&conn, &id).unwrap();
    }

    #[test]
    fn 网络图只存地址不落盘_且缺地址必须报错() {
        let conn = mem();
        let id = format!("t_galleryremote_{}", now_ms());
        // 网络图缺 source_url → 必须报错
        assert!(gallery_add(
            &conn,
            AddGalleryImage {
                id: "bad_remote".into(),
                name: "缺地址".into(),
                kind: "remote".into(),
                data: None,
                thumb: None,
                source_url: None,
                mime: "image/jpeg".into(),
                tags: "[]".into(),
                favorite: None,
                width: None,
                height: None,
                size_bytes: None,
                author: None,
                origin: None,
            },
        )
        .is_err());

        gallery_add(
            &conn,
            AddGalleryImage {
                id: id.clone(),
                name: "远程图".into(),
                kind: "remote".into(),
                data: None,
                thumb: None,
                source_url: Some("https://x/y.jpg".into()),
                mime: "image/jpeg".into(),
                tags: "[]".into(),
                favorite: None,
                width: None,
                height: None,
                size_bytes: None,
                author: None,
                origin: None,
            },
        )
        .unwrap();
        // 网络图没有落盘字节，gallery_data 不该给出 data URL（调用方直接用 source_url）
        let map = gallery_data(&conn, &[id.clone()]);
        assert!(map.get(&id).is_none());
        gallery_remove(&conn, &id).unwrap();
        gallery_purge(&conn, &id).unwrap();
    }

    #[test]
    fn 缩略图落盘_取缩略图得缩略图_取原图得原图() {
        // ★ v4.109.0（G3）：网格必须拿到缩略图、预览必须拿到原图，两条链不能串。
        let conn = mem();
        let id = format!("g_thumb_test_{}", now_ms());
        let full: Vec<u8> = vec![9, 8, 7, 6, 5];
        let thumb: Vec<u8> = vec![1, 2, 3];
        gallery_add(
            &conn,
            AddGalleryImage {
                id: id.clone(),
                name: "缩略图测试".into(),
                kind: "local".into(),
                data: Some(full.clone()),
                thumb: Some(thumb.clone()),
                source_url: None,
                mime: "image/jpeg".into(),
                tags: "[]".into(),
                favorite: None,
                width: Some(1),
                height: Some(1),
                size_bytes: Some(full.len() as i64),
                author: None,
                origin: None,
            },
        )
        .unwrap();

        // 缩略图取回缩略图字节
        assert_eq!(
            gallery_thumb_one(&conn, &id).unwrap(),
            format!("data:image/jpeg;base64,{}", b64_encode(&thumb))
        );
        // 原图取回原图字节（两条路径必须不同，否则网格/预览串了）
        assert_eq!(
            gallery_data_one(&conn, &id).unwrap(),
            format!("data:image/jpeg;base64,{}", b64_encode(&full))
        );

        gallery_remove(&conn, &id).unwrap();
        gallery_purge(&conn, &id).unwrap();
    }

    #[test]
    fn 无缩略图时取缩略图回退到原图() {
        // 老图/网络图没有 thumb_path：gallery_thumb_one 必须回退取原图，不能返回空（网格不降级）
        let conn = mem();
        let id = format!("g_nothumb_test_{}", now_ms());
        let full: Vec<u8> = vec![4, 4, 4];
        gallery_add(
            &conn,
            AddGalleryImage {
                id: id.clone(),
                name: "无缩略图".into(),
                kind: "local".into(),
                data: Some(full.clone()),
                thumb: None,
                source_url: None,
                mime: "image/jpeg".into(),
                tags: "[]".into(),
                favorite: None,
                width: Some(1),
                height: Some(1),
                size_bytes: Some(full.len() as i64),
                author: None,
                origin: None,
            },
        )
        .unwrap();
        assert_eq!(
            gallery_thumb_one(&conn, &id).unwrap(),
            format!("data:image/jpeg;base64,{}", b64_encode(&full)),
            "没有缩略图时必须回退到原图，而不是返回空让格子空着"
        );
        gallery_remove(&conn, &id).unwrap();
        gallery_purge(&conn, &id).unwrap();
    }

    #[test]
    fn 来源与作者随新增落库且能读回_改动才生效_显式空串才算清空() {
        // ★ v4.114.0（G9）：新增带 author/origin → list/get 读回一致；
        //   update 不传（None）必须**不动**旧值（只改标签时不该把标注抹掉），
        //   传空串才是显式清空。这条不锁住就会出现「改个标签，作者没了」。
        let conn = mem();
        let id = format!("g_meta_{}", now_ms());
        let data: Vec<u8> = vec![7, 7, 7];
        let row = gallery_add(
            &conn,
            AddGalleryImage {
                id: id.clone(),
                name: "带标注的图".into(),
                kind: "local".into(),
                data: Some(data.clone()),
                thumb: None,
                source_url: None,
                mime: "image/jpeg".into(),
                tags: "[]".into(),
                favorite: None,
                width: Some(1),
                height: Some(1),
                size_bytes: Some(data.len() as i64),
                author: Some("某画师".into()),
                origin: Some("某站点".into()),
            },
        )
        .unwrap();
        assert_eq!(row.author.as_deref(), Some("某画师"));
        assert_eq!(row.origin.as_deref(), Some("某站点"));

        // 列表里也要读得到（前端靠 list 渲染，不能只 get 有）
        let in_list = gallery_list(&conn)
            .unwrap()
            .into_iter()
            .find(|r| r.id == id)
            .expect("列表里必须有这张图");
        assert_eq!(in_list.author.as_deref(), Some("某画师"));
        assert_eq!(in_list.origin.as_deref(), Some("某站点"));

        // 只改标签：author/origin 必须原样不动
        gallery_update(
            &conn,
            UpdateGalleryImage {
                id: id.clone(),
                name: None,
                tags: Some("[\"角色\"]".into()),
                favorite: None,
                source_url: None,
                author: None,
                origin: None,
            },
        )
        .unwrap();
        let after = gallery_get(&conn, &id).unwrap();
        assert_eq!(after.author.as_deref(), Some("某画师"), "不传 author 就不该动它");
        assert_eq!(after.origin.as_deref(), Some("某站点"), "不传 origin 就不该动它");

        // 显式清空：传空串才允许清掉
        gallery_update(
            &conn,
            UpdateGalleryImage {
                id: id.clone(),
                name: None,
                tags: None,
                favorite: None,
                source_url: None,
                author: Some(String::new()),
                origin: Some(String::new()),
            },
        )
        .unwrap();
        let cleared = gallery_get(&conn, &id).unwrap();
        assert_eq!(cleared.author.as_deref(), Some(""), "传空串应当被当作显式清空");
        assert_eq!(cleared.origin.as_deref(), Some(""));

        // 没填标注的图：必须是 None 而不是空串（空串会被界面当成「填了但为空」）
        let id2 = format!("g_meta2_{}", now_ms());
        let row2 = gallery_add(
            &conn,
            AddGalleryImage {
                id: id2.clone(),
                name: "没标注".into(),
                kind: "local".into(),
                data: Some(data.clone()),
                thumb: None,
                source_url: None,
                mime: "image/jpeg".into(),
                tags: "[]".into(),
                favorite: None,
                width: Some(1),
                height: Some(1),
                size_bytes: Some(data.len() as i64),
                author: None,
                origin: None,
            },
        )
        .unwrap();
        assert!(row2.author.is_none());
        assert!(row2.origin.is_none());

        gallery_remove(&conn, &id).unwrap();
        gallery_purge(&conn, &id).unwrap();
        gallery_remove(&conn, &id2).unwrap();
        gallery_purge(&conn, &id2).unwrap();
    }

    // ── ★ v4.136.0（A8）远程图缩略图：全部本地测，绝不联网 ───────────
    fn add_remote(conn: &Connection, id: &str, thumb: Option<Vec<u8>>) {
        gallery_add(
            conn,
            AddGalleryImage {
                id: id.into(),
                name: "远程图".into(),
                kind: "remote".into(),
                data: None,
                thumb,
                source_url: Some(format!("https://example.com/{}.jpg", id)),
                mime: "image/jpeg".into(),
                tags: "[]".into(),
                favorite: None,
                width: None,
                height: None,
                size_bytes: None,
                author: None,
                origin: None,
            },
        )
        .unwrap();
    }

    #[test]
    fn A8_魔数识别只认真图片_HTML错误页不算() {
        assert_eq!(sniff_image_mime(&[0xFF, 0xD8, 0xFF, 0xE0]), Some("image/jpeg"));
        assert_eq!(
            sniff_image_mime(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]),
            Some("image/png")
        );
        assert_eq!(sniff_image_mime(b"GIF89a...."), Some("image/gif"));
        assert_eq!(sniff_image_mime(b"RIFF1234WEBP"), Some("image/webp"));
        assert_eq!(sniff_image_mime(b"<!DOCTYPE html><html>"), None);
        assert_eq!(sniff_image_mime(b"404 Not Found"), None);
    }

    #[test]
    fn A8_取远程图拒绝非公网地址_不联网也能挡住() {
        // 只验证「发请求之前」的校验分支：离线也能跑门禁，也不会真打本机/内网。
        for bad in [
            "file:///C:/Windows/win.ini",
            "javascript:alert(1)",
            "http://127.0.0.1:8080/a.png",
            "http://192.168.1.1/a.png",
            "https://localhost/a.png",
        ] {
            assert!(fetch_remote_image(bad).is_err(), "{} 本该被拒绝", bad);
        }
    }

    #[test]
    fn A8_远程图带缩略图新增_只落缩略图不落原图() {
        let conn = mem();
        let id = format!("g_a8_remote_{}", now_ms());
        let thumb: Vec<u8> = vec![0xFF, 0xD8, 0xFF, 1, 2, 3];
        add_remote(&conn, &id, Some(thumb.clone()));
        let (sp, tp): (Option<String>, Option<String>) = conn
            .query_row(
                "SELECT storage_path, thumb_path FROM gallery_images WHERE id=?1",
                [&id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert!(sp.is_none(), "A8 不能把远程原图落盘（storage_path 必须仍是 NULL）");
        let expect_tp = format!("{}_thumb.jpg", id);
        assert_eq!(tp.as_deref(), Some(expect_tp.as_str()));
        assert_eq!(
            gallery_thumb_one(&conn, &id),
            Some(format!("data:image/jpeg;base64,{}", b64_encode(&thumb)))
        );
        // 网格能拿到缩略图，但「原图」通道对远程图必须仍是 None ——
        // 预览/下载继续用 source_url，绝不能假装本机有原图。
        assert!(gallery_data_one(&conn, &id).is_none());
        let _ = std::fs::remove_file(gallery_dir().join(&expect_tp));
    }

    #[test]
    fn A8_待补列表是真实状态_补写后减少_本地图与空字节拒绝() {
        let conn = mem();
        let a = format!("g_a8_a_{}", now_ms());
        let b = format!("g_a8_b_{}", now_ms());
        let local = format!("g_a8_local_{}", now_ms());
        add_remote(&conn, &a, None);
        add_remote(&conn, &b, Some(vec![1, 2]));
        add_local(&conn, &local, vec![9, 9]);

        let missing = gallery_remote_missing_thumb(&conn).unwrap();
        assert_eq!(missing.len(), 1, "只该列出真正没有缩略图的那张");
        assert_eq!(missing[0].id, a);
        assert!(missing[0].source_url.starts_with("https://"));

        assert!(gallery_set_remote_thumb(&conn, &local, &[1, 2, 3]).is_err());
        assert!(gallery_set_remote_thumb(&conn, &a, &[]).is_err());
        assert!(gallery_set_remote_thumb(&conn, "不存在的id", &[1, 2, 3]).is_err());

        gallery_set_remote_thumb(&conn, &a, &[0xFF, 0xD8, 0xFF, 7]).unwrap();
        assert!(gallery_remote_missing_thumb(&conn).unwrap().is_empty());
        assert!(gallery_thumb_one(&conn, &a).is_some());

        for id in [&a, &b, &local] {
            let _ = std::fs::remove_file(gallery_dir().join(format!("{}_thumb.jpg", id)));
            let _ = std::fs::remove_file(gallery_dir().join(format!("{}.jpg", id)));
        }
    }

    #[test]
    fn A8_删除远程图不留孤儿缩略图_恢复与彻底删除都带上它() {
        let conn = mem();
        let id = format!("g_a8_del_{}", now_ms());
        add_remote(&conn, &id, Some(vec![0xFF, 0xD8, 0xFF, 1]));
        let tf = format!("{}_thumb.jpg", id);
        assert!(gallery_dir().join(&tf).is_file());

        gallery_remove(&conn, &id).unwrap();
        assert!(!gallery_dir().join(&tf).is_file(), "软删后顶层不该留孤儿文件");
        assert!(trash_dir().join(&tf).is_file(), "缩略图应随行进回收站");
        assert!(gallery_list(&conn).unwrap().is_empty());

        gallery_restore(&conn, &id).unwrap();
        assert!(gallery_dir().join(&tf).is_file(), "恢复时缩略图要跟着回来");
        assert!(gallery_thumb_one(&conn, &id).is_some());

        gallery_remove(&conn, &id).unwrap();
        gallery_purge(&conn, &id).unwrap();
        assert!(!trash_dir().join(&tf).is_file(), "彻底删除后两处都不该留文件");
        assert!(!gallery_dir().join(&tf).is_file());
    }

    #[test]
    fn A8_清空回收站也能清掉远程图缩略图() {
        let conn = mem();
        let id = format!("g_a8_empty_{}", now_ms());
        add_remote(&conn, &id, Some(vec![0xFF, 0xD8, 0xFF, 2]));
        let tf = format!("{}_thumb.jpg", id);
        gallery_remove(&conn, &id).unwrap();
        assert!(trash_dir().join(&tf).is_file());
        assert_eq!(gallery_empty_trash(&conn).unwrap(), 1);
        assert!(!trash_dir().join(&tf).is_file());
        assert!(!gallery_dir().join(&tf).is_file());
    }
}
