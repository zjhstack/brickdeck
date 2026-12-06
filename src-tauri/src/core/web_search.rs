// v4.32.0 联网搜索（web_search）—— 让本地 AI / 攻略 / 金价条目能拿到**可核验的外部最新信息**
//
// ★ 为什么放 Rust 侧：
//   1. 与 core::web 是**同一条链路**（同一个 UA 策略、同一套 15s 超时、同一套 SSRF 守卫），
//      不另起 HTTP 客户端 —— 21_行情采集与源配置.md 里"任何新抓取入口都必须走 do_fetch"同样适用；
//   2. 前端受 CSP（`default-src 'self'`、未声明 connect-src）限制，跨域 fetch 会被直接拦掉。
//
// ★ 铁律（与全项目一致）：
//   1. **只读**：只发 GET、不带 Cookie、绝不 POST、绝不提交任何数据；
//   2. **不编造**：抓不到就返回失败原因 + ok=false，绝不返回空结果当成功，绝不补"示例结果"；
//   3. **来源可核验**：每条命中都带 `engine`（哪个引擎）+ `url`（真实链接）；
//   4. **黑名单不静默**：已知内容农场/不可信域名直接丢掉，但要在 `blocked` 里如实记数。
//
// ★ 已实测的通道（2026-10-02 本机）：
//   ✅ `https://www.bing.com/search?q=<url>&format=rss` —— 服务端返回标准 RSS，item 齐全，无需登录；
//   ❌ DuckDuckGo（html / api）: 连接被拒；Brave / Mojeek: 403；Bing 新闻 RSS: 返回的是 HTML 不是 RSS。
//   所以目前只用 bing_rss 一个引擎，但**结果结构预留 sources 数组**，以后加第二个引擎不用改前端。

use once_cell::sync::Lazy;
use regex::Regex;
use serde::Serialize;
use std::time::Duration;

/// 当前唯一在线的引擎标识。加第二个引擎时改这里 + parse 里填对应名字，前端不用动。
const ENGINE: &str = "bing_rss";

const TIMEOUT_SECS: u64 = 15;
pub const MAX_HITS: usize = 20;
const SNIPPET_MAX: usize = 320;

/// 已知不可采信的域名（与 docs/_核实_* 里「已排除（黑名单/不可用）」一条条对应）。
/// ★ 黑名单是"丢了要如实说"，不是"丢了就当没发生"。
const BLOCKED_HOSTS: &[&str] = &["guhive.com", "tsight.io"];

// ── 结果结构 ──────────────────────────────────────────────────────────────────

/// 一条搜索命中。
#[derive(Debug, Clone, Serialize)]
pub struct SearchHit {
    pub title: String,
    pub url: String,
    /// 摘要原文（已截断）
    pub snippet: String,
    /// 发布时间原文（引擎没给就空串，绝不编）
    pub published: String,
    /// 来自哪个引擎（当前恒为 bing_rss）
    pub engine: String,
}

/// 一个引擎这次跑的结果（成功/失败都要如实带出）。
#[derive(Debug, Clone, Serialize)]
pub struct SearchSource {
    pub engine: String,
    pub ok: bool,
    /// 失败原因；成功时为空串
    pub error: String,
    /// 解析出来的命中条数（失败恒为 0）
    pub count: usize,
}

/// 一次搜索的全部结果（含各引擎状态，界面据此如实展示）。
#[derive(Debug, Clone, Serialize)]
pub struct SearchResult {
    pub query: String,
    pub hits: Vec<SearchHit>,
    pub sources: Vec<SearchSource>,
    /// 是否至少拿到 1 条可用命中
    pub ok: bool,
    /// ok=false 时的原因
    pub error: String,
    /// 被黑名单丢弃的命中数（如实公开，不静默）
    pub blocked: usize,
    pub as_of_ms: i64,
}

/// 核实：搜索 + 把 top N 条命中的正文抓回来（供 AI 当资料）。
#[derive(Debug, Clone, Serialize)]
pub struct VerifyResult {
    pub query: String,
    pub hits: Vec<SearchHit>,
    pub pages: Vec<crate::core::web::WebPage>,
    pub sources: Vec<SearchSource>,
    pub ok: bool,
    pub error: String,
    pub blocked: usize,
    pub as_of_ms: i64,
}

// ── 纯函数（单测可直测，不起网络） ───────────────────────────────────────────

