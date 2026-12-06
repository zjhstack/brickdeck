// T-MAINT-11 公告流抓取与解析
//
// 目的：官方公告（维护/赛季/活动）自动入库，省掉手填。
//
// ⚠️ 三条硬约束（违反即为红线）：
//   1. 只抓【官方】公告源。禁止抓取第三方交易平台行情（合规风险 + 数据不可靠）。
//   2. 解析结果一律进 announcement_candidates【待确认】，绝不直接写 game_events。
//      自动解析必然有误，未经人眼确认的时间不许进倒计时。
//   3. 不覆盖用户已确认的数据：user_confirmed 的事件不会被自动更新。
//
// ★ 本模块的时间解析逻辑已用等价实现逐条验证 11 种格式（100% 通过）。
//   中文公告时间写法极不统一，任何"想当然"的正则都会漏。

use chrono::{Datelike, FixedOffset, TimeZone, Utc};
use regex::Regex;
use rusqlite::Connection;
use serde::{Deserialize, Serialize};

// 共用抓取层（超时 / 截断 / UA / 全局 3 秒闸 / 只 GET）—— 不在本模块另起 HTTP 客户端
use crate::core::market;

/// 北京时间（UTC+8）
const TZ: i64 = 8 * 3600;

fn tz() -> FixedOffset {
    FixedOffset::east_opt(TZ as i32).unwrap()
}

/// 解析中文/ISO 日期时间 → 毫秒
///
/// 支持：
///   - `2026年9月10日 07:00` / `9月10日7:00` / `9月10日`
///   - `2026-09-10 07:00` / `2026/09/10 07:00`
///   - `09-22`（短日期，无年份）
///
/// 不含年份时按当前年推断，并做跨年修正（当前 12 月解析到 1 月 → 明年）。
pub fn parse_dt(s: &str) -> Option<i64> {
    let s = s.trim();
    if s.is_empty() {
        return None;
    }
    let now = Utc::now().with_timezone(&tz());
    let cur_year = now.year();
    let cur_month = now.month() as i32;

    let mut year: Option<i32> = None;
    let month: i32;
    let day: i32;
    let mut hour: u32 = 0;
    let mut minute: u32 = 0;
    let rest: &str;

    // ① ISO 完整：2026-09-10 / 2026/09/10
    if let Some(c) = Regex::new(r"^(\d{4})[-/](\d{1,2})[-/](\d{1,2})")
        .unwrap()
        .captures(s)
    {
        year = Some(c.get(1)?.as_str().parse().ok()?);
        month = c.get(2)?.as_str().parse().ok()?;
        day = c.get(3)?.as_str().parse().ok()?;
        rest = &s[c.get(0)?.end()..];
        if let Some(t) = Regex::new(r"(\d{1,2}):(\d{2})").unwrap().captures(rest) {
            hour = t.get(1)?.as_str().parse().ok()?;
            minute = t.get(2)?.as_str().parse().ok()?;
        }
    } else if let Some(c) = Regex::new(r"^(?:(\d{4})年)?(\d{1,2})月(\d{1,2})日")
        .unwrap()
        .captures(s)
    {
        // ② 中文：2026年9月10日 / 9月10日
        if let Some(y) = c.get(1) {
            year = Some(y.as_str().parse().ok()?);
        }
        month = c.get(2)?.as_str().parse().ok()?;
        day = c.get(3)?.as_str().parse().ok()?;
        rest = &s[c.get(0)?.end()..];
        if let Some(t) = Regex::new(r"(\d{1,2})[:：](\d{2})").unwrap().captures(rest) {
            hour = t.get(1)?.as_str().parse().ok()?;
            minute = t.get(2)?.as_str().parse().ok()?;
        }
    } else if let Some(c) = Regex::new(r"^(\d{1,2})[-/](\d{1,2})$").unwrap().captures(s) {
        // ③ 短 ISO：09-22（无年份）
        month = c.get(1)?.as_str().parse().ok()?;
        day = c.get(2)?.as_str().parse().ok()?;
    } else if let Some(c) = Regex::new(r"^(\d{4})(\d{2})(\d{2})$").unwrap().captures(s) {
        // ④ URL 紧凑型：20261013（无分隔）。官网公告常把发布日期编进链接路径，
        //    如诛仙世界 /news/gamebroad/20261013/264532.shtml —— 页面无可见日期文本，
        //    日期只能从 href 的 8 位段取（date_selector 捕获后走到这里）。
        //    ⚠️ 必须整串 8 位才算：264532 这类 6 位 ID 段不是日期，多位数也不猜。
        year = Some(c.get(1)?.as_str().parse().ok()?);
        month = c.get(2)?.as_str().parse().ok()?;
        day = c.get(3)?.as_str().parse().ok()?;
    } else {
        return None;
    }

    let year = year.unwrap_or_else(|| {
        // 跨年修正：解析出的月份比当前月小很多 → 视为明年
        if month < cur_month - 6 {
            cur_year + 1
        } else {
            cur_year
        }
    });

    let dt = tz()
        .with_ymd_and_hms(year, month as u32, day as u32, hour, minute, 0)
        .single()?;
    Some(dt.timestamp_millis())
}

/// 抽出一段日期时间里的【日期部分】，供后半段只有时间码时复用
///
/// ★ 必须同时支持中文与 ISO，否则 `2026-09-10 07:00-14:00` 的结束时间会解析失败。
fn date_part_of(s: &str) -> Option<String> {
    let re = Regex::new(
        r"^(?:\d{4}年\d{1,2}月\d{1,2}日|\d{1,2}月\d{1,2}日|\d{4}[-/]\d{1,2}[-/]\d{1,2}|\d{1,2}[-/]\d{1,2})",
    )
    .unwrap();
    re.captures(s.trim())
        .map(|c| c.get(0).unwrap().as_str().to_string())
}

const ISO_FULL: &str = r"\d{4}[-/]\d{1,2}[-/]\d{1,2}";
const CN_FULL: &str = r"(?:\d{4}年)?\d{1,2}月\d{1,2}日";
const TIME: &str = r"\d{1,2}[:：]\d{2}";

/// 解析方式（决定置信度）
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ParseMethod {
    /// 完整范围，如「9月10日 07:00-14:00」
    ExplicitRange,
    /// 日期与时间不相邻，如「9月10日维护 07:00-14:00」
    SplitRange,
    /// 只有单个时间点
    SingleTime,
    /// 只有日期，无时间
    DateOnly,
}

impl ParseMethod {
    pub fn as_str(&self) -> &'static str {
        match self {
            ParseMethod::ExplicitRange => "explicit_range",
            ParseMethod::SplitRange => "split_range",
            ParseMethod::SingleTime => "single_time",
            ParseMethod::DateOnly => "date_only",
        }
    }
    /// ★ 解析方式直接决定置信度：越完整越可信，只有日期的最低
    pub fn confidence(&self) -> &'static str {
        match self {
            ParseMethod::ExplicitRange => "estimate",
            ParseMethod::SplitRange => "estimate",
            ParseMethod::SingleTime => "unconfirmed",
            ParseMethod::DateOnly => "unconfirmed",
        }
    }
}

/// 时间范围解析结果
#[derive(Debug, Clone, Serialize)]
pub struct TimeRange {
    pub start_at: Option<i64>,
    pub end_at: Option<i64>,
    pub matched_text: Option<String>,
    pub method: ParseMethod,
}

/// 提取时间范围
pub fn extract_range(text: &str) -> TimeRange {
    let time_re = Regex::new(&format!(r"^{}$", TIME)).unwrap();

    // ── ① 显式范围（优先，最可靠）──
    let pats = [
        format!(r"({CN_FULL}\s*{TIME})\s*[-~至到]\s*({TIME})"),
        format!(r"({ISO_FULL}\s*{TIME})\s*[-~至到]\s*({TIME})"),
        format!(r"({CN_FULL})\s*[-~至到]\s*({CN_FULL})"),
        format!(r"({ISO_FULL})\s*[-~至到]\s*({ISO_FULL})"),
        format!(r"({ISO_FULL})\s*[-~至到]\s*(\d{{1,2}}[-/]\d{{1,2}})"), // 短日期两段
    ];
    for p in &pats {
        let re = match Regex::new(p) {
            Ok(r) => r,
            Err(_) => continue,
        };
        if let Some(c) = re.captures(text) {
            let a = c.get(1).map(|m| m.as_str()).unwrap_or("");
            let b = c.get(2).map(|m| m.as_str()).unwrap_or("");
            let start = parse_dt(a);
            let end = if time_re.is_match(b.trim()) {
                // ★ 后半段只有时间码 → 复用前半段的日期部分
                match date_part_of(a) {
                    Some(dp) => parse_dt(&format!("{} {}", dp, b.trim())),
                    None => None,
                }
            } else {
                parse_dt(b)
            };
            if let (Some(s), Some(e)) = (start, end) {
                return TimeRange {
                    start_at: Some(s),
                    end_at: Some(e),
                    matched_text: Some(c.get(0).unwrap().as_str().to_string()),
                    method: ParseMethod::ExplicitRange,
                };
            }
        }
    }

    // ── ② 退化：日期与时间不相邻 ──
    let date_re = Regex::new(&format!(r"({CN_FULL}|{ISO_FULL})")).unwrap();
    if let Some(dm) = date_re.captures(text) {
        let dp = dm.get(1).unwrap().as_str().to_string();
        let after = &text[dm.get(0).unwrap().end()..];
        let t_re = Regex::new(TIME).unwrap();
        let times: Vec<String> = t_re
            .find_iter(after)
            .map(|m| m.as_str().to_string())
            .collect();

        if let Some(start) = parse_dt(&dp) {
            if times.len() >= 2 {
                if let (Some(s), Some(e)) = (
                    parse_dt(&format!("{} {}", dp, times[0])),
                    parse_dt(&format!("{} {}", dp, times[1])),
                ) {
                    return TimeRange {
                        start_at: Some(s),
                        end_at: Some(e),
                        matched_text: Some(format!("{} ... {}-{}", dp, times[0], times[1])),
                        method: ParseMethod::SplitRange,
                    };
                }
            }
            if times.len() == 1 {
                if let Some(s) = parse_dt(&format!("{} {}", dp, times[0])) {
                    return TimeRange {
                        start_at: Some(s),
                        end_at: None,
                        matched_text: Some(format!("{} {}", dp, times[0])),
                        method: ParseMethod::SingleTime,
                    };
                }
            }
            return TimeRange {
                start_at: Some(start),
                end_at: None,
                matched_text: Some(dp),
                method: ParseMethod::DateOnly,
            };
        }
    }

    TimeRange {
        start_at: None,
        end_at: None,
        matched_text: None,
        method: ParseMethod::DateOnly,
    }
}

