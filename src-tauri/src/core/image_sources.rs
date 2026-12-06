// ★ v4.150.0：图片下载源（多源检索 + 源配置 + 存入画廊）
//
// ══════════════════════════════════════════════════════════════
// 可用源（2026-11-23 本机逐条实测）：
//   · Met Open Access（v1.1）        —— CC0 / 公共领域，官方原图 CDN 白名单
//   · Cleveland Museum Open Access   —— CC0，官方原图 CDN
//   · NASA Image Library             —— 美国政府作品，公共领域
// 不可用并明确不接（写进配置面板的 unavailable 列表，不装假源）：
//   · Art Institute of Chicago API   —— Cloudflare 403（实测）
//   · Smithsonian Open Access        —— 缺 API key（实测 403 API_KEY_MISSING）
//   · Openverse / Wikimedia / LOC    —— 本机连接超时（实测）
//
// 合规口径（与 cc0_artworks / gallery A8 一致，别放宽）：
//   · 只接明确允许下载/展示的机构；Unsplash / Pexels 禁 re-host，不接。
//   · 原图**不落本机**：存入画廊 = kind='remote' + 官方原图 URL（storage_path=NULL），
//     缩略图走 A8 的 400px 链路；下载 = 现取现给用户，不缓存。
//   · 源可配置（启用/默认检索词）存 image_sources 表；空表 = 代码默认值。
//   · 三态：某源取不到就 Err（带原因），绝不返回空列表冒充「没有图」。
// ══════════════════════════════════════════════════════════════

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};

use crate::core::{gallery, media_hub, web};

const TIMEOUT_SECS: u64 = 8;
const MAX_BYTES: u64 = 4 * 1024 * 1024;

const MET_SEARCH: &str =
    "https://collectionapi.metmuseum.org/public/collection/v1.1/search?isPublicDomain=true&hasImages=true";
const MET_OBJECT: &str = "https://collectionapi.metmuseum.org/public/collection/v1/objects/";
const CLEV_SEARCH: &str =
    "https://openaccess-api.clevelandart.org/api/artworks/?cc0=1&has_image=1";
const NASA_SEARCH: &str = "https://images-api.nasa.gov/search";
const NASA_ASSET: &str = "https://images-api.nasa.gov/asset/";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ImageSourceInfo {
    pub key: String,
    pub label: String,
    pub license: String,
    pub note: String,
    pub enabled: bool,
    pub query: String,
    pub available: bool,
    pub unavailable_reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ImageHit {
    pub id: String,
    pub title: String,
    pub author: String,
    pub thumb_url: String,
    pub full_url: String,
    pub page_url: String,
    pub source: String,
    pub license: String,
    pub width: i32,
    pub height: i32,
    pub date: String,
    pub note: String,
}

struct Def {
    key: &'static str,
    label: &'static str,
    license: &'static str,
    note: &'static str,
    default_query: &'static str,
    available: bool,
    reason: &'static str,
}

const DEFS: [Def; 5] = [
    Def {
        key: "met",
        label: "大都会艺术博物馆",
        license: "CC0 / 公共领域",
        note: "Met Open Access v1.1；官方原图 CDN，可下载、可再分发。",
        default_query: "landscape",
        available: true,
        reason: "",
    },
    Def {
        key: "cleveland",
        label: "克利夫兰艺术博物馆",
        license: "CC0",
        note: "Cleveland Open Access；仅取 share_license_status=CC0 且有图的条目。",
        default_query: "",
        available: true,
        reason: "",
    },
    Def {
        key: "nasa",
        label: "NASA 影像库",
        license: "公共领域（NASA Media Usage Guidelines）",
        note: "NASA 官方 images-api；图片与视频同源，均为美国政府作品。",
        default_query: "nebula",
        available: true,
        reason: "",
    },
    Def {
        key: "artic",
        label: "芝加哥艺术博物馆",
        license: "CC0",
        note: "官方 API 理论可用，但本机实测被 Cloudflare 403 拦截。",
        default_query: "landscape",
        available: false,
        reason: "Cloudflare 403（2026-11-23 实测），未接入，不提供假结果。",
    },
    Def {
        key: "smithsonian",
        label: "史密森尼学会",
        license: "CC0",
        note: "官方 Open Access API 需 api_key（数据.gov 申请）。",
        default_query: "space",
        available: false,
        reason: "缺 api_key（实测 403 API_KEY_MISSING），未接入。",
    },
];

fn def(key: &str) -> Option<&'static Def> {
    DEFS.iter().find(|d| d.key == key)
}

