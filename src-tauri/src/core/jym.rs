// 交易猫（Jiaoyimao / 奇门开放平台）只读市场参考连接器
// ══════════════════════════════════════════════════════════════════
// ★ 用途：把交易猫开放平台的【只读行情】作为 BrickDeck「变现」面板的第三方参考价。
//
// ★ 合规边界（与用户拍板，2026-10-09）：
//   1. 只读：只发 POST 调只读行情 API，绝不写成交、绝不改价、绝不代买代卖；
//   2. 不进账本：行情**绝不**写入 exchange_rates / rate_reference_ranges，
//      **绝不**参与 net_proceeds 到账计算（exchange.rs / finance.rs 的硬约束同样适用）；
//   3. 不编造：抓不到就如实说（status=no_credential / no_game_map / unavailable），
//      **绝不写 0、绝不编价**；
//   4. 诚实覆盖：交易猫开放只读行情只覆盖 Steam 饰品（appId=730），
//      国服 21 款网游（诛仙世界 / DNF / 冒险岛 …）在开放平台**没有对应 appId**，
//      故 JYM_GAME_MAP 全部如实标「未覆盖」并写原因，绝不冒充有数据；
//   5. 凭证走 v4.59.0 加密账号凭证（game_code="jym"，account=app_key / password=app_secret，
//      DPAPI 密文存储，明文只在签名当场使用、即弃、不落日志）。
//
// ★ 零新依赖：手写 MD5（RFC 1321）做签名，复用项目已有的 reqwest blocking + web::is_public_http。

use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use std::time::Duration;

// ── 手写 MD5（RFC 1321） ──────────────────────────────
// ★ 零新依赖：项目偏好离线/最小依赖，手写比引 md-5 crate 更轻。
//   单测用 RFC 1321 标准测试向量钉死正确性（"" / "abc" / "message digest" / 全字母表）。

const MD5_S: [u32; 64] = [
    7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 5, 9, 14, 20, 5, 9, 14, 20, 5,
    9, 14, 20, 5, 9, 14, 20, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 6, 10,
    15, 21, 6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21,
];

const MD5_K: [u32; 64] = [
    0xd76aa478, 0xe8c7b756, 0x242070db, 0xc1bdceee, 0xf57c0faf, 0x4787c62a, 0xa8304613, 0xfd469501,
    0x698098d8, 0x8b44f7af, 0xffff5bb1, 0x895cd7be, 0x6b901122, 0xfd987193, 0xa679438e, 0x49b40821,
    0xf61e2562, 0xc040b340, 0x265e5a51, 0xe9b6c7aa, 0xd62f105d, 0x02441453, 0xd8a1e681, 0xe7d3fbc8,
    0x21e1cde6, 0xc33707d6, 0xf4d50d87, 0x455a14ed, 0xa9e3e905, 0xfcefa3f8, 0x676f02d9, 0x8d2a4c8a,
    0xfffa3942, 0x8771f681, 0x6d9d6122, 0xfde5380c, 0xa4beea44, 0x4bdecfa9, 0xf6bb4b60, 0xbebfbc70,
    0x289b7ec6, 0xeaa127fa, 0xd4ef3085, 0x04881d05, 0xd9d4d039, 0xe6db99e5, 0x1fa27cf8, 0xc4ac5665,
    0xf4292244, 0x432aff97, 0xab9423a7, 0xfc93a039, 0x655b59c3, 0x8f0ccc92, 0xffeff47d, 0x85845dd1,
    0x6fa87e4f, 0xfe2ce6e0, 0xa3014314, 0x4e0811a1, 0xf7537e82, 0xbd3af235, 0x2ad7d2bb, 0xeb86d391,
];

/// 计算任意字节的 MD5 摘要（16 字节）。
pub fn md5(input: &[u8]) -> [u8; 16] {
    let mut msg = input.to_vec();
    let orig_len_bits = (input.len() as u64).wrapping_mul(8);
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&orig_len_bits.to_le_bytes());

    let mut a0: u32 = 0x67452301;
    let mut b0: u32 = 0xefcdab89;
    let mut c0: u32 = 0x98badcfe;
    let mut d0: u32 = 0x10325476;

    let rotl = |x: u32, c: u32| (x << c) | (x >> (32 - c));

    for chunk in msg.chunks(64) {
        let mut m = [0u32; 16];
        for i in 0..16 {
            let b = [chunk[i * 4], chunk[i * 4 + 1], chunk[i * 4 + 2], chunk[i * 4 + 3]];
            m[i] = u32::from_le_bytes(b);
        }
        let (mut a, mut b, mut c, mut d) = (a0, b0, c0, d0);
        for i in 0..64 {
            let (f, g): (u32, usize) = match i {
                0..=15 => ((b & c) | ((!b) & d), i),
                16..=31 => ((d & b) | ((!d) & c), (5 * i + 1) % 16),
                32..=47 => (b ^ c ^ d, (3 * i + 5) % 16),
                _ => (c ^ (b | (!d)), (7 * i) % 16),
            };
            let f = f
                .wrapping_add(a)
                .wrapping_add(MD5_K[i])
                .wrapping_add(m[g]);
            a = d;
            d = c;
            c = b;
            b = b.wrapping_add(rotl(f, MD5_S[i]));
        }
        a0 = a0.wrapping_add(a);
        b0 = b0.wrapping_add(b);
        c0 = c0.wrapping_add(c);
        d0 = d0.wrapping_add(d);
    }

    let mut out = [0u8; 16];
    out[0..4].copy_from_slice(&a0.to_le_bytes());
    out[4..8].copy_from_slice(&b0.to_le_bytes());
    out[8..12].copy_from_slice(&c0.to_le_bytes());
    out[12..16].copy_from_slice(&d0.to_le_bytes());
    out
}