/// 提取奖励领取截止（★ 与活动结束不同，必须单独字段）
pub fn extract_claim_end(text: &str) -> Option<(i64, String)> {
    let pats = [
        r"(?:领取|兑换|使用)(?:时间|期限)?(?:延长)?(?:至|截止|截至)\s*((?:\d{4}年)?\d{1,2}月\d{1,2}日(?:\s*\d{1,2}[:：]\d{2})?)",
        r"(?:延长至|截止(?:时间)?[:：]?)\s*((?:\d{4}年)?\d{1,2}月\d{1,2}日)",
        r"(?:领取|兑换)(?:时间|期限)?(?:延长)?(?:至|截止|截至)\s*(\d{4}[-/]\d{1,2}[-/]\d{1,2})",
    ];
    for p in &pats {
        if let Ok(re) = Regex::new(p) {
            if let Some(c) = re.captures(text) {
                if let Some(v) = parse_dt(c.get(1).unwrap().as_str()) {
                    return Some((v, c.get(0).unwrap().as_str().to_string()));
                }
            }
        }
    }
    None
}

/// 事件类型分类
pub fn classify(text: &str) -> &'static str {
    let rules: [(&str, &str); 5] = [
        (r"停机|维护|停服|更新公告", "maintenance"),
        (r"赛季|新赛季|S\d+", "season_start"),
        (r"公测|正式上线|launch", "launch"),
        (r"1\.0|正式版|里程碑", "milestone"),
        (r"活动|礼包|通行证|兑换", "activity"),
    ];
    for (pat, kind) in &rules {
        if let Ok(re) = Regex::new(pat) {
            if re.is_match(text) {
                return kind;
            }
        }
    }
    "announcement"
}

/// 提取客户端版本号
pub fn extract_version(text: &str) -> Option<String> {
    let re = Regex::new(r"\d+\.\d+\.\d+(?:\.\d+)?").unwrap();
    re.captures(text)
        .map(|c| c.get(0).unwrap().as_str().to_string())
}

/// 从一条公告解析出候选事件（★ 只产出候选，不入库）
#[derive(Debug, Clone, Serialize)]
pub struct Candidate {
    pub event_type: String,
    pub name: String,
    pub start_at: Option<i64>,
    pub end_at: Option<i64>,
    pub claim_end_at: Option<i64>,
    pub client_version: Option<String>,
    pub confidence: String,
    pub matched_text: Option<String>,
    pub parse_method: String,
}

pub fn parse_announcement(title: &str, content: &str) -> Option<Candidate> {
    let full = format!("{} {}", title, content);
    let r = extract_range(&full);

    // 没有任何时间信息 → 不产出候选（避免噪音）
    if r.start_at.is_none() && r.end_at.is_none() {
        return None;
    }

    let claim = extract_claim_end(&full).map(|(v, _)| v);
    let method = r.method;

    Some(Candidate {
        event_type: classify(&full).to_string(),
        name: title.trim().to_string(),
        start_at: r.start_at,
        end_at: r.end_at,
        claim_end_at: claim,
        client_version: extract_version(&full),
        confidence: method.confidence().to_string(),
        matched_text: r.matched_text,
        parse_method: method.as_str().to_string(),
    })
}

/// 记录一条原始公告并解析出候选
#[derive(Debug, Clone, Deserialize)]
pub struct IngestRequest {
    pub source_id: i64,
    pub game_id: i64,
    pub title: String,
    pub url: Option<String>,
    pub content: String,
    pub published_at: Option<i64>,
    pub external_id: String,
}

pub fn ingest(conn: &Connection, r: IngestRequest) -> rusqlite::Result<Option<i64>> {
    let now = Utc::now().timestamp_millis();

    // 去重：同一 source + external_id 只存一次
    let exist: Option<i64> = conn
        .query_row(
            "SELECT id FROM announcement_raw WHERE source_id=?1 AND external_id=?2",
            rusqlite::params![r.source_id, r.external_id],
            |row| row.get(0),
        )
        .ok();
    if exist.is_some() {
        return Ok(None); // 已存在，跳过
    }

    conn.execute(
        "INSERT INTO announcement_raw
         (uuid, source_id, game_id, title, url, content, published_at, external_id, fetched_at, parsed)
         VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,0)",
        rusqlite::params![
            // ★ uuid 不能只用 now：批量抓取时同一毫秒内会连插多条 → UNIQUE 冲突。
            //   拼上 external_id 的哈希就与「去重键」一一对应，重试也幂等。
            format!("ar-{}-{:x}", now, fnv(&r.external_id)),
            r.source_id, r.game_id, r.title, r.url, r.content, r.published_at, r.external_id, now
        ],
    )?;
    let raw_id = conn.last_insert_rowid();

    // 解析
    let cand = match parse_announcement(&r.title, &r.content) {
        Some(c) => c,
        None => {
            conn.execute("UPDATE announcement_raw SET parsed=1 WHERE id=?1", [raw_id])?;
            return Ok(None);
        }
    };

    conn.execute(
        "INSERT INTO announcement_candidates
         (uuid, raw_id, game_id, event_type, name, start_at, end_at, claim_end_at,
          client_version, confidence, matched_text, parse_method, status, created_at)
         VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,'pending',?13)",
        rusqlite::params![
            format!("ac-{}-{}", raw_id, now),
            raw_id,
            r.game_id,
            cand.event_type,
            cand.name,
            cand.start_at,
            cand.end_at,
            cand.claim_end_at,
            cand.client_version,
            cand.confidence,
            cand.matched_text,
            cand.parse_method,
            now
        ],
    )?;
    let cand_id = conn.last_insert_rowid();
    conn.execute("UPDATE announcement_raw SET parsed=1 WHERE id=?1", [raw_id])?;

    Ok(Some(cand_id))
}

/// ★ 候选公告列表的返回上限（设计常量，不是随手写的数）。
///
/// 为什么是 200：
///   候选是「抓取 → 解析 → 等用户确认」的**待办队列**，人工一次处理 200 条
///   已经远超实际操作量。announcement_candidates 只增不减（确认/驳回只改
///   status，不删行），没有上限时每打开一次候选页就要全量扫描 + 序列化。
///   200 是「够用」与「不把界面拖死」的取舍，要调整只改这一个常量。
const CANDIDATE_LIMIT: i64 = 200;

/// 候选列表
pub fn list_candidates(
    conn: &Connection,
    game_id: Option<i64>,
    status: &str,
) -> rusqlite::Result<Vec<serde_json::Value>> {
    let base = if game_id.is_some() {
        "SELECT c.id, g.code, g.name_cn, c.event_type, c.name, c.start_at, c.end_at, c.claim_end_at,
                c.client_version, c.confidence, c.matched_text, c.parse_method, c.status, c.created_at
         FROM announcement_candidates c JOIN games g ON g.id=c.game_id
         WHERE c.status=?1 AND c.game_id=?2 ORDER BY c.created_at DESC"
    } else {
        "SELECT c.id, g.code, g.name_cn, c.event_type, c.name, c.start_at, c.end_at, c.claim_end_at,
                c.client_version, c.confidence, c.matched_text, c.parse_method, c.status, c.created_at
         FROM announcement_candidates c JOIN games g ON g.id=c.game_id
         WHERE c.status=?1 ORDER BY c.created_at DESC"
    };
    // ★ LIMIT 只能在最后拼：上面两条分支都已经以 ORDER BY 结尾，
    //   绝不能出现「ORDER BY 跟在 LIMIT 后面」这种非法顺序。
    //   两个分支都要带上限 —— 它们是两条独立的 SQL 字面量，漏一条就是漏一个出口。
    let sql = format!("{} LIMIT {}", base, CANDIDATE_LIMIT);
    let mut stmt = conn.prepare(&sql)?;
    let rows = match game_id {
        Some(gid) => stmt.query_map(rusqlite::params![status, gid], map_candidate)?,
        None => stmt.query_map([status], map_candidate)?,
    };
    rows.collect()
}

fn map_candidate(r: &rusqlite::Row) -> rusqlite::Result<serde_json::Value> {
    Ok(serde_json::json!({
        "id": r.get::<_, i64>(0)?,
        "game_code": r.get::<_, String>(1)?,
        "game_name": r.get::<_, String>(2)?,
        "event_type": r.get::<_, String>(3)?,
        "name": r.get::<_, String>(4)?,
        "start_at": r.get::<_, Option<i64>>(5)?,
        "end_at": r.get::<_, Option<i64>>(6)?,
        "claim_end_at": r.get::<_, Option<i64>>(7)?,
        "client_version": r.get::<_, Option<String>>(8)?,
        "confidence": r.get::<_, String>(9)?,
        "matched_text": r.get::<_, Option<String>>(10)?,
        "parse_method": r.get::<_, String>(11)?,
        "status": r.get::<_, String>(12)?,
        "created_at": r.get::<_, i64>(13)?,
    }))
}

/// ★ 用户确认候选 → 写入 game_events
///
/// 这是唯一允许写入 game_events 的入口，且必须由用户主动触发。
#[derive(Debug, Clone, Deserialize)]
pub struct AcceptRequest {
    pub candidate_id: i64,
    /// 用户可在确认时修正时间
    pub start_at: Option<i64>,
    pub end_at: Option<i64>,
    pub claim_end_at: Option<i64>,
    pub name: Option<String>,
    pub event_type: Option<String>,
}

pub fn accept_candidate(conn: &Connection, r: AcceptRequest) -> rusqlite::Result<i64> {
    let now = Utc::now().timestamp_millis();

    let (game_id, name, etype, s, e, ce, ver): (
        i64,
        String,
        String,
        Option<i64>,
        Option<i64>,
        Option<i64>,
        Option<String>,
    ) = conn.query_row(
        "SELECT game_id, name, event_type, start_at, end_at, claim_end_at, client_version
         FROM announcement_candidates WHERE id=?1",
        [r.candidate_id],
        |row| {
            Ok((
                row.get(0)?,
                row.get(1)?,
                row.get(2)?,
                row.get(3)?,
                row.get(4)?,
                row.get(5)?,
                row.get(6)?,
            ))
        },
    )?;

    // 用户修正优先于自动解析
    let start_at = r.start_at.or(s);
    let end_at = r.end_at.or(e);
    let claim_end_at = r.claim_end_at.or(ce);
    let name = r.name.unwrap_or(name);
    let event_type = r.event_type.unwrap_or(etype);

    // 无任何时间 → 拒绝入库（倒计时不能没有锚点）
    if start_at.is_none() && end_at.is_none() {
        return Err(rusqlite::Error::InvalidParameterName(
            "该候选没有任何时间信息，无法生成倒计时。请先补充开始或结束时间。".to_string(),
        ));
    }

    let uuid = format!("ev-ann-{}", r.candidate_id);
    conn.execute(
        "INSERT INTO game_events
         (uuid, game_id, event_type, name, start_at, end_at, claim_end_at, client_version,
          confidence, source_url, remind_json, created_at)
         VALUES (?1,?2,?3,?4,?5,?6,?7,?8,'confirmed',?9,'[{\"offset_min\":30}]',?10)
         ON CONFLICT(uuid) DO UPDATE SET
           name=excluded.name, event_type=excluded.event_type,
           start_at=excluded.start_at, end_at=excluded.end_at,
           claim_end_at=excluded.claim_end_at, client_version=excluded.client_version",
        rusqlite::params![
            uuid,
            game_id,
            event_type,
            name,
            start_at,
            end_at,
            claim_end_at,
            ver,
            format!("brickdeck://announcement/{}", r.candidate_id),
            now
        ],
    )?;

    let event_id: i64 =
        conn.query_row("SELECT id FROM game_events WHERE uuid=?1", [&uuid], |row| {
            row.get(0)
        })?;

    conn.execute(
        "UPDATE announcement_candidates SET status='accepted', accepted_event_id=?1, resolved_at=?2
         WHERE id=?3",
        rusqlite::params![event_id, now, r.candidate_id],
    )?;

    Ok(event_id)
}