fn now_s() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// 源列表：代码默认值 + 数据库覆盖（enabled/query）。空表 = 全默认。
pub fn list_sources(conn: &Connection) -> Result<Vec<ImageSourceInfo>, String> {
    let mut out = Vec::new();
    for d in DEFS.iter() {
        let row: Option<(i64, String)> = conn
            .query_row(
                "SELECT enabled, query FROM image_sources WHERE key=?1",
                params![d.key],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .ok();
        let (enabled, query) = match row {
            Some((e, q)) => (e != 0 && d.available, if q.is_empty() { d.default_query.to_string() } else { q }),
            None => (d.available, d.default_query.to_string()),
        };
        out.push(ImageSourceInfo {
            key: d.key.into(),
            label: d.label.into(),
            license: d.license.into(),
            note: d.note.into(),
            enabled,
            query,
            available: d.available,
            unavailable_reason: d.reason.into(),
        });
    }
    Ok(out)
}

/// 改源配置（启用/默认检索词）。不可用源拒绝启用（避免界面出现「开关打开但永远失败」）。
pub fn set_source(conn: &Connection, key: &str, enabled: Option<bool>, query: Option<&str>) -> Result<(), String> {
    let d = def(key).ok_or_else(|| format!("未知图片源：{}", key))?;
    if let Some(true) = enabled {
        if !d.available {
            return Err(format!("「{}」当前不可用：{}", d.label, d.reason));
        }
    }
    let cur: Option<(i64, String)> = conn
        .query_row(
            "SELECT enabled, query FROM image_sources WHERE key=?1",
            params![key],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .ok();
    let cur_enabled = cur.as_ref().map(|(e, _)| *e != 0).unwrap_or(d.available);
    let cur_query = cur
        .as_ref()
        .map(|(_, q)| q.clone())
        .filter(|q| !q.is_empty())
        .unwrap_or_else(|| d.default_query.to_string());
    let next_enabled = enabled.unwrap_or(cur_enabled) && d.available;
    let next_query = query.map(|q| q.trim().to_string()).unwrap_or(cur_query);
    if next_query.chars().count() > 80 {
        return Err("默认检索词过长（上限 80 字）".into());
    }
    conn.execute(
        "INSERT INTO image_sources(key,enabled,query,sort_order,updated_at)
         VALUES(?1,?2,?3,0,?4)
         ON CONFLICT(key) DO UPDATE SET enabled=excluded.enabled,
                                       query=excluded.query,
                                       updated_at=excluded.updated_at",
        params![key, if next_enabled { 1 } else { 0 }, next_query, now_s()],
    )
    .map_err(|e| format!("保存图片源配置失败：{}", e))?;
    Ok(())
}

/// 进程内 TTL 缓存：Met 每页要逐件取对象，重复检索不该再打一遍网络。
static CACHE: OnceLock<Mutex<HashMap<String, (Instant, String)>>> = OnceLock::new();

fn get(url: &str) -> Result<String, String> {
    let map = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Ok(g) = map.lock() {
        if let Some((at, v)) = g.get(url) {
            if at.elapsed() <= Duration::from_secs(300) {
                return Ok(v.clone());
            }
        }
    }
    let v = web::http_get_text(url, TIMEOUT_SECS, MAX_BYTES)?;
    if let Ok(mut g) = map.lock() {
        if g.len() > 300 {
            g.clear();
        }
        g.insert(url.to_string(), (Instant::now(), v.clone()));
    }
    Ok(v)
}

fn https(s: &str) -> String {
    let t = s.trim();
    if let Some(rest) = t.strip_prefix("http://") {
        format!("https://{}", rest)
    } else {
        t.to_string()
    }
}

fn host_allowed(url: &str, hosts: &[&str]) -> bool {
    let Some(rest) = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
    else {
        return false;
    };
    let host = rest.split('/').next().unwrap_or("").to_ascii_lowercase();
    hosts.iter().any(|h| host == *h || host.ends_with(&format!(".{}", h)))
}

fn allowed_hosts(source: &str) -> &'static [&'static str] {
    match source {
        "met" => &["images.metmuseum.org"],
        "cleveland" => &["openaccess-cdn.clevelandart.org"],
        "nasa" => &["images-assets.nasa.gov"],
        _ => &[],
    }
}

fn def_hosts(source: &str) -> &'static [&'static str] {
    match source {
        "met" => &["www.metmuseum.org"],
        "cleveland" => &["clevelandart.org", "www.clevelandart.org"],
        "nasa" => &["images.nasa.gov", "www.nasa.gov", "science.nasa.gov"],
        _ => &[],
    }
}

