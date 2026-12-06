// 联网抓取（RAG 的"联网"半边）
// ══════════════════════════════════════════════════════════════
// 目的：把「本地知识检索」命中的来源页（或用户直接粘贴的网址）正文抓回来，
//   交给 AI 当资料，从而让回答能引用**外部/最新**信息，并标注出处。
//
// ★ 安全（本项目红线，务必守住）：
//   1. **只读**：只发 GET 请求读取网页文本，绝不 POST / 绝不提交任何数据。
//   2. **SSRF 防护**：只允许 http/https 公网地址；本机（localhost / 127.* / ::1）、
//      内网（10./172.16-31./192.168./169.254.）一律拒绝 —— 防止被诱导去访问本机服务。
//   3. **有限度**：单页最大 512KB、正文截断 5000 字、超时 15s、一次最多 4 页。
//   4. 抓回的只是网页文本，绝不含本应用的任何密钥/授权码（我们只发不带凭据的 GET）。
//
// 复用本仓既有的 reqwest（blocking + native-tls，见 Cargo.toml），零新增依赖。

use once_cell::sync::Lazy;
use regex::Regex;
use serde::Serialize;
use std::collections::HashSet;
use std::time::Duration;

const TIMEOUT_SECS: u64 = 15;
const MAX_BYTES: usize = 512 * 1024; // 单页最多读 512KB
const MAX_TEXT: usize = 5000; // 正文截断到 5000 字
pub const MAX_PAGES: usize = 4; // 一次最多抓 4 页

/// 抓取结果。`ok=false` 时 `error` 说明原因，界面如实展示（不静默、不假装成功）。
#[derive(Debug, Clone, Serialize)]
pub struct WebPage {
    pub url: String,
    pub title: String,
    /// 抽取后的纯文本（已截断）
    pub text: String,
    pub ok: bool,
    pub error: String,
}

static RE_COMMENT: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?s)<!--.*?-->").unwrap());
static RE_SCRIPT: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?is)<script[^>]*>.*?</script>").unwrap());
static RE_STYLE: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?is)<style[^>]*>.*?</style>").unwrap());
static RE_TITLE: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?is)<title[^>]*>(.*?)</title>").unwrap());
static RE_BLOCK: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"(?i)</(p|div|li|tr|h[1-6]|section|article|header|footer|blockquote)\s*>").unwrap());
static RE_BR: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?i)<br\s*/?>").unwrap());
static RE_TAG: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?s)<[^>]+>").unwrap());
static RE_ENTITY: Lazy<Regex> = Lazy::new(|| Regex::new(r"&#?[a-zA-Z0-9]+;").unwrap());
static RE_WS: Lazy<Regex> = Lazy::new(|| Regex::new(r"[ \t\u{00a0}]+").unwrap());

/// HTML → 纯文本。去掉注释 / script / style / 全部标签，块级标签转成换行，解码实体。
/// ★ 纯函数，单测可直测，不起网络。
pub fn html_to_text(html: &str) -> String {
    let mut s = RE_COMMENT.replace_all(html, " ").into_owned();
    s = RE_SCRIPT.replace_all(&s, " ").into_owned();
    s = RE_STYLE.replace_all(&s, " ").into_owned();
    s = RE_BLOCK.replace_all(&s, "\n").into_owned();
    s = RE_BR.replace_all(&s, "\n").into_owned();
    s = RE_TAG.replace_all(&s, "").into_owned();
    s = decode_entities(&s);
    s = RE_WS.replace_all(&s, " ").into_owned();
    // 逐行 trim + 丢空行，再把连续空行压成一个空行
    let joined = s
        .lines()
        .map(|l| l.trim())
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join("\n");
    joined.trim().to_string()
}

