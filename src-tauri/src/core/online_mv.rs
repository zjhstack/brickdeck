//! v4.149.0 — 在线 MV（酷狗官方公开接口，keyless）。
//!
//! 🔴 定位与边界（务必先读）：
//! - 数据来源是**酷狗音乐官方公开接口**：
//!   `msearch.kugou.com/api/v3/search/mv`（MV 搜索）、
//!   `mobilecdnbj.kugou.com/api/v5/video/list`（MV 热榜）、
//!   `m.kugou.com/app/i/mv.php`（取真实视频直链）、
//!   `mobilecdnbj.kugou.com/api/v3/mv/detail`（MV 详情/封面）。全部 keyless、无需登录。
//! - **只取真实直链交给前端 <video> 在线播放**：不下载、不缓存视频、不 re-host、不落盘。
//!   与 online_music / Magnatune 同一条「只在线播放」边界。
//! - 这些是第三方商业曲库的公开接口，稳定性由对方决定；取不到就如实报错（三态纪律），
//!   **绝不伪造条目、绝不摆假播放键**。直链带时效（约数小时），过期后重新取址即可。
//! - 不碰主 DB 锁、不写库（本模块纯联网只读）；由 IPC 层用 spawn_blocking 包住。
//!
//! 已实测（2026-11-22）：
//! - 搜索「周杰伦」→ 500 条真实 MV，字段 hash/filename/singername/duration/imgurl；
//! - mv.php?cmd=100&hash=<hash> → hd/sd.downurl（真实 .mkv 直链，HTTP 206 + Accept-Ranges）；
//! - Edge/WebView2 同内核 Chromium 156 实测该 MKV 可解码（loadedmetadata 960x540 / 218s）。
//!   故直链如实交给 <video>，容器标注为 mkv，能播就播、失败如实报错。
//! - 合规：官方公开接口 + 只在线播放 + 不缓存不 re-host，与已交付的酷我音频源同一口径。
//!   不碰 B 站/YT/抖音的视频解析（那是 docs/24 B3 一级红线，本模块不涉及）。

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

const UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36";
const TIMEOUT_SECS: u64 = 12;

/// MV 列表条目（搜索 / 热榜通用，给前端展示）。
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct MvItem {
    pub id: String,           // 酷狗 hash（取址用）
    pub title: String,
    pub artist: String,
    pub duration_sec: i64,
    pub cover: String,        // 封面 URL（{size} 已替换为 240）
    pub play_count: i64,
    pub source: String,       // 固定 "kugou"
    /// v4.150.0：酷狗返回的分类标签（华语/流行/新歌推荐…），用于前端分类筛选。
    /// 搜索接口不返回标签 → 空数组（界面不得伪造分类）。
    #[serde(default)]
    pub tags: Vec<String>,
}

/// 单个可播档位（v4.150.0 分辨率切换）。
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct MvVariant {
    pub label: String,        // "高清 hd" / "标清 sd"
    pub url: String,
    pub container: String,
    pub bitrate: i64,
    pub size_bytes: i64,
    pub note: String,
}

/// MV 播放直链（带画质档位标注）。
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct MvPlayUrl {
    pub url: String,
    pub quality: String,      // "hd" / "sd"
    pub container: String,    // "mkv"（如实标注，不隐瞒）
    pub bitrate: i64,
    pub size_bytes: i64,
    pub source: String,       // 固定 "kugou"
    /// v4.150.0：全部可用档位（hd/sd + backup 备用直链），供前端切换/失败回退。
    /// 顺序即推荐顺序；`url` 保持 = variants[0].url，老调用方不受影响。
    #[serde(default)]
    pub variants: Vec<MvVariant>,
}

/// v4.150.0：进程内 TTL 缓存。切板块/重复搜索不再重复打酷狗接口；
/// 直链缓存 10 分钟（官方直链时效数小时，10 分钟足够且不会拿到过期货）。
static CACHE: OnceLock<Mutex<HashMap<String, (Instant, String)>>> = OnceLock::new();

fn cached_text(url: &str, ttl_secs: u64) -> Result<String, String> {
    let map = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Ok(g) = map.lock() {
        if let Some((at, v)) = g.get(url) {
            if at.elapsed() <= Duration::from_secs(ttl_secs) {
                return Ok(v.clone());
            }
        }
    }
    let v = client()?
        .get(url)
        .send()
        .map_err(|e| format!("请求失败：{}", e))?
        .text()
        .map_err(|e| format!("读取响应失败：{}", e))?;
    if let Ok(mut g) = map.lock() {
        if g.len() > 300 {
            g.clear();
        }
        g.insert(url.to_string(), (Instant::now(), v.clone()));
    }
    Ok(v)
}

