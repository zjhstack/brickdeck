// ★ v4.150.0：视频 / 直播 / 短视频 统一媒体源（NASA 官方公开接口 + NASA TV 官方 HLS）
//
// ══════════════════════════════════════════════════════════════
// 为什么是 NASA（而不是随便找个聚合站）：
//   · NASA Images API（images-api.nasa.gov）公开、keyless、官方文档化；
//     媒体为美国政府作品，属公共领域（NASA Media Usage Guidelines 允许
//     非商业/商业使用，只需不暗示 NASA 背书）。可在线播放，也可下载。
//   · NASA TV 官方 HLS（ntv1/ntv2.akamaized.net）是官方 CDN 直播流，
//     master playlist 里带 RESOLUTION/BANDWIDTH —— 这是**真实可切的分辨率**，
//     不是前端伪造档位。播放需要 hls.js（Chromium 不原生解 HLS）。
//   · 实测（2026-11-23）：search / asset / master.m3u8 均 HTTP 200。
//     同批实测不可用：archive.org（连接超时）、Wikimedia Commons（超时）、
//     Blender download（Cloudflare 403）、Art Institute API（Cloudflare 403）、
//     Library of Congress（Cloudflare 403）、Dailymotion（超时）、
//     Openverse（超时）、Smithsonian（缺 API key）→ 一律不接，记入未集成清单。
//
// 红线：
//   · 不碰 B 站 / YouTube / 抖音 / 腾讯视频的解析（docs/24 B3）。
//   · 只在线播放，不下载视频、不缓存视频字节、不 re-host（图片源另有一套，
//     仅存官方原图 URL 进画廊，同样不落原图字节）。
//   · 取不到就报错（三态），绝不返回假条目、假时长、假分辨率。
//
// 性能：所有 JSON/播放列表走进程内 TTL 缓存（NASA 搜索 5 分钟、资产 30 分钟、
//   live master 20 秒）；由 IPC 层 spawn_blocking 调用，不占主线程、不持 DB 锁。
// ══════════════════════════════════════════════════════════════

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

const UA: &str = "BrickDeck/4.150 (Windows; local desktop app)";
const TIMEOUT_SECS: u64 = 12;
const NASA_SEARCH: &str = "https://images-api.nasa.gov/search";
const NASA_ASSET: &str = "https://images-api.nasa.gov/asset/";

/// 统一媒体条目。视频/短视频共用（直播是频道，结构不同，见 LiveChannel）。
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct MediaItem {
    pub id: String,          // NASA nasa_id / 酷狗 hash
    pub title: String,
    pub subtitle: String,    // 机构 / 艺人 / 频道
    pub description: String,
    pub duration_sec: i64,   // 0 = 官方未给，界面必须显示「时长未知」
    pub cover: String,
    pub source: String,      // "nasa" / "kugou"
    pub kind: String,        // "video" / "short"
    pub asset_url: String,   // 取播放档位用（NASA 为 collection.json）
    pub page_url: String,
    pub tags: Vec<String>,
    pub published_at: String,
    pub license: String,
}

