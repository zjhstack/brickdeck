// ★ v4.95.0（B4 电台扩源）：Radio Browser 在线电台目录
//
// ══════════════════════════════════════════════════════════════
// ★★ 为什么必须由后端来做（前端做不到）★★
//   1. CORS：radio-browser 的 API 镜像不放 Access-Control-Allow-Origin，
//      前端 fetch 会被浏览器直接拦掉（ICY 那条链路已经踩过同一个坑）。
//   2. SSRF：本模块与 core::web / core::radio 共用同一套守卫
//      （is_public_http）—— 只允许 http/https 公网地址，本机/内网一律拒绝。
//
// ★ 数据纪律（v4.93.0 踩过的坑，务必守住）：
//   **探活不可信** —— SomaFM 对不存在的频道同样返回 200 + audio/mpeg。
//   所以本模块判定"这个电台存不存在"**绝不靠探活**，只认两样东西：
//     ① 服务端 `hidebroken=true` 参数（Radio Browser 自己剔掉连续检查失败的）；
//     ② 返回记录里的 `lastcheckok=1`（社区探针最近一次真的连上过）。
//   拿不到目录时返回 Err(具体原因)，由界面显示"取不到"并回落内置源库，
//   **绝不当成 0 条、绝不显示空列表冒充成功**。
//
// ★ 多镜像轮询：`all.api.radio-browser.info` 是官方轮询名，但单点常抽风
//   （实测：用户网络下 de1/de2 通、fi1/nl1/at1/fr1 不通，且 all 名当前无响应）。
//   所以内置 7 个镜像**并行**尝试，按固定顺序取第一个成功的；
//   每个镜像 6 秒超时 → 全失败的 worst case 也只有 ~6 秒，不会卡住界面。
//
// ★ HLS 过滤：WebView2（Chromium）原生播不了 HLS/m3u8（没有 hls.js，
//   且本项目零新增依赖纪律）。列出来也播不了 = 又一类死链，所以在源头剔掉。
//
// ★ 缓存：进程内 TTL 缓存（10 分钟），避免每次切回音乐页签都重新拉一遍。
//   缓存命中会在结果里带 cached=true，界面如实标注"（缓存）"。
// ══════════════════════════════════════════════════════════════

use std::collections::HashMap;
use std::sync::mpsc;
use std::time::Duration;

use once_cell::sync::Lazy;
use serde::{Deserialize, Serialize};

use crate::core::web::is_public_http;

/// 镜像清单（官方轮询名在前，其余按地域）。
/// ⚠️ 都是写死的公网主机名；换host 的攻击面由 is_public_http 兜底（本函数构建的
///    URL 发请求前还会再过一遍守卫）。
const MIRRORS: &[&str] = &[
    "all.api.radio-browser.info",
    "de1.api.radio-browser.info",
    "de2.api.radio-browser.info",
    "fi1.api.radio-browser.info",
    "nl1.api.radio-browser.info",
    "at1.api.radio-browser.info",
    "fr1.api.radio-browser.info",
];

/// 单个镜像的超时（秒）。并行尝试，所以这是全链路的最长耗时。
const MIRROR_TIMEOUT_SECS: u64 = 6;
/// 响应体上限（字节）。2MB 足够 200 条电台的 JSON；超出说明对方不靠谱，直接放弃。
const MAX_BODY_BYTES: u64 = 2 * 1024 * 1024;
/// 缓存 TTL（毫秒）与最大条数。
const CACHE_TTL_MS: i64 = 10 * 60 * 1000;
const CACHE_MAX: usize = 24;
/// 默认条数与上限（前端不传 limit 时用默认；上限防止一次拉爆内存）。
pub const DEFAULT_LIMIT: usize = 60;
const MAX_LIMIT: usize = 200;
/// 编码格式白名单（Radio Browser 的 codec 取值）。
const CODECS: &[&str] = &["MP3", "AAC", "AAC+", "OGG", "FLAC", "OPUS", "WMA", "MPEG"];
/// 排序字段白名单（不允许把任意字符串透传给服务端）。
const ORDERS: &[&str] = &["votes", "clickcount", "name"];

// ── 对外类型 ────────────────────────────────────────────────────