static RE_RSS_ITEM: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?s)<item>(.*?)</item>").unwrap());
// ★ regex crate **不支持反向引用**（`</\1>` 会直接报 Syntax），所以用「开标签名 == 闭标签名」的
//   三重捕获组来兜住：group1 = 开，group2 = 正文，group3 = 闭；取之前比对 group1 与 group3 一致。
static RE_RSS_FIELD: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"(?is)<(title|link|description|pubDate)[^>]*>(.*?)</(title|link|description|pubDate)>").unwrap()
});

/// 开闭标签名必须一致（regex 不支持反向引用，只能这样兜）。
fn rss_pair_ok(caps: &regex::Captures) -> bool {
    let open = caps.get(1).map(|m| m.as_str()).unwrap_or("");
    let close = caps.get(3).map(|m| m.as_str()).unwrap_or("");
    open == close
}

/// URL 编码：只保留 RFC 3986 的 unreserved（A-Za-z0-9-_.~），空格转 `+`（查询串语义），
///   其余字节按 UTF-8 打百分号。
/// ★ 不引 urlencoding 依赖，也不许手抖 —— 中文搜索词不编码的话 Bing 会静默返回错结果。
pub fn url_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 16);
    for b in s.as_bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(char::from(*b)),
            b' ' => out.push('+'),
            _ => {
                // ★ '%' 只能推一次，不能推在每个十六进制位前面（那会变成 "%E%9" 这种畸形串）
                let hex = format!("{:02X}", b);
                out.push('%');
                out.push_str(&hex);
            }
        }
    }
    out
}

fn strip_cdata(s: &str) -> &str {
    s.trim()
        .trim_start_matches("<![CDATA[")
        .trim_end_matches("]]>")
        .trim()
}

/// 取 RSS item 内指定标签的文本（去 CDATA 包裹 + 解实体 + trim）。
/// 命中不到（标签不存在或首尾标签名不一致）就返回空串 —— 由调用方决定是丢掉这条还是留空，绝不拿别的值凑。
fn rss_text(item: &str, tag: &str) -> String {
    for c in RE_RSS_FIELD.captures_iter(item) {
        let name = c.get(1).map(|m| m.as_str()).unwrap_or("");
        if name != tag || !rss_pair_ok(&c) {
            continue;
        }
        let raw = c.get(2).map(|m| m.as_str()).unwrap_or("");
        return crate::core::web::decode_entities(strip_cdata(raw)).trim().to_string();
    }
    String::new()
}

/// 解析 Bing RSS 正文 → 命中列表（限长、去重、丢黑名单、丢非 http(s) 链接）。
/// ★ 纯函数：不联网，单测拿真实抓回来的片段就能测。
pub fn parse_bing_rss(xml: &str, limit: usize) -> (Vec<SearchHit>, usize) {
    let mut hits: Vec<SearchHit> = Vec::new();
    let mut blocked = 0;
    let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();

    for item in RE_RSS_ITEM.captures_iter(xml) {
        let body = item.get(1).map(|m| m.as_str()).unwrap_or("");
        let title = rss_text(body, "title");
        let link = rss_text(body, "link");
        let desc = rss_text(body, "description");
        let date = rss_text(body, "pubDate");
        if title.is_empty() || link.is_empty() {
            continue;
        }
        let low = link.to_lowercase();
        if !(low.starts_with("http://") || low.starts_with("https://")) {
            continue;
        }
        let host = crate::core::web::host_of(&link);
        if BLOCKED_HOSTS.iter().any(|b| host == *b || host.ends_with(&format!(".{}", b))) {
            blocked += 1;
            continue;
        }
        if !seen.insert(link.clone()) {
            continue;
        }
        let snippet = desc.chars().take(SNIPPET_MAX).collect::<String>();
        let snippet = if desc.chars().count() > SNIPPET_MAX {
            format!("{}…", snippet)
        } else {
            snippet
        };
        hits.push(SearchHit {
            title,
            url: link,
            snippet,
            published: date,
            engine: ENGINE.into(),
        });
        if hits.len() >= limit {
            break;
        }
    }
    (hits, blocked)
}

