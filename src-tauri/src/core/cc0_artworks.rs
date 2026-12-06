// ★ v4.142.0：CC0 / 公共领域机构图库的**真实藏品**（可合法下载 + 展示）
//
// 为什么这一版必须做：v4.141.0 的「画廊图源目录」只是 5 条静态说明，用户
// 看不到一张真图、也拿不到一条可下载的原图直链。本模块把两家 keyless 官方
// API 接进来，逐条返回 isPublicDomain / share_license_status=CC0 且确有图的对象。
//
// 合规口径（别放宽）：
//   · 只接 CC0 机构：Met Open Access / Cleveland Open Access。两者官方声明
//     「可下载、可用于任何应用、可再分发、无需署名」。Unsplash / Pexels API
//     禁 re-host，故宫 / 国博禁 APP 数字展示 → 一律排除。
//   · Met `/public/collection/v1/search` 2026-10-01 已退役（410），必须 v1.1。
//   · **原图绝不落本机**：存入画廊沿用 A8 —— kind='remote'、storage_path=NULL，
//     只存官方原图 URL + 作者 + 官方对象页；缩略图由 A8 的 400px 链路另行补齐。
//   · 用户点「载入」才联网，绝不后台自动抓（A8 同款纪律）。
//   · 三态：两家都取不到 → Err（界面标 error），不返回空列表冒充「没有藏品」。

use std::time::Duration;

use rusqlite::Connection;
use serde::Deserialize;

use crate::core::content_board::BoardEntry;
use crate::core::{gallery, web};

const MET_SEARCH: &str =
    "https://collectionapi.metmuseum.org/public/collection/v1.1/search?isPublicDomain=true&hasImages=true&q=landscape";
const MET_OBJECT: &str = "https://collectionapi.metmuseum.org/public/collection/v1/objects/";
const CLEV_FEED: &str = "https://openaccess-api.clevelandart.org/api/artworks/?cc0=1&has_image=1&limit=8";
const TIMEOUT_SECS: u64 = 6;
const MAX_BYTES: u64 = 2 * 1024 * 1024;

/// 允许存入画廊的图片 CDN 白名单（防 SSRF，也防把任意站点的图冒充 CC0）。
pub const IMAGE_HOSTS: [&str; 2] = ["images.metmuseum.org", "openaccess-cdn.clevelandart.org"];
pub const DETAIL_HOSTS: [&str; 2] = ["www.metmuseum.org", "clevelandart.org"];

#[derive(Debug, Deserialize)]
struct MetSearch {
    #[serde(rename = "objectIDs", default)]
    object_ids: Option<Vec<i64>>,
}

#[derive(Debug, Deserialize)]
struct MetObject {
    #[serde(rename = "objectID", default)]
    object_id: Option<i64>,
    #[serde(default)]
    title: Option<String>,
    #[serde(rename = "artistDisplayName", default)]
    artist: Option<String>,
    #[serde(rename = "isPublicDomain", default)]
    public_domain: Option<bool>,
    #[serde(rename = "primaryImage", default)]
    primary_image: Option<String>,
    #[serde(rename = "primaryImageSmall", default)]
    primary_small: Option<String>,
    #[serde(rename = "objectURL", default)]
    object_url: Option<String>,
    #[serde(rename = "objectDate", default)]
    object_date: Option<String>,
}

#[derive(Debug, Deserialize)]
struct ClevFeed {
    #[serde(default)]
    data: Option<Vec<ClevItem>>,
}

#[derive(Debug, Deserialize)]
struct ClevItem {
    #[serde(default)]
    id: Option<i64>,
    #[serde(default)]
    title: Option<String>,
    #[serde(rename = "share_license_status", default)]
    license: Option<String>,
    #[serde(default)]
    url: Option<String>,
    #[serde(rename = "creation_date", default)]
    date: Option<String>,
    #[serde(default)]
    images: Option<ClevImages>,
    #[serde(default)]
    creators: Option<Vec<ClevCreator>>,
}

#[derive(Debug, Deserialize)]
struct ClevImages {
    #[serde(default)]
    web: Option<ClevImage>,
}