/// 目录查询。全部可选，前端传 `{}` 就是"按投票数取默认条数"。
#[derive(Debug, Clone, Default, Deserialize)]
pub struct RadioQuery {
    /// 流派标签（如 jazz / classical / ambient）
    #[serde(default)]
    pub tag: Option<String>,
    /// 两位国家码（大写，如 CN / US / JP）
    #[serde(default)]
    pub countrycode: Option<String>,
    /// 语言（如 chinese / english / japanese）
    #[serde(default)]
    pub language: Option<String>,
    /// 编码格式（白名单内的规范写法）
    #[serde(default)]
    pub codec: Option<String>,
    /// 按名称模糊搜
    #[serde(default)]
    pub name: Option<String>,
    /// 条数（缺省 DEFAULT_LIMIT，夹到 1..=MAX_LIMIT）
    #[serde(default)]
    pub limit: Option<usize>,
    /// 排序字段（votes / clickcount / name，缺省 votes）
    #[serde(default)]
    pub order: Option<String>,
}

/// 一个电台（已过滤：lastcheckok=1、地址可播、非 HLS）。
#[derive(Debug, Clone, Serialize)]
pub struct RadioStation {
    /// Radio Browser 的 stationuuid（**不要用 id**，id 会变）
    pub uuid: String,
    pub name: String,
    /// 可播直链（url_resolved，缺失时退回 url）
    pub url: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub favicon: String,
    pub tags: Vec<String>,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub country: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub countrycode: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub language: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub codec: String,
    pub bitrate: i64,
    pub votes: i64,
    pub clicks: i64,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub homepage: String,
}

/// 拉取结果。`cached=true` 表示来自进程内缓存，界面要如实标注。
#[derive(Debug, Clone, Serialize)]
pub struct RadioDirResult {
    pub stations: Vec<RadioStation>,
    /// 实际成功的镜像（缓存命中时为当初那个）
    pub mirror: String,
    pub cached: bool,
    /// 拉取时间（epoch 毫秒；缓存时是当初拉取的时间）
    pub fetched_at: i64,
    /// 过滤后的条数。**等于请求的 limit 时说明可能还有更多**（服务端按 limit 截断），
    /// 界面据此提示"还可换分类/改条数"，不假装这就是全部。
    pub total: usize,
}

/// 服务端返回的原始记录（只取用得上的字段，其余忽略）。
#[derive(Debug, Deserialize)]
struct RawStation {
    #[serde(default)]
    stationuuid: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    url: String,
    #[serde(default)]
    url_resolved: String,
    #[serde(default)]
    favicon: String,
    #[serde(default)]
    tags: String,
    #[serde(default)]
    country: String,
    #[serde(default)]
    countrycode: String,
    #[serde(default)]
    language: String,
    #[serde(default)]
    codec: String,
    #[serde(default)]
    bitrate: i64,
    #[serde(default)]
    votes: i64,
    #[serde(default)]
    clickcount: i64,
    #[serde(default)]
    homepage: String,
    /// 服务端给 1/0（数字）
    #[serde(default)]
    lastcheckok: i64,
}

// ── 纯函数（单测直测，不起网络） ────────────────────────────────

/// 查询字符串分量编码：除 unreserved（A-Za-z0-9-._~）外全部 %XX。
/// ★ 不引 urlencoding  crate（零新增依赖纪律）；空格编码成 %20 而不是 +。
pub fn urlencode_component(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        let c = b as char;
        if c.is_ascii_alphanumeric() || matches!(c, '-' | '.' | '_' | '~') {
            out.push(c);
        } else {
            out.push('%');
            out.push_str(&format!("{:02X}", b));
        }
    }
    out
}

/// 标签串 → 标签数组：按逗号劈、trim、转小写、去空、封顶 8 个。
pub fn split_tags(s: &str) -> Vec<String> {
    s.split(',')
        .map(|t| t.trim().to_lowercase())
        .filter(|t| !t.is_empty())
        .take(8)
        .collect()
}

/// 规范化 limit：缺省默认、夹到 1..=MAX_LIMIT。
pub fn norm_limit(limit: Option<usize>) -> usize {
    limit.unwrap_or(DEFAULT_LIMIT).clamp(1, MAX_LIMIT)
}

/// 规范化 order：只认白名单，其余回落 votes。
pub fn norm_order(order: Option<&str>) -> String {
    match order.map(|o| o.trim().to_lowercase()).as_deref() {
        Some(o) if ORDERS.contains(&o) => o.to_string(),
        _ => "votes".to_string(),
    }
}

