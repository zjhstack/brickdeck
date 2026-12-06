//! v4.146.0 — 中文可播曲库（酷我官方公开接口，keyless）。
//!
//! 🔴 定位与边界（务必先读）：
//! - 数据来源是**酷我音乐官方公开接口**：`search.kuwo.cn`（搜索）、`mobi.kuwo.cn`（取址）、
//!   `mobilecdn.kugou.com`（酷狗排行榜元数据）。全部 keyless、服务端渲染、无需登录。
//! - **只取真实可播 MP3 直链交给前端 <audio> 在线播放**：不下载、不缓存音频、不 re-host、
//!   不落盘。与 Magnatune 同一条「只在线播放」边界。
//! - 这些是第三方商业曲库的公开接口，稳定性由对方决定；取不到就如实报错（三态纪律），
//!   **绝不伪造条目、绝不摆假播放键**。直链带时效（约数小时），过期后重新取址即可。
//! - 不碰主 DB 锁、不写库（本模块纯联网只读），联网超时短、避免卡住 IPC。
//!
//! 已实测（2026-11-16）：搜索「周杰伦/周深/陈奕迅」→ mobi.s 取址 → HTTP 206 audio/mpeg 拉到字节。

use std::time::Duration;

const UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36";
const TIMEOUT_SECS: u64 = 12;

/// 搜索结果条目（给前端展示）。
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct OnlineTrack {
    pub id: String,        // 酷我 MUSICRID（数字，去掉 MUSIC_ 前缀）= 后续取址用的 rid
    pub name: String,
    pub artist: String,
    pub album: String,
    pub duration_sec: i64,
    pub source: String,    // 固定 "kuwo"
}

/// 榜单条目（酷狗排行榜元数据 + 可播 flag）。
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct RankTrack {
    pub rank: usize,
    pub name: String,
    pub artist: String,
    pub hash: String,      // 酷狗 hash（仅展示/备用；实际可播走酷我同名搜索）
    pub duration_sec: i64,
    pub source: String,    // 固定 "kugou_rank"
}

fn client() -> Result<reqwest::blocking::Client, String> {
    reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(TIMEOUT_SECS))
        .gzip(true)
        .user_agent(UA)
        .build()
        .map_err(|e| format!("初始化网络客户端失败：{}", e))
}

/// 搜索中文歌曲：酷我官方 `search.kuwo.cn/r.s`（keyless，返回 jsonp/json）。
pub fn search(keyword: &str, limit: usize) -> Result<Vec<OnlineTrack>, String> {
    let kw = keyword.trim();
    if kw.is_empty() {
        return Ok(vec![]);
    }
    let url = format!(
        "http://search.kuwo.cn/r.s?client=kt&all={}&pn=0&rn={}\
         &uid=794762570&ver=kwplayer_ar_9.2.2.1&vipver=1&show_copyright_off=1&newver=1\
         &ft=music&cluster=0&strategy=2012&encoding=utf8&rformat=json&vermerge=1&mobi=1",
        percent_encode(kw),
        limit.min(50)
    );
    let text = client()?.get(&url).send().map_err(|e| format!("搜索请求失败：{}", e))?
        .error_for_status().map_err(|e| format!("搜索返回错误状态：{}", e))?
        .text().map_err(|e| format!("读取搜索结果失败：{}", e))?;
    parse_kuwo_search(&text, limit)
}

/// 解析酷我搜索响应（jsonp 包一层也兼容）。
fn parse_kuwo_search(text: &str, limit: usize) -> Result<Vec<OnlineTrack>, String> {
    let json = strip_jsonp(text);
    let v: serde_json::Value = serde_json::from_str(&json)
        .map_err(|e| format!("搜索结果解析失败：{}", e))?;
    let list = v.get("abslist").or_else(|| v.get("list")).and_then(|x| x.as_array())
        .ok_or_else(|| "搜索结果无 abslist 字段（接口结构可能已变）".to_string())?;
    let mut out = Vec::new();
    for s in list {
        let raw = jstr(s, "MUSICRID").or_else(|| jstr(s, "musicrid")).unwrap_or_default();
        let rid = raw.strip_prefix("MUSIC_").unwrap_or(&raw).trim_start_matches("MUSIC").to_string();
        if rid.is_empty() { continue; }
        let name = jstr(s, "SONGNAME").or_else(|| jstr(s, "name")).unwrap_or_default();
        if name.is_empty() { continue; }
        out.push(OnlineTrack {
            id: rid,
            name,
            artist: jstr(s, "ARTIST").or_else(|| jstr(s, "artist")).unwrap_or_default(),
            album: jstr(s, "ALBUM").or_else(|| jstr(s, "album")).unwrap_or_default(),
            duration_sec: jstr(s, "DURATION").or_else(|| jstr(s, "duration"))
                .and_then(|x| x.parse().ok()).unwrap_or(0),
            source: "kuwo".into(),
        });
        if out.len() >= limit { break; }
    }
    if out.is_empty() {
        return Err("没有搜到歌曲（换个词试试）".into());
    }
    Ok(out)
}