/// 解码常见 HTML 实体（含十进制 / 十六进制数字实体）。未知具名实体原样保留，避免丢内容。
/// ★ pub：core::web_search 复用它解 RSS/HTML 实体。
pub fn decode_entities(s: &str) -> String {
    RE_ENTITY
        .replace_all(s, |c: &regex::Captures| {
            let e = &c[0];
            match e {
                "&amp;" => "&".to_string(),
                "&lt;" => "<".to_string(),
                "&gt;" => ">".to_string(),
                "&quot;" => "\"".to_string(),
                "&apos;" => "'".to_string(),
                "&nbsp;" => " ".to_string(),
                "&mdash;" => "—".to_string(),
                "&ndash;" => "–".to_string(),
                "&hellip;" => "…".to_string(),
                "&middot;" => "·".to_string(),
                "&bull;" => "•".to_string(),
                "&times;" => "×".to_string(),
                "&copy;" => "©".to_string(),
                "&reg;" => "®".to_string(),
                "&deg;" => "°".to_string(),
                "&lsquo;" => "‘".to_string(),
                "&rsquo;" => "’".to_string(),
                "&ldquo;" => "“".to_string(),
                "&rdquo;" => "”".to_string(),
                _ => {
                    let body = e.trim_start_matches('&').trim_end_matches(';');
                    let code = if let Some(hex) = body.strip_prefix("#x").or_else(|| body.strip_prefix("#X")) {
                        u32::from_str_radix(hex, 16).ok()
                    } else if let Some(dec) = body.strip_prefix('#') {
                        dec.parse::<u32>().ok()
                    } else {
                        None
                    };
                    match code.and_then(char::from_u32) {
                        Some(ch) => ch.to_string(),
                        None => e.to_string(),
                    }
                }
            }
        })
        .into_owned()
}

/// 抽取 `<title>` 文本（解码实体）。没有就返回空串。
pub fn extract_title(html: &str) -> String {
    RE_TITLE
        .captures(html)
        .map(|c| decode_entities(c.get(1).map(|m| m.as_str()).unwrap_or("")).trim().to_string())
        .unwrap_or_default()
}

/// 从 URL 取 host（去掉 userinfo 与端口；正确处理 IPv6 的 `[...]`）。
/// ★ pub：core::web_search 复用它做黑名单判定，避免两份 host 解析各自出错。
pub fn host_of(url: &str) -> String {
    let rest = match url.find("://") {
        Some(i) => &url[i + 3..],
        None => url,
    };
    let authority = rest.split(|c| c == '/' || c == '?' || c == '#').next().unwrap_or("");
    // 去 userinfo（最后一个 @ 之后才是 host）
    let hostport = authority.rsplit('@').next().unwrap_or(authority);
    if let Some(stripped) = hostport.strip_prefix('[') {
        // IPv6 字面量 [::1]:8080
        return stripped.split(']').next().unwrap_or("").to_string();
    }
    hostport.split(':').next().unwrap_or("").to_string()
}

/// 按**字符边界**安全截断：最多取前 `max_bytes` 个字节，绝不在多字节字符中间下刀。
///
/// ★ v4.80.0 真 bug（用户体感：**点开金价行情板块就闪退，点很多次都退**）：
///   `&s[..400]` 这种按**字节偏移**的切片，一旦偏移落在中文（3 字节/字）中间就直接
///   panic —— 而本项目 `panic = "abort"`（见 Cargo.toml），panic = 整个进程当场死，
///   事件日志里是 `异常代码 0xc0000409` + 故障模块 brickdeck.exe。
///   DD373 行情页 137KB、满是中文：20 个商品块 × 3 处固定偏移切片共 80 刀，
///   实测 4 刀落在汉字中间（2026-10-18 用脚本对真实页面逐点验证）——
///   所以不是偶发，是每次点开都崩。`market.rs` 的 `&block[..500]` 同病。
///   ★ 以后凡是要「截一段看看」，一律走本函数，**别再手写 `s[..N]`**。
pub fn head_bytes(s: &str, max_bytes: usize) -> &str {
    if s.len() <= max_bytes {
        return s;
    }
    let mut end = max_bytes;
    // max_bytes > 0 时 s[0] 必然是边界，循环必然收敛；max_bytes == 0 时 end 保持 0
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    &s[..end]
}