/// 规范化 countrycode：两位字母、大写；不合法返回 None（调用方报错）。
pub fn norm_countrycode(cc: Option<&str>) -> Result<Option<String>, String> {
    let Some(raw) = cc.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(None);
    };
    let up = raw.to_uppercase();
    if up.len() == 2 && up.chars().all(|c| c.is_ascii_alphabetic()) {
        Ok(Some(up))
    } else {
        Err(format!("国家码必须是两位字母（如 CN / US），收到：{}", raw))
    }
}

/// 规范化 codec：白名单内返回规范写法，否则报错（不静默丢过滤条件——
/// 那会让用户看到"取到了但不对版"的结果，比报错更糟）。
pub fn norm_codec(codec: Option<&str>) -> Result<Option<String>, String> {
    let Some(raw) = codec.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(None);
    };
    let up = raw.to_uppercase();
    if CODECS.contains(&up.as_str()) {
        Ok(Some(up))
    } else {
        Err(format!("不支持的编码格式：{}（可用：{}）", raw, CODECS.join(" / ")))
    }
}

/// 拼查询路径（纯函数）。参数顺序固定 → 同一个查询永远得到同一个 URL，
/// 缓存键才稳。`reverse=true` 表示倒序（votes/clickcount 要大的在前）。
pub fn build_path(q: &RadioQuery) -> Result<String, String> {
    let order = norm_order(q.order.as_deref());
    let reverse = order != "name"; // name 升序（A→Z）才有阅读意义
    let limit = norm_limit(q.limit);
    let mut path = format!(
        "/json/stations/search?hidebroken=true&order={}&reverse={}&limit={}",
        order,
        reverse,
        limit
    );
    if let Some(t) = q.tag.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        path.push_str(&format!("&tag={}", urlencode_component(t)));
    }
    let cc = norm_countrycode(q.countrycode.as_deref())?;
    if let Some(cc) = cc {
        path.push_str(&format!("&countrycode={}", cc));
    }
    if let Some(l) = q.language.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        path.push_str(&format!("&language={}", urlencode_component(l)));
    }
    let codec = norm_codec(q.codec.as_deref())?;
    if let Some(c) = codec {
        path.push_str(&format!("&codec={}", urlencode_component(&c)));
    }
    if let Some(n) = q.name.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        path.push_str(&format!("&name={}", urlencode_component(n)));
    }
    Ok(path)
}

/// 镜像完整 URL（会再走一遍 is_public_http，见 fetch_one_mirror）。
pub fn build_mirror_url(mirror: &str, q: &RadioQuery) -> Result<String, String> {
    Ok(format!("https://{}{}", mirror, build_path(q)?))
}

/// 缓存键：规范化后的查询指纹。故意不含 limit/order 之外的噪声。
pub fn cache_key(q: &RadioQuery) -> String {
    let norm = |v: &Option<String>| {
        v.as_deref()
            .map(str::trim)
            .map(str::to_lowercase)
            .unwrap_or_default()
    };
    format!(
        "tag={}\u{1}cc={}\u{1}lang={}\u{1}codec={}\u{1}name={}\u{1}limit={}\u{1}order={}",
        norm(&q.tag),
        norm(&q.countrycode),
        norm(&q.language),
        norm(&q.codec),
        norm(&q.name),
        norm_limit(q.limit),
        norm_order(q.order.as_deref()),
    )
}

/// 缓存是否新鲜（纯函数：epoch 毫秒比较，测试不依赖真实时钟）。
/// ★ 取不到合理年龄（fetched_at 落在未来 = 时钟被往回拨过）→ 判**不新鲜**：
///   宁可多拉一次，也不 serve 一个时间对不上的缓存（那等于界面显示假的"更新于 X"）。
pub fn cache_fresh(fetched_at_ms: i64, now_ms: i64) -> bool {
    fetched_at_ms <= now_ms && now_ms - fetched_at_ms < CACHE_TTL_MS
}

/// 这条地址能不能进目录：http/https 公网 + 不是 HLS/m3u8（WebView2 播不了）。
/// ★ 复用 core::web 的 SSRF 守卫 —— 目录里绝不出现本机/内网地址。
pub fn playable_url(url: &str) -> bool {
    let u = url.trim();
    if u.is_empty() || is_public_http(u).is_err() {
        return false;
    }
    let lower = u.to_lowercase();
    let path = lower.split('?').next().unwrap_or(&lower);
    !(path.ends_with(".m3u") || path.ends_with(".m3u8") || lower.contains("m3u8"))
}