/// 取可播直链：酷我官方 `mobi.kuwo.cn/mobi.s`。传 rid → data.url（时效直链）。
/// 这是整个链路的关键一步，实测稳定（HTTP 206 audio/mpeg）。
pub fn resolve_url(rid: &str) -> Result<String, String> {
    let r = rid.trim().trim_start_matches("MUSIC_").trim_start_matches("MUSIC");
    if r.is_empty() { return Err("歌曲 ID 为空".into()); }
    let url = format!(
        "http://mobi.kuwo.cn/mobi.s?user=0&android_id=0&f=web\
         &source=kwplayer_ar_5.1.0.0_B_jiakong_vh.apk&type=convert_url_with_sign\
         &rid={}&br=128kmp3",
        r
    );
    let text = client()?.get(&url).send().map_err(|e| format!("取址请求失败：{}", e))?
        .text().map_err(|e| format!("读取取址结果失败：{}", e))?;
    let v: serde_json::Value = serde_json::from_str(strip_jsonp(&text).trim())
        .map_err(|e| format!("取址结果解析失败：{}", e))?;
    if jnum(&v, "code") != Some(200) {
        let msg = jstr(&v, "msg").unwrap_or_else(|| "未知错误".into());
        return Err(format!("酷我未返回播放地址：{}", msg));
    }
    let u = v.get("data").and_then(|d| d.get("url")).and_then(|x| x.as_str())
        .unwrap_or("").trim().to_string();
    if !(u.starts_with("http://") || u.starts_with("https://")) {
        return Err("播放地址无效（对方返回的不是 http 直链）".into());
    }
    Ok(u)
}

/// 中文排行榜（酷狗官方 `mobilecdn.kugou.com` 排行榜 TOP500，纯元数据）。
/// 榜单条目的 hash 只作展示；点播时对歌名走酷我搜索+取址（见前端 board play 流程）。
pub fn rank(rank_id: &str, limit: usize) -> Result<Vec<RankTrack>, String> {
    let rid = if rank_id.trim().is_empty() { "8888" } else { rank_id.trim() };
    let url = format!(
        "http://mobilecdn.kugou.com/api/v3/rank/song?rankid={}&page=1&pagesize={}",
        rid,
        limit.min(50)
    );
    let text = client()?.get(&url).send().map_err(|e| format!("榜单请求失败：{}", e))?
        .text().map_err(|e| format!("读取榜单失败：{}", e))?;
    let v: serde_json::Value = serde_json::from_str(&text)
        .map_err(|e| format!("榜单解析失败：{}", e))?;
    let list = v.get("data").and_then(|d| d.get("info")).and_then(|x| x.as_array())
        .ok_or_else(|| "榜单无 data.info 字段（接口结构可能已变）".to_string())?;
    let mut out = Vec::new();
    for (i, s) in list.iter().enumerate() {
        let name = jstr(s, "songname").unwrap_or_default();
        if name.is_empty() { continue; }
        let artist = s.get("authors").and_then(|a| a.as_array())
            .and_then(|a| a.first()).and_then(|x| jstr(x, "author_name"))
            .or_else(|| jstr(s, "singername")).unwrap_or_default();
        out.push(RankTrack {
            rank: i + 1,
            name,
            artist,
            hash: jstr(s, "hash").unwrap_or_default(),
            duration_sec: jstr(s, "duration").and_then(|x| x.parse().ok()).unwrap_or(0),
            source: "kugou_rank".into(),
        });
        if out.len() >= limit { break; }
    }
    if out.is_empty() { return Err("榜单暂时没有内容".into()); }
    Ok(out)
}

// ── helpers ─────────────────────────────────────────────────────
fn strip_jsonp(s: &str) -> &str {
    let t = s.trim();
    if let Some(start) = t.find('{') {
        if let Some(end) = t.rfind('}') {
            if end >= start { return &t[start..=end]; }
        }
    }
    t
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

/// 极简 URL 编码（只编码非 unreserved 字符；中文按 UTF-8 字节逐字节 %XX）。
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
    fn percent_encode中文与空格() {
        assert_eq!(percent_encode("周杰伦"), "%E5%91%A8%E6%9D%B0%E4%BC%A6");
        assert_eq!(percent_encode("a b"), "a%20b");
    }

    #[test]
    fn strip_jsonp兼容() {
        assert_eq!(strip_jsonp("callback({\"a\":1});"), "{\"a\":1}");
        assert_eq!(strip_jsonp(" {\"a\":1} "), "{\"a\":1}");
    }

    #[test]
    fn parse_kuwo_search真实结构() {
        let s = r#"{"abslist":[{"MUSICRID":"MUSIC_118990","SONGNAME":"发如雪","ARTIST":"周杰伦","ALBUM":"十一月的萧邦","DURATION":"299"}]}"#;
        let r = parse_kuwo_search(s, 10).unwrap();
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].id, "118990");
        assert_eq!(r[0].name, "发如雪");
    }
}
