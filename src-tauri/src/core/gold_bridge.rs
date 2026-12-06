//! 把「金价行情」接进「汇率」这条链 —— 采集到的公开挂牌价 → exchange_rates。
//!
//! # 为什么必须有这一环（v4.117.0）
//!
//! 真库实测（2026-10-28 只读探针）：
//!   · `gold_snapshot` = 0 条、`exchange_rates` = 0 条；
//!   · `account_health_daily` 有 308 行，但**最近 5 天 `revenue_cents` 全是 0**。
//!
//! 也就是说：打卡在发生（`task_completions` 497 条）、日健康在算（308 行），
//! 唯独「银两 → 人民币」这一步没有汇率可乘，于是收益永远折不出来。
//! 而 DD373 的公开游戏币页上就摆着 `1元=1.5625万银`（2026-10-28 实测）——
//! 数据一直采得到，只是**从没接到收益链上**。本模块就是那根线。
//!
//! # 四条不撒谎的规矩
//!
//! 1. **来源必须如实标注**：写进去的行是 `source='dd373_market'` +
//!    `confidence='reference'`，绝不冒充 `user_input` / `confirmed`。
//!    平台挂牌价 ≠ 本人成交价，把前者标成后者就是数据造假。
//! 2. **单位对不上就不写**：页面写「万金」「万银」还好办（量级前缀可解析），
//!    但 `火炬之光` / `流放之路` 的页面写的是「1元=1325.1454 **个**」——
//!    「个」到底是本作的哪种币，页面没说，那就**不猜**，标 skip 并写明原因。
//! 3. **页面单位折算出的币种必须与本作 `base_currency` 一致**才算 auto。
//!    例如冒险岛页写「万金」而本作币种是 `meso`（枫币），两边叫法对不上 → skip。
//!    宁可少写 3 款，也不要给一款游戏挂一个口径不明的汇率。
//! 4. **不覆盖用户手填的价**：库里 24 小时内已有 `user_input` 的价时，
//!    这一款降级为 skip 并说明「有新近手填价」。汇率是折算的唯一尺子，
//!    悄悄用一个市场参考价盖掉用户自己核过的成交价，等于把他记的账改掉。

use rusqlite::Connection;
use serde::{Deserialize, Serialize};

use crate::core::gold_source::GoldQuote;

/// 写库时使用的来源标识（与 `exchange_rates.source` 的既有取值并列）
pub const SOURCE_MARKET: &str = "dd373_market";
/// 置信度：参考价。**不是** `confirmed` —— 见文件头第 1 条
pub const CONFIDENCE_REFERENCE: &str = "reference";
/// 平台名（写进 `exchange_rates.platform`）
pub const PLATFORM_NAME: &str = "DD373";

/// 库里已有 `user_input` 的价、且比这个小时数更新时，不自动覆盖。
pub const USER_RATE_GUARD_HOURS: f64 = 24.0;

/// 同源行情的最小写入间隔（小时）。一小时内重复点「写入」不产生垃圾行。
pub const SAME_SOURCE_DEDUPE_HOURS: f64 = 1.0;

/// 页面币词 → 本作 currency_code 的白名单。
///
/// ★ 为什么是白名单而不是「随便抓个中文词」：`parse_dd373` 那侧必须宽（否则漏采），
///   但**写进汇率**这一侧必须窄 —— 写错了会让所有收益折算差几个数量级，
///   而且不报错、看不出来。名单里每个词都是实测页面上出现的原文
///   （2026-10-28 逐页核对，见 DEVLOG v4.117.0）。
pub const UNIT_WHITELIST: &[(&str, &str)] = &[
    ("银", "silver"),
    ("金", "gold"),
    ("金币", "gold"),
    ("铜钱", "coin"),
    ("基纳", "kina"),
];