/// MD5 大写十六进制串（签名用）。
pub fn md5_hex(input: &[u8]) -> String {
    md5(input)
        .iter()
        .map(|b| format!("{:02X}", b))
        .collect()
}

/// 交易猫（奇门 / TOP 网关）请求签名：MD5。
/// 规则：把【公共参数 + 业务参数】全部按 key 升序排列，拼成 `key1value1key2value2...`，
///   首尾用 secret 包裹成 `<secret>key1value1...keyNvalueN<secret>`，对整体做 MD5 后转大写。
/// ★ secret 本身**不**作为普通参数上传，只参与签名。
pub fn sign_top(params: &[(String, String)], secret: &str) -> String {
    let mut ps: Vec<(String, String)> = params.to_vec();
    ps.sort_by(|a, b| a.0.cmp(&b.0));
    let mut raw = String::new();
    raw.push_str(secret);
    for (k, v) in &ps {
        raw.push_str(k);
        raw.push_str(v);
    }
    raw.push_str(secret);
    md5_hex(raw.as_bytes())
}

// ── 网关与默认 method ──────────────────────────────────
/// 奇门网关（公网 https，调用前仍过 web::is_public_http 守卫）。
const JYM_GATEWAY: &str = "https://qimen.api.taobao.com/router/qm";

/// 商品列表类 API 的默认 method（占位）。
/// ⚠️ 交易猫开放平台各只读 API 的真实 method 字符串需按开放平台文档核对；
///   用户在 jym_game_map 里配的 method 优先于这里。我们的 16 款国服游戏当前无覆盖，
///   故该默认 method 不会被触发；仅当用户手动补了游戏→appId→method 映射时才走真实调用。
const JYM_METHOD_GOODS_LIST: &str = "qimen.alibaba.jiaoyimao.item.list";

/// 当前时刻（Unix 毫秒）。
fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

/// TOP 时间戳格式：YYYY-MM-DD HH:MM:SS（本地时区，国服平台取 GMT+8）。
fn now_timestamp() -> String {
    chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string()
}

fn http_err_msg(e: &reqwest::Error) -> String {
    if e.is_timeout() {
        "请求超时（15 秒）".into()
    } else if e.is_connect() {
        "连接失败（域名解析不了或对方拒绝连接）".into()
    } else if e.is_status() {
        "对方返回了错误状态码".into()
    } else {
        format!("请求失败：{}", e)
    }
}

/// application/x-www-form-urlencoded 编码（与 serde_urlencoded 行为一致：
/// 空格→`+`，其余非 unreserved 字符做 %XX）。本工具参数值里只有 timestamp 含空格，
/// 必须编码，否则服务端解析会错位。手写以避免引入 reqwest 的 `form` feature（项目关掉了）。
fn form_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char)
            }
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{:02X}", b)),
        }
    }
    out
}

fn to_form_body(params: &[(String, String)]) -> String {
    let mut parts: Vec<String> = Vec::with_capacity(params.len());
    for (k, v) in params {
        parts.push(format!("{}={}", form_encode(k), form_encode(v)));
    }
    parts.join("&")
}

// ── 诚实覆盖清单 ───────────────────────────────────────
const JYM_REASON_UNCOVERED: &str =
    "交易猫开放平台只读行情仅覆盖 Steam 饰品（appId=730），国服网游账号/金币无对应 appId，故不编造行情";

