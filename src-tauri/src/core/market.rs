// T-MARKET-20 行情采集引擎（核心逻辑 + 数据库 + HTTP 抓取）
//
// ⚠️ 产品铁律（违反即废）：
//   1. 只读：本模块只发 GET 请求，绝不产生游戏输入、绝不读游戏内存/进程。
//   2. 无数据必须留空（NULL），绝不填 0；解析不到的值写 None，不伪装成空成功。
//   3. 每个数值带 confidence / as_of / source_type，界面可溯源；抓来的数据 confidence 一律 unconfirmed。
//   4. 时间戳两个都要写：as_of 与 as_of_ms。
//   5. 无数据/失败不得伪装成空成功——必须有独立的错误态（status=empty/error）。
//   6. 默认关闭：所有源 enabled=0，不做后台自动轮询。只有用户显式开启 + 点「立即抓取」才发请求。
//   7. 只预置官方源，不预置任何第三方交易平台域名（预置=产品背书）。

// ★ `with_ymd_and_hms` 是 `TimeZone` trait 的方法，必须把 trait 引进作用域，
//   否则报 E0599「no method named `with_ymd_and_hms` found for struct FixedOffset」。
use chrono::{TimeZone, Utc};
use regex::Regex;
use rusqlite::Connection;
use rusqlite::types::Value as RValue;
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use uuid::Uuid;

use reqwest::header::{HeaderValue, USER_AGENT};

use crate::core::version::CURRENT_VERSION;

// ── 限频 / 网络常量 ──
const TIMEOUT_SECS: u64 = 20;
/// 响应体超过此大小则截断（512 KB），截断会在抓取流水里记 error
const MAX_BODY_BYTES: usize = 512 * 1024;
/// 同一进程内任意两次抓取之间至少间隔 3 秒
const MIN_GAP_SECS: u64 = 3;
/// 5xx 退避
const RETRY_BACKOFF_SECS: u64 = 2;

/// ★ 进程内抓取间隔门控：任意两次真实 GET 之间至少 MIN_GAP_SECS 秒。
///   用 static Mutex<Option<Instant>> 实现，不引入新依赖。
static LAST_FETCH_AT: Mutex<Option<Instant>> = Mutex::new(None);

fn user_agent() -> String {
    format!("BrickDeck/{} (read-only local price collector)", CURRENT_VERSION)
}

fn now_ms() -> i64 {
    Utc::now().timestamp_millis()
}

/// 强制两次抓取之间的间隔（同一进程内）
///
/// ★ 全应用**共用同一个节流闸**：本函数与 `do_fetch` 是 `pub(crate)` 的，
/// 公告源抓取（`core::announcement`）也走这里 —— 否则两条链路各自限速，
/// 合起来就能在 3 秒内打出两次请求，等于这个闸门不存在。
pub(crate) fn enforce_gap() {
    // ★ 锁中毒不该让整条抓取链路崩掉：中毒只说明"曾有线程持锁时 panic"，
    //   闸门里的时刻数据本身仍然有效，取回内层继续用即可（与 ipc 侧 Db 锁同一套写法）。
    let mut guard = LAST_FETCH_AT.lock().unwrap_or_else(|e| e.into_inner());
    let min_gap = Duration::from_secs(MIN_GAP_SECS);
    if let Some(last) = *guard {
        let elapsed = last.elapsed();
        if elapsed < min_gap {
            std::thread::sleep(min_gap - elapsed);
        }
    }
    *guard = Some(Instant::now());
}

// ══════════════════════════════════════════════════════════════
// 公开数据结构
// ══════════════════════════════════════════════════════════════

/// 一次抓取的产出（前端按这个展示结果）
#[derive(Debug, Clone, serde::Serialize)]
pub struct FetchOutcome {
    pub source_id: i64,
    pub status: String, // ok|empty|skipped|error
    pub http_status: Option<i64>,
    pub bytes: Option<i64>,
    pub parsed: i64,
    pub accepted: i64,
    pub error: Option<String>,
    pub message: String,
}

/// 添加行情源请求
#[derive(Debug, Clone, Deserialize)]
pub struct AddSourceReq {
    pub game_id: i64,
    pub name: String,
    pub url: String,
    pub kind: Option<String>, // official_web|official_api|official_rss|user_defined
    pub fetch_mode: Option<String>, // json_api|html_list|rss
    pub list_selector: Option<String>,
    pub item_selector: Option<String>,
    pub title_selector: Option<String>,
    pub value_selector: Option<String>,
    pub field_map_json: Option<String>,
    pub interval_min: Option<i64>, // 下限 30，上限 1440
    pub note: Option<String>,
    /// 仅当 kind='user_defined' 时必须为 true
    pub consent_ack: Option<bool>,
}

const KIND_WHITELIST: &[&str] = &[
    "official_web",
    "official_api",
    "official_rss",
    "user_defined",
];

// ══════════════════════════════════════════════════════════════
// 解析阶段的中间结果
// ══════════════════════════════════════════════════════════════

/// 解析器产出的「一条行情」（尚未落库）
struct ParsedQuote {
    currency_code: String,
    /// buy|sell|mid|unknown
    quote_kind: String,
    /// 价值二选一，另一个保持 None（绝不写 0）
    units_per_yuan: Option<f64>,
    cents_per_unit: Option<f64>,
    volume: Option<i64>,
    raw_text: Option<String>,
    /// 源侧提供的发布时间（秒）；没有则用抓取时刻
    as_of_sec: Option<i64>,
}

/// 源配置（从 DB 读出，供抓取逻辑使用）
struct SourceRow {
    #[allow(dead_code)]
    id: i64,
    game_id: i64,
    url: String,
    kind: String,
    fetch_mode: String,
    #[allow(dead_code)]
    list_selector: Option<String>,
    item_selector: Option<String>,
    title_selector: Option<String>,
    value_selector: Option<String>,
    field_map_json: Option<String>,
    #[allow(dead_code)]
    enabled: bool,
    #[allow(dead_code)]
    requires_consent: bool,
    #[allow(dead_code)]
    consent_ack: bool,
    interval_min: i64,
    last_fetched_at: Option<i64>,
}

// ══════════════════════════════════════════════════════════════
// JSON Path 风格取值（极简：支持点号路径与 [n] 数组下标；根可用 "*"）
// ══════════════════════════════════════════════════════════════

/// 把 "list[0]" 拆成 ("list", Some(0))
fn seg_name_idx(seg: &str) -> (&str, Option<usize>) {
    if let Some(open) = seg.find('[') {
        let name = &seg[..open];
        let close = seg.find(']').unwrap_or(seg.len());
        let idx: usize = seg[open + 1..close].parse().unwrap_or(0);
        (name, Some(idx))
    } else {
        (seg, None)
    }
}

/// 沿 JSON Path 取值（data.list / data.list[0].price / 根 "*"）
fn json_get<'a>(val: &'a Value, path: &str) -> Option<&'a Value> {
    let path = path.trim();
    if path.is_empty() || path == "*" {
        return Some(val);
    }
    let mut cur = val;
    for seg in path.split('.') {
        let seg = seg.trim();
        if seg.is_empty() {
            continue;
        }
        let (name, idx) = seg_name_idx(seg);
        if !name.is_empty() {
            cur = cur.get(name)?;
        }
        if let Some(i) = idx {
            cur = cur.get(i)?;
        }
    }
    Some(cur)
}

// ══════════════════════════════════════════════════════════════
// 三个解析器（纯函数，均有单元测试）
// ══════════════════════════════════════════════════════════════

/// JSON API 解析
///
/// field_map 形如：
/// ```json
/// {
///   "items": "data.list",        // 记录集合路径；
///                                //   "*" = 按根的形状自判：根是数组→逐项，
///                                //         根是对象→整个根算一条记录（绝对路径取值）
///   "currency": "currency",      // 每项内币种字段路径
///   "price": "price",            // 每项内价格字段路径
///   "price_is": "cents_per_unit",// 价格含义：cents_per_unit | units_per_yuan
///   "kind": "buy",               // 可选：整批强制报价方向
///   "as_of": "ts",               // 可选：每项内发布时间（秒）路径
///   "volume": "vol"              // 可选：每项内成交量路径
/// }
/// ```
/// 解析不出数字的字段一律 None（绝不写 0）。
fn parse_json_api(body: &str, field_map: &str) -> Vec<ParsedQuote> {
    let v: Value = match serde_json::from_str(body) {
        Ok(v) => v,
        Err(_) => return vec![],
    };
    let map: Value = serde_json::from_str(field_map).unwrap_or(Value::Null);

    let items_path = map
        .get("items")
        .and_then(|x| x.as_str())
        .unwrap_or("*");
    let currency_path = map
        .get("currency")
        .and_then(|x| x.as_str())
        .unwrap_or("currency");
    let price_path = map.get("price").and_then(|x| x.as_str()).unwrap_or("price");
    let price_is = map
        .get("price_is")
        .and_then(|x| x.as_str())
        .unwrap_or("cents_per_unit");
    let kind_hint = map.get("kind").and_then(|x| x.as_str());
    let as_of_path = map.get("as_of").and_then(|x| x.as_str());
    let volume_path = map.get("volume").and_then(|x| x.as_str());

    // 解析出「记录集合」。
    // ★ items 为 "*"（或未配置）时按**根的形状**决定，两种都必须支持：
    //   - 根是数组 → 每一项一条记录（最常见：接口直接返回列表）
    //   - 根是对象 → **整个根对象当作一条记录**（常见：接口返回单个报价，
    //     此时 currency/price 等路径就是绝对路径，在原根上取值）
    //   ⚠️ 上一版只处理了「根是数组」，根是对象时直接返回空 —— 于是
    //     「单条报价 + 绝对路径」这种最常见的配置会静默解析出 0 条，
    //     界面显示「未解析出行情」，用户完全不知道是自己配错了还是实现不支持。
    //   根是标量 → 没有记录可解，返回空（status=empty），绝不硬猜。
    let arr: Vec<&Value> = if items_path.trim().is_empty() || items_path.trim() == "*" {
        match &v {
            Value::Array(a) => a.iter().collect(),
            Value::Object(_) => vec![&v],
            _ => return vec![],
        }
    } else {
        match json_get(&v, items_path) {
            Some(Value::Array(a)) => a.iter().collect(),
            // 路径没命中但根本身就是数组 → 仍按根数组处理（保留原兜底行为）
            None => match &v {
                Value::Array(a) => a.iter().collect(),
                _ => return vec![],
            },
            Some(_) => return vec![],
        }
    };

    let mut out = Vec::with_capacity(arr.len());
    for item in arr {
        let currency = json_get(item, currency_path)
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_string();
        if currency.is_empty() {
            continue;
        }
        let price = json_get(item, price_path).and_then(|x| x.as_f64());
        // ★ 价值二选一：只存解析出的那个，另一个留 NULL，绝不写 0
        let (units, cents) = match (price, price_is) {
            (Some(p), "units_per_yuan") => (Some(p), None),
            (Some(p), _) => (None, Some(p)),
            _ => (None, None),
        };
        let volume = volume_path
            .and_then(|p| json_get(item, p))
            .and_then(|x| x.as_i64());
        let as_of = as_of_path
            .and_then(|p| json_get(item, p))
            .and_then(|x| x.as_i64());
        out.push(ParsedQuote {
            currency_code: currency,
            quote_kind: kind_hint.unwrap_or("unknown").to_string(),
            units_per_yuan: units,
            cents_per_unit: cents,
            volume,
            raw_text: Some(serde_json::to_string(item).unwrap_or_default()),
            as_of_sec: as_of,
        });
    }
    out
}