fn client() -> Result<reqwest::blocking::Client, String> {
    reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(TIMEOUT_SECS))
        .gzip(true)
        .user_agent(UA)
        .build()
        .map_err(|e| format!("初始化网络客户端失败：{}", e))
}

/// 搜索 MV：酷狗官方 `msearch.kugou.com/api/v3/search/mv`。
pub fn search(keyword: &str, limit: usize) -> Result<Vec<MvItem>, String> {
    let kw = keyword.trim();
    if kw.is_empty() { return Ok(vec![]); }
    let url = format!(
        "http://msearch.kugou.com/api/v3/search/mv?version=9108&highlight=em&keyword={}&pagesize={}&page=1&sver=2&with_res_tag=1",
        percent_encode(kw),
        limit.min(50)
    );
    let text = cached_text(&url, 300).map_err(|e| format!("MV 搜索请求失败：{}", e))?;
    let v = parse_json(&text)?;
    let list = v.get("data").and_then(|d| d.get("info")).and_then(|x| x.as_array())
        .ok_or_else(|| "MV 搜索无 data.info 字段（接口结构可能已变）".to_string())?;
    let mut out = Vec::new();
    for s in list {
        let h = jstr(s, "hash").unwrap_or_default();
        if h.is_empty() { continue; }
        let title = strip_html(&jstr(s, "filename").or_else(|| jstr(s, "videoname")).unwrap_or_default());
        if title.is_empty() { continue; }
        out.push(MvItem {
            id: h,
            title,
            artist: strip_html(&jstr(s, "singername").unwrap_or_default()),
            duration_sec: jstr(s, "duration").and_then(|x| x.parse().ok()).unwrap_or(0),
            cover: normalize_cover(&jstr(s, "imgurl").or_else(|| jstr(s, "img")).unwrap_or_default()),
            play_count: jstr(s, "historyheat").or_else(|| jstr(s, "playcount"))
                .and_then(|x| x.parse().ok()).unwrap_or(0),
            source: "kugou".into(),
            tags: kugou_tags(s),
        });
        if out.len() >= limit { break; }
    }
    if out.is_empty() { return Err("没有搜到 MV（换个词试试）".into()); }
    Ok(out)
}

/// MV 热榜：酷狗官方 `mobilecdnbj.kugou.com/api/v5/video/list`（无需搜索即有内容）。
pub fn hot(limit: usize) -> Result<Vec<MvItem>, String> {
    let url = format!(
        "http://mobilecdnbj.kugou.com/api/v5/video/list?version=9108&plat=0&pagesize={}&id=0&page=1&sort=4&short=0",
        limit.min(50)
    );
    let text = cached_text(&url, 180).map_err(|e| format!("MV 热榜请求失败：{}", e))?;
    let v = parse_json(&text)?;
    let list = v.get("data").and_then(|d| d.get("info")).and_then(|x| x.as_array())
        .ok_or_else(|| "MV 热榜无 data.info 字段（接口结构可能已变）".to_string())?;
    let mut out = Vec::new();
    for s in list {
        let h = jstr(s, "mvhash").or_else(|| jstr(s, "hash")).unwrap_or_default();
        if h.is_empty() { continue; }
        let title = strip_html(&jstr(s, "videoname").or_else(|| jstr(s, "title")).unwrap_or_default());
        if title.is_empty() { continue; }
        out.push(MvItem {
            id: h,
            title,
            artist: strip_html(&jstr(s, "singername").unwrap_or_default()),
            // 热榜 duration 是毫秒
            duration_sec: jstr(s, "duration").and_then(|x| x.parse::<i64>().ok()).unwrap_or(0) / 1000,
            cover: normalize_cover(&jstr(s, "img").or_else(|| jstr(s, "album_cover")).unwrap_or_default()),
            play_count: jstr(s, "playcount").and_then(|x| x.parse().ok()).unwrap_or(0),
            source: "kugou".into(),
            tags: kugou_tags(s),
        });
        if out.len() >= limit { break; }
    }
    if out.is_empty() { return Err("MV 热榜暂时没有内容".into()); }
    Ok(out)
}