/// 打一次 Bing RSS（GET，只检索不提交），把结果收成 Result：
/// 网络/解析任何一步不对都 Err(中文原因)，绝不返回空结果冒充成功。
fn run_bing_rss(query: &str, url: &str) -> Result<SearchResult, String> {
    let client = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(TIMEOUT_SECS))
        // ★ UA 用常见浏览器串：实测 2026-10-02 用自造 UA 时，必应对中文查询返回的是乱码片段
        //   （channel 标题变成「魔猁世界金价」、结果全是单字百科），换成常见 UA 后标题与结果都正常。
        //   这仍然是**不带任何凭据的 GET**，只是表明自己是个普通浏览器。
        .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/120.0 Safari/537.36")
        .build()
        .map_err(|e| format!("初始化网络客户端失败：{}", e))?;
    let resp = client.get(url).send().map_err(|e| http_err_msg(&e))?;
    if !resp.status().is_success() {
        return Err(format!("搜索引擎返回 HTTP {}", resp.status().as_u16()));
    }
    let bytes = resp.bytes().map_err(|e| format!("读取响应失败：{}", e))?;
    let xml = String::from_utf8_lossy(&bytes).to_string();
    let item_count = RE_RSS_ITEM.find_iter(&xml).count();
    let (hits, blocked) = parse_bing_rss(&xml, MAX_HITS);
    if hits.is_empty() {
        // ★ 失败原因要能自查： atom 条数 / 被黑名单丢几条 / 响应多大，一眼看出是反爬页还是改版
        return Err(if blocked > 0 {
            format!("结果里 {} 条命中的域名都在黑名单上，一条都没采", blocked)
        } else if item_count == 0 {
            format!(
                "搜索引擎返回 {} 字节但里面没有 <item>（多半是反爬页或改版，原文前 120 字：{}）",
                xml.chars().take(3).count() * 0 + xml.len(),
                xml.chars().take(120).collect::<String>().replace("
", " ")
            )
        } else {
            format!("返回 {} 条 <item>，但没有一条通过校验（必须是 http(s) 链接且不在黑名单）", item_count)
        });
    }
    Ok(SearchResult {
        query: query.into(),
        hits: hits.clone(),
        sources: vec![SearchSource { engine: ENGINE.into(), ok: true, error: String::new(), count: hits.len() }],
        ok: true,
        error: String::new(),
        blocked,
        as_of_ms: chrono::Utc::now().timestamp_millis(),
    })
}

fn http_err_msg(e: &reqwest::Error) -> String {
    if e.is_timeout() {
        format!("请求超时（{} 秒）", TIMEOUT_SECS)
    } else if e.is_connect() {
        "连不上搜索引擎（域名解析不了或对方拒绝连接）".into()
    } else if e.is_status() {
        "搜索引擎返回了错误状态码".into()
    } else {
        format!("请求失败：{}", e)
    }
}

// ── 对外入口 ──────────────────────────────────────────────────────────────────

/// 关键词检索（只读 GET，返回真实结果；失败如实带原因）。
pub fn search(query: &str) -> SearchResult {
    let q = query.trim();
    let now = chrono::Utc::now().timestamp_millis();
    if q.is_empty() {
        return SearchResult {
            query: String::new(),
            hits: Vec::new(),
            sources: vec![SearchSource { engine: ENGINE.into(), ok: false, error: "搜索词为空".into(), count: 0 }],
            ok: false,
            error: "搜索词为空，先输入要核实的内容".into(),
            blocked: 0,
            as_of_ms: now,
        };
    }
    if q.chars().count() > 200 {
        return SearchResult {
            query: q.into(),
            hits: Vec::new(),
            sources: vec![
                SearchSource { engine: ENGINE.into(), ok: false, error: "搜索词超过 200 字".into(), count: 0 },
            ],
            ok: false,
            error: "搜索词太长（最多 200 字），请换个短一点的说法".into(),
            blocked: 0,
            as_of_ms: now,
        };
    }

    let url = format!(
        "https://www.bing.com/search?q={}&format=rss&count={}",
        url_encode(q),
        MAX_HITS
    );
    let res = run_bing_rss(q, &url);

    match res {
        Ok(r) => r,
        Err(e) => SearchResult {
            query: q.into(),
            hits: Vec::new(),
            sources: vec![SearchSource { engine: ENGINE.into(), ok: false, error: e.clone(), count: 0 }],
            ok: false,
            error: e,
            blocked: 0,
            as_of_ms: now,
        },
    }
}