/// (game_code, 展示名, app_id, method, 原因)
/// ★ app_id 全部 None：经 2026-10-09 调研，开放平台只读行情不含国服网游，
///    nickle 全部如实标未覆盖。用户若找到可用 listing，用 jym_set_game_map 补映射。
const JYM_GAME_MAP: &[(&str, &str, Option<&str>, Option<&str>, &str)] = &[
    ("zsx", "诛仙世界", None, None, JYM_REASON_UNCOVERED),
    ("dnf", "DNF 地下城与勇士", None, None, JYM_REASON_UNCOVERED),
    ("ms", "冒险岛怀旧服", None, None, JYM_REASON_UNCOVERED),
    ("aion2", "永恒之塔2（国服）", None, None, JYM_REASON_UNCOVERED),
    ("poe2", "流放之路2", None, None, JYM_REASON_UNCOVERED),
    ("tli", "火炬之光：无限", None, None, JYM_REASON_UNCOVERED),
    ("mhxy", "梦幻西游 PC", None, None, JYM_REASON_UNCOVERED),
    ("wow", "魔兽世界", None, None, JYM_REASON_UNCOVERED),
    ("nh", "逆水寒", None, None, JYM_REASON_UNCOVERED),
    ("jx3", "剑网3", None, None, JYM_REASON_UNCOVERED),
    ("d4", "暗黑破坏神4", None, None, JYM_REASON_UNCOVERED),
    ("dhxy2", "大话西游2", None, None, JYM_REASON_UNCOVERED),
    ("tx3", "天下3", None, None, JYM_REASON_UNCOVERED),
    ("aion2g", "永恒之塔2（全球版）", None, None, JYM_REASON_UNCOVERED),
    ("msg", "冒险岛国际服(GMS)", None, None, JYM_REASON_UNCOVERED),
    ("mscw", "冒险岛经典世界(CW)", None, None, JYM_REASON_UNCOVERED),
    ("wowf", "魔兽世界:无限", None, None, JYM_REASON_UNCOVERED),
    ("ro3", "仙境传说3", None, None, JYM_REASON_UNCOVERED),
    ("lom", "诡秘之主", None, None, JYM_REASON_UNCOVERED),
    ("bdo", "黑色沙漠", None, None, JYM_REASON_UNCOVERED),
    ("la", "命运方舟", None, None, JYM_REASON_UNCOVERED),
];

fn static_map_of(game_code: &str) -> Option<(String, Option<String>)> {
    JYM_GAME_MAP
        .iter()
        .find(|(c, _, _, _, _)| *c == game_code)
        .and_then(|(_, _, aid, mth, _)| aid.map(|a| (a.to_string(), mth.map(|m| m.to_string()))))
}

fn static_reason_of(game_code: &str) -> String {
    JYM_GAME_MAP
        .iter()
        .find(|(c, _, _, _, _)| *c == game_code)
        .map(|(_, _, _, _, r)| r.to_string())
        .unwrap_or_else(|| "该游戏未在交易猫覆盖清单中".to_string())
}

/// 单条行情条目（第三方参考价，绝不等同于到账价）
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JymMarketItem {
    pub title: String,
    pub subtitle: Option<String>,
    /// Steam 饰品的 market hash name（仅饰品类有；国服游戏通常无）
    pub market_hash: Option<String>,
    pub min_price: Option<f64>,
    pub sale_count: Option<i64>,
    pub image_url: Option<String>,
}

/// 某游戏的行情视图。status ∈ {ok / no_credential / no_game_map / unavailable}。
/// ★ is_reference_only 永远为 true：本面板只作参考，绝不参与任何到账计算。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JymMarketView {
    pub game_code: String,
    pub status: String,
    pub message: String,
    pub source: String,
    pub is_reference_only: bool,
    pub app_id: Option<String>,
    pub items: Vec<JymMarketItem>,
    pub as_of_ms: i64,
}

/// 覆盖清单条目（面板用来展示「哪些有源、哪些没有、没有的原因」）
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JymCoverage {
    pub game_code: String,
    pub game_name: String,
    pub has_app_id: bool,
    pub reason: String,
}

/// 配置状态（面板用来提示「还差什么」）
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JymConfigStatus {
    pub has_credential: bool,
    /// 用户在 jym_game_map 里手动补的映射（game_code 列表）
    pub mapped_games: Vec<String>,
    pub coverage_total: usize,
    /// 有 app_id 的来源数（静态表 + 用户映射去重）
    pub coverage_covered: usize,
}

/// 用户补映射的请求
#[derive(Debug, Clone, Deserialize)]
pub struct SetGameMapReq {
    pub game_code: String,
    pub app_id: String,
    pub method: Option<String>,
    pub enabled: Option<bool>,
    pub note: Option<String>,
}

fn json_num_to_f64(v: &serde_json::Value) -> Option<f64> {
    match v {
        serde_json::Value::Number(n) => n.as_f64(),
        serde_json::Value::String(s) => s.trim().parse::<f64>().ok(),
        _ => None,
    }
}

fn json_num_to_i64(v: &serde_json::Value) -> Option<i64> {
    match v {
        serde_json::Value::Number(n) => n.as_i64().or_else(|| n.as_f64().map(|f| f as i64)),
        serde_json::Value::String(s) => s
            .trim()
            .parse::<i64>()
            .ok()
            .or_else(|| s.trim().parse::<f64>().ok().map(|f| f as i64)),
        _ => None,
    }
}