fn enc(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 2);
    for &b in s.as_bytes() {
        if b.is_ascii_alphanumeric() || b == b'-' || b == b'_' || b == b'.' || b == b'~' {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{:02X}", b));
        }
    }
    out
}

fn s_of(v: &serde_json::Value, k: &str) -> String {
    v.get(k)
        .and_then(|x| match x {
            serde_json::Value::String(s) => Some(s.clone()),
            serde_json::Value::Number(n) => Some(n.to_string()),
            _ => None,
        })
        .unwrap_or_default()
}

fn num_of(v: &serde_json::Value, k: &str) -> i32 {
    v.get(k)
        .and_then(|x| x.as_i64().or_else(|| x.as_str().and_then(|s| s.parse().ok())))
        .unwrap_or(0) as i32
}

fn met_items(query: &str, limit: usize) -> Result<Vec<ImageHit>, String> {
    let q = if query.trim().is_empty() { "landscape" } else { query.trim() };
    let url = format!("{}&q={}", MET_SEARCH, enc(q));
    let text = get(&url)?;
    let v: serde_json::Value = serde_json::from_str(&text)
        .map_err(|e| format!("Met 搜索返回不是 JSON：{}", e))?;
    let ids: Vec<i64> = v
        .get("objectIDs")
        .and_then(|x| x.as_array())
        .map(|a| a.iter().filter_map(|x| x.as_i64()).collect())
        .unwrap_or_default();
    // v4.153：合法空结果返回空数组，不伪装成故障（前端已有诚实空态）。
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let mut out = Vec::new();
    for id in ids.into_iter().take(limit.clamp(1, 12) * 3) {
        if out.len() >= limit.clamp(1, 12) {
            break;
        }
        let obj_url = format!("{}{}", MET_OBJECT, id);
        let obj = match get(&obj_url).and_then(|t| {
            serde_json::from_str::<serde_json::Value>(&t)
                .map_err(|e| format!("Met 对象解析失败：{}", e))
        }) {
            Ok(v) => v,
            Err(_) => continue,
        };
        if obj.get("isPublicDomain").and_then(|x| x.as_bool()) == Some(false) {
            continue;
        }
        let full = https(&s_of(&obj, "primaryImage"));
        let thumb = https(&s_of(&obj, "primaryImageSmall"));
        if full.is_empty() && thumb.is_empty() {
            continue;
        }
        out.push(ImageHit {
            id: id.to_string(),
            title: s_of(&obj, "title"),
            author: s_of(&obj, "artistDisplayName"),
            thumb_url: if thumb.is_empty() { full.clone() } else { thumb },
            full_url: if full.is_empty() { String::new() } else { full },
            page_url: s_of(&obj, "objectURL"),
            source: "met".into(),
            license: "CC0 / 公共领域".into(),
            width: 0,
            height: 0,
            date: s_of(&obj, "objectDate"),
            note: "Met 官方对象；原图不落本机，仅存官方 URL。".into(),
        });
    }
    if out.is_empty() {
        return Err("Met 返回的条目都没有公版原图".into());
    }
    Ok(out)
}