/// HTML 列表解析
///
/// ★ 重要限制（保守提取，宁缺毋滥）：
///   本项目不引 HTML 解析器，这里用 regex 做最保守的提取——只支持
///   「每条记录一个块，块内有前后两个可识别标记」的源（item_selector 圈出块，
///   value_selector 抽数值、title_selector 抽币种标签）。
///   任何解析不出数值的块直接跳过；整页一个块都匹配不到 → 返回空（status=empty），
///   绝不硬猜。这符合铁律 2：无数据留空，不伪装成功。
fn parse_html_list(
    body: &str,
    item_selector: &Option<String>,
    title_selector: &Option<String>,
    value_selector: &Option<String>,
) -> Vec<ParsedQuote> {
    let item_re = match item_selector {
        Some(s) => match Regex::new(s) {
            Ok(r) => r,
            Err(_) => return vec![],
        },
        None => return vec![],
    };
    let val_re = match value_selector {
        Some(s) => match Regex::new(s) {
            Ok(r) => Some(r),
            Err(_) => None,
        },
        None => None,
    };
    let title_re = match title_selector {
        Some(s) => match Regex::new(s) {
            Ok(r) => Some(r),
            Err(_) => None,
        },
        None => None,
    };

    let mut out = Vec::new();
    for cap in item_re.captures_iter(body) {
        let block = cap
            .get(1)
            .or_else(|| cap.get(0))
            .map(|m| m.as_str())
            .unwrap_or("");
        let currency = title_re
            .as_ref()
            .and_then(|re| re.captures(block))
            .and_then(|c| c.get(1).or_else(|| c.get(0)))
            .map(|m| m.as_str().trim().to_string())
            .unwrap_or_default();
        if currency.is_empty() {
            continue;
        }
        // 数值可能带千分位逗号，先去掉
        let value = val_re
            .as_ref()
            .and_then(|re| re.captures(block))
            .and_then(|c| {
                c.get(1)
                    .or_else(|| c.get(0))
                    .map(|m| m.as_str().replace(',', ""))
            })
            .and_then(|s| s.trim().parse::<f64>().ok());
        // ★ 只存解析出的价格（假设为「每单位多少分」），另一个留 NULL
        let (units, cents) = match value {
            Some(v) => (None, Some(v)),
            None => (None, None),
        };
        // ★ v4.80.0：`&block[..500]` 按字节偏移切中文会 panic（panic=abort → 进程死），
        //   与金价页同一次事故的同款隐患；改走字符边界安全截断。
        let snippet = crate::core::web::head_bytes(block, 500);
        out.push(ParsedQuote {
            currency_code: currency,
            quote_kind: "unknown".to_string(),
            units_per_yuan: units,
            cents_per_unit: cents,
            volume: None,
            raw_text: Some(snippet.to_string()),
            as_of_sec: None,
        });
    }
    out
}

/// RSS 解析：<item> → <title> / <link> / <pubDate>
///
/// 注：RSS 本是公告流，这里仅做最小提取（title 作为可溯源标识），
/// 不臆造价格；抓到的行情方向一律 unknown，价格留空。
fn parse_rss(body: &str) -> Vec<ParsedQuote> {
    let item_re = match Regex::new(r"(?is)<item\b[^>]*>(.*?)</item>") {
        Ok(r) => r,
        Err(_) => return vec![],
    };
    let title_re = match Regex::new(r"(?is)<title\b[^>]*>(.*?)</title>") {
        Ok(r) => r,
        Err(_) => return vec![],
    };
    let link_re = match Regex::new(r"(?is)<link\b[^>]*>(.*?)</link>") {
        Ok(r) => r,
        Err(_) => return vec![],
    };
    let date_re = match Regex::new(r"(?is)<pubDate\b[^>]*>(.*?)</pubDate>") {
        Ok(r) => r,
        Err(_) => return vec![],
    };

    let mut out = Vec::new();
    for cap in item_re.captures_iter(body) {
        let block = cap
            .get(1)
            .map(|m| m.as_str())
            .unwrap_or("");
        let title = title_re
            .captures(block)
            .and_then(|c| c.get(1))
            .map(|m| m.as_str().trim().to_string())
            .unwrap_or_default();
        if title.is_empty() {
            continue;
        }
        let link = link_re
            .captures(block)
            .and_then(|c| c.get(1))
            .map(|m| m.as_str().trim().to_string())
            .unwrap_or_default();
        // pubDate 解析较易出错，解析不出就留 None（绝不硬猜）
        let as_of = date_re
            .captures(block)
            .and_then(|c| c.get(1))
            .and_then(|m| parse_rfc822(m.as_str()));
        out.push(ParsedQuote {
            currency_code: title.clone(),
            quote_kind: "unknown".to_string(),
            units_per_yuan: None,
            cents_per_unit: None,
            volume: None,
            raw_text: Some(format!("{} | {}", title, link)),
            as_of_sec: as_of,
        });
    }
    out
}

/// 极简 RFC822 时间解析（如 `Mon, 10 Sep 2026 07:00:00 +0800`）
/// 解析不出返回 None，绝不硬猜。
fn parse_rfc822(s: &str) -> Option<i64> {
    let s = s.trim();
    // 月份名映射
    let months = [
        "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec",
    ];
    // 形如：10 Sep 2026 07:00:00 +0800  （去掉开头的星期与逗号）
    let cleaned: String = s
        .chars()
        .filter(|c| *c != ',')
        .collect::<String>()
        .split_whitespace()
        .skip_while(|w| w.len() <= 3 && !w.chars().all(|c| c.is_ascii_digit()))
        .collect::<Vec<_>>()
        .join(" ");
    // 重新按空格切：期望 `10 Sep 2026 07:00:00 +0800`
    let parts: Vec<&str> = cleaned.split_whitespace().collect();
    if parts.len() < 4 {
        return None;
    }
    let day: i64 = parts[0].parse().ok()?;
    let mon_idx = months.iter().position(|m| m.eq_ignore_ascii_case(parts[1]))? as u32 + 1;
    let year: i64 = parts[2].parse().ok()?;
    // 时间 HH:MM(:SS)
    let (hh, mm) = {
        let t: Vec<&str> = parts[3].split(':').collect();
        (t.get(0)?.parse().ok()?, t.get(1)?.parse().ok()?)
    };
    // 时区偏移 +HHMM
    let tz_secs = if let Some(tz) = parts.get(4) {
        let sign = if tz.starts_with('+') { 1 } else { -1 };
        let digits = tz.trim_start_matches(['+', '-']);
        let h: i64 = digits.get(0..2).and_then(|x| x.parse().ok())?;
        let m: i64 = digits.get(2..4).and_then(|x| x.parse().ok()).unwrap_or(0);
        sign * (h * 3600 + m * 60)
    } else {
        0
    };
    let dt = chrono::FixedOffset::east_opt(tz_secs as i32)?
        .with_ymd_and_hms(year as i32, mon_idx, day as u32, hh, mm, 0)
        .single()?;
    Some(dt.timestamp())
}

/// 按源的 fetch_mode 分发到对应解析器
fn parse_by_mode(src: &SourceRow, body: &str) -> Vec<ParsedQuote> {
    match src.fetch_mode.as_str() {
        "json_api" => parse_json_api(body, src.field_map_json.as_deref().unwrap_or("")),
        "html_list" => {
            parse_html_list(body, &src.item_selector, &src.title_selector, &src.value_selector)
        }
        "rss" => parse_rss(body),
        _ => vec![],
    }
}

// ══════════════════════════════════════════════════════════════
// HTTP 抓取（只 GET；无 Cookie/Authorization；不跟随到非 http(s)）
// ══════════════════════════════════════════════════════════════