/// 从开放平台响应里解析行情条目。
/// 兼容几种外包裹：list / data.list / result.list / items；
/// 兼容字段别名：name↔title、shortName↔subTitle、minPrice↔price、imageUrl↔picUrl。
/// ★ 纯函数，可离线单测；解析不出就返回空数组，绝不编。
pub fn parse_jym_items(json: &serde_json::Value) -> Vec<JymMarketItem> {
    let list = json
        .get("list")
        .or_else(|| json.get("data").and_then(|d| d.get("list")))
        .or_else(|| json.get("result").and_then(|d| d.get("list")))
        .or_else(|| json.get("items"))
        .and_then(|v| v.as_array());
    let Some(list) = list else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for it in list {
        let title = it
            .get("name")
            .or_else(|| it.get("title"))
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        if title.is_empty() {
            continue;
        }
        let subtitle = it
            .get("shortName")
            .or_else(|| it.get("subTitle"))
            .and_then(|v| v.as_str())
            .map(|s| s.to_string());
        let market_hash = it
            .get("marketHashName")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string());
        let min_price = it
            .get("minPrice")
            .or_else(|| it.get("price"))
            .and_then(json_num_to_f64);
        let sale_count = it.get("saleCount").and_then(json_num_to_i64);
        let image_url = it
            .get("imageUrl")
            .or_else(|| it.get("picUrl"))
            .and_then(|v| v.as_str())
            .map(|s| s.to_string());
        out.push(JymMarketItem {
            title,
            subtitle,
            market_hash,
            min_price,
            sale_count,
            image_url,
        });
    }
    out
}

/// 取某 game_code 下第一条凭证的明文（account=app_key, password=app_secret）。
/// 仅用于在调用当场算签名，明文即弃、不落日志、不返前端。
fn read_credential(conn: &Connection) -> Result<(String, String), String> {
    crate::core::credential::get_plaintext(conn, "jym")
}

fn read_game_map(conn: &Connection, game_code: &str) -> Option<(String, Option<String>)> {
    conn.query_row(
        "SELECT app_id, method FROM jym_game_map WHERE game_code = ?1 AND enabled = 1",
        rusqlite::params![game_code],
        |r| Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?)),
    )
    .ok()
}

fn read_all_game_maps(conn: &Connection) -> Vec<String> {
    let mut stmt = match conn.prepare("SELECT game_code FROM jym_game_map WHERE enabled = 1 ORDER BY game_code")
    {
        Ok(s) => s,
        Err(_) => return Vec::new(),
    };
    let rows = match stmt.query_map([], |r| r.get::<_, String>(0)) {
        Ok(rs) => rs,
        Err(_) => return Vec::new(),
    };
    rows.filter_map(|r| r.ok()).collect()
}

/// 发只读行情请求（先过 SSRF 守卫，再 POST 表单，再解析 JSON）。
/// 这是内部实现；jym_call 用固定网关 JYM_GATEWAY 调它，便于单测把网关换成非法地址验证守卫。
fn jym_call_to(
    gateway: &str,
    method: &str,
    biz_params: &[(String, String)],
    app_key: &str,
    app_secret: &str,
) -> Result<serde_json::Value, String> {
    // ★ SSRF 防护：网关必须是公网 http(s)，本机/内网一律拒绝（复用 web 的守卫）
    crate::core::web::is_public_http(gateway).map_err(|e| format!("网关地址不合规: {}", e))?;

    let mut params: Vec<(String, String)> = vec![
        ("app_key".to_string(), app_key.to_string()),
        ("method".to_string(), method.to_string()),
        ("timestamp".to_string(), now_timestamp()),
        ("format".to_string(), "json".to_string()),
        ("v".to_string(), "2.0".to_string()),
        ("sign_method".to_string(), "md5".to_string()),
    ];
    for (k, v) in biz_params {
        params.push((k.clone(), v.clone()));
    }
    let sign = sign_top(&params, app_secret);
    params.push(("sign".to_string(), sign));

    let client = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(15))
        .user_agent("BrickDeck/4.60 (jym read-only reference)")
        .build()
        .map_err(|e| format!("HTTP 客户端构建失败: {}", e))?;
    let body = to_form_body(&params);
    let resp = client
        .post(gateway)
        .header("Content-Type", "application/x-www-form-urlencoded")
        .body(body)
        .send()
        .map_err(|e| format!("调用交易猫网关失败: {}", http_err_msg(&e)))?;
    let body = resp
        .text()
        .map_err(|e| format!("读取响应失败: {}", e))?;
    serde_json::from_str(&body).map_err(|e| {
        format!(
            "响应不是合法 JSON: {}（原始前 200 字：{}）",
            e,
            &body.chars().take(200).collect::<String>()
        )
    })
}