/// 把一个状态行交给前端
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BridgeRow {
    /// 本应用游戏 code（可能为空：阵容外页面）
    pub game_code: String,
    pub game_name: String,
    /// 库里对应的 games.id（找不到为 None）
    pub game_id: Option<i64>,
    /// 推导出的币种（None = 没认出来）
    pub currency_code: Option<String>,
    /// 页面单位原文（"万银" / "金" / "个"）
    pub unit_raw: Option<String>,
    /// 单位里的量级倍数（万 = 1e4、亿 = 1e8、无前缀 = 1）
    pub scale: f64,
    /// 1 元 = N 平台单位（页面原文比例）
    pub platform_per_yuan: Option<f64>,
    /// 推导值：每 1 个**基础单位**多少分。前端只用于展示，落库时后端重算
    pub cents_per_unit: Option<f64>,
    /// auto | skip
    pub status: String,
    /// 为什么 auto / 为什么 skip（skip 必须写清原因，空字符串视为不合格）
    pub reason: String,
    /// 库里该 (game, currency) 最新一条汇率
    pub existing: Option<ExistingRate>,
    /// 与 existing 的偏差百分比（正 = 本次更贵）。没有 existing 时 None
    pub delta_pct: Option<f64>,
    /// 页面地址（想自己核对时点得开）
    pub source_url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExistingRate {
    pub cents_per_unit: f64,
    pub units_per_yuan: Option<f64>,
    pub source: String,
    pub confidence: String,
    pub observed_at: i64,
    /// 距现在多少小时（负数视为 0）
    pub age_hours: f64,
}

/// 预览结果：行 + 采集时刻
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BridgePreview {
    pub rows: Vec<BridgeRow>,
    pub auto_count: usize,
    pub skip_count: usize,
    /// 采集时刻（Unix 毫秒）。写库时用它当 `observed_at`
    pub as_of_ms: i64,
}

/// 写入结果
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BridgeApplyResult {
    pub written: usize,
    pub skipped: usize,
    /// 本次写入后被重算的 (账号, 日期) 组合数
    pub recomputed_days: usize,
    /// 每款一句话（写给界面直接展示，不让前端自己编）
    pub details: Vec<String>,
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// 拆单位：量级前缀倍数 + 核心币词。
///
/// `"万银"` → (1e4, "银")；`"亿金"` → (1e8, "金")；`"金币"` → (1.0, "金币")；`"个"` → (1.0, "个")
pub fn split_unit(unit: &str) -> (f64, String) {
    let mut scale = 1.0f64;
    let mut rest = unit.trim();
    // 只看开头连续的量级字符，避免把「万金币」里的「金」当量级
    while let Some(ch) = rest.chars().next() {
        match ch {
            '万' => {
                scale *= 1e4;
                rest = &rest[ch.len_utf8()..];
            }
            '亿' => {
                scale *= 1e8;
                rest = &rest[ch.len_utf8()..];
            }
            _ => break,
        }
    }
    (scale, rest.to_string())
}

/// 页面币词 → 本作 currency_code（不在白名单返回 None）
pub fn currency_for_word(word: &str) -> Option<&'static str> {
    UNIT_WHITELIST
        .iter()
        .find(|(w, _)| *w == word)
        .map(|(_, c)| *c)
}

/// 「1 元 = N 平台单位」+ 单位 → 「每 1 基础单位多少分」。
///
/// 例：`1元=1.5625万银` → 1 元 = 15625 银两 → 100 / 15625 = 0.0064 分/银两。
/// 返回 None 表示算不出来（比例非正 / 非有限数）——**绝不返回 0 充数**。
pub fn cents_per_base_unit(platform_per_yuan: f64, scale: f64) -> Option<f64> {
    if !platform_per_yuan.is_finite() || platform_per_yuan <= 0.0 {
        return None;
    }
    if !scale.is_finite() || scale <= 0.0 {
        return None;
    }
    let base_per_yuan = platform_per_yuan * scale;
    if base_per_yuan <= 0.0 {
        return None;
    }
    let cents = 100.0 / base_per_yuan;
    if cents.is_finite() && cents > 0.0 {
        Some(cents)
    } else {
        None
    }
}

/// 查某游戏某币种最新一条汇率（只读）
fn existing_rate(conn: &Connection, game_id: i64, currency_code: &str) -> Option<ExistingRate> {
    let now = now_ms();
    conn.query_row(
        "SELECT cents_per_unit, units_per_yuan, source, confidence, observed_at
           FROM exchange_rates
          WHERE game_id=?1 AND currency_code=?2
          ORDER BY observed_at DESC LIMIT 1",
        rusqlite::params![game_id, currency_code],
        |r| {
            let observed: i64 = r.get(4)?;
            let age = ((now - observed) as f64 / 3_600_000.0).max(0.0);
            Ok(ExistingRate {
                cents_per_unit: r.get(0)?,
                units_per_yuan: r.get(1)?,
                source: r.get(2)?,
                confidence: r.get(3)?,
                observed_at: observed,
                age_hours: age,
            })
        },
    )
    .ok()
}

/// 按游戏 code 查 games.id
fn game_id_of(conn: &Connection, code: &str) -> Option<(i64, String)> {
    if code.trim().is_empty() {
        return None;
    }
    conn.query_row(
        "SELECT id, COALESCE(base_currency,'') FROM games WHERE code=?1",
        [code],
        |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)),
    )
    .ok()
}