fn clev_items(query: &str, limit: usize) -> Result<Vec<ImageHit>, String> {
    let n = limit.clamp(1, 20);
    let mut url = format!("{}&limit={}", CLEV_SEARCH, n);
    if !query.trim().is_empty() {
        url.push_str(&format!("&q={}", enc(query.trim())));
    }
    let text = get(&url)?;
    let v: serde_json::Value = serde_json::from_str(&text)
        .map_err(|e| format!("Cleveland 返回不是 JSON：{}", e))?;
    let arr = v
        .get("data")
        .and_then(|x| x.as_array())
        .ok_or_else(|| "Cleveland 返回无 data 数组".to_string())?;
    let mut out = Vec::new();
    for it in arr {
        if out.len() >= n as usize {
            break;
        }
        let license = s_of(it, "share_license_status");
        if !license.is_empty() && !license.eq_ignore_ascii_case("CC0") {
            continue;
        }
        let images = it.get("images");
        let web_img = images.and_then(|i| i.get("web")).map(|x| https(&s_of(x, "url"))).unwrap_or_default();
        let print_img = images
            .and_then(|i| i.get("print"))
            .map(|x| https(&s_of(x, "url")))
            .unwrap_or_default();
        let full = if print_img.is_empty() { web_img.clone() } else { print_img };
        if full.is_empty() && web_img.is_empty() {
            continue;
        }
        let author = it
            .get("creators")
            .and_then(|c| c.as_array())
            .and_then(|a| a.first())
            .map(|c| s_of(c, "description"))
            .unwrap_or_default();
        let id = s_of(it, "id");
        out.push(ImageHit {
            id: id.clone(),
            title: s_of(it, "title"),
            author,
            thumb_url: if web_img.is_empty() { full.clone() } else { web_img },
            full_url: full,
            page_url: s_of(it, "url"),
            source: "cleveland".into(),
            license: "CC0".into(),
            width: 0,
            height: 0,
            date: s_of(it, "creation_date"),
            note: "Cleveland 官方对象；原图不落本机，仅存官方 URL。".into(),
        });
    }
    // v4.153：合法空结果返回空数组，不伪装成故障。
    Ok(out)
}

fn nasa_items(query: &str, limit: usize) -> Result<Vec<ImageHit>, String> {
    let q = if query.trim().is_empty() { "nebula" } else { query.trim() };
    let n = limit.clamp(1, 20);
    let url = format!("{}?q={}&media_type=image&page_size={}", NASA_SEARCH, enc(q), n);
    let text = get(&url)?;
    let v: serde_json::Value = serde_json::from_str(&text)
        .map_err(|e| format!("NASA 图片搜索返回不是 JSON：{}", e))?;
    let arr = v
        .get("collection")
        .and_then(|c| c.get("items"))
        .and_then(|x| x.as_array())
        .ok_or_else(|| "NASA 图片搜索无 collection.items".to_string())?;
    let mut out = Vec::new();
    for it in arr {
        if out.len() >= n as usize {
            break;
        }
        let data = match it.get("data").and_then(|d| d.as_array()).and_then(|a| a.first()) {
            Some(d) => d,
            None => continue,
        };
        let id = s_of(data, "nasa_id");
        if id.is_empty() {
            continue;
        }
        let thumb = it
            .get("links")
            .and_then(|l| l.as_array())
            .and_then(|a| a.first())
            .map(|x| https(&s_of(x, "href")))
            .unwrap_or_default();
        out.push(ImageHit {
            id: id.clone(),
            title: s_of(data, "title"),
            author: s_of(data, "center"),
            thumb_url: thumb,
            full_url: String::new(), // 需按需解析 asset 清单，避免列表阶段 N 次请求
            page_url: format!("https://images.nasa.gov/details-{}", enc(&id)),
            source: "nasa".into(),
            license: "公共领域（NASA Media Usage Guidelines）".into(),
            width: 0,
            height: 0,
            date: s_of(data, "date_created"),
            note: "NASA 官方图；原图链接在点击下载/存入画廊时解析，避免列表阶段慢。".into(),
        });
    }
    // v4.153：合法空结果返回空数组，不伪装成故障。
    Ok(out)
}