/// 公开入口：用固定网关发只读行情请求。
pub fn jym_call(
    method: &str,
    biz_params: &[(String, String)],
    app_key: &str,
    app_secret: &str,
) -> Result<serde_json::Value, String> {
    jym_call_to(JYM_GATEWAY, method, biz_params, app_key, app_secret)
}

/// 取某游戏的只读市场参考。绝不在任何分支里编造价格。
pub fn fetch_market(conn: &Connection, game_code: &str) -> Result<JymMarketView, String> {
    let base = JymMarketView {
        game_code: game_code.to_string(),
        status: "unavailable".to_string(),
        message: String::new(),
        source: "jym".to_string(),
        is_reference_only: true,
        app_id: None,
        items: Vec::new(),
        as_of_ms: now_ms(),
    };

    // 1) 凭证
    let (app_key, app_secret) = match read_credential(conn) {
        Ok(v) => v,
        Err(_) => {
            let mut b = base.clone();
            b.status = "no_credential".to_string();
            b.message = "未配置交易猫凭证（app_key / app_secret）。请在「🔐 账号凭证」新增 game_code=jym 的凭证后再用本面板。".to_string();
            return Ok(b);
        }
    };

    // 2) 映射：先查用户补的 jym_game_map，再查静态诚实覆盖表
    let (app_id, method) = match read_game_map(conn, game_code) {
        Some(m) => m,
        None => match static_map_of(game_code) {
            Some(m) => m,
            None => {
                let mut b = base.clone();
                b.status = "no_game_map".to_string();
                b.message = static_reason_of(game_code);
                return Ok(b);
            }
        },
    };

    // 3) 调只读行情（失败也如实说，绝不编价写 0）
    let biz = vec![
        ("appId".to_string(), app_id.clone()),
        ("page".to_string(), "1".to_string()),
        ("limit".to_string(), "20".to_string()),
    ];
    let method = method.unwrap_or_else(|| JYM_METHOD_GOODS_LIST.to_string());
    let json = match jym_call(&method, &biz, &app_key, &app_secret) {
        Ok(j) => j,
        Err(e) => {
            let mut b = base.clone();
            b.app_id = Some(app_id.clone());
            b.status = "unavailable".to_string();
            b.message = format!("调用交易猫只读行情失败: {}", e);
            return Ok(b);
        }
    };

    let items = parse_jym_items(&json);
    let mut b = base.clone();
    b.app_id = Some(app_id.clone());
    b.items = items;
    b.status = "ok".to_string();
    b.message = "取自交易猫开放平台只读行情（第三方参考价，仅供参考，绝不参与到账计算）".to_string();
    Ok(b)
}

/// 配置状态。
pub fn jym_config_status(conn: &Connection) -> Result<JymConfigStatus, String> {
    let has_credential = read_credential(conn).is_ok();
    let mapped = read_all_game_maps(conn);
    let coverage_covered = JYM_GAME_MAP
        .iter()
        .filter(|(c, _, aid, _, _)| aid.is_some() || mapped.iter().any(|m| m == c))
        .count();
    Ok(JymConfigStatus {
        has_credential,
        mapped_games: mapped,
        coverage_total: JYM_GAME_MAP.len(),
        coverage_covered,
    })
}

/// 用户补一条游戏→appId 映射（供后续真实调只读行情；当前 16 款国服无覆盖，由用户自行判断可用性）。
pub fn jym_set_game_map(conn: &Connection, req: SetGameMapReq) -> Result<(), String> {
    let game_code = req.game_code.trim();
    if game_code.is_empty()
        || game_code.chars().count() > 16
        || !game_code
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_')
    {
        return Err("game_code 只能是 1~16 位字母数字下划线".into());
    }
    let app_id = req.app_id.trim();
    if app_id.is_empty() {
        return Err("app_id 不能为空".into());
    }
    let enabled = req.enabled.unwrap_or(true);
    let method = req.method.as_deref().unwrap_or("").trim();
    let note = req.note.as_deref().unwrap_or("").trim();
    conn.execute(
        "INSERT INTO jym_game_map (game_code, app_id, method, enabled, note, updated_at) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6) \
         ON CONFLICT(game_code) DO UPDATE SET \
            app_id=excluded.app_id, method=excluded.method, enabled=excluded.enabled, \
            note=excluded.note, updated_at=excluded.updated_at",
        rusqlite::params![
            game_code,
            app_id,
            method,
            enabled as i64,
            note,
            now_ms().to_string()
        ],
    )
    .map_err(|e| format!("写入游戏映射失败: {}", e))?;
    Ok(())
}