/// 取 MV 真实视频直链：酷狗官方 WAP `m.kugou.com/app/i/mv.php?cmd=100`。
/// 返回 hd（优先）或 sd 档的真实直链；如实标注容器 mkv。
pub fn resolve_url(hash: &str) -> Result<MvPlayUrl, String> {
    let h = hash.trim();
    if h.is_empty() { return Err("MV ID 为空".into()); }
    let url = format!("http://m.kugou.com/app/i/mv.php?cmd=100&hash={}&plat=0", h);
    let text = cached_text(&url, 600).map_err(|e| format!("MV 取址请求失败：{}", e))?;
    let v: serde_json::Value = serde_json::from_str(&text)
        .map_err(|e| format!("MV 取址结果解析失败：{}", e))?;
    if jnum(&v, "errcode") != Some(0) && jnum(&v, "status") != Some(1) {
        let msg = jstr(&v, "error").unwrap_or_else(|| "未知错误".into());
        return Err(format!("酷狗未返回 MV 播放地址：{}", msg));
    }
    let mvdata = v.get("mvdata").ok_or_else(|| "MV 取址无 mvdata 字段".to_string())?;
    // v4.150.0：不再「取第一个能用的就扔」，而是把 hd/sd 及 backup 备用直链全部收集，
    // 前端可切换画质、播放失败可按顺序自动回退。顺序 = 推荐顺序（hd 优先）。
    let mut variants: Vec<MvVariant> = Vec::new();
    let mut seen: Vec<String> = Vec::new();
    for q in ["hd", "sd"] {
        let Some(node) = mvdata.get(q) else { continue };
        let mut urls: Vec<String> = Vec::new();
        let primary = jstr(node, "downurl").unwrap_or_default();
        if !primary.is_empty() {
            urls.push(primary);
        }
        if let Some(arr) = node.get("backupdownurl").and_then(|b| b.as_array()) {
            for x in arr {
                if let Some(s) = x.as_str() {
                    if !s.is_empty() {
                        urls.push(s.to_string());
                    }
                }
            }
        }
        let bitrate = jstr(node, "bitrate").and_then(|x| x.parse().ok()).unwrap_or(0);
        let size_bytes = jstr(node, "filesize").and_then(|x| x.parse().ok()).unwrap_or(0);
        for (i, u) in urls.into_iter().enumerate() {
            if !(u.starts_with("http://") || u.starts_with("https://")) || seen.contains(&u) {
                continue;
            }
            seen.push(u.clone());
            let container = mv_container(&u);
            let label = match (q, i) {
                ("hd", 0) => "高清 hd".to_string(),
                ("sd", 0) => "标清 sd".to_string(),
                (_, 0) => q.to_string(),
                (_, n) => format!("{} 备用 {}", q, n),
            };
            variants.push(MvVariant {
                label,
                url: u,
                container,
                bitrate,
                size_bytes,
                note: if i == 0 {
                    String::new()
                } else {
                    "酷狗备用直链（主链失败时自动回退）".into()
                },
            });
        }
    }
    if variants.is_empty() {
        return Err("酷狗返回的 MV 直链无效（可能已下架或需要会员）".into());
    }
    let first = variants[0].clone();
    Ok(MvPlayUrl {
        url: first.url,
        quality: if first.label.contains("hd") { "hd".into() } else { "sd".into() },
        container: first.container,
        bitrate: first.bitrate,
        size_bytes: first.size_bytes,
        source: "kugou".into(),
        variants,
    })
}

/// 从直链后缀判容器；不认识的按 mkv（酷狗 MV 实测多为 mkv）。
fn mv_container(u: &str) -> String {
    let no_q = u.split(['?', '#']).next().unwrap_or(u);
    let c = no_q.rsplit('.').next().unwrap_or("mkv").to_ascii_lowercase();
    if c.len() <= 5 && matches!(c.as_str(), "mkv" | "mp4" | "webm" | "m3u8" | "mov" | "flv") {
        c
    } else {
        "mkv".into()
    }
}

/// 酷狗标签数组 → 去重字符串（最多 4 个）。没有 tags 字段就返回空，别编分类。
fn kugou_tags(v: &serde_json::Value) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    if let Some(arr) = v.get("tags").and_then(|x| x.as_array()) {
        for t in arr {
            let name = t
                .get("tag_name")
                .and_then(|x| x.as_str())
                .or_else(|| t.as_str())
                .unwrap_or("")
                .trim()
                .to_string();
            if !name.is_empty() && !out.contains(&name) {
                out.push(name);
                if out.len() >= 4 {
                    break;
                }
            }
        }
    }
    out
}

// ── helpers ─────────────────────────────────────────────────────
fn parse_json(s: &str) -> Result<serde_json::Value, String> {
    let t = s.trim();
    let json = if let Some(start) = t.find('{') {
        if let Some(end) = t.rfind('}') {
            if end >= start { &t[start..=end] } else { t }
        } else { t }
    } else { t };
    serde_json::from_str(json).map_err(|e| format!("接口返回解析失败：{}", e))
}