/// 把一批采集结果整理成「可写入 / 不可写入」两堆。
///
/// 纯函数性质：只读库（查已有汇率），不写任何东西。前端拿到它直接渲染表格。
pub fn preview(conn: &Connection, quotes: &[GoldQuote]) -> Result<BridgePreview, String> {
    let mut rows = Vec::with_capacity(quotes.len());
    let mut auto_count = 0usize;
    let mut skip_count = 0usize;

    for q in quotes {
        let unit_raw = q.currency_unit.clone();
        let (scale, word) = unit_raw
            .as_deref()
            .map(split_unit)
            .unwrap_or((1.0, String::new()));

        // 比例：优先 currency_per_yuan；缺了用 yuan_per_currency 反推。
        // ★ 反推也要如实：两者都在但互相打架时按 currency_per_yuan 走（页面主动写的那个），
        //   并把差异写进 reason，让用户自己判断。
        let platform_per_yuan = match (q.currency_per_yuan, q.yuan_per_currency) {
            (Some(up), _) => Some(up),
            (None, Some(pu)) if pu.is_finite() && pu > 0.0 => Some(1.0 / pu),
            _ => None,
        };

        let cents = platform_per_yuan.and_then(|up| cents_per_base_unit(up, scale));

        let (game_id, base_currency) = match game_id_of(conn, &q.game_code) {
            Some((id, bc)) => (Some(id), bc),
            None => (None, String::new()),
        };

        let mut status = "skip".to_string();
        let mut reason = String::new();
        let mut currency_code: Option<String> = None;

        // 判断顺序很重要：先看「有没有数据」，再看「单位认不认得出」，最后看「和本作币种对不对」
        if q.status != "ok" {
            reason = format!(
                "本次没采到有效报价（{}）",
                if q.message.is_empty() {
                    "原因为空"
                } else {
                    q.message.as_str()
                }
            );
        } else if game_id.is_none() {
            reason = if q.game_code.trim().is_empty() {
                "阵容外页面，库里没有对应游戏".to_string()
            } else {
                format!("库里没有 code=`{}` 的游戏，无法挂汇率", q.game_code)
            };
        } else if unit_raw.is_none() {
            reason = "页面没给出币种单位，无法推算".to_string();
        } else if cents.is_none() {
            reason = "页面比例缺失或非正数，推算不出单价".to_string();
        } else {
            match currency_for_word(&word) {
                None => {
                    reason = format!(
                        "页面单位写「{}」，认不出是本作哪种币（不猜）",
                        unit_raw.clone().unwrap_or_default()
                    );
                }
                Some(code) => {
                    currency_code = Some(code.to_string());
                    if !base_currency.is_empty() && base_currency != code {
                        reason = format!(
                            "页面单位折算成 `{}`，但本作币种是 `{}`，对不上就不写",
                            code, base_currency
                        );
                    } else {
                        status = "auto".to_string();
                        reason = format!(
                            "1 元 = {}{} → 每 1 单位 {:.6} 分",
                            fmt_num(platform_per_yuan.unwrap_or(0.0)),
                            unit_raw.clone().unwrap_or_default(),
                            cents.unwrap_or(0.0)
                        );
                    }
                }
            }
        }

        // 已确认可写的，再过两道守卫（不覆盖用户价 / 同源去重由 apply 负责）
        let existing = match (game_id, currency_code.as_deref()) {
            (Some(gid), Some(cc)) => existing_rate(conn, gid, cc),
            _ => None,
        };
        if status == "auto" {
            if let Some(e) = &existing {
                let user_like = e.source == "user_input"
                    || e.source == "platform"
                    || e.source == "currency_trade";
                if user_like && e.age_hours < USER_RATE_GUARD_HOURS {
                    status = "skip".to_string();
                    reason = format!(
                        "库里 {:.1} 小时前有你手填的价（{} 分/单位），不覆盖你的价",
                        e.age_hours, fmt_num(e.cents_per_unit)
                    );
                }
            }
        }

        let delta_pct = match (&existing, cents) {
            (Some(e), Some(c)) if e.cents_per_unit > 0.0 => {
                Some((c - e.cents_per_unit) / e.cents_per_unit * 100.0)
            }
            _ => None,
        };

        if status == "auto" {
            auto_count += 1;
        } else {
            skip_count += 1;
        }

        rows.push(BridgeRow {
            game_code: q.game_code.clone(),
            game_name: q.game_name.clone(),
            game_id,
            currency_code,
            unit_raw,
            scale,
            platform_per_yuan,
            cents_per_unit: cents,
            status,
            reason,
            existing,
            delta_pct,
            source_url: q.source_url.clone(),
        });
    }

    Ok(BridgePreview {
        rows,
        auto_count,
        skip_count,
        as_of_ms: now_ms(),
    })
}