#[derive(Debug, Deserialize)]
struct ClevImage {
    #[serde(default)]
    url: Option<String>,
}

#[derive(Debug, Deserialize)]
struct ClevCreator {
    #[serde(default)]
    description: Option<String>,
}

fn get(url: &str) -> Result<String, String> {
    web::http_get_text(url, TIMEOUT_SECS, MAX_BYTES)
}

fn host_allowed(url: &str, hosts: &[&str]) -> bool {
    let Some(rest) = url.strip_prefix("https://").or_else(|| url.strip_prefix("http://")) else {
        return false;
    };
    let host = rest.split('/').next().unwrap_or("").to_ascii_lowercase();
    hosts.iter().any(|h| host == *h || host.ends_with(&format!(".{}", h)))
}

fn art_entry(
    id: &str,
    title: &str,
    subtitle: &str,
    detail_url: &str,
    image_url: &str,
    download_url: &str,
    note: &str,
) -> BoardEntry {
    BoardEntry {
        id: id.into(),
        title: title.into(),
        subtitle: subtitle.into(),
        metric: 0,
        metric_label: String::new(),
        license: "CC0".into(),
        detail_url: detail_url.into(),
        note: note.into(),
        image_url: Some(image_url.into()),
        download_url: Some(download_url.into()),
        status: Some("可下载 · 可展示".into()),
        verified_at: Some("2026-11-14".into()),
    }
}

fn met_entries(limit: usize) -> Result<Vec<BoardEntry>, String> {
    let text = get(MET_SEARCH).map_err(|e| format!("Met v1.1 检索失败：{}", e))?;
    let s: MetSearch = serde_json::from_str(&text)
        .map_err(|e| format!("Met 检索返回结构异常：{}", e))?;
    let ids = s.object_ids.unwrap_or_default();
    if ids.is_empty() {
        return Err("Met 检索返回 0 个对象；按纪律不把它当成「没有藏品」。".into());
    }
    let mut out = Vec::new();
    for id in ids.into_iter().take(limit.saturating_mul(2)) {
        if out.len() >= limit {
            break;
        }
        let url = format!("{}{}", MET_OBJECT, id);
        let Ok(t) = get(&url) else { continue };
        let Ok(o) = serde_json::from_str::<MetObject>(&t) else { continue };
        if o.public_domain != Some(true) {
            continue;
        }
        let big = o.primary_image.unwrap_or_default();
        let small = o.primary_small.unwrap_or_default();
        if big.is_empty() || !host_allowed(&big, &IMAGE_HOSTS) {
            continue;
        }
        let preview = if small.is_empty() || !host_allowed(&small, &IMAGE_HOSTS) { &big } else { &small };
        let title = o.title.unwrap_or_default();
        if title.is_empty() {
            continue;
        }
        let artist = o.artist.unwrap_or_default();
        let date = o.object_date.unwrap_or_default();
        let sub = [artist.clone(), date].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join(" · ");
        out.push(art_entry(
            &format!("met:{}", o.object_id.unwrap_or(id)),
            &title,
            &sub,
            o.object_url.as_deref().unwrap_or("https://www.metmuseum.org/art/collection"),
            preview,
            &big,
            "Met Open Access（CC0）。官方 API v1.1 检索 + objects/{id} 逐件核验 isPublicDomain=true 且 primaryImage 非空。可下载、可再分发、可用于展示；本应用只存 URL，原图不落本机。",
        ));
        std::thread::sleep(Duration::from_millis(120));
    }
    if out.is_empty() {
        return Err("Met 逐件核验后没有一件同时满足 CC0 + 有官方图直链；按纪律不把它当成「没有藏品」。".into());
    }
    Ok(out)
}