/// 一个可播放档位（分辨率切换的最小单位）。
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct MediaVariant {
    pub label: String,       // "原始 4K" / "大" / "中" / "小" / "720p"
    pub url: String,
    pub container: String,
    pub width: i32,          // 0 = 官方未给像素，界面不得编造
    pub height: i32,
    pub bitrate: i64,
    pub note: String,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct MediaResolve {
    pub source: String,
    pub variants: Vec<MediaVariant>,
    pub note: String,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct LiveChannel {
    pub id: String,
    pub name: String,
    pub subtitle: String,
    pub description: String,
    pub cover: String,
    pub page_url: String,
    pub status: String,      // "ok" / "error"
    pub error: String,
    /// 🔴 master playlist 地址。**必须把它交给 hls.js**，不能给 variants[0]：
    /// variants 是 master 里的子播放列表（单一码率），直接播的话 hls.js 只看到一个档位，
    /// 表现为「只有『档 1』、切档无效、ABR 失效」。variants 只用于展示与外部播放器兜底。
    pub master: String,
    pub variants: Vec<MediaVariant>,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ProbeResult {
    pub ok: bool,
    pub status: i32,
    pub content_type: String,
    pub content_length: i64,
    pub elapsed_ms: i64,
    pub note: String,
}

// ── 进程内 TTL 缓存 ────────────────────────────────────────────
type CacheMap = HashMap<String, (Instant, String)>;
static CACHE: OnceLock<Mutex<CacheMap>> = OnceLock::new();

fn cache() -> &'static Mutex<CacheMap> {
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn cache_get(key: &str, ttl: Duration) -> Option<String> {
    let g = cache().lock().ok()?;
    let (at, v) = g.get(key)?;
    if at.elapsed() <= ttl {
        Some(v.clone())
    } else {
        None
    }
}

/// v4.157：淘汰缓存时只清过期项 / 最旧项，禁止整表 clear 把刚写入的热条目一起打掉。
fn evict_cache(g: &mut CacheMap) {
    if g.len() <= 400 {
        return;
    }
    let now = Instant::now();
    // 30 分钟是所有现有 TTL 的上界；超过它必定已过期。
    g.retain(|_, (at, _)| now.duration_since(*at) < Duration::from_secs(1800));
    if g.len() > 400 {
        let mut oldest: Vec<(String, Instant)> = g.iter().map(|(k, (at, _))| (k.clone(), *at)).collect();
        oldest.sort_by_key(|(_, at)| *at);
        for (k, _) in oldest.into_iter().take(80) {
            g.remove(&k);
        }
    }
}

fn cache_put(key: &str, v: &str) {
    if let Ok(mut g) = cache().lock() {
        evict_cache(&mut g);
        g.insert(key.to_string(), (Instant::now(), v.to_string()));
    }
}

fn client() -> Result<reqwest::blocking::Client, String> {
    reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(TIMEOUT_SECS))
        .gzip(true)
        .user_agent(UA)
        .redirect(reqwest::redirect::Policy::limited(4))
        .build()
        .map_err(|e| format!("初始化网络客户端失败：{}", e))
}

fn cached_get(url: &str, ttl_secs: u64, max_bytes: u64) -> Result<String, String> {
    let key = format!("g:{}", url);
    if let Some(v) = cache_get(&key, Duration::from_secs(ttl_secs)) {
        return Ok(v);
    }
    // web::http_get_text 已含 SSRF 校验 + 限时 + 限字节。
    let v = crate::core::web::http_get_text(url, TIMEOUT_SECS, max_bytes)?;
    cache_put(&key, &v);
    Ok(v)
}

/// 子播放列表专用：清单只有几 KB，5 秒拿不到就按失效处理。
/// 用全局 12 秒的话，一个坏档位就能把整条频道探测拖到一分多钟。
fn child_playlist(url: &str) -> Result<String, String> {
    let key = format!("hls:{}", url);
    // ★ v4.155：TTL 30s→180s。直播档位清单变化极慢，短 TTL 会让每次切回直播页都重打
    // 4~6 个子列表；拉长后重复进页直接命中缓存，首屏更快。超时仍是 5s（不变）。
    if let Some(v) = cache_get(&key, Duration::from_secs(180)) {
        return Ok(v);
    }
    let v = crate::core::web::http_get_text(url, 5, 64 * 1024)?;
    cache_put(&key, &v);
    Ok(v)
}

fn jstr(v: &serde_json::Value, key: &str) -> String {
    v.get(key)
        .and_then(|x| match x {
            serde_json::Value::String(s) => Some(s.clone()),
            serde_json::Value::Number(n) => Some(n.to_string()),
            _ => None,
        })
        .unwrap_or_default()
}

fn https(s: &str) -> String {
    let t = s.trim();
    if let Some(rest) = t.strip_prefix("http://") {
        format!("https://{}", rest)
    } else {
        t.to_string()
    }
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

fn ext_of(url: &str) -> String {
    let no_q = url.split(['?', '#']).next().unwrap_or(url);
    no_q.rsplit('.').next().unwrap_or("").to_ascii_lowercase()
}

// ── NASA 视频 ─────────────────────────────────────────────────
fn nasa_item_from(v: &serde_json::Value) -> Option<MediaItem> {
    let data = v.get("data").and_then(|d| d.as_array()).and_then(|a| a.first())?;
    let nasa_id = jstr(data, "nasa_id");
    if nasa_id.is_empty() {
        return None;
    }
    let title = jstr(data, "title").trim().to_string();
    if title.is_empty() {
        return None;
    }
    let mut tags = Vec::new();
    if let Some(arr) = data.get("keywords").and_then(|k| k.as_array()) {
        for k in arr.iter().filter_map(|x| x.as_str()).take(4) {
            let t = k.trim();
            if !t.is_empty() {
                tags.push(t.to_string());
            }
        }
    }
    let cover = v
        .get("links")
        .and_then(|l| l.as_array())
        .and_then(|a| a.first())
        .map(|x| https(&jstr(x, "href")))
        .unwrap_or_default();
    let asset = https(&jstr(v, "href"));
    let page = format!("https://images.nasa.gov/details-{}", percent_encode(&nasa_id));
    let center = jstr(data, "center");
    let date = jstr(data, "date_created");
    let date = date.split('T').next().unwrap_or("").to_string();
    let subtitle = match (center.trim().is_empty(), date.trim().is_empty()) {
        (false, false) => format!("{} · {}", center.trim(), date),
        (false, true) => center.trim().to_string(),
        (true, false) => date,
        (true, true) => "NASA".to_string(),
    };
    Some(MediaItem {
        id: nasa_id.clone(),
        title,
        subtitle,
        description: jstr(data, "description"),
        duration_sec: 0,
        cover,
        source: "nasa".into(),
        kind: "video".into(),
        asset_url: asset,
        page_url: page,
        tags,
        published_at: jstr(data, "date_created"),
        license: "公共领域（NASA Media Usage Guidelines）".into(),
    })
}

/// NASA 视频搜索。空关键词 → 精选（q=space，官方接口要求有 q）。
pub fn nasa_search(keyword: &str, limit: usize) -> Result<Vec<MediaItem>, String> {
    let kw = keyword.trim();
    let q = if kw.is_empty() { "space" } else { kw };
    let n = limit.clamp(1, 40);
    let url = format!(
        "{}?q={}&media_type=video&page_size={}",
        NASA_SEARCH,
        percent_encode(q),
        n
    );
    let text = cached_get(&url, 300, 6 * 1024 * 1024)?;
    let v: serde_json::Value = serde_json::from_str(&text)
        .map_err(|e| format!("NASA 搜索返回不是 JSON：{}", e))?;
    let items = v
        .get("collection")
        .and_then(|c| c.get("items"))
        .and_then(|x| x.as_array())
        .ok_or_else(|| "NASA 搜索无 collection.items（接口结构可能已变）".to_string())?;
    let mut out = Vec::new();
    for it in items {
        if let Some(m) = nasa_item_from(it) {
            out.push(m);
            if out.len() >= n {
                break;
            }
        }
    }
    // ★ v4.153：合法的零命中结果 ≠ 取数失败。返回 Ok(空) 让前端显示诚实空态；
    // 只有网络/JSON/结构异常才走 Err（那样界面才会给重试入口）。
    let _ = kw;
    Ok(out)
}

/// 精选：不带关键词的首页内容（走同一接口，缓存 5 分钟）。
pub fn nasa_featured(limit: usize) -> Result<Vec<MediaItem>, String> {
    nasa_search("", limit)
}

/// 解析 NASA 视频的可播档位。真实档位来自官方 asset 清单（~orig/~large/~medium/~small）。
pub fn nasa_resolve(nasa_id: &str) -> Result<MediaResolve, String> {
    let id = nasa_id.trim();
    if id.is_empty() {
        return Err("NASA 视频 ID 为空".into());
    }
    let url = format!("{}{}", NASA_ASSET, percent_encode(id));
    let text = cached_get(&url, 1800, 4 * 1024 * 1024)?;
    let v: serde_json::Value = serde_json::from_str(&text)
        .map_err(|e| format!("NASA 资产清单解析失败：{}", e))?;
    let arr = v
        .get("collection")
        .and_then(|c| c.get("items"))
        .and_then(|x| x.as_array())
        .ok_or_else(|| "NASA 资产清单无 collection.items".to_string())?;
    let mut variants: Vec<MediaVariant> = Vec::new();
    let mut seen: Vec<String> = Vec::new();
    for it in arr {
        let u = https(&jstr(it, "href"));
        if u.is_empty() || seen.contains(&u) {
            continue;
        }
        let e = ext_of(&u);
        if !matches!(e.as_str(), "mp4" | "webm" | "m3u8" | "mov") {
            continue;
        }
        let lower = u.to_ascii_lowercase();
        // ~preview 是剪辑过的预告片，不是同一支片子，混进档位会误导 → 排除。
        if lower.contains("~preview") {
            continue;
        }
        let (label, _tier) = if lower.contains("~orig") {
            ("原始档", 0)
        } else if lower.contains("~large") {
            ("大档", 1)
        } else if lower.contains("~medium") {
            ("中档", 2)
        } else if lower.contains("~small") {
            ("小档", 3)
        } else if lower.contains("~mobile") {
            ("移动档", 4)
        } else {
            ("其他档", 5)
        };
        seen.push(u.clone());
        variants.push(MediaVariant {
            label: label.into(),
            url: u,
            container: e,
            width: 0,
            height: 0,
            bitrate: 0,
            note: format!("NASA 官方资产（{}）。像素以播放器实测为准，官方清单未给分辨率。", label),
        });
    }
    // 按官方后缀档位排序（原始 → 大 → 中 → 小 → 移动 → 其他）
    let order = |label: &str| match label {
        "原始档" => 0,
        "大档" => 1,
        "中档" => 2,
        "小档" => 3,
        "移动档" => 4,
        _ => 5,
    };
    variants.sort_by_key(|v| order(&v.label));
    if variants.is_empty() {
        return Err("该 NASA 条目没有可直接播放的视频文件（可能只有图片或已下架）".into());
    }
    Ok(MediaResolve {
        source: "nasa".into(),
        note: "NASA 官方资产清单；档位按官方文件名后缀区分，不伪造像素。".into(),
        variants,
    })
}

// ── NASA TV 直播（官方 HLS） ───────────────────────────────────
struct LiveDef {
    id: &'static str,
    name: &'static str,
    subtitle: &'static str,
    desc: &'static str,
    master: &'static str,
    page: &'static str,
    /// 官方流当前是否仍在分发。false = 已停播/改版，条目保留只为如实告知，
    /// 绝不发网络请求、绝不显示成可播（假 ON AIR）。
    live: bool,
    /// live=false 时给出的具体原因（必须写人话 + 实测依据）。
    offline: &'static str,
}

/// 🔴 2026-11-23 实测核对（逐个 curl + 子播放列表 + 分片三级验证）：
/// - Red Bull TV：master 200 / 6 档子列表 200（180p~1080p）/ 中间分片 200 真字节 → 可播
/// - NHK World-Japan（v4.152 新增）：官方东京节点 media-tyo master 200 / 4 档
///   1280x720×2 + 640x360 + 320x180 子列表 200 / 分片 video/mp4 200 真字节 → 可播。
///   注意大阪节点 media-osa 与 PBS 镜像 nhk.lls.pbs.org 本机超时，不收录；
///   master 里的 AUDIO/SUBTITLES 是独立轨道组，由 hls.js 自行处理。
/// - NASA ntv1：master 200，但 master_500/700/2000 **全部 404**（空壳）→ 不可播
/// - NASA ntv2：直接 403 → 不可播
/// - 其余候选（Al Jazeera/DW/Bloomberg/CGTN/Tastemade/FashionTV/France24/archive.org/
///   Wikimedia）在本机网络不可达或子列表失效 → 不收录
const LIVE_DEFS: [LiveDef; 4] = [
    LiveDef {
        id: "redbull-tv",
        name: "Red Bull TV",
        subtitle: "官方全球免费频道",
        desc: "极限运动、赛车、音乐现场与纪录片。Red Bull 官方公开 HLS 流（免 key、6 档自适应），仅在线播放、不落盘、不转存。",
        master: "https://rbmn-live.akamaized.net/hls/live/590964/BoRB-AT/master.m3u8",
        page: "https://www.redbull.com/int-en/tv/",
        live: true,
        offline: "",
    },
    LiveDef {
        id: "nhk-world-japan",
        name: "NHK World-Japan",
        subtitle: "日本公共放送官方国际频道",
        desc: "NHK 面向海外免费播出的英语国际频道（新闻、文化、纪录片）。2026-11-23 实测官方东京节点 master / 4 档子列表 / 分片全部 200，只有在线播放、不落盘、不转存。",
        master: "https://media-tyo.hls.nhkworld.jp/hls/w/live/master.m3u8",
        page: "https://www3.nhk.or.jp/nhkworld/",
        live: true,
        offline: "",
    },
    LiveDef {
        id: "nasa-tv-1",
        name: "NASA TV 1",
        subtitle: "已停止分发",
        desc: "NASA 官方公共频道（原发射直播/任务报道）。NASA 已把线性电视频道并入 NASA+ 流媒体，旧 CDN 档位已下线。",
        master: "https://ntv1.akamaized.net/hls/live/2014075/NASA-NTV1-HLS/master.m3u8",
        page: "https://plus.nasa.gov/",
        live: false,
        offline: "master playlist 仍返回 200，但它引用的 master_500/700/2000 三个档位实测全部 HTTP 404（空壳清单）；分片无从拉取，故不可播。",
    },
    LiveDef {
        id: "nasa-tv-2",
        name: "NASA TV 2",
        subtitle: "已停止分发",
        desc: "NASA 媒体与教育频道（原发布会/STEM 内容）。已随 NASA TV 线性频道一并停播。",
        master: "https://ntv2.akamaized.net/hls/live/2013923/NASA-NTV2-HLS/master.m3u8",
        page: "https://plus.nasa.gov/",
        live: false,
        offline: "官方 CDN 实测直接返回 HTTP 403（该路径已对匿名播放器关闭）。",
    },
];

/// 解析 master m3u8 的档位（#EXT-X-STREAM-INF 的 RESOLUTION/BANDWIDTH + 下一行 URI）。
/// 只解析、不联网 —— 便于单测。
pub fn parse_hls_master(text: &str, base: &str) -> Vec<MediaVariant> {
    let mut out = Vec::new();
    let mut pending: Option<(i32, i32, i64)> = None;
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() {
            continue;
        }
        if let Some(rest) = line.strip_prefix("#EXT-X-STREAM-INF:") {
            let mut w = 0;
            let mut h = 0;
            let mut bw = 0;
            for part in rest.split(',') {
                let p = part.trim();
                if let Some(v) = p.strip_prefix("RESOLUTION=") {
                    let mut it = v.split('x');
                    w = it.next().and_then(|x| x.parse().ok()).unwrap_or(0);
                    h = it.next().and_then(|x| x.parse().ok()).unwrap_or(0);
                } else if let Some(v) = p.strip_prefix("BANDWIDTH=") {
                    bw = v.parse().unwrap_or(0);
                }
            }
            pending = Some((w, h, bw));
            continue;
        }
        if line.starts_with('#') {
            continue;
        }
        if let Some((w, h, bw)) = pending.take() {
            let uri = if line.starts_with("http://") || line.starts_with("https://") {
                line.to_string()
            } else if let Some(prefix) = base.rsplit_once('/') {
                format!("{}/{}", prefix.0, line)
            } else {
                line.to_string()
            };
            let label = if h > 0 {
                format!("{}p", h)
            } else if bw > 0 {
                format!("{} kbps", bw / 1000)
            } else {
                "默认档".to_string()
            };
            out.push(MediaVariant {
                label,
                url: https(&uri),
                container: "m3u8".into(),
                width: w,
                height: h,
                bitrate: bw,
                note: String::new(),
            });
        }
    }
    out.sort_by(|a, b| b.height.cmp(&a.height).then(b.bitrate.cmp(&a.bitrate)));
    out
}

/// 🔴 二级校验：master 返回 200 **不代表能播**。NASA ntv1 就是活教材——
/// master 200 但引用的档位清单全是 404。所以必须逐个拉子播放列表，
/// 只保留真能拿到的档位；一个都不通就整条频道判 error（不显示假 ON AIR）。
fn playable_variants(vs: Vec<MediaVariant>) -> Result<Vec<MediaVariant>, String> {
    if vs.is_empty() {
        return Err("官方 master playlist 里没有可用档位（可能临时停播）".into());
    }
    let started = Instant::now();
    let mut good: Vec<MediaVariant> = Vec::new();
    let mut first_err = String::new();
    for v in vs {
        // 探测预算：整条频道最多花 12 秒。超预算的档位不验证就不上架——宁可少一档，
        // 也不给用户点下去 404 的按钮。
        if started.elapsed() > Duration::from_secs(12) {
            if first_err.is_empty() {
                first_err = "探测超时".into();
            }
            break;
        }
        match child_playlist(&v.url) {
            Ok(t) if t.contains("#EXTM3U") => good.push(v),
            Ok(_) => {
                if first_err.is_empty() {
                    first_err = format!("档位 {} 返回的不是 HLS 清单", v.label);
                }
            }
            Err(e) => {
                if first_err.is_empty() {
                    first_err = format!("档位 {} {}", v.label, e);
                }
            }
        }
    }
    if good.is_empty() {
        return Err(format!(
            "master 清单列出了档位，但子播放列表全部拉不到（{}）——官方流已失效",
            first_err
        ));
    }
    Ok(good)
}

fn live_channel(def: &LiveDef) -> LiveChannel {
    let mut ch = LiveChannel {
        id: def.id.into(),
        name: def.name.into(),
        subtitle: def.subtitle.into(),
        description: def.desc.into(),
        cover: String::new(),
        page_url: def.page.into(),
        status: "error".into(),
        error: String::new(),
        master: String::new(),
        variants: Vec::new(),
    };
    if !def.live {
        ch.error = def.offline.to_string();
        return ch;
    }
    // ★ v4.155：master TTL 20s→120s，配合子列表 180s，避免切板块往返反复联网。
    match cached_get(def.master, 120, 256 * 1024) {
        Ok(text) => match playable_variants(parse_hls_master(&text, def.master)) {
            Ok(vs) => {
                ch.status = "ok".into();
                ch.master = def.master.to_string();
                ch.variants = vs;
            }
            Err(e) => ch.error = e,
        },
        Err(e) => ch.error = format!("官方直播流不可达：{}", e),
    }
    ch
}

/// 直播频道列表。每个频道独立三态：一个挂了不影响另一个，但挂的那个必须如实标 error。
///
/// ★ v4.155 加载优化：旧写法 `iter().map(live_channel).collect()` 串行探测——
/// 每条活跃频道 master(12s) + 4~6 个子列表(每个 5s、总预算 12s)，冷缓存单频道最坏 ~24s，
/// 两条 ~48s，前端 `await listLiveChannels()` 必须等全部完成才渲染 → 首屏长时间空白。
/// 改为 thread::scope 并发探测、按原始索引保序返回（UI 顺序不变）；总耗时≈最慢单频道，
/// 不再累加。停播频道（live=false）不联网，开销为零。三态判定与三级探测逻辑完全不变。
pub fn list_live_channels() -> Vec<LiveChannel> {
    use std::sync::mpsc;
    let (tx, rx) = mpsc::channel::<(usize, LiveChannel)>();
    let mut slots: Vec<Option<LiveChannel>> = vec![None; LIVE_DEFS.len()];
    std::thread::scope(|s| {
        for (i, def) in LIVE_DEFS.iter().enumerate() {
            let tx = tx.clone();
            s.spawn(move || {
                let ch = live_channel(def);
                // 接收端若在线程结束前 drop，send 失败也无所谓（调用方已不关心结果）。
                let _ = tx.send((i, ch));
            });
        }
        drop(tx); // 放掉原始发送端，否则 recv 在所有线程结束后仍永远阻塞
        for _ in 0..LIVE_DEFS.len() {
            match rx.recv() {
                Ok((i, ch)) => slots[i] = Some(ch),
                Err(_) => break, // 通道关闭（有线程 panic）—— 有界退出，不挂死
            }
        }
    });
    // 任何线程 panic 导致某槽为空时，用「不联网的 error 条目」兜底，绝不伪装成 ok。
    slots
        .into_iter()
        .enumerate()
        .map(|(i, slot)| {
            slot.unwrap_or_else(|| LiveChannel {
                id: LIVE_DEFS[i].id.into(),
                name: LIVE_DEFS[i].name.into(),
                subtitle: LIVE_DEFS[i].subtitle.into(),
                description: LIVE_DEFS[i].desc.into(),
                cover: String::new(),
                page_url: LIVE_DEFS[i].page.into(),
                status: "error".into(),
                error: "频道探测线程异常，请重试".into(),
                master: String::new(),
                variants: Vec::new(),
            })
        })
        .collect()
}

/// 可用性探测：远程 URL（http/https）或本地文件路径。
/// 返回 Ok(ProbeResult) 即使目标 4xx/5xx（ok=false + note 说明），
/// 只有参数非法/客户端构造失败才 Err。这样界面能显示「为什么不可用」。
pub fn probe_media(url_or_path: &str) -> Result<ProbeResult, String> {
    let t = url_or_path.trim();
    if t.is_empty() {
        return Err("探测地址为空".into());
    }
    if !t.starts_with("http://") && !t.starts_with("https://") {
        let p = std::path::Path::new(t);
        if !p.is_file() {
            return Ok(ProbeResult {
                ok: false,
                status: 0,
                content_type: String::new(),
                content_length: 0,
                elapsed_ms: 0,
                note: "本地文件不存在".into(),
            });
        }
        let len = p.metadata().map(|m| m.len() as i64).unwrap_or(0);
        return Ok(ProbeResult {
            ok: true,
            status: 0,
            content_type: String::new(),
            content_length: len,
            elapsed_ms: 0,
            note: "本地文件存在".into(),
        });
    }
    crate::core::web::is_public_http(t)?;
    let started = Instant::now();
    let resp = client()?
        .get(t)
        .header("Range", "bytes=0-1023")
        .send();
    let elapsed_ms = started.elapsed().as_millis() as i64;
    match resp {
        Ok(r) => {
            let status = r.status().as_u16() as i32;
            let ct = r
                .headers()
                .get(reqwest::header::CONTENT_TYPE)
                .and_then(|v| v.to_str().ok())
                .unwrap_or("")
                .to_string();
            let cl = r
                .headers()
                .get(reqwest::header::CONTENT_LENGTH)
                .and_then(|v| v.to_str().ok())
                .and_then(|s| s.parse::<i64>().ok())
                .unwrap_or(0);
            let ok = (200..400).contains(&status);
            Ok(ProbeResult {
                ok,
                status,
                content_type: ct,
                content_length: cl,
                elapsed_ms,
                note: if ok {
                    format!("可达（HTTP {}，{} ms）", status, elapsed_ms)
                } else {
                    format!("返回 HTTP {}（不可播）", status)
                },
            })
        }
        Err(e) => {
            let elapsed_ms = started.elapsed().as_millis() as i64;
            Ok(ProbeResult {
                ok: false,
                status: 0,
                content_type: String::new(),
                content_length: 0,
                elapsed_ms,
                note: format!("连接失败：{}", e),
            })
        }
    }
}

// ── 外部播放器（本机 PotPlayer / VLC / mpv 适配） ──────────────
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct PlayerInfo {
    pub key: String,
    pub name: String,
    pub path: String,
}

fn env_paths() -> Vec<std::path::PathBuf> {
    let mut v = Vec::new();
    for k in ["ProgramFiles", "ProgramFiles(x86)", "LOCALAPPDATA"] {
        if let Ok(p) = std::env::var(k) {
            if !p.trim().is_empty() {
                v.push(std::path::PathBuf::from(p));
            }
        }
    }
    v
}

/// 探测本机可用的外部播放器（只返回真实存在的 exe，不返回「建议安装」）。
pub fn detect_players() -> Vec<PlayerInfo> {
    let candidates: [(&str, &str, &[&str]); 3] = [
        (
            "potplayer",
            "PotPlayer",
            &[
                "DAUM\\PotPlayer\\PotPlayerMini64.exe",
                "DAUM\\PotPlayer\\PotPlayerMini.exe",
                "PotPlayer\\PotPlayerMini64.exe",
            ],
        ),
        ("vlc", "VLC", &["VideoLAN\\VLC\\vlc.exe"]),
        ("mpv", "mpv", &["mpv\\mpv.exe", "mpv\\mpv.exe"]),
    ];
    let mut out = Vec::new();
    for (key, name, rels) in candidates {
        let mut hit: Option<String> = None;
        for base in env_paths() {
            for rel in rels {
                let p = base.join(rel);
                if p.is_file() {
                    hit = Some(p.to_string_lossy().to_string());
                    break;
                }
            }
            if hit.is_some() {
                break;
            }
        }
        if let Some(path) = hit {
            out.push(PlayerInfo {
                key: key.into(),
                name: name.into(),
                path,
            });
        }
    }
    out
}

/// 用外部播放器打开媒体。只允许公网 http(s) 或视频库内已存在的本地文件
/// （避免把任意本地路径交给外部程序）。返回实际使用的播放器名。
pub fn open_in_external(url_or_path: &str, prefer: Option<&str>) -> Result<String, String> {
    let t = url_or_path.trim();
    if t.is_empty() {
        return Err("播放地址为空".into());
    }
    let is_http = t.starts_with("http://") || t.starts_with("https://");
    if is_http {
        crate::core::web::is_public_http(t)?;
    } else {
        let p = std::path::Path::new(t);
        let canon = p
            .canonicalize()
            .map_err(|e| format!("本地文件路径无效：{}", e))?;
        let root = crate::core::video::video_dir()
            .canonicalize()
            .map_err(|e| format!("视频目录不可用：{}", e))?;
        if !canon.starts_with(&root) {
            return Err("只允许用外部播放器打开视频库内的本地文件".into());
        }
    }
    let players = detect_players();
    if players.is_empty() {
        return Err("本机未检测到 PotPlayer / VLC / mpv（可在设置里安装后再试）".into());
    }
    let pick = match prefer {
        Some(k) => players
            .iter()
            .find(|p| p.key == k)
            .ok_or_else(|| format!("未检测到指定播放器：{}", k))?
            .clone(),
        None => players[0].clone(),
    };
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const DETACHED: u32 = 0x0000_0008;
        std::process::Command::new(&pick.path)
            .arg(t)
            .creation_flags(DETACHED)
            .spawn()
            .map_err(|e| format!("启动 {} 失败：{}", pick.name, e))?;
    }
    #[cfg(not(windows))]
    {
        std::process::Command::new(&pick.path)
            .arg(t)
            .spawn()
            .map_err(|e| format!("启动 {} 失败：{}", pick.name, e))?;
    }
    Ok(pick.name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 解析hls主播放列表档位() {
        let s = "#EXTM3U\n#EXT-X-STREAM-INF:BANDWIDTH=549960,RESOLUTION=1280x720\nmaster_500.m3u8\n#EXT-X-STREAM-INF:BANDWIDTH=812183,RESOLUTION=1920x1080\nmaster_900.m3u8\n";
        let vs = parse_hls_master(s, "https://x/y/master.m3u8");
        assert_eq!(vs.len(), 2);
        assert_eq!(vs[0].label, "1080p");
        assert_eq!(vs[0].url, "https://x/y/master_900.m3u8");
        assert_eq!(vs[1].height, 720);
    }

    #[test]
    fn 解析hls忽略注释与空行() {
        let s = "#EXTM3U\n\n#EXT-X-INDEPENDENT-SEGMENTS\n#EXT-X-STREAM-INF:BANDWIDTH=1\n";
        let vs = parse_hls_master(s, "https://x/y/master.m3u8");
        assert!(vs.is_empty(), "没有 URI 行就不该造出档位");
    }

    #[test]
    fn 停播频道必须写明原因且可播频道不得带原因() {
        for d in LIVE_DEFS.iter() {
            if d.live {
                assert!(d.offline.is_empty(), "{} 标记可播却带了停播原因", d.id);
                assert!(d.master.starts_with("https://"), "{} 必须走 https", d.id);
            } else {
                assert!(
                    d.offline.len() > 10,
                    "{} 标为停播就必须给出实测原因，否则界面无法解释为什么不可播",
                    d.id
                );
            }
        }
        assert!(
            LIVE_DEFS.iter().any(|d| d.live),
            "至少要有一个实测可播的官方频道，否则直播页不该存在"
        );
    }

    #[test]
    fn nhk官方频道按实测证据收录() {
        let d = LIVE_DEFS
            .iter()
            .find(|d| d.id == "nhk-world-japan")
            .expect("NHK World-Japan 官方免费流已二级探测通过，必须收录");
        assert!(d.live, "NHK 官方流不可标成停播");
        assert_eq!(
            d.master,
            "https://media-tyo.hls.nhkworld.jp/hls/w/live/master.m3u8",
            "只收录实测通过的东京节点（大阪节点与 PBS 镜像本机超时）"
        );
        assert!(d.desc.contains("2026-11-23"), "必须留下实测日期依据");
    }

    #[test]
    fn 没有档位不算可播() {
        // 空清单（NASA ntv1 那种「master 200 但无档位」的情形）
        assert!(playable_variants(Vec::new()).is_err());
    }

    #[test]
    fn nasa条目解析真实结构() {
        let v: serde_json::Value = serde_json::from_str(
            r#"{"href":"https://images-assets.nasa.gov/video/X/collection.json","data":[{"nasa_id":"X","title":"Earth Views","description":"d","center":"HQ","date_created":"2019-04-30T00:00:00Z","keywords":["Earth","ISS"]}],"links":[{"href":"http://images-assets.nasa.gov/image/X/X~thumb.jpg"}]}"#,
        )
        .unwrap();
        let m = nasa_item_from(&v).unwrap();
        assert_eq!(m.id, "X");
        assert_eq!(m.title, "Earth Views");
        assert_eq!(m.cover, "https://images-assets.nasa.gov/image/X/X~thumb.jpg");
        assert!(m.tags.contains(&"Earth".to_string()));
        assert_eq!(m.duration_sec, 0, "NASA 不给时长就必须是 0（未知），不能编");
    }

    #[test]
    fn 无nasa_id的条目被丢弃() {
        let v: serde_json::Value =
            serde_json::from_str(r#"{"data":[{"title":"没有 id"}]}"#).unwrap();
        assert!(nasa_item_from(&v).is_none());
    }

    #[test]
    fn 空地址探测报错() {
        assert!(probe_media("  ").is_err());
    }

    #[test]
    fn 本地不存在文件探测为不可用而非崩溃() {
        let r = probe_media("E:/__definitely_not_here__.mp4").unwrap();
        assert!(!r.ok);
    }

    #[test]
    fn 缓存淘汰不清空刚写入的热条目() {
        let mut g = CacheMap::new();
        let now = Instant::now();
        for i in 0..399 {
            g.insert(format!("hot-{i}"), (now, "x".into()));
        }
        g.insert("old-a".into(), (now - Duration::from_secs(3600), "x".into()));
        g.insert("old-b".into(), (now - Duration::from_secs(3600), "x".into()));
        evict_cache(&mut g);
        assert_eq!(g.len(), 399, "应只淘汰过期项，热条目必须保留");
        assert!(g.contains_key("hot-398"));
        assert!(!g.contains_key("old-a"));
    }
}