/// 单次 GET。返回 (状态码, 响应体(可能已截断), 原始字节数, 是否截断)
///
/// ★ 红线：
///   - 只发 GET，绝不 POST。
///   - 不携带 Cookie / Authorization（只读本地采集器，无需鉴权）。
///   - 不手动跟随重定向；reqwest 默认只跟随 http/https，不会跳到非 http(s) 协议。
///   - 响应体超过 MAX_BODY_BYTES 时截断，并在调用方记 error。
///
/// ★ v4.82.0：字符集三级回退解码（HTTP 头 → <meta> 嗅探 → 默认 UTF-8），见 `decode_body`。
///
/// `pub(crate)`：公告源抓取复用同一实现（同一套超时 / 截断 / UA / 节流闸），
/// 不要在别的模块里另起一个 HTTP 客户端 —— 那会绕开上面的红线与节流。
pub(crate) fn do_fetch(url: &str) -> Result<(u16, String, usize, bool), String> {
    // ★ SSRF 守卫（v4.89.4）：与 core::web::fetch 同一道闸。
    //   行情源 / 公告源都允许用户自定义 URL，若这里不过闸，
    //   一条 http://127.0.0.1:8080/... 就能把本程序变成探测内网的跳板。
    //   放在咽喉处兜底，任何调用方都绕不过去。
    crate::core::web::is_public_http(url)
        .map_err(|e| format!("拒绝抓取该网址：{}", e))?;

    enforce_gap();
    let client = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(TIMEOUT_SECS))
        .build()
        .map_err(|e| format!("初始化网络客户端失败: {}", e))?;

    let ua = user_agent();
    let resp = client
        .get(url)
        .header(
            USER_AGENT,
            HeaderValue::from_str(&ua)
                .unwrap_or_else(|_| HeaderValue::from_static("BrickDeck")),
        )
        .send()
        .map_err(|e| {
            if e.is_timeout() {
                format!("请求超时（{}秒）", TIMEOUT_SECS)
            } else if e.is_connect() {
                format!("连不上 {}", url)
            } else {
                format!("网络请求失败: {}", e)
            }
        })?;

    let status = resp.status().as_u16();
    let ct_charset = resp
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .and_then(charset_from_content_type);
    let raw = resp
        .bytes()
        .map_err(|e| format!("读取响应失败: {}", e))?;
    let text = decode_body(&raw, ct_charset.as_deref());
    let bytes = text.len();
    let truncated = bytes > MAX_BODY_BYTES;
    // 截断只按字符数近似，避免把 UTF-8 多字节切坏（解析更稳定）
    let body = if truncated {
        text.chars().take(MAX_BODY_BYTES).collect::<String>()
    } else {
        text
    };
    Ok((status, body, bytes, truncated))
}

/// 从 `Content-Type: text/html; charset=gbk` 里取 charset 标签（取不到返回 None）
fn charset_from_content_type(ct: &str) -> Option<String> {
    let lower = ct.to_ascii_lowercase();
    let idx = lower.find("charset=")?;
    let rest = ct[idx + "charset=".len()..].trim();
    let label: String = rest
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
        .collect();
    if label.is_empty() {
        None
    } else {
        Some(label)
    }
}

/// ★ v4.82.0（P1-1）：把响应体字节按正确字符集解码成 String。
///
/// 为什么不能直接用 `resp.text()`：reqwest 只认 **HTTP 响应头**里的 charset，
/// 而 dnf.qq.com / poe2.qq.com / xyq.163.com / xy2.163.com / tx3.163.com 等官网
/// 的响应头一律只有 `text/html`（不带 charset），页面内才有 `<meta charset="gbk">`。
/// 一律按默认 UTF-8 有损解码 → 中文标题变成 U+FFFD 乱码 ——
/// **乱码公告比抓不到更糟**：用户看到一堆"����"还以为官方公告就长这样，
/// 这是变相假数据，直接踩项目红线（缺数据留白不编）。
///
/// 三级回退（优先级从高到低）：
///   ① HTTP 响应头的 charset（网站自己声明过的，最权威）
///   ② 页面头部 4KB 内 `<meta ... charset=...>` 嗅探（中文站的实际声明位置）
///   ③ 默认 UTF-8（现代站的默认，BOM 由 encoding_rs 自动识别并剥除）
///
/// 兜底纪律：标签解析不出合法编码时退回 UTF-8 有损解码 —— 与旧行为一致，
/// 不会把"能显示部分内容"变成"完全空白"。
fn decode_body(raw: &[u8], ct_charset: Option<&str>) -> String {
    let label = ct_charset
        .map(|s| s.to_string())
        .or_else(|| sniff_meta_charset(raw))
        .unwrap_or_else(|| "utf-8".to_string());
    let enc = encoding_rs::Encoding::for_label(label.as_bytes()).unwrap_or(encoding_rs::UTF_8);
    // decode_with_bom_removal：有 BOM 时 BOM 优先定编码并剥除；无 BOM 用上面选定的编码。
    // 两种情况下非法字节序列都替换成 U+FFFD（与旧行为一致，不静默丢内容）。
    // 返回值第二个 bool 是「是否剥掉了 BOM」，这里不需要。
    let (text, _had_bom) = enc.decode_with_bom_removal(raw);
    text.into_owned()
}