/// 判断 host 是否属于本机 / 内网 / 保留地址（SSRF 防护核心）。
fn is_private_host(host: &str) -> bool {
    let h = host.trim().trim_end_matches('.').to_lowercase();
    if h.is_empty() {
        return true;
    }
    if h == "localhost" || h == "0.0.0.0" || h.ends_with(".localhost") || h.ends_with(".local") {
        return true;
    }
    // IPv4
    if let Ok(ip) = h.parse::<std::net::Ipv4Addr>() {
        let o = ip.octets();
        return ip.is_loopback()
            || ip.is_private()
            || ip.is_link_local()
            || ip.is_unspecified()
            || ip.is_broadcast()
            || o[0] == 0
            || (o[0] == 100 && (64..=127).contains(&o[1])); // CGNAT 100.64/10
    }
    // IPv6
    if let Ok(ip) = h.parse::<std::net::Ipv6Addr>() {
        let seg0 = ip.segments()[0];
        return ip.is_loopback()
            || ip.is_unspecified()
            || (seg0 & 0xfe00) == 0xfc00 // fc00::/7 唯一本地
            || (seg0 & 0xffc0) == 0xfe80; // fe80::/10 链路本地
    }
    // 纯主机名（没有点）多半是内网机器名 —— 拒绝
    !h.contains('.')
}

/// 只允许 http/https 公网地址。返回 Err(中文原因) 供调用方如实展示。
pub fn is_public_http(url: &str) -> Result<(), String> {
    let u = url.trim();
    if u.is_empty() {
        return Err("网址为空".into());
    }
    let lower = u.to_lowercase();
    if !(lower.starts_with("http://") || lower.starts_with("https://")) {
        return Err("只允许 http/https 链接".into());
    }
    let host = host_of(u);
    if host.is_empty() {
        return Err("网址缺少主机名".into());
    }
    if is_private_host(&host) {
        return Err("出于安全考虑，不允许抓取本机或内网地址".into());
    }
    Ok(())
}

fn err_page(url: &str, msg: impl Into<String>) -> WebPage {
    WebPage { url: url.into(), title: String::new(), text: String::new(), ok: false, error: msg.into() }
}

fn http_err_msg(e: &reqwest::Error) -> String {
    if e.is_timeout() {
        format!("请求超时（{} 秒）", TIMEOUT_SECS)
    } else if e.is_connect() {
        "连接失败（域名解析不了或对方拒绝连接）".into()
    } else if e.is_status() {
        "对方返回了错误状态码".into()
    } else {
        format!("请求失败：{}", e)
    }
}

/// 抓取单个网址：GET（只读）→ 抽标题 + 正文（截断）。任何失败都返回 ok=false + 原因。
pub fn fetch(url: &str) -> WebPage {
    if let Err(e) = is_public_http(url) {
        return err_page(url, e);
    }
    let client = match reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(TIMEOUT_SECS))
        .user_agent("BrickDeck/4.21 (local read-only companion; GET only)")
        .build()
    {
        Ok(c) => c,
        Err(e) => return err_page(url, format!("初始化网络客户端失败：{}", e)),
    };
    let resp = match client.get(url.trim()).send() {
        Ok(r) => r,
        Err(e) => return err_page(url, http_err_msg(&e)),
    };
    if !resp.status().is_success() {
        return err_page(url, format!("对方返回 HTTP {}", resp.status().as_u16()));
    }
    let bytes = match resp.bytes() {
        Ok(b) => b,
        Err(e) => return err_page(url, format!("读取响应失败：{}", e)),
    };
    let slice = &bytes[..bytes.len().min(MAX_BYTES)];
    let html = String::from_utf8_lossy(slice).to_string();
    let title = extract_title(&html);
    let mut text = html_to_text(&html);
    if text.chars().count() > MAX_TEXT {
        text = text.chars().take(MAX_TEXT).collect::<String>();
        text.push('…');
    }
    WebPage { url: url.trim().into(), title, text, ok: true, error: String::new() }
}