/// 服务端 JSON → 电台列表。
/// 过滤链（顺序即理由）：
///   ① lastcheckok != 1 → 丢（社区探针没连上过，不靠探活但认这个历史结论）；
///   ② 地址不可播（空 / 非 http(s) / 内网 / HLS）→ 丢；
///   ③ 名称为空 → 丢（没有标题的卡片是废卡片）；
///   ④ 按 stationuuid 去重（服务端已排序，先到先得）；
///   ⑤ 截到 limit。
pub fn parse_stations(text: &str, limit: usize) -> Result<Vec<RadioStation>, String> {
    let raw: Vec<RawStation> = serde_json::from_str(text).map_err(|e| format!("目录返回的不是合法 JSON：{}", e))?;
    let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut out: Vec<RadioStation> = Vec::new();
    for r in raw {
        if r.lastcheckok != 1 {
            continue;
        }
        // url_resolved 缺失时退回 url（有的提交者只填了原始地址）
        let url = if r.url_resolved.trim().is_empty() {
            r.url.trim()
        } else {
            r.url_resolved.trim()
        };
        if !playable_url(url) {
            continue;
        }
        let name = r.name.trim();
        if name.is_empty() {
            continue;
        }
        let codec = r.codec.trim().to_uppercase();
        if codec == "HLS" {
            continue;
        }
        if !seen.insert(r.stationuuid.trim().to_string()) {
            continue;
        }
        out.push(RadioStation {
            uuid: r.stationuuid.trim().to_string(),
            name: name.to_string(),
            url: url.to_string(),
            favicon: r.favicon.trim().to_string(),
            tags: split_tags(&r.tags),
            country: r.country.trim().to_string(),
            countrycode: r.countrycode.trim().to_uppercase(),
            language: r.language.trim().to_lowercase(),
            codec,
            bitrate: r.bitrate.max(0),
            votes: r.votes.max(0),
            clicks: r.clickcount.max(0),
            homepage: r.homepage.trim().to_string(),
        });
        if out.len() >= limit {
            break;
        }
    }
    Ok(out)
}

// ── 进程内缓存 ──────────────────────────────────────────────────

struct CachedDir {
    fetched_at_ms: i64,
    result: RadioDirResult,
}

static DIR_CACHE: Lazy<std::sync::Mutex<HashMap<String, CachedDir>>> = Lazy::new(Default::default);

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// 电台目录缓存当前条目数（界面「清理缓存」的 memory 项用）
pub fn dir_cache_len() -> usize {
    DIR_CACHE.lock().map(|m| m.len()).unwrap_or(0)
}

/// 清空电台目录缓存，返回被清掉的条目数（锁中毒时返回 0，不 panic）。
pub fn dir_cache_clear() -> usize {
    match DIR_CACHE.lock() {
        Ok(mut m) => {
            let n = m.len();
            m.clear();
            n
        }
        Err(_) => 0,
    }
}

/// 取缓存（过期即丢并返回 None）。
fn cache_get(key: &str) -> Option<RadioDirResult> {
    let now = now_ms();
    let mut map = DIR_CACHE.lock().ok()?;
    if let Some(hit) = map.get(key) {
        if cache_fresh(hit.fetched_at_ms, now) {
            return Some(hit.result.clone());
        }
    }
    map.remove(key);
    None
}

/// 写缓存：先清过期项；仍然满就整体清空（缓存而已，不值得为它写 LRU）。
fn cache_put(key: &str, result: &RadioDirResult) {
    let Ok(mut map) = DIR_CACHE.lock() else { return };
    let now = now_ms();
    map.retain(|_, v| cache_fresh(v.fetched_at_ms, now));
    if map.len() >= CACHE_MAX {
        map.clear();
    }
    map.insert(
        key.to_string(),
        CachedDir { fetched_at_ms: result.fetched_at, result: result.clone() },
    );
}

// ── 网络 ────────────────────────────────────────────────────────