fn clev_entries(limit: usize) -> Result<Vec<BoardEntry>, String> {
    let text = get(CLEV_FEED).map_err(|e| format!("Cleveland CC0 目录失败：{}", e))?;
    let f: ClevFeed = serde_json::from_str(&text)
        .map_err(|e| format!("Cleveland 返回结构异常：{}", e))?;
    let data = f.data.unwrap_or_default();
    if data.is_empty() {
        return Err("Cleveland CC0 目录返回 0 条；按纪律不把它当成「没有藏品」。".into());
    }
    let mut out = Vec::new();
    for x in data.into_iter() {
        if out.len() >= limit {
            break;
        }
        if x.license.as_deref() != Some("CC0") {
            continue;
        }
        let img = x
            .images
            .as_ref()
            .and_then(|i| i.web.as_ref())
            .and_then(|w| w.url.clone())
            .unwrap_or_default();
        if img.is_empty() || !host_allowed(&img, &IMAGE_HOSTS) {
            continue;
        }
        let title = x.title.unwrap_or_default();
        if title.is_empty() {
            continue;
        }
        let creator = x
            .creators
            .as_ref()
            .and_then(|v| v.first())
            .and_then(|c| c.description.clone())
            .unwrap_or_default();
        let date = x.date.unwrap_or_default();
        let sub = [creator, date].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · ");
        let detail = x.url.unwrap_or_else(|| "https://www.clevelandart.org/open-access".into());
        out.push(art_entry(
            &format!("clev:{}", x.id.unwrap_or(0)),
            &title,
            &sub,
            &detail,
            &img,
            &img,
            "Cleveland Museum of Art Open Access（CC0）。官方 share_license_status=CC0 逐条核验，images.web.url 为官方图直链；官方条款允许任何应用使用、无需付费或限制。本应用只存 URL，原图不落本机。",
        ));
    }
    if out.is_empty() {
        return Err("Cleveland 逐条核验后没有一件同时满足 CC0 + 有官方图直链；按纪律不把它当成「没有藏品」。".into());
    }
    Ok(out)
}

/// 两家分别取，任一成功即可；两家都失败才 Err（三态：不拿空列表冒充空榜）。
pub fn list_artworks(limit: usize) -> Result<Vec<BoardEntry>, String> {
    let limit = limit.clamp(1, 20);
    let half = (limit / 2).max(1);
    let met = met_entries(half);
    std::thread::sleep(Duration::from_millis(250));
    let clev = clev_entries(limit.saturating_sub(half).max(1));
    match (met, clev) {
        (Ok(a), Ok(b)) => Ok(a.into_iter().chain(b).collect()),
        (Ok(a), Err(_)) => Ok(a),
        (Err(_), Ok(b)) => Ok(b),
        (Err(a), Err(b)) => Err(format!("{}；{}", a, b)),
    }
}

/// 存入画廊的请求体。所有 URL 必须是官方白名单域名，防止把任意图冒充 CC0。
#[derive(Debug, Clone, Deserialize)]
pub struct SaveArtwork {
    pub title: String,
    #[serde(default)]
    pub artist: String,
    pub image_url: String,
    pub download_url: String,
    pub detail_url: String,
    #[serde(default)]
    pub source: String,
}