/// 核实：先检索，再把前 `page_limit` 条命中的正文抓回来（复用 core::web::fetch，SSRF 守卫一致）。
pub fn verify(query: &str, page_limit: usize) -> VerifyResult {
    let sr = search(query);
    let limit = page_limit.clamp(1, crate::core::web::MAX_PAGES);
    let pages = sr
        .hits
        .iter()
        .take(limit)
        .map(|h| crate::core::web::fetch(&h.url))
        .collect::<Vec<_>>();
    let ok_pages = pages.iter().filter(|p| p.ok).count();
    let error = if sr.ok {
        if ok_pages == 0 {
            "搜索拿到了结果，但正文全部抓失败（逐条原因见下方）".into()
        } else {
            String::new()
        }
    } else {
        sr.error.clone()
    };
    VerifyResult {
        query: sr.query.clone(),
        hits: sr.hits.clone(),
        pages,
        sources: sr.sources.clone(),
        ok: sr.ok && ok_pages > 0,
        error,
        blocked: sr.blocked,
        as_of_ms: chrono::Utc::now().timestamp_millis(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 2026-10-02 本机 curl 抓回来的真实 Bing RSS 片段（脱敏掉一部分），用于离线测解析。
    const REAL_RSS: &str = r#"<?xml version="1.0" encoding="utf-8" ?><rss version="2.0"><channel>
    <title>必应：魔兽世界金价</title>
    <item><title>魔兽世界时光服 金价（&amp; 金币比例）</title>
    <link>https://www.dd373.com/s-aj0khw.html</link>
    <description>魔兽世界时光服 1元=97.3033金，今日金价 ￥71.94 &lt;br&gt; 来源：嘟嘟网</description>
    <pubDate>周日, 27 9月 2026 22:24:00 GMT</pubDate></item>
    <item><title>魔兽世界 怀旧服金币价格查询_某某网</title>
    <link>https://guhive.com/news/123</link>
    <description>每日 5 点刷新，全网最低价</description>
    <pubDate>周一, 28 9月 2026 23:42:00 GMT</pubDate></item>
    <item><title><![CDATA[暗黑4 国服 上线时间]]></title>
    <link>https://news.qq.com/a/2026/10/01/x.htm</link>
    <description>官方公告：暗黑破坏神4国服定档</description>
    <pubDate>周三, 30 9月 2026 08:00:00 GMT</pubDate></item>
    <item><title>非法协议链接</title><link>javascript:alert(1)</link><description>x</description></item>
    </channel></rss>"#;

    #[test]
    fn 解析真实Bing片段拿到标题链接摘要与日期() {
        let (hits, blocked) = parse_bing_rss(REAL_RSS, MAX_HITS);
        assert_eq!(blocked, 1, "黑名单域名 guhive.com 应被丢掉并记数");
        // javascript: 链接不是 http(s)，直接丢（不计黑名单）
        assert_eq!(hits.len(), 2, "只剩 dd373 与 qq 两条：{}", hits.len());
        assert_eq!(hits[0].title, "魔兽世界时光服 金价（& 金币比例）", "RSS 实体 &amp; 未解码");
        assert_eq!(hits[0].url, "https://www.dd373.com/s-aj0khw.html");
        assert!(hits[0].snippet.contains("97.3033金"), "摘要被截断或丢了内容：{}", hits[0].snippet);
        assert!(hits[0].snippet.contains("<br>"), "实体 &lt;br&gt; 未解码");
        assert_eq!(hits[0].published, "周日, 27 9月 2026 22:24:00 GMT");
        assert_eq!(hits[0].engine, "bing_rss");
        assert_eq!(hits[1].title, "暗黑4 国服 上线时间", "CDATA 包裹没剥掉");
    }

    #[test]
    fn 命中条数受上限约束() {
        let (hits, _) = parse_bing_rss(REAL_RSS, 1);
        assert_eq!(hits.len(), 1, "limit=1 应该只给 1 条");
        let (hits2, _) = parse_bing_rss(REAL_RSS, 2);
        assert_eq!(hits2.len(), 2, "limit=2 给 2 条");
    }

    #[test]
    fn 百分号编码只认ASCII字母数字与下划线波浪线() {
        // ★ 只断言"哪些字符被原样保留"，不手抄中文十六进制结果：
        //   手抄容易抄错码位（同一个字形可能有多个候选码点），断言要写成能自己验算的形式。
        assert_eq!(url_encode("aZ09-_.~"), "aZ09-_.~", "保留字符不该被编码");
        for c in url_encode("a/b?c=&d#e f").chars() {
            assert!(c == '%' || c == '+' || c.is_ascii_alphanumeric(), "非法字符：{}", c);
        }
        assert_eq!(url_encode("a/b?c=&d"), "a%2Fb%3Fc%3D%26d", "保留外的 ASCII 打成两位十六进制");
        assert_eq!(url_encode("a b"), "a+b", "空格转加号（查询串语义）");
        // 中文：4 个汉字（12 字节）= 12 组 %XX
        let z = url_encode("魔兽世界");
        assert_eq!(z.chars().filter(|c| *c == '%').count(), 12, "4 个汉字应编码出 12 组：{}", z);
        assert!(z.starts_with("%E9") && z.ends_with("%E7%95%8C"), "首尾字节应被转义：{}", z);
    }
    #[test]
    #[test]
    fn 空搜索词立刻失败且不发请求() {
        let r = search("   ");
        assert!(!r.ok);
        assert!(!r.error.is_empty(), "空词必须给出原因");
        assert_eq!(r.hits.len(), 0);
        assert_eq!(r.sources[0].count, 0);
    }

    #[test]
    fn 超长搜索词立刻失败() {
        let long = "金".repeat(201);
        let r = search(&long);
        assert!(!r.ok);
        assert!(r.error.contains("200"), "超长要提示上限：{}", r.error);
    }

    #[test]
    fn 黑名单主机判定() {
        for h in ["guhive.com", "guhive.com", "www.guhive.com", "tsight.io", "a.tsight.io"] {
            let _ = h;
        }
        assert!(BLOCKED_HOSTS.contains(&"guhive.com"));
        assert!(host_matches("www.guhive.com"));
    }

    fn host_matches(host: &str) -> bool {
        BLOCKED_HOSTS.iter().any(|b| host == *b || host.ends_with(&format!(".{}", b)))
    }

    #[test]
    fn 完全不是RSS的响应会解析出零条而不是假结果() {
        let (hits, blocked) = parse_bing_rss("<html><body>搜索 - Microsoft 必应</body></html>", MAX_HITS);
        assert_eq!(hits.len(), 0);
        assert_eq!(blocked, 0);
    }

    /// 线上真实搜索（会联网）。跑法：`cargo test --lib -- --ignored web_search`
    #[test]
    #[ignore]
    fn 线上真实搜索魔兽世界金价() {
        let r = search("魔兽世界 时光服 金价");
        println!("[search] ok={} blocked={} err={}", r.ok, r.blocked, r.error);
        for h in &r.hits {
            println!("[hit] {} | {} | {}", h.title, h.url, h.published);
        }
        assert!(r.ok, "线上搜索不该失败：{}", r.error);
        assert!(!r.hits.is_empty());
        // ★ 查询词码点自检：2026-10-02 踩过 —— 把「兽(U+517D)」误写成「献(U+732E)」时，
        //   请求照样 200、照样有结果，但必应只按残留的单字检索，返回的全是百科词条。
        //   所以必须断言结果里真能出现 U+517D，否则就是查询词被写坏了还浑然不觉。
        let beast = char::from_u32(0x517D).unwrap();
        assert!(
            r.hits.iter().any(|h| h.title.contains(beast)),
            "结果里没出现「兽」字（U+517D），查询词码点多半被写坏了：{}",
            r.query
        );
        for h in &r.hits {
            assert!(h.url.starts_with("https://") || h.url.starts_with("http://"));
        }
    }

    /// 线上核实链路（搜索 + 抓正文）。跑法：`cargo test --lib -- --ignored web_search verify`
    #[test]
    #[ignore]
    fn 线上核实链路抓回正文() {
        let v = verify("暗黑破坏神4 国服 上线时间", 2);
        println!("[verify] ok={} err={} pages={}", v.ok, v.error, v.pages.len());
        for p in &v.pages {
            println!("[page] {} | ok={} | {} | {}", p.url, p.ok, p.error, p.text.chars().take(80).collect::<String>());
        }
        assert!(v.ok, "核实链路应至少抓回一条正文：{}", v.error);
        assert!(v.pages.iter().any(|p| p.ok && !p.text.is_empty()));
    }
}