/// 单个镜像抓一次，返回响应体文本。任何失败都返回 Err(具体原因) —— 由上层汇总展示。
/// ★ 只回文本、不在这里解析：解析与过滤统一走 parse_stations（单一真源，
///   避免"抓取路径过滤一遍、测试路径又过滤一遍"的两份实现漂移）。
fn fetch_one_mirror(url: &str) -> Result<String, String> {
    // SSRF 守卫：与 core::web / core::radio 同一套规则
    is_public_http(url)?;
    let client = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(MIRROR_TIMEOUT_SECS))
        .user_agent("BrickDeck/4.95 (local music companion; GET only)")
        .build()
        .map_err(|e| format!("初始化网络客户端失败：{}", e))?;
    let resp = client
        .get(url)
        .send()
        .map_err(|e| {
            if e.is_timeout() {
                "超时".to_string()
            } else if e.is_connect() {
                "连接失败".to_string()
            } else {
                format!("请求失败：{}", e)
            }
        })?;
    if !resp.status().is_success() {
        return Err(format!("HTTP {}", resp.status().as_u16()));
    }
    // 限量读：坏镜像可能返回无限流，不能傻等
    use std::io::Read;
    let mut buf: Vec<u8> = Vec::new();
    resp.take(MAX_BODY_BYTES)
        .read_to_end(&mut buf)
        .map_err(|e| format!("读取响应失败：{}", e))?;
    Ok(String::from_utf8_lossy(&buf).into_owned())
}

/// 并行尝试所有镜像，按固定顺序取第一个成功的。
/// 返回 (成功结果, 各镜像失败原因)。全失败时第一个元素为 None。
fn try_all_mirrors(q: &RadioQuery) -> (Option<RadioDirResult>, Vec<String>) {
    let limit = norm_limit(q.limit);
    let urls: Vec<String> = MIRRORS
        .iter()
        .map(|m| build_mirror_url(m, q).unwrap_or_default())
        .collect();
    let (tx, rx) = mpsc::channel::<(usize, Result<String, String>)>();
    std::thread::scope(|s| {
        for (i, url) in urls.iter().enumerate() {
            let tx = tx.clone();
            let url = url.clone();
            s.spawn(move || {
                let _ = tx.send((i, fetch_one_mirror(&url)));
            });
        }
        // 关键：放掉原始发送端，否则 recv 会在所有线程结束后仍然永远阻塞
        drop(tx);
        let mut bodies: Vec<Option<Result<String, String>>> = vec![None; MIRRORS.len()];
        for _ in 0..MIRRORS.len() {
            match rx.recv() {
                Ok((i, b)) => bodies[i] = Some(b),
                Err(_) => break, // 通道关闭（有线程panic了）—— 有界退出
            }
        }
        for i in 0..bodies.len() {
            if let Some(Ok(text)) = &bodies[i] {
                // 过滤/去重/截断只此一处实现（parse_stations）
                match parse_stations(text, limit) {
                    Ok(stations) => {
                        let result = RadioDirResult {
                            total: stations.len(),
                            stations,
                            mirror: MIRRORS[i].to_string(),
                            cached: false,
                            fetched_at: now_ms(),
                        };
                        return (Some(result), Vec::new());
                    }
                    // 这个镜像返回了不能解析的东西 → 跳过，试下一个；
                    // 具体原因由下面的汇总统一展示（不在这里静默吞掉）
                    Err(_) => {}
                }
            }
        }
        let mut errs = Vec::new();
        for (i, b) in bodies.iter().enumerate() {
            match b {
                Some(Err(e)) => errs.push(format!("{}: {}", MIRRORS[i], e)),
                Some(Ok(_)) => errs.push(format!("{}: 返回无法解析", MIRRORS[i])),
                None => errs.push(format!("{}: 无响应", MIRRORS[i])),
            }
        }
        (None, errs)
    })
}

/// 拉取目录（带缓存）。全失败 → Err(所有镜像的原因)，界面显示"取不到"。
pub fn fetch_directory(q: &RadioQuery) -> Result<RadioDirResult, String> {
    // 参数先规范化：非法国家码/编码在这里就报错，不浪费一次网络往返
    build_path(q)?;
    let key = cache_key(q);
    if let Some(hit) = cache_get(&key) {
        return Ok(hit);
    }
    let (hit, errs) = try_all_mirrors(q);
    match hit {
        Some(r) => {
            cache_put(&key, &r);
            Ok(r)
        }
        None => Err(format!(
            "在线目录取不到（已试 {} 个镜像：{}）",
            MIRRORS.len(),
            errs.join("；")
        )),
    }
}