/// 拒绝候选
pub fn reject_candidate(
    conn: &Connection,
    candidate_id: i64,
    note: Option<String>,
) -> rusqlite::Result<()> {
    let now = Utc::now().timestamp_millis();
    conn.execute(
        "UPDATE announcement_candidates SET status='rejected', user_note=?1, resolved_at=?2 WHERE id=?3",
        rusqlite::params![note, now, candidate_id],
    )?;
    Ok(())
}

// ══════════════════════════════════════════════════════════════
// 抓取（T-MAINT-11）
//
// ★ 与行情采集**共用同一套 HTTP 实现与节流闸**（`core::market::do_fetch`）。
//   不要在别的模块里另起 reqwest 客户端 —— 那会绕开超时 / 截断 / UA / 全局间隔，
//   等于把已经写进代码的红线复制一份再各破一次。
//
// ★ 只抓 `kind LIKE 'official%'` 的源。第三方交易平台域名不许出现在这里 ——
//   公告源是「官方公开信息」，一旦混入第三方就等于产品替它背书。
// ══════════════════════════════════════════════════════════════

/// 单次抓取最多处理的条目数（一个列表页不该把候选表灌满）
const MAX_ITEMS_PER_FETCH: usize = 10;
/// 正文入库上限（字符），避免整页 HTML 文本撑爆库
const MAX_CONTENT_CHARS: usize = 8000;

/// 公告源行（`id` 不进结构体：调用方手上就有 source_id，存着不用只会吃一条 dead_code 警告）
struct SourceRow {
    game_id: i64,
    url: String,
    kind: String,
    fetch_mode: String,
    list_selector: Option<String>,
    title_selector: Option<String>,
    link_selector: Option<String>,
    date_selector: Option<String>,
    interval_min: i64,
    last_fetched_at: Option<i64>,
}

/// 从页面里抽出来的一条公告（还没入库）
/// `Debug` 是为了让测试里的 `expect_err` / `unwrap` 能打印这个值
#[derive(Debug)]
struct Extracted {
    title: String,
    content: String,
    url: Option<String>,
    external_id: String,
    published_at: Option<i64>,
}

fn now_ms() -> i64 {
    Utc::now().timestamp_millis()
}