/// 单源检索。源不可用/取数失败 → Err（带原因）；真的没有匹配 → Ok(空数组)。
pub fn search(conn: &Connection, source: &str, query: &str, limit: usize) -> Result<Vec<ImageHit>, String> {
    let d = def(source).ok_or_else(|| format!("未知图片源：{}", source))?;
    if !d.available {
        return Err(format!("「{}」当前不可用：{}", d.label, d.reason));
    }
    // 未显式传检索词 → 用该源配置里的默认词
    let q = if query.trim().is_empty() {
        list_sources(conn)?
            .into_iter()
            .find(|s| s.key == source)
            .map(|s| s.query)
            .unwrap_or_else(|| d.default_query.to_string())
    } else {
        query.trim().to_string()
    };
    search_with_query(source, &q, limit)
}

/// 不碰 DB 的检索入口（IPC 层先在短锁里解析默认词，再 spawn_blocking 调这里）。
pub fn search_with_query(source: &str, query: &str, limit: usize) -> Result<Vec<ImageHit>, String> {
    let d = def(source).ok_or_else(|| format!("未知图片源：{}", source))?;
    if !d.available {
        return Err(format!("「{}」当前不可用：{}", d.label, d.reason));
    }
    match source {
        "met" => met_items(query, limit),
        "cleveland" => clev_items(query, limit),
        "nasa" => nasa_items(query, limit),
        _ => Err(format!("图片源 {} 未实现", source)),
    }
}

/// 按需解析原图 URL（NASA 列表阶段不解析）。其他源原样返回传入值前做域名校验。
pub fn resolve_full(source: &str, id: &str, known_full: &str) -> Result<String, String> {
    if !known_full.trim().is_empty() {
        let u = https(known_full);
        if !host_allowed(&u, allowed_hosts(source)) {
            return Err("原图不在该源官方 CDN 白名单内".into());
        }
        return Ok(u);
    }
    if source != "nasa" {
        return Err("该源条目缺少原图地址".into());
    }
    let url = format!("{}{}", NASA_ASSET, enc(id.trim()));
    let text = get(&url)?;
    let v: serde_json::Value = serde_json::from_str(&text)
        .map_err(|e| format!("NASA 资产清单解析失败：{}", e))?;
    let arr = v
        .get("collection")
        .and_then(|c| c.get("items"))
        .and_then(|x| x.as_array())
        .ok_or_else(|| "NASA 资产清单无 items".to_string())?;
    let mut fallback = String::new();
    for it in arr {
        let u = https(&s_of(it, "href"));
        let lower = u.to_ascii_lowercase();
        if !(lower.ends_with(".jpg") || lower.ends_with(".jpeg") || lower.ends_with(".png")) {
            continue;
        }
        if lower.contains("~orig") {
            return Ok(u);
        }
        if fallback.is_empty() && lower.contains("~large") {
            fallback = u;
        }
    }
    if fallback.is_empty() {
        return Err("该 NASA 条目没有可下载的图片原图".into());
    }
    Ok(fallback)
}