fn strip_html(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut in_tag = false;
    for c in s.chars() {
        match c {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => out.push(c),
            _ => {}
        }
    }
    out.trim().to_string()
}

fn normalize_cover(s: &str) -> String {
    if s.is_empty() { return String::new(); }
    // ★ v4.149.0：升级为 https。酷狗封面 http:// 在 WebView2 的 tauri.localhost
    //   页面里会被「混合内容」策略拦截导致封面全空；实测 imge.kugou.com 的
    //   https 证书正常（HTTP 200 image/jpeg），升级后封面能正常显示。
    let sized = s.replace("{size}", "240");
    if let Some(rest) = sized.strip_prefix("http://") {
        format!("https://{}", rest)
    } else {
        sized
    }
}

fn jstr(v: &serde_json::Value, key: &str) -> Option<String> {
    v.get(key).and_then(|x| match x {
        serde_json::Value::String(s) => Some(s.clone()),
        serde_json::Value::Number(n) => Some(n.to_string()),
        _ => None,
    })
}

fn jnum(v: &serde_json::Value, key: &str) -> Option<i64> {
    v.get(key).and_then(|x| x.as_i64().or_else(|| x.as_str().and_then(|s| s.parse().ok())))
}

fn percent_encode(s: &str) -> String {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strip_html去掉em标签() {
        assert_eq!(strip_html("<em>周杰伦</em>"), "周杰伦");
        assert_eq!(strip_html("肖战"), "肖战");
    }

    #[test]
    fn normalize_cover替换size占位并升级https() {
        assert_eq!(normalize_cover("http://x/{size}/a.jpg"), "https://x/240/a.jpg");
        assert_eq!(normalize_cover("https://x/{size}/a.jpg"), "https://x/240/a.jpg");
        assert_eq!(normalize_cover(""), "");
    }

    #[test]
    fn parse_mv_search真实结构() {
        let s = r#"<!--KG_TAG_RES_START-->{"data":{"info":[{"hash":"abc123","filename":"<em>晴天</em>","singername":"<em>周杰伦</em>","duration":280,"imgurl":"http://imge.kugou.com/x/{size}/a.jpg","historyheat":12345}]}}<!--KG_TAG_RES_END-->"#;
        let v = parse_json(s).unwrap();
        let list = v.get("data").unwrap().get("info").unwrap().as_array().unwrap();
        let item = &list[0];
        assert_eq!(jstr(item, "hash").unwrap(), "abc123");
        assert_eq!(strip_html(&jstr(item, "filename").unwrap()), "晴天");
        assert_eq!(normalize_cover(&jstr(item, "imgurl").unwrap()), "https://imge.kugou.com/x/240/a.jpg");
    }

    #[test]
    fn resolve_mv_url真实结构() {
        let s = r#"{"mvdata":{"hd":{"downurl":"http://fsmvpc.tx.kugou.com/x/hd.mkv","bitrate":1286211,"filesize":35123053},"sd":{}},"errcode":0,"status":1}"#;
        let v: serde_json::Value = serde_json::from_str(s).unwrap();
        let hd = v.get("mvdata").unwrap().get("hd").unwrap();
        assert_eq!(jstr(hd, "downurl").unwrap(), "http://fsmvpc.tx.kugou.com/x/hd.mkv");
        assert_eq!(jstr(hd, "bitrate").unwrap(), "1286211");
    }

    #[test]
    fn mv容器识别只认真实后缀() {
        assert_eq!(mv_container("http://x/a.mkv?token=1"), "mkv");
        assert_eq!(mv_container("http://x/a.MP4"), "mp4");
        assert_eq!(mv_container("http://x/a"), "mkv");
        assert_eq!(mv_container("http://x/a.php"), "mkv");
    }

    #[test]
    fn 酷狗标签去重且最多四个() {
        let v: serde_json::Value = serde_json::from_str(
            r#"{"tags":[{"tag_name":"华语精选"},{"tag_name":"流行音乐"},{"tag_name":"华语精选"},{"tag_name":"新歌推荐"},{"tag_name":"国语"},{"tag_name":"第五个"}]}"#,
        )
        .unwrap();
        let t = kugou_tags(&v);
        assert_eq!(t, vec!["华语精选", "流行音乐", "新歌推荐", "国语"]);
        let empty: serde_json::Value = serde_json::from_str("{}").unwrap();
        assert!(kugou_tags(&empty).is_empty(), "没有 tags 就必须空，不得编分类");
    }
}