// ══════════════════════════════════════════════════════════════
// 单测（纯函数 + 过滤链；网络部分不测，交给真库/界面验收）
// ══════════════════════════════════════════════════════════════
#[cfg(test)]
mod tests {
    use super::*;

    fn q() -> RadioQuery {
        RadioQuery::default()
    }

    #[test]
    fn 查询路径默认按投票倒序且参数顺序固定() {
        assert_eq!(
            build_path(&q()).unwrap(),
            "/json/stations/search?hidebroken=true&order=votes&reverse=true&limit=60"
        );
        // name 排序必须升序（reverse=false），否则 A→Z 的榜单是反的
        assert!(build_path(&RadioQuery { order: Some("name".into()), ..q() })
            .unwrap()
            .contains("order=name&reverse=false"));
    }

    #[test]
    fn 查询参数做百分比编码() {
        // 空格必须编成 %20（不是 +）；中文按 UTF-8 字节编
        let qq = RadioQuery { name: Some("BBC 广播".into()), ..q() };
        let p = build_path(&qq).unwrap();
        assert!(p.contains("name=BBC%20%E5%B9%BF%E6%92%AD"), "实际：{}", p);
        // 排序字段不在白名单 → 回落 votes，不透传
        let bad = RadioQuery { order: Some("votes;drop".into()), ..q() };
        assert!(build_path(&bad).unwrap().contains("order=votes"));
    }

    #[test]
    fn 国家码与编码走白名单_非法即报错() {
        assert_eq!(norm_countrycode(Some("cn")).unwrap().unwrap(), "CN");
        assert_eq!(norm_countrycode(None).unwrap(), None);
        assert!(norm_countrycode(Some("CHN")).is_err(), "三位国家码必须报错");
        assert!(norm_countrycode(Some("C1")).is_err(), "数字混入必须报错");
        assert_eq!(norm_codec(Some("mp3")).unwrap().unwrap(), "MP3");
        assert_eq!(norm_codec(Some("aac+")).unwrap().unwrap(), "AAC+");
        assert!(norm_codec(Some("HLS")).is_err(), "HLS 播不了，不许当过滤条件放进去");
        assert!(norm_codec(Some("xyz")).is_err());
    }

    #[test]
    fn limit缺省60夹到1到200() {
        assert_eq!(norm_limit(None), 60);
        assert_eq!(norm_limit(Some(0)), 1);
        assert_eq!(norm_limit(Some(9999)), 200);
        assert_eq!(norm_limit(Some(12)), 12);
    }

    #[test]
    fn 缓存键同一查询同一键_不同查询不同键() {
        let a = cache_key(&q());
        let b = cache_key(&RadioQuery { tag: Some("Jazz".into()), ..q() });
        let c = cache_key(&RadioQuery { tag: Some("jazz ".into()), ..q() });
        assert_eq!(a, cache_key(&q()));
        assert_ne!(a, b);
        assert_eq!(b, c, "大小写与空白不该影响缓存键");
    }

    #[test]
    fn 缓存新鲜度按毫秒差算() {
        let now = 1_000_000_i64;
        assert!(cache_fresh(now, now));
        assert!(cache_fresh(now - CACHE_TTL_MS + 1, now));
        assert!(!cache_fresh(now - CACHE_TTL_MS, now), "等于 TTL 即过期");
        assert!(!cache_fresh(now - CACHE_TTL_MS - 1, now));
        // 时钟跳到过去也不能 panic 或误判为新鲜
        assert!(!cache_fresh(now + 5000, now));
    }

    #[test]
    fn 标签串劈成小写数组() {
        assert_eq!(split_tags("Jazz, blues ,,"), vec!["jazz", "blues"]);
        assert_eq!(split_tags(""), Vec::<String>::new());
        assert_eq!(split_tags("a,b,c,d,e,f,g,h,i,j").len(), 8, "封顶 8 个");
    }

    fn raw_json(items: &str) -> String {
        format!("[{}]", items)
    }