/// 诚实覆盖清单（面板展示用）。
pub fn jym_coverage() -> Vec<JymCoverage> {
    JYM_GAME_MAP
        .iter()
        .map(|(c, n, aid, _, r)| JymCoverage {
            game_code: c.to_string(),
            game_name: n.to_string(),
            has_app_id: aid.is_some(),
            reason: r.to_string(),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusqlite::Connection;

    fn tmp_db() -> Connection {
        let conn = Connection::open_in_memory().expect("内存库应可建");
        conn.execute_batch(
            "CREATE TABLE credentials (\
                id INTEGER PRIMARY KEY AUTOINCREMENT, \
                game_code TEXT NOT NULL, \
                label TEXT NOT NULL DEFAULT '', \
                cipher BLOB NOT NULL, \
                created_at TEXT NOT NULL, \
                updated_at TEXT NOT NULL, \
                UNIQUE (game_code, label))",
        )
        .unwrap();
        conn.execute_batch(
            "CREATE TABLE jym_game_map (\
                game_code TEXT PRIMARY KEY, \
                app_id TEXT NOT NULL, \
                method TEXT NOT NULL DEFAULT '', \
                enabled INTEGER NOT NULL DEFAULT 1, \
                note TEXT NOT NULL DEFAULT '', \
                updated_at TEXT NOT NULL)",
        )
        .unwrap();
        conn
    }

    // ── MD5 标准测试向量（RFC 1321）──
    #[test]
    fn md5_空串() {
        assert_eq!(
            md5_hex(b""),
            "D41D8CD98F00B204E9800998ECF8427E",
            "RFC 1321 向量 1"
        );
    }

    #[test]
    fn md5_abc() {
        assert_eq!(
            md5_hex(b"abc"),
            "900150983CD24FB0D6963F7D28E17F72",
            "RFC 1321 向量 2"
        );
    }

    #[test]
    fn md5_message_digest() {
        assert_eq!(
            md5_hex(b"message digest"),
            "F96B697D7CB7938D525A2F31AAF161D0",
            "RFC 1321 向量 3"
        );
    }

    #[test]
    fn md5_全字母表() {
        assert_eq!(
            md5_hex(b"abcdefghijklmnopqrstuvwxyz"),
            "C3FCD3D76192E4007DFB496CCA67E13B",
            "RFC 1321 向量 4"
        );
    }

    #[test]
    fn md5_经典长串向量() {
        // 经典测试向量（广泛引用）：The quick brown fox jumps over the lazy dog
        assert_eq!(
            md5_hex(b"The quick brown fox jumps over the lazy dog"),
            "9E107D9D372BB6826BD81D3542A419D6"
        );
    }

    // ── 签名 ──
    #[test]
    fn sign_top_是32位大写十六进制且稳定() {
        let params: Vec<(String, String)> = vec![
            ("method".into(), "demo".into()),
            ("app_key".into(), "k".into()),
            ("timestamp".into(), "2026-10-09 12:00:00".into()),
        ];
        let s1 = sign_top(&params, "secret");
        let s2 = sign_top(&params, "secret");
        assert_eq!(s1, s2, "同输入签名必须稳定（幂等）");
        assert_eq!(s1.len(), 32, "MD5 大写十六进制应 32 位");
        assert!(s1.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit()));
    }

    #[test]
    fn sign_top_参数乱序结果一致() {
        // TOP 签名要求按 key 排序，所以入参顺序不应影响签名
        let a: Vec<(String, String)> = vec![
            ("app_key".into(), "k".into()),
            ("method".into(), "demo".into()),
            ("v".into(), "2.0".into()),
        ];
        let mut b = a.clone();
        b.reverse();
        assert_eq!(sign_top(&a, "s"), sign_top(&b, "s"), "参数顺序不影响签名");
    }

    #[test]
    fn sign_top_secret不同签名不同() {
        let params: Vec<(String, String)> = vec![("k".into(), "v".into())];
        assert_ne!(sign_top(&params, "s1"), sign_top(&params, "s2"), "secret 改变签名必须变");
    }

    #[test]
    fn form_encode_空格转加号且特殊字符转义() {
        assert_eq!(form_encode("a b"), "a+b", "空格必须转成 +");
        assert_eq!(form_encode("k&v=1"), "k%26v%3D1", "&= 必须百分号转义");
        assert_eq!(form_encode("app_key"), "app_key");
        assert_eq!(form_encode("2026-10-09 12:00:00"), "2026-10-09+12%3A00%3A00");
    }

    #[test]
    fn to_form_body_按key_value拼接() {
        let params: Vec<(String, String)> = vec![
            ("method".into(), "demo".into()),
            ("timestamp".into(), "2026-10-09 12:00:00".into()),
        ];
        assert_eq!(
            to_form_body(&params),
            "method=demo&timestamp=2026-10-09+12%3A00%3A00"
        );
    }

    #[test]
    fn sign_top_与手工拼接结果一致() {
        // 手工拼：secret + 排序后 keyvalue + secret，再 MD5 大写
        let params: Vec<(String, String)> = vec![
            ("b".into(), "2".into()),
            ("a".into(), "1".into()),
        ];
        let expected = md5_hex(b"s1a1b2s1");
        assert_eq!(sign_top(&params, "s1"), expected);
    }

    // ── SSRF 守卫 ──
    #[test]
    fn jym_call_拒绝本机网关() {
        let r = jym_call_to(
            "http://127.0.0.1/x",
            "demo",
            &[],
            "app_key",
            "app_secret",
        );
        assert!(r.is_err(), "本机网关必须被 SSRF 守卫拦下，不应发出请求");
        let e = r.unwrap_err();
        assert!(e.contains("本机") || e.contains("内网"), "拒绝原因应点明 SSRF：{}", e);
    }

    #[test]
    fn jym_call_拒绝非http协议() {
        let r = jym_call_to("ftp://example.com/x", "demo", &[], "k", "s");
        assert!(r.is_err());
    }

    // ── 解析 ──
    #[test]
    fn parse_jym_items_解析apiId68354形态() {
        // 交易猫开放平台 apiId 68354「商品列表」实测响应形态（字段含 Steam 饰品特有 marketHashName）
        let json: serde_json::Value = serde_json::from_str(
            r#"{
              "list": [
                {"name":"★ StatTrak™ 匕首", "shortName":"刀", "marketHashName":"★ StatTrak™ Knife", "minPrice":12.5, "saleCount":33, "subsidyPrice":11.0, "imageUrl":"https://img.example/1.png"},
                {"name":"普通手套", "shortName":"手套", "marketHashName":"Glove", "minPrice":3.2, "saleCount":7, "imageUrl":"https://img.example/2.png"}
              ]
            }"#,
        )
        .unwrap();
        let items = parse_jym_items(&json);
        assert_eq!(items.len(), 2, "应解析出 2 条");
        assert_eq!(items[0].title, "★ StatTrak™ 匕首");
        assert_eq!(items[0].subtitle.as_deref(), Some("刀"));
        assert_eq!(items[0].market_hash.as_deref(), Some("★ StatTrak™ Knife"));
        assert_eq!(items[0].min_price, Some(12.5));
        assert_eq!(items[0].sale_count, Some(33));
        assert_eq!(items[0].image_url.as_deref(), Some("https://img.example/1.png"));
        assert_eq!(items[1].min_price, Some(3.2));
    }

    #[test]
    fn parse_jym_items_兼容data_list与别名() {
        let json: serde_json::Value = serde_json::from_str(
            r#"{"data":{"list":[{"title":"甲","price":"9.99","picUrl":"https://x/y.png","saleCount":"5"}]}}"#,
        )
        .unwrap();
        let items = parse_jym_items(&json);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].title, "甲");
        assert_eq!(items[0].min_price, Some(9.99), "price 字符串也要认");
        assert_eq!(items[0].sale_count, Some(5), "saleCount 字符串也要认");
        assert_eq!(items[0].image_url.as_deref(), Some("https://x/y.png"));
    }

    #[test]
    fn parse_jym_items_没有列表就空() {
        assert!(parse_jym_items(&serde_json::json!({"code": 500, "msg": "err"})).is_empty());
        assert!(parse_jym_items(&serde_json::Value::Null).is_empty());
        assert!(parse_jym_items(&serde_json::json!("not an object")).is_empty());
    }

    // ── fetch_market 诚实分支（离线，不碰网络）──
    #[test]
    fn fetch_market_无凭证返回no_credential() {
        let conn = tmp_db();
        let v = fetch_market(&conn, "zsx").unwrap();
        assert_eq!(v.status, "no_credential");
        assert!(v.items.is_empty(), "没凭证就绝不该有行情");
        assert!(v.is_reference_only);
        assert!(!v.message.is_empty());
    }

    #[test]
    fn fetch_market_有凭证但无映射返回no_game_map() {
        let conn = tmp_db();
        // 写一条 jym 凭证（app_key=account, app_secret=password）
        crate::core::credential::upsert(&conn, "jym", "交易猫主号", "my_app_key", "my_app_secret")
            .unwrap();
        let v = fetch_market(&conn, "zsx").unwrap();
        assert_eq!(v.status, "no_game_map", "国服游戏无 appId，应如实说未覆盖");
        assert!(v.items.is_empty(), "没映射就绝不该编造行情");
        assert!(v.message.contains("appId"), "原因应点明无对应 appId：{}", v.message);
    }

    #[test]
    #[ignore = "联网测试：有映射时发起真实调用，平时门禁不跑（离线会 unavailable 但不编价）"]
    fn fetch_market_有映射时走真实调用且离线失败不编价() {
        // 这条用例会真正去打网络（离线环境连不上 → unavailable），用来证明：
        // 有映射时确实发起调用、但任何失败都如实 unavailable，绝不写假价。
        let conn = tmp_db();
        crate::core::credential::upsert(&conn, "jym", "交易猫主号", "my_app_key", "my_app_secret")
            .unwrap();
        // 手动补一个（明显是占位、不会被交易猫识别的）映射，仅验证调用路径不编价
        jym_set_game_map(
            &conn,
            SetGameMapReq {
                game_code: "zsx".to_string(),
                app_id: "730".to_string(), // Steam 饰品的 appId，纯占位验证
                method: Some("qimen.alibaba.jiaoyimao.item.list".to_string()),
                enabled: Some(true),
                note: Some("占位验证".to_string()),
            },
        )
        .unwrap();
        let v = fetch_market(&conn, "zsx").unwrap();
        assert_eq!(v.app_id.as_deref(), Some("730"));
        // 离线必失败 → unavailable；线上若成功才是 ok。无论如何 items 不会是凭空编的。
        assert!(v.status == "unavailable" || v.status == "ok");
        if v.status == "unavailable" {
            assert!(v.items.is_empty(), "调用失败就空着，绝不编价");
        }
    }

    // ── 覆盖清单诚实性 ──
    #[test]
    fn 覆盖清单覆盖全部21款且全部未覆盖有原因() {
        let cov = jym_coverage();
        assert_eq!(cov.len(), 21, "应覆盖全部 21 款（v4.74.0 新增 wowf/ro3/lom/bdo/la）");
        let codes: Vec<&str> = cov.iter().map(|c| c.game_code.as_str()).collect();
        for expect in [
            "zsx", "dnf", "ms", "aion2", "poe2", "tli", "mhxy", "wow", "nh", "jx3", "d4", "dhxy2",
            "tx3", "aion2g", "msg", "mscw", "wowf", "ro3", "lom", "bdo", "la",
        ] {
            assert!(codes.contains(&expect), "覆盖清单缺 {}", expect);
        }
        for c in &cov {
            assert!(!c.game_name.is_empty());
            assert!(!c.has_app_id, "{} 当前不应有 appId（诚实标未覆盖）", c.game_code);
            assert!(!c.reason.is_empty(), "{} 未覆盖必须写明原因", c.game_code);
        }
    }

    #[test]
    fn 配置状态正确反映凭证与映射() {
        let conn = tmp_db();
        let s0 = jym_config_status(&conn).unwrap();
        assert!(!s0.has_credential);
        assert!(s0.mapped_games.is_empty());
        assert_eq!(s0.coverage_total, 21);

        crate::core::credential::upsert(&conn, "jym", "主号", "k", "s").unwrap();
        jym_set_game_map(
            &conn,
            SetGameMapReq {
                game_code: "zsx".to_string(),
                app_id: "730".to_string(),
                method: None,
                enabled: Some(true),
                note: None,
            },
        )
        .unwrap();
        let s1 = jym_config_status(&conn).unwrap();
        assert!(s1.has_credential);
        assert_eq!(s1.mapped_games, vec!["zsx".to_string()]);
        assert_eq!(s1.coverage_covered, 1);
    }

    #[test]
    fn 设映射校验拒绝非法game_code与空app_id() {
        let conn = tmp_db();
        assert!(jym_set_game_map(
            &conn,
            SetGameMapReq {
                game_code: "zsx-1".to_string(),
                app_id: "730".to_string(),
                method: None,
                enabled: None,
                note: None,
            }
        )
        .is_err());
        assert!(jym_set_game_map(
            &conn,
            SetGameMapReq {
                game_code: "zsx".to_string(),
                app_id: "   ".to_string(),
                method: None,
                enabled: None,
                note: None,
            }
        )
        .is_err());
    }

    // ── 线上真实调用验证（显式 --ignored 才跑：走真实网络，平时门禁不跑）──
    #[test]
    #[ignore = "联网测试：需真实交易猫凭证，平时门禁不跑"]
    fn 线上真实调只读行情() {
        let conn = tmp_db();
        // 跑 --ignored 时才执行；需先在凭证里配好真实 app_key/app_secret 与游戏映射
        crate::core::credential::upsert(&conn, "jym", "主号", "REAL_APP_KEY", "REAL_APP_SECRET")
            .unwrap();
        jym_set_game_map(
            &conn,
            SetGameMapReq {
                game_code: "zsx".to_string(),
                app_id: "REAL_APP_ID".to_string(),
                method: Some("qimen.alibaba.jiaoyimao.item.list".to_string()),
                enabled: Some(true),
                note: None,
            },
        )
        .unwrap();
        let v = fetch_market(&conn, "zsx").unwrap();
        println!("[jym] status={} items={} msg={}", v.status, v.items.len(), v.message);
        assert!(v.is_reference_only);
    }
}