/// 批量抓取：去重 + 跳过空串 + 上限 max 页（默认调用方给 MAX_PAGES）。
pub fn fetch_many(urls: &[String], max: usize) -> Vec<WebPage> {
    let mut seen: HashSet<String> = HashSet::new();
    let mut out = Vec::new();
    for u in urls {
        let u = u.trim();
        if u.is_empty() || !seen.insert(u.to_string()) {
            continue;
        }
        if out.len() >= max {
            break;
        }
        out.push(fetch(u));
    }
    out
}

/// 只读 GET 一段**文本**（JSON API 用，如 Jamendo 榜单）。
/// 与 fetch 同一套纪律：SSRF 守卫（is_public_http）+ 限量读 + 超时；
/// 失败一律 Err(中文原因)，由调用方如实展示，绝不返回空串冒充成功。
/// ★ 不复用 fetch：那个会抽标题/正文并把 HTML 标签洗掉，JSON 会被洗坏。
pub fn http_get_text(url: &str, timeout_secs: u64, max_bytes: u64) -> Result<String, String> {
    is_public_http(url)?;
    let client = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(timeout_secs.max(1)))
        .user_agent("BrickDeck/4.96 (local music companion; GET only)")
        .build()
        .map_err(|e| format!("初始化网络客户端失败：{}", e))?;
    let resp = client
        .get(url.trim())
        .send()
        .map_err(|e| {
            if e.is_timeout() {
                format!("请求超时（{} 秒）", timeout_secs.max(1))
            } else if e.is_connect() {
                "连接失败（域名解析不了或对方拒绝连接）".into()
            } else {
                format!("请求失败：{}", e)
            }
        })?;
    if !resp.status().is_success() {
        return Err(format!("对方返回 HTTP {}", resp.status().as_u16()));
    }
    use std::io::Read;
    let mut buf: Vec<u8> = Vec::new();
    resp.take(max_bytes)
        .read_to_end(&mut buf)
        .map_err(|e| format!("读取响应失败：{}", e))?;
    Ok(String::from_utf8_lossy(&buf).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn head_bytes按字符边界截断() {
        // ★ v4.80.0 闪退 bug 的单元护栏：固定字节偏移切片中文必 panic，本函数兜底。
        // 纯 ASCII：每个偏移都是边界，直接切
        assert_eq!(head_bytes("abcdef", 3), "abc");
        assert_eq!(head_bytes("abcdef", 6), "abcdef");
        assert_eq!(head_bytes("abcdef", 99), "abcdef");
        assert_eq!(head_bytes("", 5), "");
        assert_eq!(head_bytes("abcdef", 0), "");
        // 中文 3 字节/字：偏移落在字中间就往回退到边界，绝不 panic
        let s = "一二三四五"; // 15 字节
        assert_eq!(head_bytes(s, 4), "一"); // 4 → 退到 3
        assert_eq!(head_bytes(s, 5), "一"); // 5 → 退到 3
        assert_eq!(head_bytes(s, 6), "一二"); // 6 正好是边界
        assert_eq!(head_bytes(s, 15), s);
        assert_eq!(head_bytes(s, 100), s);
        // 中英混排：边界两侧字节数不同，照样只退不退过站
        let m = "a一b二c"; // a(1) 一(3) b(1) 二(3) c(1) = 9 字节
        assert_eq!(head_bytes(m, 2), "a"); // 2 落在「一」的中间 → 退到 1
        assert_eq!(head_bytes(m, 4), "a一"); // 4 = 1+3，正好是「b」的起点
        assert_eq!(head_bytes(m, 5), "a一b"); // 5 正好是「二」的起点 → 不退
        assert_eq!(head_bytes(m, 6), "a一b"); // 6 落在「二」的中间 → 退到 5
    }

    #[test]
    fn html转文本去掉标签脚本与样式() {
        let html = r#"<html><head><style>body{color:red}</style>
            <script>var x = "<div>不该出现</div>";</script></head>
            <body><h1>标题</h1><p>第一段</p><!-- 注释 -->
            <p>第二段<br>换行后</p></body></html>"#;
        let t = html_to_text(html);
        assert!(!t.contains("color:red"), "样式不该残留");
        assert!(!t.contains("var x"), "脚本不该残留");
        assert!(!t.contains("<"), "不该残留标签：{}", t);
        assert!(t.contains("第一段") && t.contains("第二段"));
        assert!(t.contains("换行后"), "br 应转换成换行而非吞掉文本");
    }

    #[test]
    fn html转文本解码常见实体() {
        let t = html_to_text("<p>A&amp;B &lt;x&gt; &quot;q&quot; &#65; &#x42; &nbsp;end</p>");
        assert!(t.contains("A&B"), "实体 &amp; 未解码: {}", t);
        assert!(t.contains("<x>"), "实体 &lt;/&gt; 未解码: {}", t);
        assert!(t.contains("\"q\""), "实体 &quot; 未解码: {}", t);
        assert!(t.contains("A B"), "数字实体 &#65;/&#x42; 未解码: {}", t);
    }

    #[test]
    fn 提取标题并解码实体() {
        let html = "<html><head><title>你好 &amp; 世界</title></head><body>x</body></html>";
        assert_eq!(extract_title(html), "你好 & 世界");
        assert_eq!(extract_title("<html><body>无标题</body></html>"), "");
    }

    #[test]
    fn 只允许http或https链接() {
        assert!(is_public_http("https://example.com/a").is_ok());
        assert!(is_public_http("http://example.com").is_ok());
        assert!(is_public_http("ftp://example.com").is_err(), "非 http(s) 应拒绝");
        assert!(is_public_http("file:///c:/x").is_err(), "file 协议应拒绝");
        assert!(is_public_http("").is_err());
        assert!(is_public_http("https://").is_err(), "缺主机名应拒绝");
    }

    #[test]
    fn 拒绝本机与内网地址() {
        // ★ SSRF 防护守卫：这些地址一律不许抓
        for u in [
            "http://127.0.0.1/x",
            "http://localhost/x",
            "http://localhost:3000/v1/models",
            "http://[::1]:8080/x",
            "http://0.0.0.0/",
            "http://10.0.0.5/x",
            "http://172.16.3.4/x",
            "http://172.31.255.1/x",
            "http://192.168.1.1/admin",
            "http://169.254.169.254/latest/meta-data/",
            "http://100.64.0.1/x",
            "http://intranet-host/x",
            "http://printer.local/x",
        ] {
            assert!(is_public_http(u).is_err(), "本机/内网地址不该放行：{}", u);
        }
    }

    #[test]
    fn 公开地址放行() {
        for u in ["https://example.com/a", "http://news.qq.com/x?y=1", "https://1.1.1.1/", "https://a.b.c.d.example.org/p"] {
            assert!(is_public_http(u).is_ok(), "公网地址应放行：{}", u);
        }
    }

    #[test]
    fn 抓取非法地址返回失败而不panic也不发请求() {
        // 127.0.0.1 会被 SSRF 守卫在发请求前拦下 → 不依赖网络，测试可在离线环境稳定通过
        let p = fetch("http://127.0.0.1:3000/v1/models");
        assert!(!p.ok, "本机地址必须被拒");
        assert!(!p.error.is_empty(), "拒绝应给出原因");
        assert!(p.text.is_empty());
    }

    #[test]
    fn 批量抓取会去重并跳过空串() {
        // 全是不合法/空地址 → 不产生任何网络请求，只验证去重与上限逻辑走通不 panic
        let urls = vec!["".to_string(), "  ".to_string(), "ftp://x".to_string(), "ftp://x".to_string()];
        let pages = fetch_many(&urls, MAX_PAGES);
        assert_eq!(pages.len(), 1, "空串被跳过、重复被去重，只剩一个 ftp://x（会被拒但计入）");
        assert!(!pages[0].ok);
    }

    #[test]
    fn http_get_text先过ssrf守卫再发请求() {
        // 本机地址必须在发请求前被拦下，不断网也能稳定判红
        let r = http_get_text("http://127.0.0.1:9/x", 3, 1024);
        assert!(r.is_err(), "本机地址必须被拒");
        assert!(!r.unwrap_err().is_empty(), "拒绝必须给出原因");
        // 非 http(s) 同样拒
        assert!(http_get_text("ftp://example.com/x.json", 3, 1024).is_err());
    }
}