/// 存入画廊（A8 口径）：kind='remote'、storage_path=NULL、thumb_path=NULL。
/// 返回新建（或已存在）的图片 id；重复存同一张原图幂等。
pub fn save_to_gallery(conn: &Connection, req: SaveArtwork) -> Result<String, String> {
    if req.title.trim().is_empty() {
        return Err("藏品缺标题".into());
    }
    for (name, u) in [
        ("原图", req.download_url.as_str()),
        ("预览图", req.image_url.as_str()),
    ] {
        web::is_public_http(u).map_err(|e| format!("{}链接不合法：{}", name, e))?;
        if !host_allowed(u, &IMAGE_HOSTS) {
            return Err(format!("{}不在 CC0 官方 CDN 白名单内：{}", name, u));
        }
    }
    if !req.detail_url.is_empty() && !host_allowed(&req.detail_url, &DETAIL_HOSTS) {
        return Err("官方对象页不在机构域名白名单内".into());
    }
    let existing: Option<String> = conn
        .query_row(
            "SELECT id FROM gallery_images WHERE source_url=?1 AND deleted_at IS NULL LIMIT 1",
            [req.download_url.trim()],
            |r| r.get(0),
        )
        .ok();
    if let Some(id) = existing {
        return Ok(id);
    }
    let id = format!("cc0-{}", uuid::Uuid::new_v4());
    let tag = if req.source == "cleveland" { "克利夫兰艺术博物馆" } else { "大都会艺术博物馆" };
    let tags = serde_json::to_string(&["CC0", tag]).unwrap_or_else(|_| "[\"CC0\"]".into());
    gallery::gallery_add(
        conn,
        gallery::AddGalleryImage {
            id: id.clone(),
            name: req.title.trim().to_string(),
            kind: "remote".into(),
            data: None,
            thumb: None,
            source_url: Some(req.download_url.trim().to_string()),
            mime: "image/jpeg".into(),
            tags,
            favorite: None,
            width: None,
            height: None,
            size_bytes: None,
            author: Some(req.artist.trim().to_string()),
            origin: Some(req.detail_url.trim().to_string()),
        },
    )
    .map_err(|e| format!("存入画廊失败：{}", e))?;
    Ok(id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusqlite::params;

    fn mem() -> Connection {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch(include_str!("../data/migrations/0048_gallery_music.sql")).unwrap();
        c.execute_batch(include_str!("../data/migrations/0057_gallery_thumb.sql")).unwrap();
        c.execute_batch(include_str!("../data/migrations/0058_gallery_meta.sql")).unwrap();
        c
    }

    fn req() -> SaveArtwork {
        SaveArtwork {
            title: "Sunset".into(),
            artist: "John Frederick Kensett".into(),
            image_url: "https://images.metmuseum.org/CRDImages/ad/web-large/ap74.37.jpg".into(),
            download_url: "https://images.metmuseum.org/CRDImages/ad/original/ap74.37.jpg".into(),
            detail_url: "https://www.metmuseum.org/art/collection/search/11324".into(),
            source: "met".into(),
        }
    }

    #[test]
    fn 官方CDN白名单只认两家机构() {
        assert!(host_allowed("https://images.metmuseum.org/a.jpg", &IMAGE_HOSTS));
        assert!(host_allowed("https://openaccess-cdn.clevelandart.org/a.jpg", &IMAGE_HOSTS));
        assert!(!host_allowed("https://evil.example.com/a.jpg", &IMAGE_HOSTS));
        assert!(!host_allowed("http://127.0.0.1/a.jpg", &IMAGE_HOSTS));
    }

    #[test]
    fn 非白名单图片一律拒收() {
        let c = mem();
        let mut r = req();
        r.download_url = "https://evil.example.com/a.jpg".into();
        assert!(save_to_gallery(&c, r).is_err());
        let n: i64 = c.query_row("SELECT COUNT(*) FROM gallery_images", [], |x| x.get(0)).unwrap();
        assert_eq!(n, 0);
    }

    #[test]
    fn 存入画廊只存URL不落原图且重复幂等() {
        let c = mem();
        let a = save_to_gallery(&c, req()).unwrap();
        let b = save_to_gallery(&c, req()).unwrap();
        assert_eq!(a, b, "同一张原图重复存必须幂等");
        let (n, kind, storage, thumb, src, author, origin): (i64, String, Option<String>, Option<String>, String, String, String) = c
            .query_row(
                "SELECT COUNT(*), kind, storage_path, thumb_path, source_url, COALESCE(author,''), COALESCE(origin,'') FROM gallery_images",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?)),
            )
            .unwrap();
        assert_eq!(n, 1);
        assert_eq!(kind, "remote");
        assert!(storage.is_none(), "A8：原图绝不落本机");
        assert!(thumb.is_none());
        assert!(src.contains("images.metmuseum.org"));
        assert_eq!(author, "John Frederick Kensett");
        assert!(origin.contains("metmuseum.org"));
        // 删除链路核对：软删/清空都会按 id 命中这一行，不留孤儿文件（本行无本地文件）。
        c.execute("UPDATE gallery_images SET deleted_at=1 WHERE id=?1", params![a]).unwrap();
        assert_eq!(
            c.query_row("SELECT COUNT(*) FROM gallery_images WHERE deleted_at IS NULL", [], |r| r.get::<_, i64>(0)).unwrap(),
            0
        );
    }
}