/// 在页面头部嗅探 `<meta charset="...">` / `<meta http-equiv="Content-Type"
/// content="text/html; charset=...">`。只扫前 4KB（meta 声明按 HTML 规范必须在前 1024
/// 字节内，4KB 是留了余量；再往后扫只会把正文里偶然出现的字样误当成编码声明）。
fn sniff_meta_charset(raw: &[u8]) -> Option<String> {
    let head = &raw[..raw.len().min(4096)];
    // 先按 UTF-8 宽松解出头段（meta 标签本身全是 ASCII，GBK 正文字节无所谓）
    let head_str = String::from_utf8_lossy(head);
    let re = Regex::new(r#"(?i)<meta[^>]*?\bcharset\s*=\s*["']?([a-z0-9_\-:.]+)"#).ok()?;
    let label = re.captures(&head_str)?.get(1)?.as_str().to_string();
    if label.is_empty() {
        None
    } else {
        Some(label)
    }
}

// ══════════════════════════════════════════════════════════════
// DB 辅助
// ══════════════════════════════════════════════════════════════

fn load_source(conn: &Connection, source_id: i64) -> Result<SourceRow, String> {
    conn.query_row(
        "SELECT id, game_id, url, kind, fetch_mode, list_selector, item_selector,
                title_selector, value_selector, field_map_json, enabled, requires_consent,
                consent_ack, interval_min, last_fetched_at
         FROM market_sources WHERE id=?1",
        [source_id],
        |r| {
            Ok(SourceRow {
                id: r.get(0)?,
                game_id: r.get(1)?,
                url: r.get(2)?,
                kind: r.get(3)?,
                fetch_mode: r.get(4)?,
                list_selector: r.get(5)?,
                item_selector: r.get(6)?,
                title_selector: r.get(7)?,
                value_selector: r.get(8)?,
                field_map_json: r.get(9)?,
                enabled: r.get::<_, i64>(10)? != 0,
                requires_consent: r.get::<_, i64>(11)? != 0,
                consent_ack: r.get::<_, i64>(12)? != 0,
                interval_min: r.get(13)?,
                last_fetched_at: r.get(14)?,
            })
        },
    )
    .map_err(|e| format!("读取行情源 {} 失败: {}", source_id, e))
}

fn update_source_status(
    conn: &Connection,
    source_id: i64,
    status: &str,
    err: Option<&str>,
    now: i64,
) -> Result<(), String> {
    conn.execute(
        "UPDATE market_sources SET last_fetched_at=?1, last_status=?2, last_error=?3, updated_at=?1 WHERE id=?4",
        rusqlite::params![now, status, err, source_id],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

fn log_fetch(
    conn: &Connection,
    source_id: i64,
    fetched_at: i64,
    status: &str,
    http_status: Option<i64>,
    bytes: Option<i64>,
    parsed: i64,
    accepted: i64,
    error: Option<&str>,
) -> Result<(), String> {
    conn.execute(
        "INSERT INTO market_fetch_log
         (uuid, source_id, fetched_at, status, http_status, bytes, parsed_count, accepted_count, error, created_at)
         VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?3)",
        rusqlite::params![
            Uuid::new_v4().to_string(),
            source_id,
            fetched_at,
            status,
            http_status,
            bytes,
            parsed,
            accepted,
            error
        ],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

/// 归一化并落库一条 ParsedQuote（★ 严格遵守铁律 2/3/4）
fn insert_quote(
    conn: &Connection,
    source_id: i64,
    game_id: i64,
    source_type: &str,
    pq: &ParsedQuote,
    fetched_at_ms: i64,
) -> Result<(), String> {
    // as_of：源给了发布时间就用源的，否则用抓取时刻（秒）
    let as_of_sec = pq.as_of_sec.unwrap_or(fetched_at_ms / 1000);
    let as_of_ms = as_of_sec * 1000;
    conn.execute(
        "INSERT OR IGNORE INTO market_quotes
         (uuid, source_id, game_id, server_id, currency_code, quote_kind,
          units_per_yuan, cents_per_unit, volume, raw_text, source_type,
          confidence, as_of, as_of_ms, created_at)
         VALUES (?1,?2,?3,NULL,?4,?5,?6,?7,?8,?9,?10,'unconfirmed',?11,?12,?13)",
        rusqlite::params![
            Uuid::new_v4().to_string(),
            source_id,
            game_id,
            pq.currency_code,
            pq.quote_kind,
            pq.units_per_yuan,
            pq.cents_per_unit,
            pq.volume,
            pq.raw_text,
            source_type,
            as_of_sec,
            as_of_ms,
            fetched_at_ms
        ],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

// ══════════════════════════════════════════════════════════════
// 公开 API
// ══════════════════════════════════════════════════════════════

/// ★ 行情源列表的返回上限（设计常量，不是随手写的数）。
///
/// 为什么是 200：
///   行情源是**人工维护**的官方源清单，现实中是个位数到几十个；
///   200 已经远超真实规模。加这个上限是为了让「只增不减的表 + 全量列表」
///   这条路彻底封死（见下 QUOTE_LIST_LIMIT 的说明）。要调整只改这里。
const SOURCE_LIST_LIMIT: i64 = 200;

/// ★ 行情点列表的兜底上限（设计常量）。
///
/// 为什么是 500：
///   market_quotes 是被抓取/录入持续累积的**时序表**，天生只增不减；
///   这里只做 `默认值` 兜底 —— 上层可以显式传 limit 覆盖它，
///   默认 500 与 list_quotes / list_fetch_log 的既有默认值保持一致，
///   避免同一个页面上两个列表用两套默认口径。
const QUOTE_LIST_LIMIT: i64 = 500;

/// 列出全部行情源（含游戏名、是否官方等渲染字段）
pub fn list_sources(conn: &Connection) -> Result<Vec<Value>, rusqlite::Error> {
    // ★ LIMIT 拼在语句末尾。截断顺序沿用界面展示顺序（游戏 code → 源名），
    //   即「按显示顺序保留前 SOURCE_LIST_LIMIT 条」，是确定的、可解释的，
    //   不会出现「同样数据每次查出来的条数不一样」。
    let sql = format!(
        "SELECT s.id, g.id, g.code, g.name_cn, s.name, s.url, s.kind, s.fetch_mode,
                s.enabled, s.requires_consent, s.consent_ack, s.interval_min,
                s.last_fetched_at, s.last_status, s.last_error, s.note
         FROM market_sources s JOIN games g ON g.id=s.game_id
         ORDER BY g.code, s.name LIMIT {}",
        SOURCE_LIST_LIMIT
    );
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map([], |r| {
        Ok(json!({
            "id": r.get::<_, i64>(0)?,
            "game_id": r.get::<_, i64>(1)?,
            "game_code": r.get::<_, String>(2)?,
            "game_name": r.get::<_, String>(3)?,
            "name": r.get::<_, String>(4)?,
            "url": r.get::<_, String>(5)?,
            "kind": r.get::<_, String>(6)?,
            "fetch_mode": r.get::<_, String>(7)?,
            "enabled": r.get::<_, i64>(8)? != 0,
            "requires_consent": r.get::<_, i64>(9)? != 0,
            "consent_ack": r.get::<_, i64>(10)? != 0,
            "interval_min": r.get::<_, i64>(11)?,
            "last_fetched_at": r.get::<_, Option<i64>>(12)?,
            "last_status": r.get::<_, Option<String>>(13)?,
            "last_error": r.get::<_, Option<String>>(14)?,
            "note": r.get::<_, Option<String>>(15)?,
            // 非 user_defined 即官方
            "is_official": r.get::<_, String>(6)? != "user_defined",
        }))
    })?;
    rows.collect()
}

/// 添加行情源（含完整校验）
pub fn add_source(conn: &Connection, req: AddSourceReq) -> Result<i64, String> {
    // 1) url 必须过 SSRF 闸：http(s) 前缀 + 非本机 / 非内网 / 非保留地址
    //    （v4.89.4 起与 core::web 用同一套判定；此前只查前缀，
    //     漏掉了 127.0.0.1 / 10.x / 169.254 等内网地址）
    if let Err(e) = crate::core::web::is_public_http(&req.url) {
        return Err(format!("url 不合法：{}", e));
    }
    // 2) kind 白名单
    let kind = req.kind.clone().unwrap_or_else(|| "official_web".into());
    if !KIND_WHITELIST.contains(&kind.as_str()) {
        return Err(format!("kind 不在白名单: {}", kind));
    }
    // 3) interval_min 下限 30（防误配成高频抓取）、上限 1440
    let interval = req.interval_min.unwrap_or(120);
    if interval < 30 {
        return Err(
            "抓取间隔过短：interval_min 不得低于 30 分钟（防误配成高频抓取）".into(),
        );
    }
    if interval > 1440 {
        return Err("抓取间隔过长：interval_min 不得超过 1440 分钟".into());
    }
    // 4) user_defined 必须知情同意
    let (requires_consent, consent_ack) = if kind == "user_defined" {
        if !req.consent_ack.unwrap_or(false) {
            return Err(
                "添加自定义源需要先勾选「我已确认该站点的服务条款与抓取限制，并自行承担合规责任」".into(),
            );
        }
        (1i64, 1i64)
    } else {
        // 非 user_defined 一律 requires_consent=0（不背书第三方）
        (0i64, 0i64)
    };
    // 5) 同 (game_id, url) 不可重复
    let dup: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM market_sources WHERE game_id=?1 AND url=?2",
            rusqlite::params![req.game_id, req.url],
            |r| r.get(0),
        )
        .map_err(|e| e.to_string())?;
    if dup > 0 {
        return Err("该游戏下已存在相同 url 的行情源".into());
    }
    // 6) uuid 用 v4 随机生成，绝不用时间戳派生（BUG-34）
    let now = now_ms();
    let uuid = Uuid::new_v4().to_string();
    conn.execute(
        "INSERT INTO market_sources
         (uuid, game_id, name, url, kind, fetch_mode, list_selector, item_selector,
          title_selector, value_selector, field_map_json, enabled, requires_consent,
          consent_ack, interval_min, note, created_at, updated_at)
         VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,0,?12,?13,?14,?15,?16,?16)",
        rusqlite::params![
            uuid,
            req.game_id,
            req.name,
            req.url,
            kind,
            req.fetch_mode.clone().unwrap_or_else(|| "json_api".into()),
            req.list_selector,
            req.item_selector,
            req.title_selector,
            req.value_selector,
            req.field_map_json,
            requires_consent,
            consent_ack,
            interval,
            req.note,
            now
        ],
    )
    .map_err(|e| e.to_string())?;
    Ok(conn.last_insert_rowid())
}

/// 启用/停用行情源（含知情同意门控）
pub fn set_source_enabled(
    conn: &Connection,
    source_id: i64,
    enabled: bool,
) -> Result<(), String> {
    if enabled {
        let (rc, ca): (i64, i64) = conn
            .query_row(
                "SELECT requires_consent, consent_ack FROM market_sources WHERE id=?1",
                [source_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .map_err(|e| format!("读取行情源失败: {}", e))?;
        if rc != 0 && ca == 0 {
            return Err("该源需要知情同意，请先勾选知情同意后再启用".into());
        }
    }
    let now = now_ms();
    conn.execute(
        "UPDATE market_sources SET enabled=?1, updated_at=?2 WHERE id=?3",
        rusqlite::params![if enabled { 1 } else { 0 }, now, source_id],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

/// 删除行情源（级联删除其行情与流水）
pub fn delete_source(conn: &Connection, source_id: i64) -> Result<(), String> {
    conn.execute(
        "DELETE FROM market_sources WHERE id=?1",
        [source_id],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

/// 抓取单个源（含限频跳过、5xx 重试、解析、落库、流水记录）
pub fn fetch_source(conn: &Connection, source_id: i64) -> Result<FetchOutcome, String> {
    let src = load_source(conn, source_id)?;
    let now = now_ms();

    // 限频：未到间隔不打网络，直接 skipped
    if let Some(last) = src.last_fetched_at {
        let gap = (src.interval_min as i64).max(1) * 60;
        let elapsed = (now - last) / 1000;
        if elapsed < gap {
            // ★ 只记流水，**绝不动 last_fetched_at**。
            //   踩过的坑（本轮自查发现）：原先这里也调了 update_source_status，
            //   而它会写 last_fetched_at=now —— 于是每次「未到间隔」的跳过都把窗口
            //   往后推。用户只要点得比 interval_min 勤，就永远凑不满间隔，
            //   fetch_due() 会**永远不再真实抓取**，而且状态显示一切正常、不报错。
            //   语义修正：「最近抓取时间/状态」= 最近一次**真实**抓取，跳过不算。
            let _ = log_fetch(conn, source_id, now, "skipped", None, None, 0, 0, None);
            return Ok(FetchOutcome {
                source_id,
                status: "skipped".into(),
                http_status: None,
                bytes: None,
                parsed: 0,
                accepted: 0,
                error: None,
                message: format!(
                    "距上次抓取仅 {} 秒，未到间隔 {} 分钟，跳过",
                    elapsed, src.interval_min
                ),
            });
        }
    }

    // HTTP GET：5xx 最多重试 1 次（退避 2 秒）；4xx 不重试
    let mut attempt = 0u32;
    let mut last_err: Option<String> = None;
    let mut got: Option<(u16, String, usize, bool)> = None;
    loop {
        match do_fetch(&src.url) {
            Ok(r) => {
                if r.0 >= 500 && r.0 < 600 && attempt == 0 {
                    attempt += 1;
                    std::thread::sleep(Duration::from_secs(RETRY_BACKOFF_SECS));
                    continue;
                }
                got = Some(r);
                break;
            }
            Err(e) => {
                last_err = Some(e);
                break;
            }
        }
    }

    // 网络层失败
    let (http_status, body, bytes, truncated) = match got {
        Some(g) => g,
        None => {
            let msg = last_err.clone().unwrap_or_else(|| "网络请求失败".into());
            let _ = log_fetch(conn, source_id, now, "error", None, None, 0, 0, Some(&msg));
            let _ = update_source_status(conn, source_id, "error", Some(&msg), now);
            return Ok(FetchOutcome {
                source_id,
                status: "error".into(),
                http_status: None,
                bytes: None,
                parsed: 0,
                accepted: 0,
                error: Some(msg.clone()),
                message: "抓取失败".into(),
            });
        }
    };

    // HTTP 错误状态码（4xx/5xx 已到上限）→ 失败态，不伪装成功
    if http_status >= 400 {
        let msg = format!("HTTP 状态码 {}", http_status);
        let _ = log_fetch(
            conn,
            source_id,
            now,
            "error",
            Some(http_status as i64),
            Some(bytes as i64),
            0,
            0,
            Some(&msg),
        );
        let _ = update_source_status(conn, source_id, "error", Some(&msg), now);
        return Ok(FetchOutcome {
            source_id,
            status: "error".into(),
            http_status: Some(http_status as i64),
            bytes: Some(bytes as i64),
            parsed: 0,
            accepted: 0,
            error: Some(msg.clone()),
            message: format!("抓取返回错误状态码 {}", http_status),
        });
    }

    // 解析
    let parsed = parse_by_mode(&src, &body);
    let parsed_n = parsed.len() as i64;

    // 截断告警并入 error 文案
    let trunc_note = if truncated {
        Some(format!("响应体超过 {} 字节已截断", MAX_BODY_BYTES))
    } else {
        None
    };

    // 落库（★ 绝不自动轮询：这里仅由用户显式触发的本次抓取执行）
    let source_type = if src.kind == "user_defined" {
        "user_defined"
    } else {
        "official"
    };
    let mut accepted = 0i64;
    for pq in &parsed {
        if insert_quote(conn, source_id, src.game_id, source_type, pq, now).is_ok() {
            accepted += 1;
        }
    }

    let status = if parsed_n == 0 { "empty" } else { "ok" };
    let mut err_msg: Option<String> = if parsed_n == 0 {
        Some("未解析出任何行情（页面结构不符或字段映射未配置）".into())
    } else {
        None
    };
    if let Some(t) = trunc_note {
        err_msg = Some(t);
    }

    let _ = log_fetch(
        conn,
        source_id,
        now,
        status,
        Some(http_status as i64),
        Some(bytes as i64),
        parsed_n,
        accepted,
        err_msg.as_deref(),
    );
    let _ = update_source_status(conn, source_id, status, err_msg.as_deref(), now);

    let message = match status {
        "ok" => format!("抓取成功：解析 {} 条，入库 {} 条", parsed_n, accepted),
        "empty" => "抓取成功但页面未解析出行情（请检查选择器/字段映射）".into(),
        _ => "done".into(),
    };
    Ok(FetchOutcome {
        source_id,
        status: status.into(),
        http_status: Some(http_status as i64),
        bytes: Some(bytes as i64),
        parsed: parsed_n,
        accepted,
        error: err_msg,
        message,
    })
}

/// 抓取所有「已启用且到达间隔」的源
pub fn fetch_due(conn: &Connection) -> Result<Vec<FetchOutcome>, String> {
    let ids: Vec<i64> = {
        let mut stmt = conn
            .prepare("SELECT id FROM market_sources WHERE enabled=1")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |r| r.get::<_, i64>(0))
            .map_err(|e| e.to_string())?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?
    };
    let mut out = Vec::with_capacity(ids.len());
    for id in ids {
        match fetch_source(conn, id) {
            Ok(o) => out.push(o),
            Err(e) => out.push(FetchOutcome {
                source_id: id,
                status: "error".into(),
                http_status: None,
                bytes: None,
                parsed: 0,
                accepted: 0,
                error: Some(e),
                message: "抓取异常".into(),
            }),
        }
    }
    Ok(out)
}

/// 行情点列表（可选按游戏过滤、限制条数）
pub fn list_quotes(
    conn: &Connection,
    game_id: Option<i64>,
    limit: Option<i64>,
) -> Result<Vec<Value>, String> {
    let mut sql = String::from(
        "SELECT q.id, q.source_id, s.name, q.game_id, g.code, q.server_id, sv.name,
                q.currency_code, q.quote_kind, q.units_per_yuan, q.cents_per_unit, q.volume,
                q.raw_text, q.source_type, q.confidence, q.as_of, q.as_of_ms
         FROM market_quotes q
         JOIN market_sources s ON s.id=q.source_id
         JOIN games g ON g.id=q.game_id
         LEFT JOIN servers sv ON sv.id=q.server_id",
    );
    let mut args: Vec<RValue> = Vec::new();
    if let Some(gid) = game_id {
        sql.push_str(" WHERE q.game_id=?");
        args.push(RValue::Integer(gid));
    }
    sql.push_str(" ORDER BY q.as_of_ms DESC");
    let lim = limit.unwrap_or(500);
    sql.push_str(&format!(" LIMIT {}", lim));

    let mut stmt = conn.prepare(&sql).map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map(rusqlite::params_from_iter(args), map_quote)
        .map_err(|e| e.to_string())?;
    rows.collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())
}

/// 每个 (game, currency_code, quote_kind) 取 as_of_ms 最大的一条
pub fn latest_quotes(
    conn: &Connection,
    game_id: Option<i64>,
) -> Result<Vec<Value>, String> {
    let mut sql = String::from(
        "SELECT q.id, q.source_id, s.name, q.game_id, g.code, q.server_id, sv.name,
                q.currency_code, q.quote_kind, q.units_per_yuan, q.cents_per_unit, q.volume,
                q.raw_text, q.source_type, q.confidence, q.as_of, q.as_of_ms
         FROM market_quotes q
         JOIN (SELECT game_id, currency_code, quote_kind, MAX(as_of_ms) AS mx
               FROM market_quotes GROUP BY game_id, currency_code, quote_kind) m
           ON q.game_id=m.game_id AND q.currency_code=m.currency_code
          AND q.quote_kind=m.quote_kind AND q.as_of_ms=m.mx
         JOIN market_sources s ON s.id=q.source_id
         JOIN games g ON g.id=q.game_id
         LEFT JOIN servers sv ON sv.id=q.server_id",
    );
    let mut args: Vec<RValue> = Vec::new();
    if let Some(gid) = game_id {
        sql.push_str(" WHERE q.game_id=?");
        args.push(RValue::Integer(gid));
    }
    sql.push_str(" ORDER BY q.game_id, q.currency_code, q.quote_kind");
    // ★ LIMIT 必须最后拼：上面已拼过 ORDER BY，行程末尾不能再接 ORDER BY。
    //   返回行数本来就受「(游戏, 币种, 报价方向) 组合数」限制，
    //   这里给一个兜底上限，防止组合数随使用失控（例如误导入大量币种）。
    //   ⚠️ 这个 LIMIT 只约束**返回**行数，内层 GROUP BY 仍会扫全表；
    //      真要降扫描量得改索引/物化，不在本次改动范围。
    sql.push_str(&format!(" LIMIT {}", QUOTE_LIST_LIMIT));

    let mut stmt = conn.prepare(&sql).map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map(rusqlite::params_from_iter(args), map_quote)
        .map_err(|e| e.to_string())?;
    rows.collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())
}

/// 抓取流水列表（可选按源过滤、限制条数）
pub fn list_fetch_log(
    conn: &Connection,
    source_id: Option<i64>,
    limit: Option<i64>,
) -> Result<Vec<Value>, String> {
    let mut sql = String::from(
        "SELECT id, source_id, fetched_at, status, http_status, bytes,
                parsed_count, accepted_count, error, created_at
         FROM market_fetch_log",
    );
    let mut args: Vec<RValue> = Vec::new();
    if let Some(sid) = source_id {
        sql.push_str(" WHERE source_id=?");
        args.push(RValue::Integer(sid));
    }
    sql.push_str(" ORDER BY fetched_at DESC");
    let lim = limit.unwrap_or(500);
    sql.push_str(&format!(" LIMIT {}", lim));

    let mut stmt = conn.prepare(&sql).map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map(rusqlite::params_from_iter(args), |r| {
            Ok(json!({
                "id": r.get::<_, i64>(0)?,
                "source_id": r.get::<_, i64>(1)?,
                "fetched_at": r.get::<_, i64>(2)?,
                "status": r.get::<_, String>(3)?,
                "http_status": r.get::<_, Option<i64>>(4)?,
                "bytes": r.get::<_, Option<i64>>(5)?,
                "parsed_count": r.get::<_, i64>(6)?,
                "accepted_count": r.get::<_, i64>(7)?,
                "error": r.get::<_, Option<String>>(8)?,
                "created_at": r.get::<_, i64>(9)?,
            }))
        })
        .map_err(|e| e.to_string())?;
    rows.collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())
}

/// 行情点行 → JSON（list_quotes / latest_quotes 共用）
fn map_quote(r: &rusqlite::Row) -> rusqlite::Result<Value> {
    Ok(json!({
        "id": r.get::<_, i64>(0)?,
        "source_id": r.get::<_, i64>(1)?,
        "source_name": r.get::<_, String>(2)?,
        "game_id": r.get::<_, i64>(3)?,
        "game_code": r.get::<_, String>(4)?,
        "server_id": r.get::<_, Option<i64>>(5)?,
        "server_name": r.get::<_, Option<String>>(6)?,
        "currency_code": r.get::<_, String>(7)?,
        "quote_kind": r.get::<_, String>(8)?,
        "units_per_yuan": r.get::<_, Option<f64>>(9)?,
        "cents_per_unit": r.get::<_, Option<f64>>(10)?,
        "volume": r.get::<_, Option<i64>>(11)?,
        "raw_text": r.get::<_, Option<String>>(12)?,
        "source_type": r.get::<_, String>(13)?,
        "confidence": r.get::<_, String>(14)?,
        "as_of": r.get::<_, i64>(15)?,
        "as_of_ms": r.get::<_, i64>(16)?,
    }))
}

// ══════════════════════════════════════════════════════════════
// 单元测试（不联网，用内联假数据）
// ══════════════════════════════════════════════════════════════
#[cfg(test)]
mod tests {
    use super::*;

    /// ★ 回归守卫：抓取节流闸的锁被毒化后，`enforce_gap` 不得 panic。
    ///
    /// 改造前是 `LAST_FETCH_AT.lock().unwrap()` —— 只要曾有线程持锁时 panic
    /// （抓取线程崩过一次就够），后续**每一次**抓取都会在闸门这里二次 panic，
    /// 表现为"行情/公告再也抓不动，且不报原因"。改成 `unwrap_or_else(|e| e.into_inner())`
    /// 后：中毒只说明持锁线程出过事，闸门里的时刻数据仍然有效，取回内层继续用。
    #[test]
    fn 节流闸在锁中毒时不panic() {
        // 人为把闸门锁毒：一个线程持锁后 panic
        let r = std::thread::spawn(|| {
            let _g = LAST_FETCH_AT.lock().unwrap();
            panic!("故意毒化闸门");
        })
        .join();
        assert!(r.is_err(), "前置条件：持锁线程应当 panic");
        assert!(LAST_FETCH_AT.is_poisoned(), "前置条件：闸门应已被毒化");

        // 清空闸门，避免 enforce_gap 真的睡满 MIN_GAP_SECS 拖慢整轮测试
        *LAST_FETCH_AT.lock().unwrap_or_else(|e| e.into_inner()) = None;
        // 旧写法在这一行 panic；现在必须正常返回
        enforce_gap();
    }

    #[test]
    fn json_api_带字段映射() {
        let body = r#"{"data":{"list":[
            {"currency":"DNF点券","price":88.5,"ts":1700000000},
            {"currency":"金币","price":12.3,"ts":1700000001}
        ]}}"#;
        let map = r#"{"items":"data.list","currency":"currency","price":"price",
                      "price_is":"cents_per_unit","as_of":"ts","kind":"buy"}"#;
        let q = parse_json_api(body, map);
        assert_eq!(q.len(), 2);
        assert_eq!(q[0].currency_code, "DNF点券");
        // ★ 只存解析出的那个，另一个留 NULL
        assert_eq!(q[0].cents_per_unit, Some(88.5));
        assert_eq!(q[0].units_per_yuan, None);
        assert_eq!(q[0].quote_kind, "buy");
        assert_eq!(q[0].as_of_sec, Some(1700000000));
    }

    #[test]
    fn json_api_数组根与units_per_yuan() {
        let body = r#"[{"currency":"A","price":1.0}]"#;
        let map = r#"{"items":"*","currency":"currency","price":"price","price_is":"units_per_yuan"}"#;
        let q = parse_json_api(body, map);
        assert_eq!(q.len(), 1);
        assert_eq!(q[0].units_per_yuan, Some(1.0));
        assert_eq!(q[0].cents_per_unit, None);
    }

    #[test]
    fn json_api_数组下标路径() {
        // data.list[0].price：把数组第 0 项的 price 取出来当作整批价格
        let body = r#"{"data":{"list":[{"price":9.9}]},"currency":"X"}"#;
        let map = r#"{"items":"*","currency":"currency","price":"data.list[0].price","price_is":"cents_per_unit"}"#;
        let q = parse_json_api(body, map);
        assert_eq!(q.len(), 1);
        assert_eq!(q[0].currency_code, "X");
        assert_eq!(q[0].cents_per_unit, Some(9.9));
    }

    #[test]
    fn json_api_解析不出数字留空() {
        let body = r#"{"data":{"list":[{"currency":"A","price":"N/A"}]}}"#;
        let map = r#"{"items":"data.list","currency":"currency","price":"price","price_is":"cents_per_unit"}"#;
        let q = parse_json_api(body, map);
        assert_eq!(q.len(), 1);
        // ★ 解析不出数字 → 留 NULL，绝不写 0
        assert_eq!(q[0].cents_per_unit, None);
        assert_eq!(q[0].units_per_yuan, None);
    }

    #[test]
    fn json_api_非法json返回空() {
        assert!(parse_json_api("not json", "{}").is_empty());
    }

    #[test]
    fn html_list_保守提取() {
        let body = r#"<div class="item">金币 价格：12,300</div><div class="item">点券 价格：88</div>"#;
        let item = r#"(?s)<div class="item">(.*?)</div>"#;
        let title = r"([^ ]+) ";
        let val = r"价格：([\d,]+)";
        let q = parse_html_list(&body, &Some(item.into()), &Some(title.into()), &Some(val.into()));
        assert_eq!(q.len(), 2);
        assert_eq!(q[0].currency_code, "金币");
        assert_eq!(q[0].cents_per_unit, Some(12300.0));
        assert_eq!(q[0].units_per_yuan, None);
        assert_eq!(q[1].currency_code, "点券");
        assert_eq!(q[1].cents_per_unit, Some(88.0));
    }

    #[test]
    fn html_list_无选择器返回空() {
        let body = "<div>anything</div>";
        let q = parse_html_list(&body, &None, &None, &None);
        assert!(q.is_empty(), "缺少 item_selector 必须返回空，绝不硬猜");
    }

    #[test]
    fn html_list_块内无数值跳过() {
        let body = r#"<div class="item">金币 暂无报价</div>"#;
        let item = r#"(?s)<div class="item">(.*?)</div>"#;
        let title = r"([^ ]+) ";
        let val = r"价格：([\d,]+)";
        let q = parse_html_list(&body, &Some(item.into()), &Some(title.into()), &Some(val.into()));
        // 币种能抽出来但无数值 → 仍记录（价格留 NULL，符合铁律 2）
        assert_eq!(q.len(), 1);
        assert_eq!(q[0].currency_code, "金币");
        assert_eq!(q[0].cents_per_unit, None);
    }

    /// ★ v4.80.0 真 bug 回归：与金价页闪退**同一次事故的同款隐患** ——
    ///   `raw_text` 截断原来写 `&block[..500]`，按固定字节偏移切中文块会 panic
    ///   （本项目 panic=abort，panic = 进程当场死，事件日志异常码 0xC0000409）。
    ///   本 fixture 的块 1356 字节、第 500 字节处正好落在一个汉字中间（脚本验证过）。
    ///   修复前：本测试直接 panic；修复后：走 web::head_bytes 按字符边界截断。
    #[test]
    fn html_list_中文块按字节偏移切片不得panic_v4_80_0() {
        let body = format!(
            r#"<div class="item">{} </div>"#,
            "金币 价格：12,300  游戏币交易平台秒发货安全充值极速到账人工客服全天候在线专业担保交易放心购买".repeat(12)
        );
        // 复现性守卫：块的 500 字节处必须落在汉字中间，否则本测试失去意义
        let block_start = body.find('>').expect("fixture 必须含 div 开标签") + 1;
        let seg = &body[block_start..];
        assert!(
            !seg.is_char_boundary(500),
            "fixture 失去复现意义：500 字节处不在汉字中间（改过 fixture？）"
        );
        let item = r#"(?s)<div class="item">(.*?)</div>"#;
        let title = r"([^ ]+) ";
        let val = r"价格：([\d,]+)";
        let q = parse_html_list(&body, &Some(item.into()), &Some(title.into()), &Some(val.into()));
        assert_eq!(q.len(), 1, "块仍应被解析出一条");
        assert_eq!(q[0].currency_code, "金币");
        assert_eq!(q[0].cents_per_unit, Some(12300.0), "数值照实解析");
        assert!(q[0].raw_text.is_some(), "raw_text 仍保留截断片段");
    }

    #[test]
    fn rss_提取title_link() {
        let body = r#"<rss><channel>
            <item><title>维护公告</title><link>http://x.example/1</link><pubDate>Mon, 10 Sep 2026 07:00:00 +0800</pubDate></item>
            <item><title>活动预告</title><link>http://x.example/2</link></item>
        </channel></rss>"#;
        let q = parse_rss(body);
        assert_eq!(q.len(), 2);
        assert_eq!(q[0].currency_code, "维护公告");
        assert!(q[0].raw_text.as_ref().unwrap().contains("http://x.example/1"));
        // RFC822 解析：2026-09-10 07:00:00 +0800 的 UTC 时间戳
        assert_eq!(q[0].as_of_sec, Some(1788994800));
    }

    #[test]
    fn rss_无item返回空() {
        assert!(parse_rss("<rss><channel></channel></rss>").is_empty());
    }

    #[test]
    fn rfc822_解析失败返回None() {
        assert_eq!(parse_rfc822("不是时间"), None);
    }

    #[test]
    fn add_source_url校验() {
        // 不连库，仅校验纯字符串逻辑由调用方保证；此处验证白名单常量
        assert!(KIND_WHITELIST.contains(&"user_defined"));
        assert!(KIND_WHITELIST.contains(&"official_web"));
        assert!(!KIND_WHITELIST.contains(&"evil"));
    }

    // ─────────── 以下为连库测试（内存库，不联网）───────────

    fn mem() -> Connection {
        let c = Connection::open_in_memory().unwrap();
        crate::data::migrate::run(&c).unwrap();
        c
    }

    fn game_id(c: &Connection, code: &str) -> i64 {
        c.query_row("SELECT id FROM games WHERE code=?1", [code], |r| r.get(0))
            .unwrap_or_else(|e| panic!("games 里找不到 code={}: {}", code, e))
    }

    /// 构造测试用请求（字段多，集中一处，后续加字段只改这里）
    fn req(game_id: i64, url: &str, kind: &str, consent: Option<bool>) -> AddSourceReq {
        AddSourceReq {
            game_id,
            name: "测试源".into(),
            url: url.into(),
            kind: Some(kind.into()),
            fetch_mode: Some("html_list".into()),
            list_selector: None,
            item_selector: None,
            title_selector: None,
            value_selector: None,
            field_map_json: None,
            interval_min: None,
            note: None,
            consent_ack: consent,
        }
    }

    #[test]
    fn 添加源_url必须带协议头() {
        let c = mem();
        let g = game_id(&c, "dnf");
        let e = add_source(&c, req(g, "dnf.qq.com/price", "official_web", None)).unwrap_err();
        assert!(e.contains("http"), "错误文案应说明需要 http(s)：{}", e);
    }

    #[test]
    fn 添加源_拒绝本机与内网地址() {
        let c = mem();
        let g = game_id(&c, "dnf");
        for bad in [
            "http://127.0.0.1:8080/price",
            "http://localhost/price",
            "http://10.0.0.5/price",
            "http://192.168.1.1/price",
            "http://172.16.0.1/price",
            "http://169.254.169.254/latest/meta-data", // 云主机元数据，最经典的 SSRF 目标
        ] {
            let e = add_source(&c, req(g, bad, "user_defined", Some(true))).unwrap_err();
            assert!(
                e.contains("内网") || e.contains("本机"),
                "{} 应被 SSRF 闸拦下，实际错误: {}",
                bad,
                e
            );
        }
        // 公网地址必须放行（否则等于把功能废了）
        assert!(add_source(
            &c,
            req(g, "https://example.com/ok", "user_defined", Some(true))
        )
        .is_ok());
    }

    /// 咽喉守卫：任何调用方（行情源 / 公告源）都绕不过去，且不发起任何网络请求
    #[test]
    fn do_fetch_拒绝内网与非http协议() {
        for bad in [
            "http://127.0.0.1:1/x",
            "http://169.254.169.254/latest/meta-data",
            "https://10.1.2.3/x",
            "file:///C:/Windows/win.ini",
            "ftp://x.example/a",
        ] {
            let e = do_fetch(bad).unwrap_err();
            assert!(e.contains("拒绝抓取"), "{} 应被拦下，实际: {}", bad, e);
        }
    }

    #[test]
    fn 添加源_间隔下限30分钟() {
        let c = mem();
        let g = game_id(&c, "dnf");
        // 10 分钟 → 拒（防误配成高频抓取）
        let mut r = req(g, "https://example.com/a", "official_web", None);
        r.interval_min = Some(10);
        assert!(add_source(&c, r).unwrap_err().contains("30"));
        // 30 分钟 → 通过（边界必须放行）
        let mut r2 = req(g, "https://example.com/b", "official_web", None);
        r2.interval_min = Some(30);
        assert!(add_source(&c, r2).is_ok(), "下限 30 本身应当允许");
        // 1441 → 拒
        let mut r3 = req(g, "https://example.com/c", "official_web", None);
        r3.interval_min = Some(1441);
        assert!(add_source(&c, r3).unwrap_err().contains("1440"));
    }

    #[test]
    fn 添加源_user_defined必须知情同意() {
        let c = mem();
        let g = game_id(&c, "dnf");
        // 未勾选 → 拒（★ 断言只锁"必须勾选"这个语义，不锁整句文案，
        //   否则改一个错别字就会让测试红掉，反而诱导后来的人去改文案而不是改逻辑）
        let e = add_source(&c, req(g, "https://example.com/x", "user_defined", None)).unwrap_err();
        assert!(e.contains("勾选"), "应提示需要勾选知情同意，实际错误: {}", e);
        // 勾选 → 入库，且两个标记都落成 1
        let id = add_source(&c, req(g, "https://example.com/x", "user_defined", Some(true))).unwrap();
        let (rc, ca): (i64, i64) = c
            .query_row(
                "SELECT requires_consent, consent_ack FROM market_sources WHERE id=?1",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!((rc, ca), (1, 1), "自定义源必须标记 requires_consent/consent_ack");
        // 官方源不需要同意，且不得被标成需同意（不背书第三方）
        let id2 = add_source(&c, req(g, "https://example.com/y", "official_web", None)).unwrap();
        let rc2: i64 = c
            .query_row(
                "SELECT requires_consent FROM market_sources WHERE id=?1",
                [id2],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(rc2, 0);
    }

    #[test]
    fn 启用时未同意则拒绝() {
        // ★ 双层拦截的第二层：即便绕过 add_source 也不会真的跑起来
        let c = mem();
        let g = game_id(&c, "dnf");
        let id = add_source(&c, req(g, "https://example.com/z", "user_defined", Some(true))).unwrap();
        // 人工把同意标记抹掉，模拟异常数据
        c.execute("UPDATE market_sources SET consent_ack=0 WHERE id=?1", [id]).unwrap();
        assert!(set_source_enabled(&c, id, true).unwrap_err().contains("知情同意"));
        // 关掉是允许的（不能把用户卡死在启用状态）
        assert!(set_source_enabled(&c, id, false).is_ok());
        // 官方源可自由启停
        let id2 = add_source(&c, req(g, "https://example.com/w", "official_web", None)).unwrap();
        assert!(set_source_enabled(&c, id2, true).is_ok());
    }

    #[test]
    fn 同一游戏下url不可重复() {
        let c = mem();
        let g = game_id(&c, "dnf");
        assert!(add_source(&c, req(g, "https://example.com/dup", "official_web", None)).is_ok());
        assert!(add_source(&c, req(g, "https://example.com/dup", "official_web", None))
            .unwrap_err()
            .contains("已存在"));
    }

    #[test]
    fn 跳过不得推进抓取窗口() {
        // ★ 回归守卫（本轮自查发现的真缺陷）：
        //   fetch_source 在「未到 interval_min」时返回 skipped。
        //   原实现顺手调了 update_source_status，而它会写 last_fetched_at=now ——
        //   于是每次跳过都把窗口往后推：用户点得越勤，越凑不满间隔，
        //   fetch_due() 会**永远不再真实抓取**，而且全程不报错、状态看似正常。
        //   语义修正：「最近抓取时间」= 最近一次**真实**抓取，跳过不算。
        let c = mem();
        let sid: i64 = c
            .query_row("SELECT id FROM market_sources ORDER BY id LIMIT 1", [], |r| r.get(0))
            .unwrap();
        let now = now_ms();
        c.execute(
            "UPDATE market_sources SET enabled=1, interval_min=120, last_fetched_at=?1 WHERE id=?2",
            rusqlite::params![now, sid],
        )
        .unwrap();

        let o = fetch_source(&c, sid).unwrap();
        assert_eq!(o.status, "skipped", "刚抓过就该跳过，不该打网络");

        let after: i64 = c
            .query_row(
                "SELECT last_fetched_at FROM market_sources WHERE id=?1",
                [sid],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(after, now, "skipped 不得推进 last_fetched_at（否则窗口自锁，永不抓取）");

        // 但跳过必须留流水，否则用户看不到「为什么没抓」
        let n: i64 = c
            .query_row(
                "SELECT COUNT(*) FROM market_fetch_log WHERE source_id=?1 AND status='skipped'",
                [sid],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(n, 1, "跳过必须记一条流水");
    }

    #[test]
    fn 预置源默认关闭且无第三方域名() {
        // 之所以在 core 层再断言一次：seed 的 INSERT...SELECT 匹配不到 games.code
        // 时会**静默插 0 行**（本项目历史高发），必须查行数而不是看有没有报错。
        let c = mem();
        let n: i64 = c
            .query_row("SELECT COUNT(*) FROM market_sources", [], |r| r.get(0))
            .unwrap();
        assert!(n > 0, "预置行情源一条都没有（seed 未生效？）");
        let on: i64 = c
            .query_row("SELECT COUNT(*) FROM market_sources WHERE enabled<>0", [], |r| r.get(0))
            .unwrap();
        assert_eq!(on, 0, "预置源必须全部默认关闭");
        for host in ["dd373", "7881", "5173", "taobao"] {
            let cnt: i64 = c
                .query_row(
                    "SELECT COUNT(*) FROM market_sources WHERE lower(url) LIKE ?1",
                    [format!("%{}%", host)],
                    |r| r.get(0),
                )
                .unwrap();
            assert_eq!(cnt, 0, "预置源里不允许出现第三方交易平台域名: {}", host);
        }
    }

    /// ★ LIMIT 守卫：行情源列表与报价列表的上限都不能被顺手删掉。
    ///
    /// 两条查询各自插入「上限 + 5」行再查，断言返回行数恰好等于上限。
    /// 删掉任一 LIMIT 都会返回「上限 + 5」，测试立刻红。
    #[test]
    fn 行情源与报价列表都有返回上限() {
        let c = mem();
        let g = game_id(&c, "dnf");

        // ① 行情源：SOURCE_LIST_LIMIT
        let sn = SOURCE_LIST_LIMIT + 5;
        for i in 0..sn {
            c.execute(
                "INSERT INTO market_sources
                     (uuid, game_id, name, url, kind, fetch_mode, enabled, created_at, updated_at)
                 VALUES (?1, ?2, ?3, 'https://example.com/limit', 'user_defined', 'json_api', 0, ?4, ?4)",
                rusqlite::params![
                    format!("ms-limit-test-{}", i),
                    g,
                    format!("限流测试源 {:04}", i),
                    1_700_000_000_000i64 + i
                ],
            )
            .unwrap();
        }
        let srcs = list_sources(&c).unwrap();
        assert_eq!(
            srcs.len() as i64, SOURCE_LIST_LIMIT,
            "库里远不止 {} 个行情源、却只读到 {} 个 —— LIMIT {} 是不是被删了？",
            SOURCE_LIST_LIMIT, srcs.len(), SOURCE_LIST_LIMIT
        );

        // ② 报价：QUOTE_LIST_LIMIT
        //    唯一索引是 (source_id, currency_code, quote_kind, as_of_ms)
        //    —— 用互不相同的 currency_code 造出 505 个「不同的最新组合」。
        let sid: i64 = c
            .query_row("SELECT id FROM market_sources ORDER BY id LIMIT 1", [], |r| r.get(0))
            .unwrap();
        let qn = QUOTE_LIST_LIMIT + 5;
        for i in 0..qn {
            c.execute(
                "INSERT INTO market_quotes
                     (uuid, source_id, game_id, currency_code, quote_kind, units_per_yuan,
                      source_type, confidence, as_of, as_of_ms, created_at)
                 VALUES (?1, ?2, ?3, ?4, 'buy', 100.0, 'official', 'unconfirmed', 1, ?5, ?5)",
                rusqlite::params![
                    format!("mq-limit-test-{}", i),
                    sid,
                    g,
                    format!("LIMITCUR{:04}", i),
                    1_700_000_000_000i64 + i
                ],
            )
            .unwrap();
        }
        let quotes = latest_quotes(&c, None).unwrap();
        assert_eq!(
            quotes.len() as i64, QUOTE_LIST_LIMIT,
            "库里远不止 {} 个最新报价组合、却只读到 {} 个 —— LIMIT {} 是不是被删了？",
            QUOTE_LIST_LIMIT, quotes.len(), QUOTE_LIST_LIMIT
        );
    }

    // ══════════════════════════════════════════════════════════════
    // ★ v4.82.0（P1-1）：字符集三级回退解码（decode_body）回归守卫
    //
    // 背景：dnf / poe2 / mhxy / dhxy2 / tx3 等官网的 HTTP 响应头一律只有
    // `text/html` 不带 charset，页面内才有 <meta charset="gbk">。
    // reqwest 的 .text() 只认响应头 → 这些页按 UTF-8 有损解码，中文标题全变
    // U+FFFD 乱码。乱码公告比抓不到更糟（变相假数据），故 do_fetch 加三级回退。
    // ══════════════════════════════════════════════════════════════

const TX3_GBK_META: &[u8] = b"\x3c\x6d\x65\x74\x61\x20\x63\x68\x61\x72\x73\x65\x74\x3d\x22\x67\x62\x6b\x22\x3e\x0a\x20\x20\x20\x20\x0a\x0a\x0a\x0a\x3c\x21\x2d\x2d\x54\x68\x69\x73\x20\x69\x73";

const TX3_GBK_ITEM: &[u8] = b"\x3c\x64\x69\x76\x20\x63\x6c\x61\x73\x73\x3d\x22\x63\x6f\x6e\x74\x31\x5f\x62\x6f\x78\x5a\x4c\x69\x22\x3e\x0a\x20\x20\x20\x20\x20\x20\x20\x20\x20\x20\x20\x20\x20\x20\x20\x20\x20\x20\x20\x20\x20\x20\x20\x20\x20\x20\x20\x20\x3c\x61\x20\x68\x72\x65\x66\x3d\x22\x2f\x2f\x74\x78\x33\x2e\x31\x36\x33\x2e\x63\x6f\x6d\x2f\x6e\x65\x77\x73\x2f\x32\x30\x32\x36\x31\x30\x31\x33\x2f\x39\x33\x39\x39\x5f\x31\x33\x31\x36\x35\x30\x32\x2e\x68\x74\x6d\x6c\x22\x20\x74\x69\x74\x6c\x65\x3d\x22\xa1\xb6\xcc\xec\xcf\xc2\x33\xa1\xb7\x31\x30\xd4\xc2\x31\x34\xc8\xd5\xb8\xfc\xd0\xc2\xb9\xab\xb8\xe6\xa3\xa8\xb0\xe6\xb1\xbe\x32\x2e\x30\x2e\x31\x35\x36\x30\xa3\xa9\x22\x20\x74\x61\x72\x67\x65\x74\x3d\x22\x5f\x62\x6c\x61\x6e\x6b\x22\x3e\x0a\x20\x20\x20\x20\x20\x20\x20\x20\x20\x20\x20\x20\x20\x20\x20\x20\x20\x20\x20\x20\x20\x20\x20\x20\x20\x20\x20\x20\x20\x20\x20\x20\x3c\x21\x2d\x2d\x20\x3c\x68\x32\x3e\xb9\xab\xb8\xe6\x3c\x2f\x68\x32\x3e\x20\x2d\x2d\x3e\x0a\x20\x20\x20\x20\x20\x20\x20\x20\x20\x20\x20\x20\x20\x20\x20\x20\x20\x20\x20\x20\x20\x20\x20\x20\x20\x20\x20\x20\x20\x20\x20\x20\x3c\x73\x70\x61\x6e\x20\x63\x6c\x61\x73\x73\x3d\x22\x64\x61\x74\x65\x22\x3e\x3c\x73\x70\x61\x6e\x20\x63\x6c\x61\x73\x73\x3d\x22\x79\x65\x61\x72\x22\x3e\x32\x30\x32\x36\x3c\x2f\x73\x70\x61\x6e\x3e\x2f\x31\x30\x2f\x31\x33\x3c\x2f\x73\x70\x61\x6e\x3e\x0a\x20\x20\x20\x20\x20\x20\x20\x20\x20\x20\x20\x20\x20\x20\x20\x20\x20\x20\x20\x20\x20\x20\x20\x20\x20\x20\x20\x20\x20\x20\x20\x20\x3c\x68\x34\x3e\xa1\xb6\xcc\xec\xcf\xc2\x33\xa1\xb7\x31\x30\xd4\xc2\x31\x34\xc8\xd5\xb8\xfc\xd0\xc2\xb9\xab\xb8\xe6\xa3\xa8\xb0\xe6\xb1\xbe\x32\x2e\x30\x2e\x31\x35\x36\x30\xa3\xa9\x3c\x2f\x68\x34\x3e";

    #[test]
    fn gbk页面按meta声明解码出中文_v4_82_0() {
        // 拼成「meta 在前 + 条目在后」的真实页面形态，且不给 HTTP 头 charset
        let mut page = Vec::new();
        page.extend_from_slice(TX3_GBK_META);
        page.extend_from_slice(TX3_GBK_ITEM);
        let text = decode_body(&page, None);
        // 关键断言：中文标题必须原样解出，而不是 U+FFFD 乱码
        assert!(
            text.contains("《天下3》10月14日更新公告（版本2.0.1560）"),
            "GBK 页面解码后找不到中文标题 —— meta 嗅探没生效？解出片段: {:?}",
            &text.chars().take(120).collect::<String>()
        );
        assert!(!text.contains('\u{FFFD}'), "解码结果里还有 U+FFFD 替换字符 —— 等于把乱码当数据入库");
        // 结构字节也必须完好（选择器靠它们定位）
        assert!(text.contains(r#"href="//tx3.163.com/news/20261013/9399_1316502.html""#));
        assert!(text.contains("<h4>"));
    }

    #[test]
    fn http头charset优先于meta_v4_82_0() {
        // meta 撒谎写 utf-8，HTTP 头说 gbk → 以 HTTP 头为准（网站自己的响应头最权威）
        let mut page = Vec::new();
        page.extend_from_slice(b"<meta charset=\"utf-8\">");
        page.extend_from_slice(TX3_GBK_ITEM);
        let text = decode_body(&page, Some("gbk"));
        assert!(
            text.contains("《天下3》10月14日更新公告"),
            "HTTP 头 charset 应该优先于 meta 声明"
        );
        // 反向：meta 说 gbk、HTTP 头说 utf-8 → 按 utf-8 有损解 → ASCII 结构仍应在
        // （记录的是旧行为：用户看到乱码至少知道抓取坏了，而不是静默错数据）
        let text2 = decode_body(&page, Some("utf-8"));
        assert!(text2.contains("9399_1316502.html"), "UTF-8 解码下 ASCII 结构仍应可读");
    }

    #[test]
    fn 无声明页面按utf8解码_v4_82_0() {
        let page = "<html><body><h1>诛仙世界 10 月 13 日维护公告</h1></body></html>".as_bytes();
        let text = decode_body(page, None);
        assert_eq!(text, "<html><body><h1>诛仙世界 10 月 13 日维护公告</h1></body></html>");
    }

    #[test]
    fn 非法charset标签退回utf8不panic_v4_82_0() {
        // 网站写了个不存在的编码名 → for_label 返回 None → 退回 UTF-8（旧行为），不得 panic
        let text = decode_body(TX3_GBK_ITEM, Some("gbk-9000-not-real"));
        assert!(text.contains("9399_1316502.html"), "退回 UTF-8 后 ASCII 部分仍应可读");
    }

    #[test]
    fn content_type里的charset解析_v4_82_0() {
        assert_eq!(charset_from_content_type("text/html"), None);
        assert_eq!(charset_from_content_type("text/html; charset=gbk"), Some("gbk".to_string()));
        assert_eq!(
            charset_from_content_type("TEXT/HTML; CHARSET=UTF-8"),
            Some("UTF-8".to_string())
        );
        assert_eq!(
            charset_from_content_type("text/html;charset=gb2312; foo=1"),
            Some("gb2312".to_string())
        );
        assert_eq!(charset_from_content_type("text/html; charset="), None);
    }

    #[test]
    fn meta嗅探只认前4kb的meta标签_v4_82_0() {
        // HTML5 简写
        assert_eq!(
            sniff_meta_charset(b"<html><head><meta charset=\"gbk\"></head>"),
            Some("gbk".to_string())
        );
        // HTML4 老写法（charset 藏在 content 里）
        assert_eq!(
            sniff_meta_charset(
                b"<meta http-equiv=\"Content-Type\" content=\"text/html; charset=gb2312\">"
            ),
            Some("gb2312".to_string())
        );
        // 没有 meta 声明
        assert_eq!(sniff_meta_charset(b"<html><head><title>x</title></head>"), None);
        // 4KB 之后的 meta 不算（正文里偶然出现的字样不得被当成编码声明）
        let mut far = vec![b'x'; 5000];
        far.extend_from_slice(b"<meta charset=\"gbk\">");
        assert_eq!(sniff_meta_charset(&far), None, "4KB 之外的 meta 不应被嗅探");
    }
}