    #[test]
    fn 解析只留lastcheckok为1且地址可播的台() {
        let text = raw_json(&format!(
            "{},{}",
            r#"{"stationuuid":"u1","name":"Good","url_resolved":"https://a.example/x.mp3","tags":"Jazz","countrycode":"us","codec":"MP3","bitrate":128,"votes":10,"clickcount":3,"lastcheckok":1}"#,
            r#"{"stationuuid":"u2","name":"Broken","url_resolved":"https://b.example/x.mp3","lastcheckok":0}"#
        ));
        let list = parse_stations(&text, 60).unwrap();
        assert_eq!(list.len(), 1, "lastcheckok=0 必须被剔掉");
        assert_eq!(list[0].uuid, "u1");
        assert_eq!(list[0].tags, vec!["jazz"]);
        assert_eq!(list[0].countrycode, "US");
        assert_eq!(list[0].codec, "MP3");
    }

    #[test]
    fn 解析拒绝内网地址与hls() {
        let text = raw_json(&format!(
            "{},{},{},{}",
            r#"{"stationuuid":"u1","name":"Local","url_resolved":"http://127.0.0.1:8000/x.mp3","lastcheckok":1}"#,
            r#"{"stationuuid":"u2","name":"LAN","url_resolved":"http://192.168.1.9/x.mp3","lastcheckok":1}"#,
            r#"{"stationuuid":"u3","name":"HlsByCodec","url_resolved":"https://c.example/live","codec":"HLS","lastcheckok":1}"#,
            r#"{"stationuuid":"u4","name":"HlsByExt","url_resolved":"https://d.example/live.m3u8","lastcheckok":1}"#
        ));
        let list = parse_stations(&text, 60).unwrap();
        assert!(list.is_empty(), "内网地址与 HLS 一条都不该进目录，实际 {:?}", list.len());
    }

    #[test]
    fn 解析按uuid去重并按limit截断() {
        let mut items = Vec::new();
        for i in 0..5 {
            items.push(format!(
                r#"{{"stationuuid":"dup","name":"S{i}","url_resolved":"https://e{}.example/x.mp3","lastcheckok":1}}"#,
                i
            ));
        }
        let text = raw_json(&items.join(","));
        let all = parse_stations(&text, 60).unwrap();
        assert_eq!(all.len(), 1, "同一 stationuuid 只留第一条");
        assert_eq!(all[0].name, "S0");
        // limit 在解析链末尾生效
        let text2 = raw_json(&(0..5).map(|i| format!(r#"{{"stationuuid":"u{i}","name":"N{i}","url_resolved":"https://f{}.example/x.mp3","lastcheckok":1}}"#, i)).collect::<Vec<_>>().join(","));
        assert_eq!(parse_stations(&text2, 2).unwrap().len(), 2);
    }

    #[test]
    fn 解析丢掉空名称与url_resolved回退url() {
        let text = raw_json(&format!(
            "{},{}",
            r#"{"stationuuid":"u1","name":"  ","url_resolved":"https://a.example/x.mp3","lastcheckok":1}"#,
            r#"{"stationuuid":"u2","name":"Fallback","url":"https://b.example/x.mp3","lastcheckok":1}"#
        ));
        let list = parse_stations(&text, 60).unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].url, "https://b.example/x.mp3", "url_resolved 空时退回 url");
    }

    #[test]
    fn 非json或非数组都报错而不是返回空列表() {
        // ★ 这条守"界面在说谎"：解析失败必须 Err，让上层显示"取不到"，
        //   绝不能悄悄返回空列表冒充"这个分类没有电台"。
        assert!(parse_stations("<html>oops</html>", 60).is_err());
        assert!(parse_stations(r#"{"a":1}"#, 60).is_err());
        assert!(parse_stations("[]", 60).unwrap().is_empty(), "真空数组是合法空结果");
    }

    #[test]
    fn 镜像url是https公网且带查询路径() {
        let u = build_mirror_url("de1.api.radio-browser.info", &q()).unwrap();
        assert!(u.starts_with("https://de1.api.radio-browser.info/json/stations/search?"));
        assert!(is_public_http(&u).is_ok());
        // 镜像名被污染成内网名时，守卫必须在发请求前拦下
        let bad = build_mirror_url("localhost", &q()).unwrap();
        assert!(is_public_http(&bad).is_err());
    }

    #[test]
    fn 查询参数非法时不发请求直接报错() {
        // fetch_directory 第一步就是 build_path：非法国家码连缓存都不查
        let bad = RadioQuery { countrycode: Some("CHN".into()), ..q() };
        // 不断言 Err 文本（可能命中缓存路径前的早退），只断言不会 Ok
        let r = fetch_directory(&bad);
        assert!(r.is_err(), "非法国家码必须报错");
    }
}