/// 存入画廊（A8 口径）：kind='remote'、storage_path=NULL、按 source_url 幂等。
pub fn save_to_gallery(
    conn: &Connection,
    source: &str,
    id: &str,
    title: &str,
    author: &str,
    full_url: &str,
    page_url: &str,
) -> Result<String, String> {
    let d = def(source).ok_or_else(|| format!("未知图片源：{}", source))?;
    if !d.available {
        return Err(format!("「{}」当前不可用", d.label));
    }
    if title.trim().is_empty() {
        return Err("图片缺标题".into());
    }
    let full = resolve_full(source, id, full_url)?;
    if !host_allowed(&full, allowed_hosts(source)) {
        return Err(format!("原图域名不在 {} 官方 CDN 白名单内", d.label));
    }
    if !page_url.trim().is_empty() && !host_allowed(page_url, def_hosts(source)) {
        return Err("官方对象页域名不在该机构白名单内".into());
    }
    let existing: Option<String> = conn
        .query_row(
            "SELECT id FROM gallery_images WHERE source_url=?1 AND deleted_at IS NULL LIMIT 1",
            params![full],
            |r| r.get(0),
        )
        .ok();
    if let Some(existing) = existing {
        return Ok(existing);
    }
    let gid = format!("src-{}", uuid::Uuid::new_v4());
    let tags = serde_json::to_string(&[d.license, d.label]).unwrap_or_else(|_| "[\"图片源\"]".into());
    gallery::gallery_add(
        conn,
        gallery::AddGalleryImage {
            id: gid.clone(),
            name: title.trim().to_string(),
            kind: "remote".into(),
            data: None,
            thumb: None,
            source_url: Some(full),
            mime: "image/jpeg".into(),
            tags,
            favorite: None,
            width: None,
            height: None,
            size_bytes: None,
            author: Some(author.trim().to_string()),
            origin: Some(page_url.trim().to_string()),
        },
    )
    .map_err(|e| format!("存入画廊失败：{}", e))?;
    Ok(gid)
}

/// 图片源健康检查：真正请求一次（limit=1），报告耗时与条数。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SourceHealth {
    pub key: String,
    pub ok: bool,
    pub count: i64,
    pub elapsed_ms: i64,
    pub note: String,
}

pub fn check_source(conn: &Connection, source: &str) -> SourceHealth {
    let started = std::time::Instant::now();
    match search(conn, source, "", 1) {
        Ok(v) => SourceHealth {
            key: source.into(),
            ok: !v.is_empty(),
            count: v.len() as i64,
            elapsed_ms: started.elapsed().as_millis() as i64,
            note: format!("可达，返回 {} 条", v.len()),
        },
        Err(e) => SourceHealth {
            key: source.into(),
            ok: false,
            count: 0,
            elapsed_ms: started.elapsed().as_millis() as i64,
            note: e,
        },
    }
}

/// 供前端展示的「本机可用外部播放器」。
pub fn external_players() -> Vec<media_hub::PlayerInfo> {
    media_hub::detect_players()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 源列表默认值_不可用源永远关闭() {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch(include_str!("../data/migrations/0069_image_sources.sql"))
            .unwrap();
        let list = list_sources(&c).unwrap();
        assert!(list.iter().any(|s| s.key == "met" && s.enabled));
        assert!(list.iter().any(|s| s.key == "nasa" && s.enabled));
        let artic = list.iter().find(|s| s.key == "artic").unwrap();
        assert!(!artic.available && !artic.enabled, "被 403 的源不得默认开启");
        assert!(!artic.unavailable_reason.is_empty());
    }

    #[test]
    fn 不可用源拒绝启用并带原因() {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch(include_str!("../data/migrations/0069_image_sources.sql"))
            .unwrap();
        let e = set_source(&c, "artic", Some(true), None).unwrap_err();
        assert!(e.contains("不可用"), "错误必须说明原因：{}", e);
    }

    #[test]
    fn 源配置可持久化覆盖默认检索词() {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch(include_str!("../data/migrations/0069_image_sources.sql"))
            .unwrap();
        set_source(&c, "met", Some(false), Some("  monet  ")).unwrap();
        let list = list_sources(&c).unwrap();
        let met = list.iter().find(|s| s.key == "met").unwrap();
        assert!(!met.enabled);
        assert_eq!(met.query, "monet");
    }

    #[test]
    fn 未知源报错() {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch(include_str!("../data/migrations/0069_image_sources.sql"))
            .unwrap();
        assert!(search(&c, "nope", "x", 3).is_err());
        assert!(set_source(&c, "nope", None, None).is_err());
    }

    #[test]
    fn 非白名单域名拒绝存入画廊() {
        let c = Connection::open_in_memory().unwrap();
        assert!(save_to_gallery(&c, "met", "1", "x", "", "https://evil.example/a.jpg", "").is_err());
    }
}