fn fmt_num(v: f64) -> String {
    // 只用于拼中文说明，最多 6 位小数、去掉尾零
    let s = format!("{:.6}", v);
    let s = s.trim_end_matches('0').trim_end_matches('.').to_string();
    if s.is_empty() {
        "0".to_string()
    } else {
        s
    }
}

/// 进程内自增序号：同一毫秒写多行时保证 uuid 不撞 UNIQUE 约束。
static BRIDGE_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

fn unique_market_uuid() -> String {
    let n = BRIDGE_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    format!("mkt-{}-{}", now_ms(), n)
}

/// 真正写入汇率。
///
/// # 为什么参数是 `&[BridgeRow]` 而不是「几个 code」
///
/// 前端要能**逐行勾选**（他只想要其中几款）。但前端的数字**一律不可信**：
/// `cents_per_unit` / `status` 全部在后端**重新推导**一遍，
/// 只把 `game_code`、`unit_raw`、`platform_per_yuan` 当输入。
/// 这样即便前端被改坏，也不可能往库里写一个算错的数量级。
///
/// `picked` = 用户勾选的 game_code 列表。不在列表里的行一律不写。
pub fn apply(
    conn: &Connection,
    rows: &[BridgeRow],
    picked: &[String],
) -> Result<BridgeApplyResult, String> {
    let now = now_ms();
    let tx = conn.unchecked_transaction().map_err(|e| e.to_string())?;
    let mut written = 0usize;
    let mut skipped = 0usize;
    let mut details: Vec<String> = Vec::new();
    let mut games_touched: Vec<i64> = Vec::new();

    for row in rows {
        if !picked.iter().any(|p| p == &row.game_code) {
            skipped += 1;
            continue;
        }
        // ① 后端重新推导币种与单价，绝不信前端传来的 cents_per_unit
        let (scale, word) = row
            .unit_raw
            .as_deref()
            .map(split_unit)
            .unwrap_or((1.0, String::new()));
        let currency = match currency_for_word(&word) {
            Some(c) => c.to_string(),
            None => {
                skipped += 1;
                details.push(format!(
                    "{}：单位「{}」认不出币种，跳过",
                    row.game_name,
                    row.unit_raw.clone().unwrap_or_default()
                ));
                continue;
            }
        };
        let up = match row.platform_per_yuan {
            Some(v) if v.is_finite() && v > 0.0 => v,
            _ => {
                skipped += 1;
                details.push(format!("{}：没有有效比例，跳过", row.game_name));
                continue;
            }
        };
        let cents = match cents_per_base_unit(up, scale) {
            Some(c) => c,
            None => {
                skipped += 1;
                details.push(format!("{}：推算单价失败，跳过", row.game_name));
                continue;
            }
        };
        // ② 游戏必须真实存在，且币种要与本作 base_currency 一致
        let (gid, base) = match game_id_of(&tx, &row.game_code) {
            Some(v) => v,
            None => {
                skipped += 1;
                details.push(format!("{}：库里没有这款游戏，跳过", row.game_name));
                continue;
            }
        };
        if !base.is_empty() && base != currency {
            skipped += 1;
            details.push(format!(
                "{}：币种对不上（页面 `{}` / 本作 `{}`），跳过",
                row.game_name, currency, base
            ));
            continue;
        }
        // ③ 用户手填价保护 + 同源一小时内去重
        if let Some(e) = existing_rate(&tx, gid, &currency) {
            let user_like =
                e.source == "user_input" || e.source == "platform" || e.source == "currency_trade";
            if user_like && e.age_hours < USER_RATE_GUARD_HOURS {
                skipped += 1;
                details.push(format!(
                    "{}：{:.1} 小时前有你手填的价，跳过",
                    row.game_name, e.age_hours
                ));
                continue;
            }
            if e.source == SOURCE_MARKET && e.age_hours < SAME_SOURCE_DEDUPE_HOURS {
                skipped += 1;
                details.push(format!(
                    "{}：{:.1} 小时前刚写过同源行情，跳过",
                    row.game_name, e.age_hours
                ));
                continue;
            }
        }

        let units_per_yuan = 100.0 / cents;
        tx.execute(
            "INSERT INTO exchange_rates
               (uuid, game_id, server_id, currency_code, cents_per_unit, units_per_yuan,
                fee_permille, source, source_note, platform, observed_at, confidence, created_at)
             VALUES (?1,?2,NULL,?3,?4,?5,0,?6,?7,?8,?9,?10,?9)",
            rusqlite::params![
                unique_market_uuid(),
                gid,
                currency,
                cents,
                units_per_yuan,
                SOURCE_MARKET,
                format!(
                    "DD373 公开挂牌价：1 元 = {}{}（自动采集，非本人成交价，仅供折算参考）",
                    fmt_num(up),
                    row.unit_raw.clone().unwrap_or_default()
                ),
                PLATFORM_NAME,
                now,
                CONFIDENCE_REFERENCE,
            ],
        )
        .map_err(|e| format!("写汇率失败（{}）：{}", row.game_name, e))?;
        written += 1;
        if !games_touched.contains(&gid) {
            games_touched.push(gid);
        }
        details.push(format!(
            "{}：写入 {} 分/单位（1 元 = {}{}）",
            row.game_name,
            fmt_num(cents),
            fmt_num(up),
            row.unit_raw.clone().unwrap_or_default()
        ));
    }

    // ④ 写完之后按游戏重算受影响日期的收益 —— 只写不算是白写（v4.56.0 的教训）
    let mut recomputed_days = 0usize;
    for gid in &games_touched {
        match crate::core::health::reconcile_after_rate(&tx, *gid) {
            Ok(n) => recomputed_days += n,
            // 重算失败不能让整笔写入回滚：汇率本身是对的，收益下次打卡还会再算。
            // 但**必须说出来**，不能假装重算过。
            Err(e) => details.push(format!("游戏 {} 的收益重算失败：{}", gid, e)),
        }
    }

    tx.commit().map_err(|e| e.to_string())?;
    Ok(BridgeApplyResult {
        written,
        skipped,
        recomputed_days,
        details,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mem() -> Connection {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch(
            "CREATE TABLE games (id INTEGER PRIMARY KEY, code TEXT UNIQUE, name_cn TEXT,
                                 base_currency TEXT);
             CREATE TABLE exchange_rates (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                uuid TEXT UNIQUE NOT NULL,
                game_id INTEGER NOT NULL,
                server_id INTEGER,
                currency_code TEXT NOT NULL,
                cents_per_unit REAL NOT NULL,
                units_per_yuan REAL,
                fee_permille INTEGER NOT NULL DEFAULT 0,
                source TEXT NOT NULL DEFAULT 'user_input',
                source_note TEXT,
                platform TEXT,
                observed_at INTEGER NOT NULL,
                confidence TEXT NOT NULL DEFAULT 'unconfirmed',
                created_at INTEGER NOT NULL);
             CREATE TABLE account_health_daily (
                account_id INTEGER, date TEXT, revenue_cents INTEGER DEFAULT 0,
                tasks_total INTEGER DEFAULT 0, created_at INTEGER);
             CREATE TABLE task_completions (
                id INTEGER PRIMARY KEY AUTOINCREMENT, account_id INTEGER,
                template_id INTEGER, character_id INTEGER, completed_at INTEGER);
             CREATE TABLE task_templates (
                id INTEGER PRIMARY KEY, game_id INTEGER);
             INSERT INTO games (id, code, name_cn, base_currency) VALUES
                (1,'zsx','诛仙世界','silver'),
                (2,'wow','魔兽世界','gold'),
                (3,'ms','冒险岛怀旧服','meso'),
                (4,'poe2','流放之路2','chaos');",
        )
        .unwrap();
        c
    }

    fn quote(code: &str, name: &str, up: f64, pu: f64, unit: &str) -> GoldQuote {
        GoldQuote {
            game_code: code.to_string(),
            game_name: name.to_string(),
            source: "dd373".to_string(),
            source_url: "https://www.dd373.com/s-x.html".to_string(),
            listed_price_cny: None,
            currency_per_yuan: Some(up),
            yuan_per_currency: Some(pu),
            currency_unit: Some(unit.to_string()),
            status: "ok".to_string(),
            message: String::new(),
            as_of_ms: now_ms(),
        }
    }

    #[test]
    fn 单位拆解_万与亿都算对倍率() {
        assert_eq!(split_unit("万银"), (1e4, "银".to_string()));
        assert_eq!(split_unit("亿金"), (1e8, "金".to_string()));
        assert_eq!(split_unit("金币"), (1.0, "金币".to_string()));
        assert_eq!(split_unit("个"), (1.0, "个".to_string()));
        // 万金币不能把「金」吃了当倍率
        assert_eq!(split_unit("万金币"), (1e4, "金币".to_string()));
    }

    #[test]
    fn 单价推导_1元1点5625万银等于0点0064分() {
        let c = cents_per_base_unit(1.5625, 1e4).unwrap();
        assert!((c - 0.0064).abs() < 1e-12, "实得 {}", c);
        // 1 元 = 100 个 → 1 分/个
        assert!((cents_per_base_unit(100.0, 1.0).unwrap() - 1.0).abs() < 1e-12);
        // 非正 / 非有限一律 None，绝不返回 0 充数
        assert!(cents_per_base_unit(0.0, 1e4).is_none());
        assert!(cents_per_base_unit(-1.0, 1e4).is_none());
        assert!(cents_per_base_unit(f64::NAN, 1e4).is_none());
        assert!(cents_per_base_unit(1.0, 0.0).is_none());
    }

    #[test]
    fn 白名单只认实测出现过的币词_个一律不认() {
        assert_eq!(currency_for_word("银"), Some("silver"));
        assert_eq!(currency_for_word("金币"), Some("gold"));
        assert_eq!(currency_for_word("金"), Some("gold"));
        assert_eq!(currency_for_word("铜钱"), Some("coin"));
        assert_eq!(currency_for_word("基纳"), Some("kina"));
        assert_eq!(currency_for_word("个"), None);
        assert_eq!(currency_for_word(""), None);
    }

    #[test]
    fn 预览_截图实测六款判auto_个与币种不符判skip且写明原因() {
        let c = mem();
        let qs = vec![
            quote("zsx", "诛仙世界", 1.5625, 0.64, "万银"),
            quote("wow", "魔兽世界时光服", 128.4192, 0.0078, "金"),
            quote("ms", "冒险岛怀旧服", 20.421, 0.049, "万金"),
            quote("poe2", "流放之路：降临", 103.0928, 0.0097, "个"),
            quote("dh2", "暗黑2：重制版国服", 1591.6955, 0.0006, "万金"),
        ];
        let p = preview(&c, &qs).unwrap();
        let by = |code: &str| p.rows.iter().find(|r| r.game_code == code).unwrap().clone();
        assert_eq!(by("zsx").status, "auto");
        assert_eq!(by("zsx").currency_code.as_deref(), Some("silver"));
        assert_eq!(by("wow").status, "auto");
        // ms：页面「万金」折算 gold，但本作币种是 meso → 对不上就不写
        assert_eq!(by("ms").status, "skip");
        assert!(by("ms").reason.contains("对不上"), "原因要写清对不上：{}", by("ms").reason);
        // poe2：单位「个」认不出 → 不猜
        assert_eq!(by("poe2").status, "skip");
        assert!(by("poe2").reason.contains("认不出"), "原因要写清认不出：{}", by("poe2").reason);
        // dh2：库里没有这款游戏
        assert_eq!(by("dh2").status, "skip");
        assert_eq!(p.auto_count, 2);
        assert_eq!(p.skip_count, 3);
    }

    #[test]
    fn 预览_采集失败的行一律skip而不是当成0() {
        let c = mem();
        let mut q = quote("zsx", "诛仙世界", 0.0, 0.0, "万银");
        q.status = "unavailable".to_string();
        q.currency_per_yuan = None;
        q.yuan_per_currency = None;
        q.message = "抓取失败: 请求超时".to_string();
        let p = preview(&c, &[q]).unwrap();
        assert_eq!(p.rows[0].status, "skip");
        assert_eq!(p.rows[0].cents_per_unit, None);
        assert!(p.rows[0].reason.contains("请求超时"));
    }

    #[test]
    fn 预览_库里24小时内有手填价时不自动写也不覆盖() {
        let c = mem();
        let now = now_ms();
        c.execute(
            "INSERT INTO exchange_rates (uuid,game_id,currency_code,cents_per_unit,units_per_yuan,
                source,observed_at,confidence,created_at)
             VALUES ('u1',1,'silver',0.0071,14084.5,'user_input',?1,'confirmed',?1)",
            rusqlite::params![now - 3_600_000],
        )
        .unwrap();
        let p = preview(&c, &[quote("zsx", "诛仙世界", 1.5625, 0.64, "万银")]).unwrap();
        let r = &p.rows[0];
        assert_eq!(r.status, "skip");
        assert!(r.reason.contains("手填"), "{}", r.reason);
        // 偏差要算出来给他看：0.0064 vs 0.0071 = -9.86%
        let d = r.delta_pct.unwrap();
        assert!(d < -9.0 && d > -10.5, "实得 {}", d);
    }

    #[test]
    fn 写入只认勾选项_未勾选的不落库() {
        let c = mem();
        let qs = vec![
            quote("zsx", "诛仙世界", 1.5625, 0.64, "万银"),
            quote("wow", "魔兽世界时光服", 128.4192, 0.0078, "金"),
        ];
        let p = preview(&c, &qs).unwrap();
        let res = apply(&c, &p.rows, &["zsx".to_string()]).unwrap();
        assert_eq!(res.written, 1);
        assert_eq!(res.skipped, 1);
        let n: i64 = c
            .query_row("SELECT COUNT(*) FROM exchange_rates", [], |r| r.get(0))
            .unwrap();
        assert_eq!(n, 1);
        let (src, conf): (String, String) = c
            .query_row("SELECT source, confidence FROM exchange_rates", [], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })
            .unwrap();
        // ★ 断言写**字面量**而不是常量：拿常量自比对等于自己证明自己，
        //   把常量改成 confirmed 也照样绿 —— 那正好是这条守卫最该拦住的事。
        assert_eq!(src, "dd373_market");
        assert_eq!(conf, "reference", "绝不冒充 confirmed");
    }

    #[test]
    fn 写入_前端传来的单价不可信_后端重算() {
        let c = mem();
        let p = preview(&c, &[quote("zsx", "诛仙世界", 1.5625, 0.64, "万银")]).unwrap();
        let mut row = p.rows[0].clone();
        // 篡改：前端把单价改成 100 分/单位
        row.cents_per_unit = Some(100.0);
        let res = apply(&c, &[row], &["zsx".to_string()]).unwrap();
        assert_eq!(res.written, 1);
        let cpu: f64 = c
            .query_row("SELECT cents_per_unit FROM exchange_rates", [], |r| r.get(0))
            .unwrap();
        assert!((cpu - 0.0064).abs() < 1e-12, "后端必须按比例重算，实得 {}", cpu);
    }

    #[test]
    fn 写入_同源一小时内重复点不产生垃圾行() {
        let c = mem();
        let qs = vec![quote("zsx", "诛仙世界", 1.5625, 0.64, "万银")];
        let p1 = preview(&c, &qs).unwrap();
        assert_eq!(apply(&c, &p1.rows, &["zsx".to_string()]).unwrap().written, 1);
        let p2 = preview(&c, &qs).unwrap();
        let r2 = apply(&c, &p2.rows, &["zsx".to_string()]).unwrap();
        assert_eq!(r2.written, 0);
        assert_eq!(r2.skipped, 1);
        let n: i64 = c
            .query_row("SELECT COUNT(*) FROM exchange_rates", [], |r| r.get(0))
            .unwrap();
        assert_eq!(n, 1);
    }

    #[test]
    fn 写入_币种与本作不符的行即使被勾选也不落库() {
        let c = mem();
        let p = preview(&c, &[quote("ms", "冒险岛怀旧服", 20.421, 0.049, "万金")]).unwrap();
        assert_eq!(p.rows[0].status, "skip");
        let res = apply(&c, &p.rows, &["ms".to_string()]).unwrap();
        assert_eq!(res.written, 0, "skip 的行勾了也不能写");
        assert_eq!(res.skipped, 1);
    }

    #[test]
    fn 写入_备注写明平台与参考口径不冒充成交价() {
        let c = mem();
        let p = preview(&c, &[quote("zsx", "诛仙世界", 1.5625, 0.64, "万银")]).unwrap();
        apply(&c, &p.rows, &["zsx".to_string()]).unwrap();
        let (note, platform): (String, String) = c
            .query_row("SELECT source_note, platform FROM exchange_rates", [], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })
            .unwrap();
        assert_eq!(platform, PLATFORM_NAME);
        assert!(note.contains("1 元 = 1.5625万银"), "备注要留原始比例：{}", note);
        assert!(note.contains("非本人成交价"), "备注要说清不是成交价：{}", note);
    }
}