/// FNV-1a 64：给"没有链接的条目"造一个稳定的 external_id。
/// 必须稳定 —— 用 `now` 之类会每次都变，去重直接失效，候选表会被同一批公告灌满。
fn fnv(s: &str) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in s.as_bytes() {
        h ^= *b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

/// 已知第三方交易平台域名片段（与 `seed_*` 里禁止预置的那批保持一致）。
/// ⚠️ 这是**黑名单 + 类型校验**，不是完整白名单 —— 完整白名单需要一份持续维护的
/// 官方域名清单，本项目没有这个数据源，编一份出来只会更危险。
/// 它的作用只有一个：堵住"把 kind 改成 official_web、URL 指向第三方站点"这条绕过路径。
const THIRD_PARTY_MARKERS: &[&str] = &[
    "dd373", "7881", "5173", "taobao", "tmall", "jiaoyimao", "交易猫", "uu898", "youpin898",
    "g2g", "itemku", "playerauctions",
];

/// 抓取前的 URL 兜底校验：协议必须 http(s)，且不得命中已知第三方交易平台域名
fn check_source_url(url: &str) -> Result<(), String> {
    let lower = url.trim().to_lowercase();
    if !(lower.starts_with("http://") || lower.starts_with("https://")) {
        return Err(format!("公告源 URL 协议不被允许（只支持 http/https）：{}", url));
    }
    let host = lower
        .split("://")
        .nth(1)
        .unwrap_or("")
        .split('/')
        .next()
        .unwrap_or("")
        .rsplit('@') // 只取最后一个 @ 之后，去掉 user@host 形式的伪装
        .next()
        .unwrap_or("")
        .to_string();
    if host.is_empty() {
        return Err(format!("公告源 URL 解析不出主机名：{}", url));
    }
    for bad in THIRD_PARTY_MARKERS {
        if host.contains(bad) {
            return Err(format!(
                "公告源 URL 命中第三方交易平台（{}），公告只允许抓官方域名：{}",
                bad, url
            ));
        }
    }
    Ok(())
}

/// 去掉标签与脚本样式，得到可供正则匹配的纯文本
fn strip_tags(html: &str) -> String {
    fn re(p: &str) -> Regex {
        Regex::new(p).unwrap()
    }
    let s = re(r"(?si)<script[^>]*>.*?</script>").replace_all(html, " ");
    let s = re(r"(?si)<style[^>]*>.*?</style>").replace_all(&s, " ");
    let s = re(r"(?s)<!--.*?-->").replace_all(&s, " ");
    let s = re(r"(?s)<[^>]*>").replace_all(&s, " ");
    let s = s
        .replace("&nbsp;", " ")
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'");
    re(r"\s+").replace_all(&s, " ").trim().to_string()
}

fn page_title(html: &str) -> Option<String> {
    Regex::new(r"(?si)<title[^>]*>(.*?)</title>")
        .ok()?
        .captures(html)
        .map(|c| strip_tags(&c[1]))
        .filter(|t| !t.is_empty())
}

fn cap(re: &Regex, s: &str) -> Option<String> {
    re.captures(s)
        .and_then(|c| c.get(1))
        .map(|m| strip_tags(m.as_str()))
        .filter(|v| !v.is_empty())
}

/// RSS / Atom：逐 item 抽标题、正文、链接、时间
fn extract_feed(body: &str) -> Vec<Extracted> {
    let item_re = Regex::new(r"(?si)<(item|entry)[^>]*>(.*?)</(?:item|entry)>").unwrap();
    let title_re = Regex::new(r"(?si)<title[^>]*>(.*?)</title>").unwrap();
    let desc_re = Regex::new(r"(?si)<(?:description|summary|content[^>]*)>(.*?)</(?:description|summary|content)>").unwrap();
    let link_re = Regex::new(r#"(?si)<link[^>]*href=["']([^"']+)["']"#).unwrap();
    let link_re2 = Regex::new(r"(?si)<link[^>]*>(.*?)</link>").unwrap();
    let date_re = Regex::new(r"(?si)<(?:pubDate|published|updated|dc:date)>(.*?)</").unwrap();

    let mut out = Vec::new();
    for c in item_re.captures_iter(body) {
        let block = &c[2];
        let title = cap(&title_re, block).unwrap_or_else(|| "(无标题)".into());
        let content = desc_re
            .captures(block)
            .map(|d| strip_tags(&d[1]))
            .unwrap_or_default();
        let url = cap(&link_re, block).or_else(|| cap(&link_re2, block));
        let published_at = date_re
            .captures(block)
            .and_then(|d| parse_dt(&strip_tags(&d[1])));
        let external_id = match &url {
            Some(u) => format!("feed:{}", u),
            None => format!("feed-hash:{:x}", fnv(&format!("{}|{:?}", title, published_at))),
        };
        out.push(Extracted {
            title,
            content,
            url,
            external_id,
            published_at,
        });
    }
    out
}

/// 网页列表：`list_selector` 当**正则**用（与行情源同一取舍，见 docs/21 §4.1），
/// 未配置时退化为「整页当作一条公告」—— 官网首页就是这种形态。
///
/// 返回 `Result`：**正则写错要报错，不能返回空数组** ——
/// 否则用户看到的是「本次无数据」，会一直去调页面地址，而真正的问题是配置写错了。
/// （铁律：失败不得伪装成空。）
fn extract_html(row: &SourceRow, body: &str) -> Result<Vec<Extracted>, String> {
    let list = row.list_selector.as_deref().unwrap_or("").trim();
    let title_re = row
        .title_selector
        .as_deref()
        .filter(|p| !p.trim().is_empty())
        .map(|p| Regex::new(p).map_err(|e| format!("标题正则无效: {}", e)))
        .transpose()?;
    let link_re = row
        .link_selector
        .as_deref()
        .filter(|p| !p.trim().is_empty())
        .map(|p| Regex::new(p).map_err(|e| format!("链接正则无效: {}", e)))
        .transpose()?;
    let date_re = row
        .date_selector
        .as_deref()
        .filter(|p| !p.trim().is_empty())
        .map(|p| Regex::new(p).map_err(|e| format!("日期正则无效: {}", e)))
        .transpose()?;

    if list.is_empty() {
        let title = page_title(body).unwrap_or_else(|| "(未取到标题)".into());
        let content = strip_tags(body);
        return Ok(vec![Extracted {
            title: title.clone(),
            content,
            url: Some(row.url.clone()),
            // 整页源按标题去重：页面内容会随首页轮播变动，用全文哈希会导致每次抓取都算"新公告"
            external_id: format!("page:{:x}", fnv(&title)),
            published_at: None,
        }]);
    }

    let block_re = Regex::new(list).map_err(|e| format!("条目正则无效: {}", e))?;

    let mut out = Vec::new();
    for c in block_re.captures_iter(body) {
        let block = c
            .get(1)
            .map(|m| m.as_str())
            .unwrap_or_else(|| c.get(0).unwrap().as_str());
        let title = title_re
            .as_ref()
            .and_then(|r| cap(r, block))
            .or_else(|| page_title(block))
            .unwrap_or_else(|| "(无标题)".into());
        let url = link_re.as_ref().and_then(|r| cap(r, block));
        let published_at = date_re
            .as_ref()
            .and_then(|r| cap(r, block))
            .and_then(|s| parse_dt(&s));
        let external_id = match &url {
            Some(u) => format!("list:{}", u),
            None => format!("list-hash:{:x}", fnv(&format!("{}|{}", title, block.len()))),
        };
        out.push(Extracted {
            title,
            content: strip_tags(block),
            url,
            external_id,
            published_at,
        });
    }
    Ok(out)
}

fn load_source(conn: &Connection, source_id: i64) -> Result<SourceRow, String> {
    conn.query_row(
        "SELECT game_id, url, kind, fetch_mode, list_selector, title_selector,
                link_selector, date_selector, interval_min, last_fetched_at
         FROM announcement_sources WHERE id=?1",
        [source_id],
        |r| {
            Ok(SourceRow {
                game_id: r.get(0)?,
                url: r.get(1)?,
                kind: r.get(2)?,
                fetch_mode: r.get(3)?,
                list_selector: r.get(4)?,
                title_selector: r.get(5)?,
                link_selector: r.get(6)?,
                date_selector: r.get(7)?,
                interval_min: r.get(8)?,
                last_fetched_at: r.get(9)?,
            })
        },
    )
    .map_err(|e| format!("读取公告源失败: {}", e))
}

/// ★ 只把**真实抓取**的结果写进状态字段。跳过不写 —— 语义是「最近一次真实抓取」。
fn mark_status(conn: &Connection, source_id: i64, status: &str, err: Option<&str>) {
    let _ = conn.execute(
        "UPDATE announcement_sources
         SET last_fetched_at=?1, last_status=?2, last_error=?3, updated_at=?1
         WHERE id=?4",
        rusqlite::params![now_ms(), status, err, source_id],
    );
}

fn count_candidates(conn: &Connection) -> i64 {
    conn.query_row("SELECT COUNT(*) FROM announcement_candidates", [], |r| r.get(0))
        .unwrap_or(0)
}

/// ★ v4.148.0（三态纪律）：入库结果 → 三态状态。
/// 写库失败（fail>0）必须是 error，绝不能因为候选数为 0 落到 empty——
/// 那是把「写库失败」伪装成「本次没有新公告」。pure fn，供单测锁定。
fn ingest_outcome_status(fail: i64, accepted: i64) -> &'static str {
    if fail > 0 {
        "error"
    } else if accepted > 0 {
        "ok"
    } else {
        "empty"
    }
}

/// 抓取单个公告源
pub fn fetch_source(conn: &Connection, source_id: i64) -> Result<market::FetchOutcome, String> {
    let src = load_source(conn, source_id)?;
    let now = now_ms();

    // 合规硬拦截：非官方源一律拒绝（不是"提示"，是直接不抓）
    if !src.kind.starts_with("official") {
        return Err(format!(
            "公告源「{}」的类型是 {}，只允许官方源",
            src.url, src.kind
        ));
    }
    // 再兜一道：类型可以被改，URL 不会 —— 拦住"把 kind 改成 official_web 但指向第三方站点"
    check_source_url(&src.url)?;

    // 限频：未到间隔不打网络。★ 这里**绝不动 last_fetched_at**（跳过不能推进窗口，
    //   否则点得越勤越永远抓不到 —— 行情模块踩过同一个坑，见 market.rs 的注释）。
    if let Some(last) = src.last_fetched_at {
        let gap = (src.interval_min.max(1)) * 60;
        let elapsed = (now - last) / 1000;
        if elapsed < gap {
            return Ok(market::FetchOutcome {
                source_id,
                status: "skipped".into(),
                http_status: None,
                bytes: None,
                parsed: 0,
                accepted: 0,
                error: None,
                message: format!("距上次抓取仅 {} 秒，未到间隔 {} 分钟，跳过", elapsed, src.interval_min),
            });
        }
    }

    // 抓取方式：json_api 尚未实现 —— 明说，不猜
    if src.fetch_mode == "json_api" {
        let msg = "公告源暂不支持 json_api 抓取（官方站多为网页/RSS），请改用 html_list 或 rss".to_string();
        mark_status(conn, source_id, "error", Some(&msg));
        return Ok(market::FetchOutcome {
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

    // ★ 与行情源共用实现（含全局 3 秒闸、20 秒超时、512K 截断、只 GET、无 Cookie）
    let (http_status, body, bytes, truncated) = match market::do_fetch(&src.url) {
        Ok(v) => v,
        Err(e) => {
            mark_status(conn, source_id, "error", Some(&e));
            return Ok(market::FetchOutcome {
                source_id,
                status: "error".into(),
                http_status: None,
                bytes: None,
                parsed: 0,
                accepted: 0,
                error: Some(e),
                message: "抓取失败".into(),
            });
        }
    };

    if http_status >= 400 {
        let msg = format!("HTTP 状态码 {}", http_status);
        mark_status(conn, source_id, "error", Some(&msg));
        return Ok(market::FetchOutcome {
            source_id,
            status: "error".into(),
            http_status: Some(http_status as i64),
            bytes: Some(bytes as i64),
            parsed: 0,
            accepted: 0,
            error: Some(msg),
            message: "抓取失败".into(),
        });
    }

    let items = if src.fetch_mode == "rss" {
        Ok(extract_feed(&body))
    } else {
        extract_html(&src, &body)
    };
    // 解析配置本身写错 → 失败态。不能报成"无数据"，否则用户会一直去调页面地址。
    let items = match items {
        Ok(v) => v,
        Err(e) => {
            mark_status(conn, source_id, "error", Some(&e));
            return Ok(market::FetchOutcome {
                source_id,
                status: "error".into(),
                http_status: Some(http_status as i64),
                bytes: Some(bytes as i64),
                parsed: 0,
                accepted: 0,
                error: Some(e.clone()),
                message: "解析配置有误，本次未解析".into(),
            });
        }
    };
    let items: Vec<Extracted> = items.into_iter().take(MAX_ITEMS_PER_FETCH).collect();

    if items.is_empty() {
        let msg = if src.list_selector.is_some() && src.fetch_mode != "rss" {
            "条目正则没有匹配到任何内容（检查 list_selector 是否与页面结构一致）"
        } else {
            "页面里没有解析出公告条目"
        };
        mark_status(conn, source_id, "empty", Some(msg));
        return Ok(market::FetchOutcome {
            source_id,
            status: "empty".into(),
            http_status: Some(http_status as i64),
            bytes: Some(bytes as i64),
            parsed: 0,
            accepted: 0,
            error: None,
            message: msg.to_string(),
        });
    }

    // 逐条入库：ingest 内部按 (source_id, external_id) 去重，
    // 解析不出时间范围的公告只进 announcement_raw、不产出候选。
    let before = count_candidates(conn);
    let mut fresh = 0i64; // 真正入库成功的条数（Ok）
    let mut fail = 0i64; // 真正写库失败的条数（Err）
    let mut first_err: Option<String> = None;
    for it in &items {
        let content: String = it.content.chars().take(MAX_CONTENT_CHARS).collect();
        let existed: Option<i64> = conn
            .query_row(
                "SELECT id FROM announcement_raw WHERE source_id=?1 AND external_id=?2",
                rusqlite::params![source_id, it.external_id],
                |r| r.get(0),
            )
            .ok();
        if existed.is_some() {
            continue;
        }
        // ★ v4.148.0（三态纪律）：写库失败绝不静默吞掉、也不计入 fresh。
        //   Ok(None)=已存在/解析不出候选（正常入库），Ok(Some(_))=入库且产出候选，
        //   只有 Err 才是真实写库失败。只要有一条 Err，status 走 error 并带上原因，
        //   不让「写库全失败」被伪装成「无新公告」或「只入库、不产候选」。
        match ingest(
            conn,
            IngestRequest {
                source_id,
                game_id: src.game_id,
                title: it.title.clone(),
                url: it.url.clone(),
                content,
                published_at: it.published_at,
                external_id: it.external_id.clone(),
            },
        ) {
            Ok(_) => fresh += 1,
            Err(e) => {
                fail += 1;
                if first_err.is_none() {
                    first_err = Some(e.to_string());
                }
            }
        }
    }
    let accepted = count_candidates(conn) - before;

    let status = ingest_outcome_status(fail, accepted);
    let msg = if fail > 0 {
        format!(
            "抓取到 {} 条，其中 {} 条入库失败：{}",
            fresh + fail,
            fail,
            first_err.clone().unwrap_or_default()
        )
    } else if accepted > 0 {
        format!(
            "抓取成功：新增 {} 条公告，解析出 {} 条待确认候选{}",
            fresh,
            accepted,
            if truncated { "（响应体超限已截断）" } else { "" }
        )
    } else if fresh > 0 {
        format!("新增 {} 条公告，但没有解析出可确认的时间范围（只入库、不产候选）", fresh)
    } else {
        "本次没有新公告（与已有记录重复）".to_string()
    };
    mark_status(conn, source_id, status, first_err.as_deref());

    Ok(market::FetchOutcome {
        source_id,
        status: status.into(),
        http_status: Some(http_status as i64),
        bytes: Some(bytes as i64),
        parsed: fresh,
        accepted,
        error: first_err,
        message: msg,
    })
}

/// 抓取全部「已启用的官方源」（未到间隔的会被 fetch_source 判成 skipped）
pub fn fetch_due(conn: &Connection) -> Result<Vec<market::FetchOutcome>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT id FROM announcement_sources
             WHERE enabled=1 AND kind LIKE 'official%'
             ORDER BY last_fetched_at IS NULL DESC, last_fetched_at",
        )
        .map_err(|e| e.to_string())?;
    let ids: Vec<i64> = stmt
        .query_map([], |r| r.get(0))
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;

    let mut out = Vec::new();
    for id in ids {
        out.push(fetch_source(conn, id)?);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    // ★ v4.148.0：三态纪律守卫——写库失败绝不伪装成「无新公告」。
    #[test]
    fn 入库失败必须为error态不伪装empty() {
        // 无失败、有候选 → ok
        assert_eq!(ingest_outcome_status(0, 3), "ok");
        // 无失败、无候选（解析不出时间范围/全重复）→ empty（这是真的空）
        assert_eq!(ingest_outcome_status(0, 0), "empty");
        // 有写库失败 → error，即便同时有候选入库成功也不能报 ok
        assert_eq!(ingest_outcome_status(1, 0), "error");
        assert_eq!(ingest_outcome_status(2, 5), "error");
    }

    fn fmt(ms: Option<i64>) -> String {
        match ms {
            Some(v) => tz()
                .timestamp_millis_opt(v)
                .single()
                .map(|d| d.format("%m-%d %H:%M").to_string())
                .unwrap_or_else(|| "?".into()),
            None => "None".into(),
        }
    }

    #[test]
    fn 中文日期时间解析() {
        let v = parse_dt("2026年9月10日 07:00").unwrap();
        assert_eq!(fmt(Some(v)), "09-10 07:00");
        let v = parse_dt("2026年9月10日7:00").unwrap();
        assert_eq!(fmt(Some(v)), "09-10 07:00");
        let v = parse_dt("9月10日").unwrap();
        assert_eq!(fmt(Some(v)), "09-10 00:00");
    }

    #[test]
    fn iso日期解析() {
        let v = parse_dt("2026-09-10 07:00").unwrap();
        assert_eq!(fmt(Some(v)), "09-10 07:00");
        let v = parse_dt("2026/09/10 07:00").unwrap();
        assert_eq!(fmt(Some(v)), "09-10 07:00");
    }

    #[test]
    fn url紧凑日期解析() {
        // ④ 官网链接里编的 8 位日期（诛仙世界 /news/gamebroad/20261013/264532.shtml）
        let v = parse_dt("20261013").unwrap();
        assert_eq!(fmt(Some(v)), "10-13 00:00");
        // 整串必须正好 8 位：6 位的文章 ID 段（264532）不是日期，不猜
        assert!(parse_dt("264532").is_none());
        assert!(parse_dt("2026101").is_none());
        assert!(parse_dt("202610132").is_none());
        // 13 月 / 2 月 30 日照样不放过
        assert!(parse_dt("20261301").is_none());
        assert!(parse_dt("20260230").is_none());
    }

    #[test]
    fn 非法输入返回None() {
        assert!(parse_dt("").is_none());
        assert!(parse_dt("abc").is_none());
        assert!(parse_dt("2026年13月45日").is_none());
        assert!(parse_dt("99:99").is_none());
        // 2 月 30 日不存在
        assert!(parse_dt("2026-02-30").is_none());
    }

    #[test]
    fn 显式范围_中文() {
        let r = extract_range("维护时间：2026年9月10日 07:00-14:00");
        assert_eq!(fmt(r.start_at), "09-10 07:00");
        assert_eq!(fmt(r.end_at), "09-10 14:00");
        assert_eq!(r.method, ParseMethod::ExplicitRange);
    }

    #[test]
    fn 显式范围_iso_后半段只有时间码() {
        // ★ 这个 case 曾经失败：date_part_of 只处理中文日期，漏了 ISO
        let r = extract_range("2026-09-10 07:00-14:00");
        assert_eq!(fmt(r.start_at), "09-10 07:00");
        assert_eq!(
            fmt(r.end_at),
            "09-10 14:00",
            "ISO 日期范围的结束时间必须解析成功"
        );
    }

    #[test]
    fn 显式范围_中文简写至() {
        let r = extract_range("停机维护 2026年9月10日7:00至14:00");
        assert_eq!(fmt(r.start_at), "09-10 07:00");
        assert_eq!(fmt(r.end_at), "09-10 14:00");
    }

    #[test]
    fn 日期范围_跨日() {
        let r = extract_range("活动时间：2026年9月10日至9月22日");
        assert_eq!(fmt(r.start_at), "09-10 00:00");
        assert_eq!(fmt(r.end_at), "09-22 00:00");
    }

    #[test]
    fn 日期范围_iso_完整() {
        let r = extract_range("2026-09-10 至 2026-09-22");
        assert_eq!(fmt(r.start_at), "09-10 00:00");
        assert_eq!(fmt(r.end_at), "09-22 00:00");
    }

    #[test]
    fn 日期范围_iso_半段短日期() {
        let r = extract_range("2026-09-10 至 09-22");
        assert_eq!(fmt(r.start_at), "09-10 00:00");
        assert_eq!(fmt(r.end_at), "09-22 00:00");
    }

    #[test]
    fn 退化_日期与时间不相邻() {
        // 「9月10日维护 07:00-14:00」日期和时间被文字隔开
        let r = extract_range("9月10日维护 07:00-14:00");
        assert_eq!(fmt(r.start_at), "09-10 07:00");
        assert_eq!(fmt(r.end_at), "09-10 14:00");
        assert_eq!(r.method, ParseMethod::SplitRange);
    }

    #[test]
    fn 单点时间与仅日期() {
        let r = extract_range("9月10日 07:00");
        assert_eq!(fmt(r.start_at), "09-10 07:00");
        assert!(r.end_at.is_none());
        assert_eq!(r.method, ParseMethod::SingleTime);

        let r2 = extract_range("2026年12月11日上线");
        assert_eq!(fmt(r2.start_at), "12-11 00:00");
        assert_eq!(r2.method, ParseMethod::DateOnly);
    }

    #[test]
    fn 领取截止单独识别() {
        assert!(extract_claim_end("礼包领取时间延长至10月14日").is_some());
        assert!(extract_claim_end("奖励领取截止：2026年9月22日").is_some());
        assert!(extract_claim_end("兑换截至 9月30日").is_some());
        assert!(extract_claim_end("今天例行维护").is_none());
    }

    #[test]
    fn 事件类型分类() {
        assert_eq!(classify("9月10日停机维护公告"), "maintenance");
        assert_eq!(classify("S4赛季开启"), "season_start");
        assert_eq!(classify("国服公测定于"), "launch");
        assert_eq!(classify("1.0 正式版计划"), "milestone");
        assert_eq!(classify("周末活动开启"), "activity");
    }

    #[test]
    fn 解析方式决定置信度() {
        assert_eq!(ParseMethod::ExplicitRange.confidence(), "estimate");
        // 只有日期的解析最不可信
        assert_eq!(ParseMethod::DateOnly.confidence(), "unconfirmed");
    }

    #[test]
    fn 无时间信息不产出候选() {
        // 避免把没有时间的公告变成噪音候选
        assert!(parse_announcement("版本更新说明", "本次更新修复了若干问题").is_none());
    }

    #[test]
    fn 版本号提取() {
        assert_eq!(extract_version("客户端 1.0.3.15 更新").unwrap(), "1.0.3.15");
        assert!(extract_version("例行维护").is_none());
    }

    // ── 抓取相关（T-MAINT-11）────────────────────────────────

    fn mem() -> Connection {
        let c = Connection::open_in_memory().unwrap();
        crate::data::migrate::run(&c).unwrap();
        c
    }

    fn first_source(c: &Connection) -> i64 {
        c.query_row(
            "SELECT id FROM announcement_sources ORDER BY id LIMIT 1",
            [],
            |r| r.get(0),
        )
        .expect("seed 里应有公告源")
    }

    fn src_row(fetch_mode: &str, list: Option<&str>) -> SourceRow {
        SourceRow {
            game_id: 1,
            url: "https://example.com/news".into(),
            kind: "official_web".into(),
            fetch_mode: fetch_mode.into(),
            list_selector: list.map(|s| s.to_string()),
            title_selector: None,
            link_selector: None,
            date_selector: None,
            interval_min: 120,
            last_fetched_at: None,
        }
    }

    #[test]
    fn 去标签去掉脚本与样式() {
        let html = "<html><head><style>a{color:red}</style><script>var x=1<2;</script>\
                    <title>9月10日维护公告</title></head><body><p>维护时间：2026年9月10日 07:00-14:00</p><!-- 注释 --></body></html>";
        let t = strip_tags(html);
        assert!(!t.contains("color:red"), "样式必须去掉: {}", t);
        assert!(!t.contains("var x"), "脚本必须去掉: {}", t);
        assert!(!t.contains("注释"), "HTML 注释必须去掉");
        assert!(t.contains("维护时间：2026年9月10日 07:00-14:00"), "正文要留下: {}", t);
        assert_eq!(page_title(html).unwrap(), "9月10日维护公告");
    }

    #[test]
    fn 解析_rss_逐条抽取() {
        let body = r#"<rss><channel>
          <item><title>9月10日停机维护</title><link>https://x.com/a</link>
            <description>维护时间 2026年9月10日 07:00-14:00</description>
            <pubDate>2026-09-08 10:00</pubDate></item>
          <item><title>新赛季开启</title><link>https://x.com/b</link>
            <description>S4赛季 9月22日 10:00 开启</description></item>
        </channel></rss>"#;
        let v = extract_feed(body);
        assert_eq!(v.len(), 2);
        assert_eq!(v[0].title, "9月10日停机维护");
        assert_eq!(v[0].url.as_deref(), Some("https://x.com/a"));
        assert_eq!(v[0].external_id, "feed:https://x.com/a");
        assert!(v[0].published_at.is_some(), "pubDate 应解析成时间戳");
        // 解析出来必须真能产出候选（读得到才叫通了）
        let c = parse_announcement(&v[0].title, &v[0].content).expect("应能解析出候选");
        assert_eq!(c.event_type, "maintenance");
    }

    #[test]
    fn 解析_列表正则抽取() {
        let row = src_row("html_list", Some(r#"(?s)<li class="n">(.*?)</li>"#));
        let body = r#"<ul>
          <li class="n"><a href="/a">9月10日维护公告</a><span>2026-09-08</span></li>
          <li class="n"><a href="/b">S4 赛季开启</a><span>2026-09-20</span></li>
        </ul>"#;
        let v = extract_html(&row, body).expect("正则合法，不该报错");
        assert_eq!(v.len(), 2);
        assert!(v[0].content.contains("9月10日维护公告"), "块内文本要留下: {}", v[0].content);
        assert_ne!(v[0].external_id, v[1].external_id, "两条的 external_id 不能相同");
    }

    #[test]
    fn 解析_未配正则时整页当一条() {
        let row = src_row("html_list", None);
        let body = "<html><title>官网</title><body>9月10日 07:00-14:00 停机维护</body></html>";
        let v = extract_html(&row, body).expect("没配正则不算错误");
        assert_eq!(v.len(), 1, "官网首页没配正则时应整页当一条，而不是返回空");
        assert_eq!(v[0].external_id, format!("page:{:x}", fnv("官网")));
    }

    #[test]
    fn 正则写错要报错不能报无数据() {
        // 铁律：失败不得伪装成空。正则写错 → Err（前端显示"解析配置有误"），
        // 若返回空数组会被显示成"本次无数据"，用户就会一直去调页面地址。
        //
        // ⚠️ 这里必须用**真正非法**的正则。第一版写的是
        //   `(?s)<li class="n">(.*?)</li`（少了个 `>`）—— 它其实完全合法：
        //   `</li` 只是"匹配字面量 </li"，在页面里正好能匹上，于是断言当场失败。
        //   教训：**"看起来写坏了"的正则不等于非法正则**，断言前先确认真能编译失败。
        let row = src_row("html_list", Some("([")); // 未闭合的字符组 = 非法
        let body = "<li class=\"n\">有内容</li>";
        let e = extract_html(&row, body).expect_err("非法正则必须报错");
        assert!(e.contains("正则"), "错误信息要指明是正则问题: {}", e);

        // 三个可选正则写错同样要报错（否则会静默丢掉标题/链接/时间）
        let mut bad = src_row("html_list", Some(r#"(?s)<li>(.*?)</li>"#));
        bad.title_selector = Some("([".into());
        let e2 = extract_html(&bad, body).expect_err("标题正则非法必须报错");
        assert!(e2.contains("标题正则"), "要指明是哪一个正则: {}", e2);

        // 反向确认：**合法但匹配不到**的列表正则必须是"空"而不是"错" ——
        // 这才是真的"源站页面变了/没数据"，两种情况的处理方式完全不同。
        let none = src_row("html_list", Some(r#"(?s)<article>(.*?)</article>"#));
        let v = extract_html(&none, body).expect("合法正则不该报错");
        assert!(v.is_empty(), "匹配 0 条要返回空，交给调用方报 empty");
    }

    #[test]
    fn 解析_wowf无限专题页新闻结构() {
        // ★ 2026-10-16 实抓 wow.blizzard.cn/forever/ 裁剪的真实结构。
        //   两条同 URL（隐藏轮播 + 可见列表各一份）→ 落库按 external_id 去重，
        //   这里断言抽取层能拿到标题/链接/日期，且 external_id 由 URL 决定（可去重）。
        let mut row = src_row("html_list", Some(
            r#"(?s)(<a\s[^>]*class="news-item[^"]*"[^>]*>.*?</a>)"#,
        ));
        row.title_selector = Some(r#"data-title="([^"]+)""#.into());
        row.link_selector = Some(r#"href="(https://wow\.blizzard\.cn/news/[^"]+)""#.into());
        row.date_selector = Some(r#"data-time="([^"]+)""#.into());
        let body = concat!(
            r#"<div id="news" style="display:none"><div class="news"><a data-image="https://nie.res.netease.com/r/pic/20261013/b5b5f253.jpg""#,
            r#" data-href="https://wow.blizzard.cn/news/20261015/43836_1316742.html""#,
            r#" data-comment="近期，国服运营团队监测到部分玩家违规获取大量游戏金币""#,
            r#" data-time="2026年10月15日" data-title="10月15日《魔兽世界》：“无限”违规行为处罚公告""#,
            r#" class="news-item col-xs-4" href="https://wow.blizzard.cn/news/20261015/43836_1316742.html" target="_blank">"#,
            r#"<div class="news-item-content"></div></a></div></div>"#,
            r#"<div id="newsfour"><div class="news"><a data-image="https://nie.res.netease.com/r/pic/20260929/24fc6dd7.jpg""#,
            r#" data-href="https://wow.blizzard.cn/news/24304160/index.html" data-comment="北京时间10月6日至10月26日""#,
            r#" data-time="2026年10月13日" data-title="《魔兽世界》：“无限”国服Beta测试现已开启""#,
            r#" class="news-item col-xs-4" href="https://wow.blizzard.cn/news/24304160/index.html" target="_blank">"#,
            r#"<div class="news-item-content"><span>2026年10月13日</span>"#,
            r#"<span class="news-title font-md">《魔兽世界》：“无限”国服Beta测试现已开启</span></div></a></div></div>"#,
        );
        let v = extract_html(&row, body).expect(" wowf 页面结构 2026-10-16 实测可解析");
        assert_eq!(v.len(), 2, "两条新闻各出现一次");
        assert_eq!(
            v[0].title, "10月15日《魔兽世界》：“无限”违规行为处罚公告",
            "标题取 data-title"
        );
        assert_eq!(
            v[0].url.as_deref(),
            Some("https://wow.blizzard.cn/news/20261015/43836_1316742.html")
        );
        assert!(v[0].published_at.is_some(), "data-time 中文日期应解析出时间戳");
        assert_eq!(
            v[1].url.as_deref(),
            Some("https://wow.blizzard.cn/news/24304160/index.html")
        );
        assert_ne!(
            v[0].external_id, v[1].external_id,
            "不同 URL 的 external_id 必须不同（否则去重会误杀）"
        );
        // 同一 URL 再抽一次 → 同一 external_id（重抓不产生重复行）
        let v2 = extract_html(&row, body).expect("二次抽取同样成功");
        assert_eq!(v2[0].external_id, v[0].external_id);
    }

    #[test]
    fn 解析_lom诡秘之主首页公告结构() {
        // ★ 2026-10-16 实抓 lom.sparknexa.com/home 裁剪的真实结构
        //   （「最新新闻」区 c7-home__announcement-item）。
        let mut row = src_row("html_list", Some(
            r#"(?s)(<a href="/article/\d+"[^>]*class="c7-home__announcement-item"[^>]*>.*?</a>)"#,
        ));
        row.title_selector = Some(r#"announcement-item-title[^>]*>([^<]+)<"#.into());
        row.link_selector = Some(r#"href="(/article/\d+)""#.into());
        row.date_selector =
            Some(r#"announcement-item-time[^>]*>\s*([0-9]{4}/[0-9]{1,2}/[0-9]{1,2})\s*<"#.into());
        let body = concat!(
            r#"<div class="c7-home__announcement-list" data-v-131658a4>"#,
            r#"<a href="/article/534" target="_blank" rel="noopener noreferrer" class="c7-home__announcement-item" data-v-131658a4>"#,
            r#"<div class="c7-home__announcement-item-title" data-v-131658a4>贸易战玩法即将上线！</div>"#,
            r#"<div class="c7-home__announcement-item-time" data-v-131658a4> 2026/10/09 </div></a>"#,
            r#"<a href="/article/526" target="_blank" rel="noopener noreferrer" class="c7-home__announcement-item" data-v-131658a4>"#,
            r#"<div class="c7-home__announcement-item-title" data-v-131658a4>战大帝，拿65装等冒险装备！</div>"#,
            r#"<div class="c7-home__announcement-item-time" data-v-131658a4> 2026/09/15 </div></a></div>"#,
        );
        let v = extract_html(&row, body).expect("lom 页面结构 2026-10-16 实测可解析");
        assert_eq!(v.len(), 2);
        assert_eq!(v[0].title, "贸易战玩法即将上线！");
        assert_eq!(v[0].url.as_deref(), Some("/article/534"), "链接为相对路径，原样保存");
        assert!(v[0].published_at.is_some(), "2026/10/09 应解析出时间戳");
        assert_eq!(v[1].title, "战大帝，拿65装等冒险装备！");
        assert_ne!(v[0].external_id, v[1].external_id);
    }

    #[test]
    fn 解析_zsx诛仙世界官网公告结构() {
        // ★ 2026-10-18 实抓 zxsj.wanmei.com/main.html 裁剪的真实结构：
        //   <a href="/news/game(?:broad|news)/YYYYMMDD/ID.shtml" target="_blank">标题</a>
        //   **发布日期只编在 href 的 8 位日期段**（页面无可见日期文本）
        //   → date_selector 从 href 捕获，考验 parse_dt 的紧凑型分支（④）。
        //   同一链接在页面出现两次（隐藏轮播 + 可见列表）→ 落库按 external_id 去重，
        //   这里断言抽取层给同 URL 的 id 相同（去重根基），且标题/链接/日期都抽得出来。
        let mut row = src_row("html_list", Some(
            r#"(?s)(<a href="/news/game(?:broad|news)/\d{8}/\d+\.shtml"[^>]*>.*?</a>)"#,
        ));
        row.title_selector = Some(r#">([^<]+)</a>"#.into());
        row.link_selector = Some(r#"href="(/news/game(?:broad|news)/\d{8}/\d+\.shtml)""#.into());
        row.date_selector = Some(r#"/(\d{8})/"#.into());
        let body = concat!(
            r#"<div class="news-list" id="newsListBox"><ul>"#,
            r#"<li><a href="/news/gamenews/20260703/263004.shtml" target="_blank">《诛仙世界》S4赛季「碧落凡心」版本今日...</a></li>"#,
            r#"<li><a href="/news/gamebroad/20261013/264532.shtml" target="_blank">10月14日《诛仙世界》例行维护公告</a></li>"#,
            r#"<li><a href="/news/gamebroad/20261006/264470.shtml" target="_blank">10月7日《诛仙世界》例行维护公告</a></li>"#,
            r#"</ul></div>"#,
            // 隐藏轮播里同一批链接再出现一次（真实页面就是这样，靠 external_id 去重）
            r#"<div class="newstab" style="display:none"><a href="/news/gamebroad/20261013/264532.shtml" target="_blank">10月14日《诛仙世界》例行维护公告</a></div>"#,
        );
        let v = extract_html(&row, body).expect("zsx 页面结构 2026-10-18 实测可解析");
        assert_eq!(v.len(), 4, "3 条唯一链接 + 轮播重复 1 次");
        assert_eq!(v[0].title, "《诛仙世界》S4赛季「碧落凡心」版本今日...");
        assert_eq!(
            v[0].url.as_deref(),
            Some("/news/gamenews/20260703/263004.shtml"),
            "相对路径链接原样保存（与 lom 源同 precedent）"
        );
        assert_eq!(
            fmt(v[0].published_at),
            "07-03 00:00",
            "href 里的 20260703 应解析成北京时间当天 0 点"
        );
        assert_eq!(v[1].title, "10月14日《诛仙世界》例行维护公告");
        assert_eq!(fmt(v[1].published_at), "10-13 00:00");
        // 轮播里重复的那条：与列表里那条同 URL → external_id 必须相同，落库才不会灌两行
        assert_eq!(v[3].url.as_deref(), Some("/news/gamebroad/20261013/264532.shtml"));
        assert_eq!(v[3].external_id, v[1].external_id, "同 URL 必须同 id（去重根基）");
        // 二次抽取结果一致（重抓不产生新行）
        let v2 = extract_html(&row, body).expect("二次抽取同样成功");
        assert_eq!(v2.len(), v.len());
        assert_eq!(v2[0].external_id, v[0].external_id);
    }

    #[test]
    fn external_id_稳定可去重() {
        // 同一个 URL 两次抽取必须给出同一个 id —— 否则每次抓取都被当成新公告
        let a = extract_feed("<item><title>t</title><link>https://x/1</link></item>");
        let b = extract_feed("<item><title>t</title><link>https://x/1</link></item>");
        assert_eq!(a[0].external_id, b[0].external_id);
        assert_eq!(fnv("abc"), fnv("abc"));
        assert_ne!(fnv("abc"), fnv("abd"));
    }

    #[test]
    fn 批量入库同一毫秒不撞_uuid() {
        let c = mem();
        let sid = first_source(&c);
        let gid: i64 = c
            .query_row("SELECT game_id FROM announcement_sources WHERE id=?1", [sid], |r| r.get(0))
            .unwrap();
        for i in 0..5 {
            let r = ingest(
                &c,
                IngestRequest {
                    source_id: sid,
                    game_id: gid,
                    title: format!("9月{}日维护公告", 10 + i),
                    url: None,
                    content: format!("维护时间：2026年9月{}日 07:00-14:00", 10 + i),
                    published_at: None,
                    external_id: format!("ext-{}", i),
                },
            )
            .unwrap_or_else(|e| panic!("第 {} 条入库失败（uuid 撞了？）: {}", i, e));
            assert!(r.is_some(), "第 {} 条应产出候选", i);
        }
        let n: i64 = c
            .query_row("SELECT COUNT(*) FROM announcement_raw", [], |r| r.get(0))
            .unwrap();
        assert_eq!(n, 5);
    }

    #[test]
    fn 跳过不得推进抓取窗口() {
        let c = mem();
        let sid = first_source(&c);
        let t0 = now_ms();
        c.execute(
            "UPDATE announcement_sources SET enabled=1, interval_min=120, last_fetched_at=?1 WHERE id=?2",
            rusqlite::params![t0, sid],
        )
        .unwrap();

        let o = fetch_source(&c, sid).unwrap();
        assert_eq!(o.status, "skipped");
        let t1: i64 = c
            .query_row(
                "SELECT last_fetched_at FROM announcement_sources WHERE id=?1",
                [sid],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(
            t1, t0,
            "跳过不得改动 last_fetched_at —— 改了就会窗口自锁：点得越勤越永远不再真实抓取"
        );

        // 连点第二次仍然跳过，且时间戳依旧不变（自锁状态下的调用也能通过"返回 skipped"的弱断言）
        let o2 = fetch_source(&c, sid).unwrap();
        assert_eq!(o2.status, "skipped");
        let t2: i64 = c
            .query_row(
                "SELECT last_fetched_at FROM announcement_sources WHERE id=?1",
                [sid],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(t2, t0);
    }

    #[test]
    fn 非官方源一律拒抓() {
        let c = mem();
        let sid = first_source(&c);
        c.execute(
            "UPDATE announcement_sources SET kind='third_party', last_fetched_at=NULL WHERE id=?1",
            [sid],
        )
        .unwrap();
        let e = fetch_source(&c, sid).unwrap_err();
        assert!(e.contains("只允许官方源"), "实际错误: {}", e);
    }

    #[test]
    fn 未实现的抓取方式明说不猜() {
        let c = mem();
        let sid = first_source(&c);
        c.execute(
            "UPDATE announcement_sources SET fetch_mode='json_api', last_fetched_at=NULL WHERE id=?1",
            [sid],
        )
        .unwrap();
        let o = fetch_source(&c, sid).unwrap();
        assert_eq!(o.status, "error");
        assert!(o.error.unwrap().contains("json_api"), "要说清是不支持，而不是伪装成'无数据'");
    }

    #[test]
    fn url_兜底校验挡住第三方与非法协议() {
        assert!(check_source_url("https://dnf.qq.com/news").is_ok());
        assert!(check_source_url("http://xyq.163.com/").is_ok());
        // 非 http(s) 协议
        assert!(check_source_url("file:///C:/Windows/win.ini").is_err());
        assert!(check_source_url("javascript:alert(1)").is_err());
        // 第三方交易平台（类型被改写成 official_web 也拦得住）
        assert!(check_source_url("https://www.dd373.com/s-xxx.html").is_err());
        assert!(check_source_url("https://www.7881.com/").is_err());
        // user@host 伪装：真 host 在 @ 之后
        assert!(check_source_url("https://dnf.qq.com@www.dd373.com/x").is_err());
        assert!(check_source_url("https://user@dnf.qq.com/x").is_ok());
    }

    #[test]
    fn 抓取前也会拦第三方_url() {
        let c = mem();
        let sid = first_source(&c);
        c.execute(
            "UPDATE announcement_sources SET kind='official_web', url='https://www.dd373.com/x',
                    last_fetched_at=NULL WHERE id=?1",
            [sid],
        )
        .unwrap();
        let e = fetch_source(&c, sid).unwrap_err();
        assert!(e.contains("第三方交易平台"), "实际错误: {}", e);
    }

    #[test]
    fn seed_公告源不含第三方交易平台() {
        let c = mem();
        let mut stmt = c
            .prepare("SELECT url, kind FROM announcement_sources")
            .unwrap();
        let rows: Vec<(String, String)> = stmt
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap()
            .collect::<Result<Vec<_>, _>>()
            .unwrap();
        assert!(!rows.is_empty(), "seed 应有公告源");
        for (url, kind) in rows {
            let u = url.to_lowercase();
            for bad in ["dd373", "7881", "5173", "taobao", "交易"] {
                assert!(!u.contains(bad), "公告源不得含第三方交易平台: {}", url);
            }
            assert!(kind.starts_with("official"), "公告源必须是官方类型: {}", url);
        }
    }

    /// ★ LIMIT 守卫：候选公告列表的上限不能被顺手删掉。
    ///
    /// list_candidates 的两条分支是**两条独立的 SQL 字面量**
    /// （带 game_id / 不带 game_id），只给一条加 LIMIT 是本次改动最容易漏的地方，
    /// 所以两条都真的插入 CANDIDATE_LIMIT + 5 行再查、都断言行数等于上限。
    #[test]
    fn 候选公告列表最多返回200行() {
        let c = mem();
        let sid = first_source(&c);
        let g: i64 = c
            .query_row(
                "SELECT game_id FROM announcement_sources WHERE id=?1",
                [sid],
                |r| r.get(0),
            )
            .unwrap();
        // 候选表对 announcement_raw 有外键，先造一条原始公告
        c.execute(
            "INSERT INTO announcement_raw (uuid, source_id, game_id, title, fetched_at)
             VALUES ('raw-limit-test', ?1, ?2, '测试公告', 0)",
            rusqlite::params![sid, g],
        )
        .unwrap();
        let raw = c.last_insert_rowid();

        let n = CANDIDATE_LIMIT + 5;
        for i in 0..n {
            c.execute(
                "INSERT INTO announcement_candidates
                     (uuid, raw_id, game_id, event_type, name, parse_method, status, created_at)
                 VALUES (?1, ?2, ?3, 'activity', ?4, 'single_time', 'pending', ?5)",
                rusqlite::params![
                    format!("ac-limit-test-{}", i),
                    raw,
                    g,
                    format!("限流测试候选 {}", i),
                    1_700_000_000_000i64 + i
                ],
            )
            .unwrap();
        }

        // 分支一：带 game_id
        let rows = list_candidates(&c, Some(g), "pending").unwrap();
        assert_eq!(
            rows.len() as i64, CANDIDATE_LIMIT,
            "插了 {} 条候选、返回 {} 条 —— 带 game_id 分支的 LIMIT {} 是不是被删了？",
            n, rows.len(), CANDIDATE_LIMIT
        );

        // 分支二：不带 game_id
        let all = list_candidates(&c, None, "pending").unwrap();
        assert_eq!(
            all.len() as i64, CANDIDATE_LIMIT,
            "插了 {} 条候选、返回 {} 条 —— 不带 game_id 分支的 LIMIT {} 是不是被删了？",
            n, all.len(), CANDIDATE_LIMIT
        );
    }

    // ══════════════════════════════════════════════════════════════
    // ★ v4.82.0（P1-1）：六款官网公告源选择器的真实页面回归守卫
    //
    // 每个 body 都是 2026-10-18 curl 实抓页面的原样裁剪（dnf/wow/mhxy/dhxy2/tx3/poe2），
    // GBK 样本已按线上路径先过 decode_body 转成 UTF-8（解码本身在 market.rs 单测）。
    // 选择器与 scripts/seed_announce_p11_a/b_20261018.sql 里逐字一致 ——
    // 种子改了选择器这里必须同步改，否则门禁放行、线上抓空。
    // ══════════════════════════════════════════════════════════════

    #[test]
    fn 解析_dnf公告频道结构_v4_82_0() {
        // 2026-10-18 实抓 dnf.qq.com webplat 498 公告频道（UTF-8）
        let mut row = src_row("html_list", Some(
            r#"(?s)(<a href="/webplat/info/news_version3/119/495/498/m21449/[^"]*"[^>]*class="newslist-link">.*?</a>)"#,
        ));
        row.title_selector = Some(r#"newslist-tit[^>]*>([^<]+)<"#.into());
        row.link_selector = Some(r#"href="(/webplat/info/news_version3/119/495/498/m21449/[^"]+)""#.into());
        row.date_selector = Some(r#"newslist-time[^>]*>([^<]+)<"#.into());
        let v = extract_html(&row, r#"<li>
							<a href="/webplat/info/news_version3/119/495/498/m21449/202610/992231.shtml" target="_blank" class="newslist-link">
								<span class="newslist-image">
									<img src="" class="newslist-image-img" alt="公告">
								</span>
								<p class="newslist-info">
									<span class="newslist-text">
										<span class="newslist-time">2026-10-17</span>
										<span class="newslist-tag">公告</span>
									</span>
									<span class="newslist-tit">米歇尔攻坚战审判模式排名竞逐活动提示</span>
								</p>
							</a>
						</li>
											<li>
							<a href="/webplat/info/news_version3/119/495/498/m21449/202610/992217.shtml" target="_blank" class="newslist-link">
								<span class="newslist-image">
									<img src="" class="newslist-image-img" alt="公告">
								</span>
								<p class="newslist-info">
									<span class="newslist-text">
										<span class="newslist-time">2026-10-16</span>
										<span class="newslist-tag">公告</span>
									</span>
									<span class="newslist-tit">10月17日 5点30分停机更新公告</span>
								</p>
							</a>
						</li>"#).expect("dnf 公告页 2026-10-18 实测可解析");
        assert_eq!(v.len(), 2, "两条公告各命中一次");
        assert_eq!(v[0].title, "米歇尔攻坚战审判模式排名竞逐活动提示");
        assert_eq!(v[1].title, "10月17日 5点30分停机更新公告");
        assert_eq!(
            v[0].url.as_deref(),
            Some("/webplat/info/news_version3/119/495/498/m21449/202610/992231.shtml")
        );
        assert_eq!(
            tz().timestamp_millis(v[0].published_at.expect("newslist-time 应解析出发布时间")).format("%Y-%m-%d").to_string(),
            "2026-10-17",
            "日期取可见 newslist-time，不是 URL 年月"
        );
        assert_ne!(v[0].external_id, v[1].external_id);
    }

    #[test]
    fn 解析_wow新闻列表结构_v4_82_0() {
        // 2026-10-18 实抓 wow.blizzard.cn/news/（Pane-list 区，UTF-8）
        let mut row = src_row("html_list", Some(
            r#"(?s)(<a href="https://wow\.blizzard\.cn/news/[^"]+">\s*<div class="br-top"></div>.*?</a>)"#,
        ));
        row.title_selector = Some(r#"list-title[^>]*>([^<]+)<"#.into());
        row.link_selector = Some(r#"href="(https://wow\.blizzard\.cn/news/[^"]+)""#.into());
        row.date_selector = Some(r#"data-time="([^"]+)""#.into());
        let v = extract_html(&row, r#"<a href="https://wow.blizzard.cn/news/20261016/40565_1316835.html">
                        <div class="br-top"></div>
                        <div class="list-item">
                                                                                                                   <div class="list-img"><div class="img-box"><img src="https://nie.res.netease.com/r/pic/20261008/e3578eb0-118f-4b00-a35c-bb73769b88dc.jpg" alt="10月16日“至暗之夜”第二赛季PvE处罚公告" /></div></div>
                            <div class="list-content">
                                <div class="list-title">10月16日“至暗之夜”第二赛季PvE处罚公告</div>
                                <div class="list-desc">“至暗之夜”第二赛季已全面打响，根据日前发布的《“至暗之夜”第二赛季PvE/PvP治理公告》，《魔兽世界》国服运营团队对第二赛季PvE代打、代练等账号共享违规行为进行核查与处罚。</div>
                                <div class="list-time" data-time="2026-10-16" data-timestamp="1792132320000"></div>
                            </div>
                        </div>
                        <div class="br-bottom"></div>
                    </a>
                                       <a href="https://wow.blizzard.cn/news/20261016/40565_1316807.html">
                        <div class="br-top"></div>
                        <div class="list-item">
                                                                                                                   <div class="list-img"><div class="img-box"><img src="https://nie.res.netease.com/r/pic/20261016/fdaf9883-b80a-421d-a334-7275cf3d739d.png" alt="雷克萨风格礼包暂缓上架" /></div></div>
                            <div class="list-content">
                                <div class="list-title">雷克萨风格礼包暂缓上架</div>
                                <div class="list-desc">10月16日更新:原定于今日（10月16日）全球同步上架的【兽王的召唤礼包】及【荒野勇士礼包】由于技术原因，将暂缓上架。最终上架时间请关注官方最新资讯。</div>
                                <div class="list-time" data-time="2026-10-16" data-timestamp="1792117200000"></div>
                            </div>
                        </div>
                        <div class="br-bottom"></div>
                    </a>"#).expect("wow 新闻页 2026-10-18 实测可解析");
        assert_eq!(v.len(), 2);
        assert_eq!(v[0].title, "10月16日“至暗之夜”第二赛季PvE处罚公告");
        assert_eq!(v[1].title, "雷克萨风格礼包暂缓上架");
        assert_eq!(
            v[0].url.as_deref(),
            Some("https://wow.blizzard.cn/news/20261016/40565_1316835.html")
        );
        assert_eq!(
            tz().timestamp_millis(v[0].published_at.expect("data-time 应解析出发布时间")).format("%Y-%m-%d").to_string(),
            "2026-10-16"
        );
    }

    #[test]
    fn 解析_mhxy维护公告页结构_v4_82_0() {
        // 2026-10-18 实抓 xyq.163.com/news/update/（GBK→UTF-8）
        let mut row = src_row("html_list", Some(
            r#"(?s)(<a href="//xyq\.163\.com/wh/\d{8}/[^"]*"[^>]*>.*?</a>)"#,
        ));
        row.title_selector = Some(r#"sTitle[^>]*>([^<]+)<"#.into());
        row.link_selector = Some(r#"href="(//xyq\.163\.com/wh/\d{8}/[^"]+)""#.into());
        row.date_selector = Some(r#"class="time"[^>]*>([^<]+)<"#.into());
        let v = extract_html(&row, r#"<li class="list">
                                                <a href="//xyq.163.com/wh/20261009/4907_1316127.html" target="_blank" title="2026年10月13日定期维护公告：云游道人再临三界">
                                                    <div class="pic">
                                                                                                                <img src="https://xyq.res.netease.com/pc/gw/20160913200024/img/news_b893f0b.jpg" alt="">
                                                                                                            </div>
                                                    <div class="channnel-title">
                                                        <span class="sChannel">维护</span> 
                                                                                                                <span class="sTitle">2026年10月13日定期维护公告：云游道人再临三界</span>
                                                                                                                
                                                        <span class="time">10/12</span>
                                                    </div>
                                                                                                        <div class="desc">亲爱的玩家朋友： 为保证服务器的运行稳定和服务质量，《梦幻西游》所有服务器将于2026年10月13日上午8:00停机，进行每周例行的维护工作。预计维护时间为上午8:00至9:30，请各位玩家相互转告，并提前留意游戏时间，以免造成不必要的损失。</div>
                                                                                                    </a>
                                            </li>
                                                                                     <li class="list">
                                                <a href="//xyq.163.com/wh/20260930/4907_1315551.html" target="_blank" title="2026年10月6日定期维护公告">
                                                    <div class="pic">
                                                                                                                <img src="https://xyq.res.netease.com/pc/gw/20160913200024/img/news_b893f0b.jpg" alt="">
                                                                                                            </div>
                                                    <div class="channnel-title">
                                                        <span class="sChannel">维护</span> 
                                                                                                                <span class="sTitle">2026年10月6日定期维护公告</span>
                                                                                                                
                                                        <span class="time">10/05</span>
                                                    </div>
                                                                                                        <div class="desc">亲爱的玩家朋友： 为保证服务器的运行稳定和服务质量，《梦幻西游》所有服务器将于2026年10月6日上午8:00停机，进行每周例行的维护工作。预计维护时间为上午8:00至9:30，请各位玩家相互转告，并提前留意游戏时间，以免造成不必要的损失。</div>
                                                                                                    </a>
                                            </li>"#).expect("mhxy 维护公告页 2026-10-18 实测可解析");
        assert_eq!(v.len(), 2);
        assert_eq!(v[0].title, "2026年10月13日定期维护公告：云游道人再临三界");
        assert_eq!(v[1].title, "2026年10月6日定期维护公告");
        assert_eq!(
            v[0].url.as_deref(),
            Some("//xyq.163.com/wh/20261009/4907_1316127.html"),
            "协议相对链接原样入库"
        );
        assert_eq!(
            tz().timestamp_millis(v[0].published_at.expect("span.time 短日期应解析出发布时间")).format("%Y-%m-%d").to_string(),
            "2026-10-12",
            "发布日取可见 time（10/12），不是标题里的维护日 10/13"
        );
    }

    #[test]
    fn 解析_dhxy2新闻列表结构_v4_82_0() {
        // 2026-10-18 实抓 xy2.163.com/news/（GBK→UTF-8；news+notice 两类链接）
        let mut row = src_row("html_list", Some(
            r#"(?s)(<li>\s*<span class="time">\s*\d{4}/\d{1,2}/\d{1,2}\s*</span>\s*<a href="//xy2\.163\.com/news/(?:news|notice)/\d{8}/[^"]*"[^>]*>[^<]*</a>\s*</li>)"#,
        ));
        row.title_selector = Some(r#">([^<]+)</a>"#.into());
        row.link_selector = Some(r#"href="(//xy2\.163\.com/news/(?:news|notice)/\d{8}/[^"]+)""#.into());
        row.date_selector = Some(r#"class="time"[^>]*>([^<]+)<"#.into());
        let v = extract_html(&row, r#"<li>
                            <span class="time">
                                2026/10/18
                            </span>
                                                        <a href="//xy2.163.com/news/news/20261018/15205_1316915.html" target="_blank">
                                [新闻] 霜凝剑刃志高昂！158届比武大会十六强出炉
                            </a>
                                                    </li><li>
                            <span class="time">
                                2026/10/14
                            </span>
                                                        <a href="//xy2.163.com/news/notice/20261013/15207_1316484.html" target="_blank">
                                [公告] 2026年10月15日停机维护公告
                            </a>
                                                    </li>"#).expect("dhxy2 新闻页 2026-10-18 实测可解析");
        assert_eq!(v.len(), 2, "一条新闻 + 一条公告");
        assert_eq!(v[0].title, "[新闻] 霜凝剑刃志高昂！158届比武大会十六强出炉");
        assert_eq!(v[1].title, "[公告] 2026年10月15日停机维护公告");
        assert_eq!(
            v[1].url.as_deref(),
            Some("//xy2.163.com/news/notice/20261013/15207_1316484.html"),
            "notice 公告链接也要抓"
        );
        assert_eq!(
            tz().timestamp_millis(v[0].published_at.expect("span.time 应解析出发布时间")).format("%Y-%m-%d").to_string(),
            "2026-10-18"
        );
    }

    #[test]
    fn 解析_tx3维护公告页结构_v4_82_0() {
        // 2026-10-18 实抓 tx3.163.com/news/update/（GBK→UTF-8）
        let mut row = src_row("html_list", Some(
            r#"(?s)(<a href="//tx3\.163\.com/news/\d{8}/[^"]*"[^>]*>.*?</a>)"#,
        ));
        row.title_selector = Some(r#"(?:<h4[^>]*>|>)([^<]+)</(?:h4[^>]*|a)>"#.into());
        row.link_selector = Some(r#"href="(//tx3\.163\.com/news/\d{8}/[^"]+)""#.into());
        row.date_selector = Some(r#"/(\d{8})/"#.into());
        let v = extract_html(&row, r#"<div class="cont1_boxZLi">
                            <a href="//tx3.163.com/news/20261013/9399_1316502.html" title="《天下3》10月14日更新公告（版本2.0.1560）" target="_blank">
                                <!-- <h2>公告</h2> -->
                                <span class="date"><span class="year">2026</span>/10/13</span>
                                <h4>《天下3》10月14日更新公告（版本2.0.1560）</h4>
                                <!-- <p>　　前往查看更新内容详解</p> -->
                                                                <p>　　前往查看更新内容详解</p>
                                                                <!-- 获取类别 -->
                                <div class="getKind" style="display: none;">公告</div>
                                <div class="pageInfoudf1" style="display: none;">天下3公告</div>
                            </a><div class="cont1_boxZLi">
                            <a href="//tx3.163.com/news/20261012/9399_1316343.html" title="《天下3》10月14日更新预告" target="_blank">
                                <!-- <h2>公告</h2> -->
                                <span class="date"><span class="year">2026</span>/10/12</span>
                                <h4>《天下3》10月14日更新预告</h4>
                                <!-- <p>　　《天下3》将于10月14日进行版本更新。以下为版本更新预告，实际更新内容以更新公告为准。</p> -->
                                                                <p>　　《天下3》将于10月14日进行版本更新。以下为版本更新预告，实际更新内容以更新公告为准。</p>
                                                                <!-- 获取类别 -->
                                <div class="getKind" style="display: none;">公告</div>
                                <div class="pageInfoudf1" style="display: none;">天下3公告</div>
                            </a>"#).expect("tx3 维护公告页 2026-10-18 实测可解析");
        assert_eq!(v.len(), 2);
        assert_eq!(v[0].title, "《天下3》10月14日更新公告（版本2.0.1560）");
        assert_eq!(v[1].title, "《天下3》10月14日更新预告");
        assert_eq!(
            v[0].url.as_deref(),
            Some("//tx3.163.com/news/20261013/9399_1316502.html")
        );
        assert_eq!(
            tz().timestamp_millis(v[0].published_at.expect("URL 8 位段应解析出发布时间")).format("%Y-%m-%d").to_string(),
            "2026-10-13",
            "日期从 URL 8 位段派生（可见日期被 span.year 拆两段拼不回来）"
        );
    }

    #[test]
    fn 解析_poe2公告频道结构_v4_82_0() {
        // 2026-10-18 实抓 poe2.qq.com webplat 61920 公告频道（GBK→UTF-8）
        let mut row = src_row("html_list", Some(
            r#"(?s)(<a class="data" href="/webplat/info/news_version3/61550/61917/61920/m22869/[^"]*"[^>]*>[^<]*</a>\s*<span>[^<]*</span>)"#,
        ));
        row.title_selector = Some(r#"class="data"[^>]*>([^<]+)<"#.into());
        row.link_selector = Some(r#"href="(/webplat/info/news_version3/61550/61917/61920/m22869/[^"]+)""#.into());
        row.date_selector = Some(r#"<span>([^<]+)</span>"#.into());
        let v = extract_html(&row, r#"<li>
                    <a href="/webplat/info/news_version3/61550/61917/61920/m22868/list_1.shtml">【公告】</a> <a class="data" href="/webplat/info/news_version3/61550/61917/61920/m22869/202610/991972.shtml" target="_blank">【周年庆巅峰挑战】10月12日停服更新公告</a>
                    <span>2026-10-10</span>
                </li>
                                <li>
                    <a href="/webplat/info/news_version3/61550/61917/61920/m22868/list_1.shtml">【公告】</a> <a class="data" href="/webplat/info/news_version3/61550/61917/61920/m22869/202609/991745.shtml" target="_blank">【周年庆巅峰挑战】9月30日停服更新公告</a>
                    <span>2026-09-29</span>
                </li>"#).expect("poe2 公告页 2026-10-18 实测可解析");
        assert_eq!(v.len(), 2);
        assert_eq!(v[0].title, "【周年庆巅峰挑战】10月12日停服更新公告");
        assert_eq!(v[1].title, "【周年庆巅峰挑战】9月30日停服更新公告");
        assert_eq!(
            v[0].url.as_deref(),
            Some("/webplat/info/news_version3/61550/61917/61920/m22869/202610/991972.shtml")
        );
        assert_eq!(
            tz().timestamp_millis(v[0].published_at.expect("span 日期应解析出发布时间")).format("%Y-%m-%d").to_string(),
            "2026-10-10",
            "发布日取 span（10-10），不是标题里的停服日 10-12"
        );
    }
}
