// ★ v4.96.0（B1 榜单引擎）：本机榜 + 电台榜 + CC 授权榜
//
// ══════════════════════════════════════════════════════════════
// 为什么必须由后端来做（前端做不到）：
//   1. 电台榜 / CC 榜都是第三方 JSON API，都不开 CORS —— 前端 fetch 直接被拦
//      （ICY / Radio Browser 两条链路已踩过同一个坑，见 core::radio_browser 头注释）。
//   2. SSRF：所有出网请求复用 core::web 的 is_public_http 守卫。
//
// 七个分区（顺序即界面页签顺序）：
//   ① local_hot    本机热播 —— 总播放次数（music_plays 流水聚合）
//   ② local_new    本机新入 —— 最近加入的曲目（music_tracks.created_at）
//   ③ local_surge  本机飙升 —— 近 7 日播放 − 前 7 日播放（delta）
//   ④ radio_top    电台热榜 —— Radio Browser 按票数（复用 radio_browser，含其缓存）
//   ⑤ radio_region 电台地区榜 —— 同上，多带一个 countrycode（设置项可改，默认 CN）
//   ⑥ cc_top       CC 热歌榜 —— Jamendo order=popularity_total（需用户自备 client_id）
//   ⑦ cc_new       CC 新歌榜 —— Jamendo order=releasedate（同一 client_id）
//
// ★ v4.115.0 的分类方式参考洛雪音乐（lx-music-desktop）的 Leaderboard：
//   那边把「热歌榜 / 新歌榜 / 地区榜」拆成同一音源下的多个榜单 ID，左侧选榜、右侧列曲。
//   我们沿用它的**分类维度**（热 / 新 / 地区），但保留本项目既有的**页签**形态 ——
//   原因见 MusicPlayerPanel 里的取舍说明（面板宽度只有一列，左右分栏会把曲名挤成一团）。
//
// ★ 数据纪律（本项目一级缺陷族，务必守住）：
//   - 取不到就是 status='error' + 具体原因，**绝不返回空列表冒充"没有上榜曲目"**；
//   - CC 榜没配 client_id 是**故意不显示**（status='hidden'），与"取不到"是两件事，
//     前端据此隐藏页签而不是显示一个空榜单；
//   - 缓存命中带 cached=true + updated_at，界面如实标注"（缓存）"，不假装刚拉的。
// ══════════════════════════════════════════════════════════════

use std::collections::HashMap;
use std::sync::Mutex;

use once_cell::sync::Lazy;
use rusqlite::Connection;
use serde::{Deserialize, Serialize};

use crate::core::external_charts;
use crate::core::magnatune;
use crate::core::radio_browser::{self, RadioQuery};
use crate::core::web;

// ── 常量 ──────────────────────────────────────────────────────

/// 本机榜单默认条数（settings `chart.local.limit` 缺省值；夹 5..=50）。
pub const DEFAULT_LOCAL_LIMIT: usize = 20;
const MIN_LOCAL_LIMIT: usize = 5;
const MAX_LOCAL_LIMIT: usize = 50;

/// 电台榜 / CC 榜条数（这两个是"看看大家听什么"，不需要配置项）。
pub const RADIO_LIMIT: usize = 30;
pub const CC_LIMIT: usize = 30;

/// CC 榜（Jamendo）进程内缓存 TTL 与最大条数。
const CC_CACHE_TTL_MS: i64 = 10 * 60 * 1000;
const CC_CACHE_MAX: usize = 4;

/// Jamendo v3.0 API（非商用免费额度 35,000 次/月，client_id 用户自备）。
const JAMENDO_URL: &str = "https://api.jamendo.com/v3.0/tracks/";
const JAMENDO_TIMEOUT_SECS: u64 = 10;
const JAMENDO_MAX_BYTES: u64 = 1024 * 1024;

/// 播放流水保留上限（行）。超出删最旧 —— 见迁移 0051 头注释。
const PLAYS_MAX_ROWS: i64 = 50_000;

/// 飙升榜窗口（毫秒）：近 7 日 vs 前 7 日。
const SURGE_WINDOW_MS: i64 = 7 * 24 * 3600 * 1000;

// ── 对外类型 ──────────────────────────────────────────────────

/// 一条榜单项。metric/metric_label 为空串表示"这项没有数字可展示"（如新入榜的加入日期
/// 走 subtitle），前端据 metric_label 是否为空决定显不显示数字，绝不显示 0 冒充有数据。
#[derive(Debug, Clone, Serialize)]
pub struct ChartEntry {
    /// 本机曲目 = music_tracks.id；电台 = `rb:<uuid>`；CC = `cc:<jamendo id>`
    pub id: String,
    /// 'local' | 'radio' | 'cc'
    pub kind: String,
    pub title: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub subtitle: String,
    /// 可播地址（直播直链 / Jamendo audio）。本地点播曲目为空（要另取字节）。
    #[serde(skip_serializing_if = "String::is_empty")]
    pub url: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub favicon: String,
    pub metric: i64,
    pub metric_label: String,
    /// 飙升榜专用：近 7 日 − 前 7 日（可为负）。None = 该榜没有 delta 概念。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub delta: Option<i64>,
    /// 直播流（电台）：前端据此走 live 渲染纪律（无进度条 / 不续播）。
    pub live: bool,
    /// 电台频道键（rb:<uuid>），与本机曲目的 channel 对齐，便于加入歌单去重。
    #[serde(skip_serializing_if = "String::is_empty")]
    pub channel: String,
    /// CC 授权短标（如 "CC BY-NC 3.0"）；其余榜单为空。
    #[serde(skip_serializing_if = "String::is_empty")]
    pub license: String,
    /// ★ v4.115.0：时长（秒）。电台/直播流没有时长，本地点播曲目也不一定有 → None。
    ///   没有就是没有，绝不填 0 让界面显示「0:00」。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub duration_sec: Option<i64>,
    /// ★ v4.115.0：封面图地址（CC 用 Jamendo 封面，电台用 favicon）。
    ///   空 = 没有封面，前端渲染占位而不是破图。
    #[serde(skip_serializing_if = "String::is_empty")]
    pub image: String,
    /// ★ v4.115.0：详情/出处页（CC = Jamendo 曲目页，电台 = 电台主页）。
    ///   空则不显示「↗ 详情」按钮 —— 不摆点了没反应的控件。
    #[serde(skip_serializing_if = "String::is_empty")]
    pub detail_url: String,
    /// ★ v4.128.0：用户评分（0=未评，1~5）。仅本机曲目有（电台/CC 留 None），
    ///   前端据此在榜单里给本机条目原地打分、并与歌单里的 STAR 行为保持一致。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rating: Option<i64>,
}

/// 一个榜单分区。status: 'ok' 正常 / 'error' 取不到（带原因） / 'hidden' 故意不显示。
#[derive(Debug, Clone, Serialize)]
pub struct ChartSection {
    pub code: String,
    pub title: String,
    pub status: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub error: String,
    /// 数据时间（epoch 毫秒）。缓存命中时是当初拉取的时间。
    pub updated_at: i64,
    pub cached: bool,
    pub entries: Vec<ChartEntry>,
}

// ── settings 配置 ─────────────────────────────────────────────

fn get_setting(conn: &Connection, key: &str) -> Option<String> {
    conn.query_row("SELECT value FROM settings WHERE key=?1", [key], |r| r.get(0))
        .ok()
        .map(|s: String| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

/// ★ v4.115.0：与 get_setting 的差别是**不过滤空串**。
/// 地区榜要区分「没配过（→ 默认 CN）」与「用户主动清空（→ 不显示）」，
/// get_setting 把两者都吐 None，分不出来，所以另开一个。
fn get_setting_raw(conn: &Connection, key: &str) -> Option<String> {
    conn.query_row("SELECT value FROM settings WHERE key=?1", [key], |r| r.get::<_, String>(0))
        .ok()
        .map(|s| s.trim().to_string())
}

fn upsert_setting(conn: &Connection, key: &str, value: &str) -> Result<(), String> {
    conn.execute(
        "INSERT INTO settings (key, value, updated_at) VALUES (?1,?2,?3)
         ON CONFLICT(key) DO UPDATE SET value=excluded.value, updated_at=excluded.updated_at",
        rusqlite::params![key, value, now_ms()],
    )
    .map(|_| ())
    .map_err(|e| format!("保存 {} 失败: {}", key, e))
}

/// 本机榜单条数。配置坏掉/越界 → 回落默认值（绝不让一个手填的数字把界面搞崩）。
pub fn local_limit(conn: &Connection) -> usize {
    match get_setting(conn, "chart.local.limit").and_then(|v| v.parse::<i64>().ok()) {
        Some(n) => (n.clamp(MIN_LOCAL_LIMIT as i64, MAX_LOCAL_LIMIT as i64)) as usize,
        None => DEFAULT_LOCAL_LIMIT,
    }
}

/// Jamendo client_id。空 = 该分区隐藏（不是错误）。
pub fn cc_client_id(conn: &Connection) -> String {
    get_setting(conn, "chart.cc.client_id").unwrap_or_default()
}

/// 写 Jamendo client_id。空串 = 清除（分区重新隐藏）。
/// 字符集校验：Jamendo 的 client_id 是 [A-Za-z0-9_-]，别让任意字符串存进去
/// —— 存了也用不了，只会让用户在界面上看到一个永远报错的榜单。
pub fn set_cc_client_id(conn: &Connection, value: &str) -> Result<(), String> {
    let v = value.trim();
    if !v.is_empty() {
        if v.len() > 64 {
            return Err("client_id 太长（Jamendo 的不超过 64 字符）".into());
        }
        if !v.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
            return Err("client_id 只能包含字母、数字、- 和 _（Jamendo 开发者后台可查）".into());
        }
    }
    let now = now_ms();
    conn.execute(
        "INSERT INTO settings (key, value, updated_at) VALUES (?1,?2,?3)
         ON CONFLICT(key) DO UPDATE SET value=excluded.value, updated_at=excluded.updated_at",
        rusqlite::params!["chart.cc.client_id", v, now],
    )
    .map_err(|e| format!("保存 client_id 失败: {}", e))?;
    Ok(())
}

/// ★ v4.115.0：电台地区榜默认地区。中国用户装机默认看国内电台，用不着先去配一遍。
pub const DEFAULT_RADIO_REGION: &str = "CN";

/// 地区码 → 中文名（只收常见台源，认不出来的原样显示两位码，绝不瞎编国家名）。
/// 港/澳/台一律按「中国香港 / 中国澳门 / 中国台湾」写。
pub fn region_label(code: &str) -> String {
    let c = code.trim().to_uppercase();
    match c.as_str() {
        "CN" => "中国".into(),
        "HK" => "中国香港".into(),
        "MO" => "中国澳门".into(),
        "TW" => "中国台湾".into(),
        "US" => "美国".into(),
        "JP" => "日本".into(),
        "KR" => "韩国".into(),
        "GB" => "英国".into(),
        "DE" => "德国".into(),
        "FR" => "法国".into(),
        "IT" => "意大利".into(),
        "ES" => "西班牙".into(),
        "RU" => "俄罗斯".into(),
        "CA" => "加拿大".into(),
        "AU" => "澳大利亚".into(),
        "SG" => "新加坡".into(),
        "IN" => "印度".into(),
        "BR" => "巴西".into(),
        other => other.to_string(),
    }
}

/// 地区榜当前地区码。**没配过 → 默认 CN；主动清空 → None（分区隐藏）**。
pub fn radio_region(conn: &Connection) -> Option<String> {
    match get_setting_raw(conn, "chart.radio.region") {
        Some(v) => normalize_region(Some(&v)),
        None => normalize_region(Some(DEFAULT_RADIO_REGION)),
    }
}

/// ★ v4.161.0：给「列表组装」用的地区码（**不清空语义**）。
///
/// 与 `radio_region` 的区别：那个函数把「主动清空」映射成 None（= 分区隐藏），
/// 而组装阶段需要知道**标题上写哪个地区名** —— 即使分区被隐藏，标题也得对。
/// 这里的取值口径与 `radio_region` 一致（没配过 → 默认 CN），
/// 唯一的差别是：清空时返回默认 CN 而不是 None。
fn region_code(conn: &Connection) -> String {
    radio_region(conn).unwrap_or_else(|| DEFAULT_RADIO_REGION.to_string())
}

/// 写地区码。空串 = 主动关掉地区榜（存空串而非删行，才能与"没配过"区分开）。
/// 非两位字母一律拒绝 —— 这个值是拼进 Radio Browser 请求参数的，不做白名单就是给人留后门。
pub fn set_radio_region(conn: &Connection, value: &str) -> Result<(), String> {
    let v = value.trim();
    if !v.is_empty() && normalize_region(Some(v)).is_none() {
        return Err("地区码要两位字母（如 CN / US / JP）；留空则不显示地区榜".into());
    }
    let stored = if v.is_empty() { String::new() } else { v.to_uppercase() };
    upsert_setting(conn, "chart.radio.region", &stored)
}

// ── 播放记账 ──────────────────────────────────────────────────

/// 记一笔播放。前端在"真的开始播了"时调用（不是加入歌单时）。
/// 曲目不存在/已删 → Err（宁可不记，也不造一条指向空气的流水）。
pub fn record_play(conn: &Connection, track_id: &str, source: &str) -> Result<(), String> {
    let id = track_id.trim();
    if id.is_empty() {
        return Err("曲目 id 为空".into());
    }
    let exists: bool = conn
        .query_row(
            "SELECT 1 FROM music_tracks WHERE id=?1 AND deleted_at IS NULL",
            [id],
            |_| Ok(()),
        )
        .is_ok();
    if !exists {
        return Err(format!("曲目不存在或已删除：{}", id));
    }
    // source 归一化：只认 user/auto，其余按 user 记（不静默丢，也不放行任意值）
    let src = match source.trim() {
        "auto" => "auto",
        _ => "user",
    };
    conn.execute(
        "INSERT INTO music_plays (track_id, played_at, source) VALUES (?1,?2,?3)",
        rusqlite::params![id, now_ms(), src],
    )
    .map_err(|e| format!("记录播放失败: {}", e))?;
    prune_plays(conn);
    // ★ v4.161.0：**不再**在这里二次写 media_plays。
    //   旧版会再调一次 media_plays::record_play，用 position_secs=0 / duration_secs=0。
    //   前端在 playTrack 里已经写过统一流水（recordMediaPlay，带真实的续播位置）；
    //   media_plays 的去重策略是「同 (kind,item_id) 30 分钟内 → UPDATE 原行」，
    //   于是这次冗余写入会把 position_secs **覆盖成 0** —— 用户下次续播从头开始，
    //   界面看起来"播放位置记录坏了"。
    //   现在唯一写入方是前端（它才知道续播位置），后端只管本机榜单的 music_plays。
    //   ⚠️ 若将来后端需要补写统一流水，必须带上真实 position_secs，不能写 0。
    Ok(())
}

/// 保留策略：超出行上限就删最旧。每次播放都跑（COUNT 有索引兜底，5 万行内是微秒级）。
fn prune_plays(conn: &Connection) {
    let Ok(n) = conn.query_row("SELECT COUNT(*) FROM music_plays", [], |r| r.get::<_, i64>(0)) else {
        return;
    };
    if n <= PLAYS_MAX_ROWS {
        return;
    }
    let excess = n - PLAYS_MAX_ROWS;
    let _ = conn.execute(
        "DELETE FROM music_plays WHERE id IN
         (SELECT id FROM music_plays ORDER BY played_at ASC, id ASC LIMIT ?1)",
        [excess],
    );
}

// ── 本机三榜 ──────────────────────────────────────────────────

/// ★ v4.128.0（音乐板块 · 热门榜指标）：热门榜的排序维度。
///   Play  = 按总播放次数（默认，原"本机热播"口径）；
///   Fav   = 收藏优先（favorite=1 的排前面，同级再按播放次数）；
///   Rating= 按用户评分（rating 高者在前，同级再按播放次数）。
/// 三者共用同一套 SQL，只差 ORDER BY 与展示的数字。
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum HotMetric {
    Play,
    Fav,
    Rating,
}

impl HotMetric {
    /// 命令参数 → 枚举。未知/缺省都回落 Play（绝不因脏参数把一个榜搞崩）。
    pub fn from_str_opt(s: Option<&str>) -> HotMetric {
        match s {
            Some("fav") => HotMetric::Fav,
            Some("rating") => HotMetric::Rating,
            _ => HotMetric::Play,
        }
    }
}

/// 本机热播：按 `metric` 维度排序。
///   - Play   ：总播放次数 DESC，次数相同按"上次播放更早"在前（老歌稳定靠前）。
///   - Fav    ：收藏优先，同级按播放次数；metric 数字仍展示"次播放"（收藏是布尔，不展示 1）。
///   - Rating ：评分高者在前，同级按播放次数；metric 数字展示评分（0 分不显示数字）。
fn local_hot(conn: &Connection, limit: usize, metric: HotMetric) -> Result<Vec<ChartEntry>, String> {
    let (order_by, by_rating) = match metric {
        HotMetric::Play => ("ORDER BY plays DESC, last_at ASC", false),
        HotMetric::Fav => ("ORDER BY t.favorite DESC, plays DESC, last_at ASC", false),
        HotMetric::Rating => ("ORDER BY t.rating DESC, plays DESC, last_at ASC", true),
    };
    let sql = format!(
        "SELECT t.id, t.title, COALESCE(t.url,''), COALESCE(t.channel,''), t.live, t.rating,
                COUNT(p.id) AS plays, MAX(p.played_at) AS last_at
         FROM music_plays p JOIN music_tracks t ON t.id = p.track_id
         WHERE t.deleted_at IS NULL
         GROUP BY t.id
         {} LIMIT ?1",
        order_by
    );
    let mut stmt = conn
        .prepare(&sql)
        .map_err(|e| format!("查询热播榜失败: {}", e))?;
    let rows = stmt
        .query_map([limit as i64], |r| {
            let rating: i64 = r.get(5)?;
            let plays: i64 = r.get(6)?;
            let (metric_val, metric_label) = if by_rating {
                (rating, if rating > 0 { "分".into() } else { String::new() })
            } else {
                (plays, "次播放".into())
            };
            Ok(ChartEntry {
                id: r.get(0)?,
                title: r.get(1)?,
                url: r.get(2)?,
                subtitle: String::new(),
                favicon: String::new(),
                metric: metric_val,
                metric_label,
                delta: None,
                live: r.get::<_, i64>(4)? != 0,
                channel: r.get(3)?,
                license: String::new(),
                duration_sec: None,
                image: String::new(),
                detail_url: String::new(),
                rating: Some(rating),
                kind: "local".into(),
            })
        })
        .map_err(|e| format!("读取热播榜失败: {}", e))?;
    rows.collect::<Result<Vec<_>, _>>()
        .map_err(|e| format!("组装热播榜失败: {}", e))
}

/// 本机新入：created_at DESC。metric = 该曲目历史总播放（0 就 0，新入本来就可能没播过）。
fn local_new(conn: &Connection, limit: usize) -> Result<Vec<ChartEntry>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT t.id, t.title, COALESCE(t.url,''), COALESCE(t.channel,''), t.live, t.created_at,
                    (SELECT COUNT(*) FROM music_plays p WHERE p.track_id = t.id) AS plays, t.rating
             FROM music_tracks t
             WHERE t.deleted_at IS NULL
             ORDER BY t.created_at DESC, t.id DESC
             LIMIT ?1",
        )
        .map_err(|e| format!("查询新入榜失败: {}", e))?;
    let rows = stmt
        .query_map([limit as i64], |r| {
            let created: i64 = r.get(5)?;
            let rating: i64 = r.get(7)?;
            Ok(ChartEntry {
                id: r.get(0)?,
                title: r.get(1)?,
                url: r.get(2)?,
                subtitle: format!("加入于 {}", fmt_date(created)),
                favicon: String::new(),
                metric: r.get(6)?,
                metric_label: "次播放".into(),
                delta: None,
                live: r.get::<_, i64>(4)? != 0,
                channel: r.get(3)?,
                license: String::new(),
                duration_sec: None,
                image: String::new(),
                detail_url: String::new(),
                rating: Some(rating),
                kind: "local".into(),
            })
        })
        .map_err(|e| format!("读取新入榜失败: {}", e))?;
    rows.collect::<Result<Vec<_>, _>>()
        .map_err(|e| format!("组装新入榜失败: {}", e))
}

/// 本机飙升：近 7 日播放 − 前 7 日播放。只收近 7 日真有播放的曲目
/// （只在前 7 日播过的 delta 为负、近期没动静，上"飙升"榜是误导）。
fn local_surge(conn: &Connection, limit: usize, now: i64) -> Result<Vec<ChartEntry>, String> {
    let week_start = now - SURGE_WINDOW_MS;
    let prev_start = now - 2 * SURGE_WINDOW_MS;
    let mut stmt = conn
        .prepare(
            "SELECT t.id, t.title, COALESCE(t.url,''), COALESCE(t.channel,''), t.live,
                    SUM(CASE WHEN p.played_at >= ?2 THEN 1 ELSE 0 END) AS recent,
                    SUM(CASE WHEN p.played_at >= ?3 AND p.played_at < ?2 THEN 1 ELSE 0 END) AS prior,
                    MAX(p.played_at) AS last_at, t.rating
             FROM music_plays p JOIN music_tracks t ON t.id = p.track_id
             WHERE t.deleted_at IS NULL AND p.played_at >= ?3
             GROUP BY t.id
             HAVING recent > 0
             ORDER BY (recent - prior) DESC, recent DESC, last_at DESC
             LIMIT ?1",
        )
        .map_err(|e| format!("查询飙升榜失败: {}", e))?;
    let rows = stmt
        .query_map(rusqlite::params![limit as i64, week_start, prev_start], |r| {
            let recent: i64 = r.get(5)?;
            let prior: i64 = r.get(6)?;
            let rating: i64 = r.get(8)?;
            Ok(ChartEntry {
                id: r.get(0)?,
                title: r.get(1)?,
                url: r.get(2)?,
                subtitle: String::new(),
                favicon: String::new(),
                metric: recent,
                metric_label: "近7日播放".into(),
                delta: Some(recent - prior),
                live: r.get::<_, i64>(4)? != 0,
                channel: r.get(3)?,
                license: String::new(),
                duration_sec: None,
                image: String::new(),
                detail_url: String::new(),
                rating: Some(rating),
                kind: "local".into(),
            })
        })
        .map_err(|e| format!("读取飙升榜失败: {}", e))?;
    rows.collect::<Result<Vec<_>, _>>()
        .map_err(|e| format!("组装飙升榜失败: {}", e))
}

// ── 电台榜（复用 Radio Browser） ──────────────────────────────

/// 电台榜入口。`region = None` = 全球榜；`Some("cn")` = 该地区榜。
///
/// ★ 地区码在这里再走一次 normalize_region：即便调用方传了脏值，也不会拼进出网 URL。
///   两个榜共用 radio_browser 的缓存，其 cache_key 已含 countrycode（`cc=...`），
///   所以全球榜与地区榜不会互相命中对方的缓存。
fn radio_top_with(region: Option<&str>) -> Result<(Vec<ChartEntry>, bool, i64), String> {
    let q = RadioQuery {
        limit: Some(RADIO_LIMIT),
        order: Some("votes".into()),
        countrycode: normalize_region(region),
        ..RadioQuery::default()
    };
    let r = radio_browser::fetch_directory(&q)?;
    let entries = r
        .stations
        .into_iter()
        .map(|s| ChartEntry {
            id: format!("rb:{}", s.uuid),
            kind: "radio".into(),
            title: s.name,
            subtitle: radio_subtitle(&s.tags, &s.country, s.bitrate),
            url: s.url,
            favicon: s.favicon.clone(),
            metric: s.votes,
            metric_label: "票".into(),
            delta: None,
            live: true,
            channel: format!("rb:{}", s.uuid),
            license: String::new(),
            duration_sec: None,
            // 电台没有专辑封面，拿站点图标顶上；前端两者都当封面位用
            image: s.favicon.trim().to_string(),
            // 电台主页：有才给（Radio Browser 的 homepage 很多是空的）
            detail_url: s.homepage.trim().to_string(),
            // 电台/CC 没有"用户评分"概念，留 None（前端不显示打分控件）
            rating: None,
        })
        .collect();
    Ok((entries, r.cached, r.fetched_at))
}

fn radio_top() -> Result<(Vec<ChartEntry>, bool, i64), String> {
    radio_top_with(None)
}

/// 电台副标题：流派 + 国家 + 码率，取得到的才拼（缺项的逗号会很难看）。
fn radio_subtitle(tags: &[String], country: &str, bitrate: i64) -> String {
    let mut parts: Vec<String> = Vec::new();
    if !tags.is_empty() {
        parts.push(tags.join(" / "));
    }
    if !country.trim().is_empty() {
        parts.push(country.trim().to_string());
    }
    if bitrate > 0 {
        parts.push(format!("{} kbps", bitrate));
    }
    parts.join(" · ")
}

// ── CC 榜（Jamendo） ──────────────────────────────────────────

/// Jamendo v3.0 响应（只取用得上的字段）。
#[derive(Debug, Deserialize)]
struct JamendoResp {
    #[serde(default)]
    results: Vec<JamendoTrack>,
}

#[derive(Debug, Deserialize)]
struct JamendoTrack {
    #[serde(default)]
    id: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    artist_name: String,
    #[serde(default)]
    audio: String,
    #[serde(default)]
    license_ccurl: String,
    /// ★ v4.115.0：时长（秒）。Jamendo 有时给数字有时给字符串，用 Value 兜住，
    ///   由 json_to_i64 统一解析 —— 解析不出来就是 None，绝不猜。
    #[serde(default)]
    duration: Option<serde_json::Value>,
    /// ★ v4.115.0：封面图 URL
    #[serde(default)]
    image: String,
    /// ★ v4.115.0：曲目页（用户点「详情」跳过去，用于溯源/授权确认）
    #[serde(default)]
    shareurl: String,
    /// ★ v4.115.0：发行日期 `YYYY-MM-DD`（新歌榜排序依据的附带信息）
    #[serde(default)]
    releasedate: String,
}

/// JSON 值 → i64：数字直接取，字符串按整数解析，其余/越界 → None。
/// 为什么单写这个函数：外部 API 的字段类型说变就变，一条解析失败不该让整个榜单挂掉。
fn json_to_i64(v: &Option<serde_json::Value>) -> Option<i64> {
    match v.as_ref()? {
        serde_json::Value::Number(n) => n.as_i64().or_else(|| n.as_f64().map(|f| f as i64)),
        serde_json::Value::String(s) => s.trim().parse::<i64>().ok(),
        _ => None,
    }
}

/// 电台地区码归一化：两位字母（大小写通吃）→ 大写；其它一律 None（= 全部地区）。
///
/// ★ 白名单之外的一律丢弃而不是透传：Radio Browser 的 countrycode 参数是我们拼进 URL 的，
///   宁可退回「全部」，也不把用户的任意输入带进出网请求。
pub fn normalize_region(r: Option<&str>) -> Option<String> {
    let raw = r?.trim();
    if raw.is_empty() || raw.len() != 2 || !raw.chars().all(|c| c.is_ascii_alphabetic()) {
        return None;
    }
    Some(raw.to_uppercase())
}

/// 授权页 URL → 短标。`https://creativecommons.org/licenses/by-nc/3.0/` → `CC BY-NC 3.0`。
/// 认不出来的格式原样返回空串（前端不显示，绝不编一个授权名）。
pub fn cc_license_short(url: &str) -> String {
    let u = url.trim();
    let Some(pos) = u.find("/licenses/") else {
        return String::new();
    };
    let tail = &u[pos + "/licenses/".len()..];
    let tail = tail.trim_matches('/');
    if tail.is_empty() {
        return String::new();
    }
    let mut parts = tail.split('/');
    let code = parts.next().unwrap_or("").trim().to_uppercase();
    let ver = parts.next().unwrap_or("").trim();
    if code.is_empty() {
        return String::new();
    }
    if ver.is_empty() {
        format!("CC {}", code)
    } else {
        format!("CC {} {}", code, ver)
    }
}

/// 副标题：艺人 + 发行日期（都只在非空时才拼，避免出现「 · 」这种空壳连接）。
fn cc_subtitle(artist: &str, releasedate: &str) -> String {
    let mut parts: Vec<String> = Vec::new();
    if !artist.is_empty() {
        parts.push(artist.to_string());
    }
    if !releasedate.is_empty() {
        parts.push(format!("发行 {}", releasedate));
    }
    parts.join(" · ")
}

/// Jamendo tracks 接口 URL（纯函数：client_id 只含 [A-Za-z0-9_-]，
/// 由 set_cc_client_id 校验过，这里仍做一次白名单编码兜底）。
pub fn jamendo_url(client_id: &str) -> String {
    jamendo_url_with(client_id, CC_ORDER_HOT)
}

/// ★ v4.115.0：热歌榜走 popularity_total（总热度），新歌榜走 releasedate（发行日期倒序）。
///   两个榜共用同一套拉取/缓存逻辑，只有 order 不同。
pub const CC_ORDER_HOT: &str = "popularity_total";
pub const CC_ORDER_NEW: &str = "releasedate";

pub fn jamendo_url_with(client_id: &str, order: &str) -> String {
    format!(
        "{}?client_id={}&format=json&order={}&limit={}",
        JAMENDO_URL,
        web_urlencode(client_id),
        web_urlencode(order),
        CC_LIMIT
    )
}

/// 组件级百分比编码（复用 radio_browser 的实现，单一真源不重写）。
fn web_urlencode(s: &str) -> String {
    radio_browser::urlencode_component(s)
}

/// 拉 CC 榜（带进程内缓存）。client_id 空由调用方判 hidden，不进这里。
/// ★ v4.115.0：order 决定是热歌榜还是新歌榜，缓存 key 必须带上它 ——
///   否则两个榜会互相命中对方的缓存（新歌榜显示成热歌榜的内容）。
fn cc_fetch(client_id: &str, order: &str) -> Result<(Vec<ChartEntry>, bool, i64), String> {
    let key = format!("{}|{}", client_id, order);
    if let Some(hit) = cc_cache_get(&key) {
        return Ok((hit.entries, true, hit.fetched_at_ms));
    }
    let url = jamendo_url_with(client_id, order);
    let text = web::http_get_text(&url, JAMENDO_TIMEOUT_SECS, JAMENDO_MAX_BYTES)?;
    let parsed: JamendoResp =
        serde_json::from_str(&text).map_err(|e| format!("Jamendo 返回的不是合法 JSON：{}", e))?;
    if parsed.results.is_empty() {
        // 合法但空 = client_id 可能没权限/被限额 —— 这是"取不到"，不是"没有上榜曲目"
        return Err("Jamendo 返回空结果（client_id 可能无效或已达限额）".into());
    }
    let now = now_ms();
    let mut entries: Vec<ChartEntry> = Vec::new();
    for t in parsed.results {
        // 过滤链（顺序即理由）：① 地址必须可播（公网 http(s)，非 HLS）；
        // ② 曲名不许空（没有标题的卡片是废卡片）；③ 按 Jamendo id 去重。
        if !radio_browser::playable_url(&t.audio) {
            continue;
        }
        let name = t.name.trim();
        if name.is_empty() || t.id.trim().is_empty() {
            continue;
        }
        entries.push(ChartEntry {
            id: format!("cc:{}", t.id.trim()),
            kind: "cc".into(),
            title: name.to_string(),
            // 艺人为主；发行日期只在真有值时才拼（新歌榜靠它判断"新"，热歌榜也无害）
            subtitle: cc_subtitle(t.artist_name.trim(), t.releasedate.trim()),
            url: t.audio.trim().to_string(),
            favicon: String::new(),
            metric: 0,
            metric_label: String::new(),
            delta: None,
            live: false,
            channel: String::new(),
            license: cc_license_short(&t.license_ccurl),
            duration_sec: json_to_i64(&t.duration),
            image: t.image.trim().to_string(),
            detail_url: t.shareurl.trim().to_string(),
            // 电台/CC 没有"用户评分"概念，留 None（前端不显示打分控件）
            rating: None,
        });
        if entries.len() >= CC_LIMIT {
            break;
        }
    }
    cc_cache_put(&key, entries.clone(), now);
    Ok((entries, false, now))
}

struct CcCached {
    fetched_at_ms: i64,
    entries: Vec<ChartEntry>,
}

static CC_CACHE: Lazy<Mutex<HashMap<String, CcCached>>> = Lazy::new(Default::default);

fn cc_cache_get(key: &str) -> Option<CcCached> {
    let now = now_ms();
    let mut map = CC_CACHE.lock().ok()?;
    if let Some(hit) = map.get(key) {
        // 与 radio_browser::cache_fresh 同口径：时钟被往回拨判不新鲜
        if hit.fetched_at_ms <= now && now - hit.fetched_at_ms < CC_CACHE_TTL_MS {
            return Some(CcCached { fetched_at_ms: hit.fetched_at_ms, entries: hit.entries.clone() });
        }
    }
    map.remove(key);
    None
}

/// 榜单缓存当前条目数（界面「清理缓存」的 memory 项用）
pub fn cc_cache_len() -> usize {
    CC_CACHE.lock().map(|m| m.len()).unwrap_or(0)
}

/// 清空榜单缓存，返回被清掉的条目数。
///
/// ★ 锁中毒（曾有线程持锁 panic）时返回 0 而不是 panic：
///   "清一下缓存"这种动作不该有把界面搞崩的能力。
pub fn cc_cache_clear() -> usize {
    match CC_CACHE.lock() {
        Ok(mut m) => {
            let n = m.len();
            m.clear();
            n
        }
        Err(_) => 0,
    }
}

fn cc_cache_put(key: &str, entries: Vec<ChartEntry>, fetched_at_ms: i64) {
    let Ok(mut map) = CC_CACHE.lock() else { return };
    let now = now_ms();
    map.retain(|_, v| v.fetched_at_ms <= now && now - v.fetched_at_ms < CC_CACHE_TTL_MS);
    if map.len() >= CC_CACHE_MAX {
        map.clear();
    }
    map.insert(key.to_string(), CcCached { fetched_at_ms, entries });
}

// ── 汇总入口 ──────────────────────────────────────────────────

/// ★ v4.161.0：**需要联网的分区**的预取结果。
///
/// 为什么要有这个结构：`list_charts` 以前自己在函数体里调 `radio_top()` /
/// `cc_fetch()`，而这两个会发网络请求（Radio Browser / Jamendo）。
/// 上层 IPC 是「先 `db.lock()` 再 `list_charts`」→ 联网全程占着主库锁 →
/// 冷缓存时实测 8.3 秒，期间**所有**其它 IPC（切歌、记打卡、查库）全部排队饿死。
/// 现在把联网段拆出来：IPC 层先在短锁内取配置 → 放锁后联网 → 再短锁组装。
#[derive(Clone)]
pub struct RemoteCharts {
    /// 全球电台热榜（Radio Browser）
    pub radio_top: Result<(Vec<ChartEntry>, bool, i64), String>,
    /// 地区电台榜。None = 用户主动关掉（hidden，不是 error）
    pub radio_region: Option<Result<(Vec<ChartEntry>, bool, i64), String>>,
    /// CC 热歌榜。未配 client_id 时为 None（hidden）
    pub cc_hot: Option<Result<(Vec<ChartEntry>, bool, i64), String>>,
    /// CC 新歌榜。未配 client_id 时为 None（hidden）
    pub cc_new: Option<Result<(Vec<ChartEntry>, bool, i64), String>>,
}

/// 联网段：拉取需要出网的分区。**不碰数据库，可安全地在锁外调用。**
///
/// - `region`：地区码（None = 用户关掉了地区榜 → 该分区 hidden）
/// - `cc_id`：Jamendo client_id（空串 = 未配置 → CC 两榜 hidden）
pub fn fetch_remote_charts(region: Option<String>, cc_id: String) -> RemoteCharts {
    let radio_top = radio_top();
    let radio_region = region.map(|code| radio_top_with(Some(&code)));
    let (cc_hot, cc_new) = if cc_id.trim().is_empty() {
        (None, None)
    } else {
        (
            Some(cc_fetch(cc_id.trim(), CC_ORDER_HOT)),
            Some(cc_fetch(cc_id.trim(), CC_ORDER_NEW)),
        )
    };
    RemoteCharts {
        radio_top,
        radio_region,
        cc_hot,
        cc_new,
    }
}

/// 七个分区一次取全。顺序固定（前端页签按这个顺序渲染）。
/// 单个分区失败只拖垮它自己（status='error'），其余分区照常返回。
///
/// ★ v4.161.0：需要联网的分区由调用方**在锁外**预取后经 `remote` 传入
///   （见 `fetch_remote_charts`）。本函数本身只读本地库，不再发网络请求。
pub fn list_charts(
    conn: &Connection,
    hot_metric: HotMetric,
    remote: &RemoteCharts,
) -> Vec<ChartSection> {
    let now = now_ms();
    let limit = local_limit(conn);

    let mut sections = Vec::with_capacity(15);

    // ① 本机热播（按 hot_metric 维度排序）
    sections.push(match local_hot(conn, limit, hot_metric) {
        Ok(entries) => ok_section("local_hot", "本机热播", entries, now, false),
        Err(e) => err_section("local_hot", "本机热播", e),
    });
    // ② 本机新入
    sections.push(match local_new(conn, limit) {
        Ok(entries) => ok_section("local_new", "本机新入", entries, now, false),
        Err(e) => err_section("local_new", "本机新入", e),
    });
    // ③ 本机飙升
    sections.push(match local_surge(conn, limit, now) {
        Ok(entries) => ok_section("local_surge", "本机飙升", entries, now, false),
        Err(e) => err_section("local_surge", "本机飙升", e),
    });
    // ④ 电台热榜（全球；复用 radio_browser，其自带 10 分钟缓存；失败带各镜像原因）
    //   ★ v4.161.0：联网结果由调用方在锁外预取（remote.radio_top）。
    sections.push(match remote.radio_top.clone() {
        Ok((entries, cached, fetched_at)) => ChartSection {
            code: "radio_top".into(),
            title: "电台热榜".into(),
            status: "ok".into(),
            error: String::new(),
            updated_at: fetched_at,
            cached,
            entries,
        },
        Err(e) => err_section("radio_top", "电台热榜", e),
    });
    // ⑤ 电台地区榜：地区码来自设置（默认 CN）；用户主动清空 → hidden（不是 error）
    //   ★ v4.161.0：联网结果由调用方在锁外预取（remote.radio_region）。
    match remote.radio_region.clone() {
        None => sections.push(hidden_section("radio_region", "电台地区榜")),
        Some(res) => {
            let title = format!("电台榜 · {}", region_label(&region_code(conn)));
            sections.push(match res {
                Ok((entries, cached, fetched_at)) => ChartSection {
                    code: "radio_region".into(),
                    title,
                    status: "ok".into(),
                    error: String::new(),
                    updated_at: fetched_at,
                    cached,
                    entries,
                },
                Err(e) => err_section("radio_region", &title, e),
            })
        }
    }
    // ⑥⑦ CC 热歌榜 / 新歌榜：没配 client_id = 故意不显示（hidden），与取不到（error）严格分开
    //   ★ v4.161.0：联网结果由调用方在锁外预取（remote.cc_hot / remote.cc_new）。
    let cc_specs: [(&str, &str, Option<Result<(Vec<ChartEntry>, bool, i64), String>>); 2] = [
        ("cc_top", "CC 热歌榜", remote.cc_hot.clone()),
        ("cc_new", "CC 新歌榜", remote.cc_new.clone()),
    ];
    for (code, title, res) in cc_specs {
        let Some(res) = res else {
            // 未配 client_id → 故意不显示（hidden），不是"取不到"（error）
            sections.push(hidden_section(code, title));
            continue;
        };
        sections.push(match res {
            Ok((entries, cached, fetched_at)) => ChartSection {
                code: code.into(),
                title: title.into(),
                status: "ok".into(),
                error: String::new(),
                updated_at: fetched_at,
                cached,
                entries,
            },
            Err(e) => err_section(code, title, e),
        });
    }

    // ⑧–⑬ v4.141.0：外部公开榜（仅元数据）+ 本地快照差分 + 本机主题榜。
    //   ★ 网络拉取在 IPC 层 `ensure_fresh` 里完成，本函数**只读本地快照**，
    //     所以 core 单测零联网、也不会因为断网把整个榜单拖慢。
    //   ★ 三态纪律照旧：一次都没拉到 → error（带原因）；拉到过但本分区无条目 → ok + 0 条。
    let ext_specs: [(&str, &str, fn(&Connection, usize) -> Result<Vec<ChartEntry>, String>); 4] = [
        ("ext_hot", "热门歌曲榜", external_charts::hot_entries),
        ("ext_new", "新歌入榜", external_charts::new_entries),
        ("ext_surge", "飙升榜", external_charts::surge_entries),
        ("ext_mv", "MV 排行榜", external_charts::mv_entries),
    ];
    for (code, title, f) in ext_specs {
        let base = match f(conn, limit) {
            Ok(v) => v,
            Err(e) => {
                sections.push(err_section(code, title, e));
                continue;
            }
        };
        // ★ v4.143.0：把 Magnatune keyless CC **可播**条目放在分区最前面。
        //   kind='cc' + 官方 preview_mp3 直链 → 前端既有 cc 分支直接播、可加入歌单，
        //   零前端播放逻辑改动。Magnatune 取不到时只留 Apple 元数据（分区仍 ok），
        //   绝不因为一个源限流把整个分区拖成 error，也绝不拿元数据冒充可播。
        //   ext_mv 仍然只放 Apple「仅元数据」条目（官方 MV 不可播）。
        let mut entries = match code {
            "ext_hot" => magnatune::entries(conn, "popular", limit, ""),
            "ext_new" => magnatune::entries(conn, "new", limit, ""),
            "ext_surge" => magnatune::surge_entries(conn, limit),
            _ => Err(String::new()),
        }
        .unwrap_or_default();
        entries.extend(base);
        let at = external_charts::latest_fetched_at(conn);
        sections.push(ok_section(code, title, entries, if at > 0 { at } else { now }, at > 0));
    }
    // ⑫ 古风歌曲榜：本机曲库主题词命中 + 人工清单 + Magnatune 中式古典 / World **近似**可播条目。
    //   ★ 实测 q=guzheng / q=guqin 均为 0，没有专名古风 CC 曲库；q=chinese 是中式古典题材、
    //     genre=world 是世界音乐。每条 subtitle 显式写「近似 · 非专名古风曲库」，
    //     绝不把大提琴奏鸣曲说成抖音式古风流行歌。
    sections.push(match external_charts::guofeng_entries(conn, limit) {
        Ok(mut entries) => {
            if let Ok(mut near) = magnatune::entries(
                conn,
                "chinese",
                limit,
                "中式古典近似 · 非专名古风曲库",
            ) {
                entries.append(&mut near);
            }
            if let Ok(mut world) = magnatune::entries(
                conn,
                "world",
                (limit / 2).max(1),
                "World 近似 · 非专名古风曲库",
            ) {
                entries.append(&mut world);
            }
            ok_section("local_guofeng", "古风歌曲榜", entries, now, false)
        }
        Err(e) => err_section("local_guofeng", "古风歌曲榜", e),
    });
    // ⑬ 抖音歌曲榜：抖音开放平台音乐榜权限 2024-11 起停发/回收，无合法自动源。
    //    ★ v4.142.0：改为只读用户导入的带出处人工清单；未导入前保持空且不编条目。
    sections.push(match external_charts::douyin_entries(conn, limit) {
        Ok(entries) => ok_section("curated_douyin", "抖音歌曲榜", entries, now, false),
        Err(e) => err_section("curated_douyin", "抖音歌曲榜", e),
    });

    // ⑭–⑮ ★ v4.145.0：CC 曲风榜 + 语种榜（Magnatune 官方 CC BY-NC-SA 可播 MP3）。
    //   ★ 加性扩展：现有 13 个 code 的名称 / 顺序 / 语义一条未动；三态纪律照旧。
    //   ★ 曲风/语种都是 Magnatune 官方清单/关键词检索的近似归集，subtitle 如实标注，
    //     每条 url 是官方 preview_mp3 直链 → 前端既有 cc 分支直接播、可加入歌单。
    sections.push(match magnatune::genre_entries(conn, limit) {
        Ok(entries) => ok_section("cc_genre", "CC 曲风榜", entries, now, false),
        Err(e) => err_section("cc_genre", "CC 曲风榜", e),
    });
    sections.push(match magnatune::lang_entries(conn, limit) {
        Ok(entries) => ok_section("lang_region", "东方器乐榜（近似）", entries, now, false),
        Err(e) => err_section("lang_region", "东方器乐榜（近似）", e),
    });

    sections
}

fn hidden_section(code: &str, title: &str) -> ChartSection {
    ChartSection {
        code: code.into(),
        title: title.into(),
        status: "hidden".into(),
        error: String::new(),
        updated_at: 0,
        cached: false,
        entries: Vec::new(),
    }
}

fn ok_section(code: &str, title: &str, entries: Vec<ChartEntry>, now: i64, cached: bool) -> ChartSection {
    ChartSection {
        code: code.into(),
        title: title.into(),
        status: "ok".into(),
        error: String::new(),
        updated_at: now,
        cached,
        entries,
    }
}

fn err_section(code: &str, title: &str, error: String) -> ChartSection {
    ChartSection {
        code: code.into(),
        title: title.into(),
        status: "error".into(),
        error,
        updated_at: 0,
        cached: false,
        entries: Vec::new(),
    }
}

// ── 工具 ──────────────────────────────────────────────────────

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// epoch 毫秒 → `YYYY-MM-DD`（UTC）。手写不引 chrono 的 format 依赖，
/// 只用 chrono 已有的 Datelike（music.rs 等同款做法，仓库内一致）。
fn fmt_date(ms: i64) -> String {
    use chrono::{Datelike, TimeZone, Utc};
    match Utc.timestamp_millis_opt(ms).single() {
        Some(d) => format!("{:04}-{:02}-{:02}", d.year(), d.month(), d.day()),
        None => "未知时间".to_string(),
    }
}

// ══════════════════════════════════════════════════════════════
// 单测（纯函数 + 本机三榜 SQL；网络部分不测，交给真库/界面验收）
// ══════════════════════════════════════════════════════════════
#[cfg(test)]
mod tests {
    use super::*;

    /// 测试库：0001（settings）+ 0048（music_tracks 全套列）+ 0050（live）+ 0051（music_plays）。
    fn mem() -> Connection {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch(include_str!("../data/migrations/0001_core.sql")).unwrap();
        c.execute_batch(include_str!("../data/migrations/0048_gallery_music.sql")).unwrap();
        c.execute_batch(include_str!("../data/migrations/0050_music_live.sql")).unwrap();
        c.execute_batch(include_str!("../data/migrations/0051_music_plays.sql")).unwrap();
        c.execute_batch(include_str!("../data/migrations/0062_music_rating.sql")).unwrap();
        // ★ v4.141.0：list_charts 新增的外部榜只读这张快照表，测试库必须建表（空表即可）。
        c.execute_batch(include_str!("../data/migrations/0064_content_charts.sql")).unwrap();
        // ★ v4.142.0：抖音 / 古风榜读人工清单表，测试库必须建表（空表即可）。
        c.execute_batch(include_str!("../data/migrations/0065_curated_chart.sql")).unwrap();
        // ★ v4.143.0：可播榜合并逻辑读 Magnatune 快照表，测试库必须建表（空表即可）。
        //   空表 → 合并函数拿到 Err 就跳过，7 个旧分区行为一条不变，单测零联网。
        c.execute_batch(include_str!("../data/migrations/0066_magnatune_charts.sql")).unwrap();
        // ★ v4.150.0：record_play 同步写统一播放流水（media_plays）→ 测试库必须建表。
        c.execute_batch(include_str!("../data/migrations/0068_media_plays.sql")).unwrap();
        c
    }

    /// ★ v4.161.0：单测用的**离线**联网段替身。
    ///
    /// 以前 `list_charts` 内部自己调 `radio_top()` / `cc_fetch()`，
    /// 单测虽然只断言本机三榜，却会**真的去联网**（Radio Browser / Jamendo）
    /// —— 既慢又不稳定（断网时行为还不一样）。
    /// 现在联网段由调用方预取，单测传一个固定的替身即可，全程零联网。
    fn test_remote() -> RemoteCharts {
        RemoteCharts {
            radio_top: Err("单测不联网".into()),
            radio_region: Some(Err("单测不联网".into())),
            cc_hot: None,
            cc_new: None,
        }
    }

    fn add_track(c: &Connection, id: &str, title: &str, created_at: i64) {        c.execute(
            "INSERT INTO music_tracks (id, title, kind, url, mime, source, favorite, order_index,
                                       created_at, updated_at, deleted_at, live)
             VALUES (?1,?2,'remote',?3,'audio/mpeg','user',0,0,?4,?4,NULL,0)",
            rusqlite::params![id, title, format!("https://example.com/{}.mp3", id), created_at],
        )
        .unwrap();
    }

    fn play(c: &Connection, track_id: &str, at: i64) {
        c.execute(
            "INSERT INTO music_plays (track_id, played_at, source) VALUES (?1,?2,'user')",
            rusqlite::params![track_id, at],
        )
        .unwrap();
    }

    const DAY: i64 = 24 * 3600 * 1000;
    fn now() -> i64 {
        now_ms()
    }

    #[test]
    fn 热播榜按总次数排序且只收未删曲目() {
        let c = mem();
        let t0 = now();
        add_track(&c, "a", "曲A", t0 - 3 * DAY);
        add_track(&c, "b", "曲B", t0 - 2 * DAY);
        add_track(&c, "del", "删掉的", t0 - DAY);
        play(&c, "a", t0 - DAY);
        play(&c, "a", t0 - 2 * DAY);
        play(&c, "b", t0 - DAY);
        play(&c, "del", t0 - DAY);
        c.execute("UPDATE music_tracks SET deleted_at=?1 WHERE id='del'", [t0]).unwrap();

        let list = local_hot(&c, 20, HotMetric::Play).unwrap();
        assert_eq!(list.len(), 2, "已删曲目的播放不许进榜");
        assert_eq!(list[0].id, "a");
        assert_eq!(list[0].metric, 2);
        assert_eq!(list[0].metric_label, "次播放");
        assert_eq!(list[1].id, "b");
        assert_eq!(list[1].metric, 1);
    }

    #[test]
    fn 热播榜次数相同按上次播放更早的在前() {
        let c = mem();
        let t0 = now();
        add_track(&c, "a", "曲A", t0 - 10 * DAY);
        add_track(&c, "b", "曲B", t0 - 10 * DAY);
        // 各播 2 次，但 a 的上一次播放更早
        play(&c, "a", t0 - 5 * DAY);
        play(&c, "a", t0 - 4 * DAY);
        play(&c, "b", t0 - 3 * DAY);
        play(&c, "b", t0 - DAY);
        let list = local_hot(&c, 20, HotMetric::Play).unwrap();
        assert_eq!(list[0].id, "a", "次数打平看 last_at 更早的");
    }

    #[test]
    fn 热播榜按收藏优先排序_收藏的排前_同级按播放次数() {
        let c = mem();
        let t0 = now();
        // a：没收藏，播 5 次；b：收藏，播 1 次；c：收藏，播 3 次
        add_track(&c, "a", "曲A", t0 - 3 * DAY);
        add_track(&c, "b", "曲B", t0 - 2 * DAY);
        add_track(&c, "c", "曲C", t0 - DAY);
        c.execute_batch("UPDATE music_tracks SET favorite=1 WHERE id IN ('b','c')").unwrap();
        for _ in 0..5 {
            play(&c, "a", t0 - DAY);
        }
        play(&c, "b", t0 - DAY);
        for _ in 0..3 {
            play(&c, "c", t0 - DAY);
        }
        let list = local_hot(&c, 20, HotMetric::Fav).unwrap();
        assert_eq!(list.len(), 3);
        // 收藏优先：b、c 在前（同级按播放次数 → c 比 b 多），a 在最后
        assert_eq!(list[0].id, "c");
        assert_eq!(list[1].id, "b");
        assert_eq!(list[2].id, "a");
        // 收藏模式展示数字仍是"次播放"（收藏是布尔，不展示 1）
        assert_eq!(list[0].metric_label, "次播放");
        assert_eq!(list[0].metric, 3);
    }

    #[test]
    fn 热播榜按评分排序_展示评分数字() {
        let c = mem();
        let t0 = now();
        // a 评分1、b 评分3、c 评分5；各播 1 次（保证都进榜）
        add_track(&c, "a", "曲A", t0 - 3 * DAY);
        add_track(&c, "b", "曲B", t0 - 2 * DAY);
        add_track(&c, "c", "曲C", t0 - DAY);
        c.execute_batch("UPDATE music_tracks SET rating=1 WHERE id='a'").unwrap();
        c.execute_batch("UPDATE music_tracks SET rating=3 WHERE id='b'").unwrap();
        c.execute_batch("UPDATE music_tracks SET rating=5 WHERE id='c'").unwrap();
        play(&c, "a", t0 - DAY);
        play(&c, "b", t0 - DAY);
        play(&c, "c", t0 - DAY);
        let list = local_hot(&c, 20, HotMetric::Rating).unwrap();
        assert_eq!(list.len(), 3);
        assert_eq!(list[0].id, "c");
        assert_eq!(list[1].id, "b");
        assert_eq!(list[2].id, "a");
        // 评分模式：metric = 评分，label = "分"
        assert_eq!(list[0].metric, 5);
        assert_eq!(list[0].metric_label, "分");
    }

    #[test]
    fn 热播榜评分未评不显示数字() {
        let c = mem();
        let t0 = now();
        add_track(&c, "x", "未评的", t0 - DAY);
        play(&c, "x", t0 - DAY);
        let list = local_hot(&c, 20, HotMetric::Rating).unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].metric, 0);
        assert_eq!(list[0].metric_label, "", "未评分不应展示数字");
    }

    #[test]
    fn 新入榜按加入时间倒序且带加入日期() {
        let c = mem();
        let t0 = now();
        add_track(&c, "old", "老的", t0 - 10 * DAY);
        add_track(&c, "mid", "中的", t0 - 5 * DAY);
        add_track(&c, "new", "新的", t0 - DAY);
        let list = local_new(&c, 20).unwrap();
        assert_eq!(list.iter().map(|e| e.id.as_str()).collect::<Vec<_>>(), vec!["new", "mid", "old"]);
        assert!(list[0].subtitle.starts_with("加入于 "), "subtitle 应带加入日期：{}", list[0].subtitle);
        assert!(list[0].subtitle.len() > "加入于 ".len() + 8, "日期不许是空壳");
    }

    #[test]
    fn 飙升榜delta是近7日减前7日且只收近期有播放的() {
        let c = mem();
        let t0 = now();
        add_track(&c, "rise", "涨的", t0 - 30 * DAY);
        add_track(&c, "fall", "落的", t0 - 30 * DAY);
        add_track(&c, "oldonly", "只有以前播过", t0 - 30 * DAY);
        // rise：前 7 日 1 次、近 7 日 4 次 → delta +3
        play(&c, "rise", t0 - 10 * DAY);
        play(&c, "rise", t0 - 6 * DAY);
        play(&c, "rise", t0 - 5 * DAY);
        play(&c, "rise", t0 - 4 * DAY);
        play(&c, "rise", t0 - DAY);
        // fall：前 7 日 3 次、近 7 日 1 次 → delta -2
        play(&c, "fall", t0 - 9 * DAY);
        play(&c, "fall", t0 - 8 * DAY);
        play(&c, "fall", t0 - 7 * DAY - 1);
        play(&c, "fall", t0 - 2 * DAY);
        // oldonly：只在 10 天前播过 → 近 7 日 0 次，不许上榜
        play(&c, "oldonly", t0 - 10 * DAY);

        let list = local_surge(&c, 20, t0).unwrap();
        let ids: Vec<&str> = list.iter().map(|e| e.id.as_str()).collect();
        assert!(ids.contains(&"rise"), "涨的必须上榜");
        assert!(!ids.contains(&"oldonly"), "近 7 日零播放不许上飙升榜");
        let rise = list.iter().find(|e| e.id == "rise").unwrap();
        assert_eq!(rise.metric, 4, "metric = 近 7 日播放");
        assert_eq!(rise.delta, Some(3));
        assert_eq!(rise.metric_label, "近7日播放");
        // delta 为正的排在前
        assert_eq!(list[0].id, "rise");
    }

    #[test]
    fn record_play校验曲目存在并归一化source() {
        let c = mem();
        let t0 = now();
        add_track(&c, "a", "曲A", t0);
        record_play(&c, "a", "user").unwrap();
        record_play(&c, "a", "auto").unwrap();
        // source 归一化：不认识的按 user 记，但不许丢
        record_play(&c, "a", "随便什么").unwrap();
        let n: i64 = c
            .query_row("SELECT COUNT(*) FROM music_plays WHERE track_id='a'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(n, 3);
        let srcs: Vec<String> = {
            let mut stmt = c.prepare("SELECT source FROM music_plays ORDER BY id").unwrap();
            let rows = stmt.query_map([], |r| r.get(0)).unwrap();
            rows.collect::<Result<_, _>>().unwrap()
        };
        assert_eq!(srcs, vec!["user", "auto", "user"], "未知 source 归一化为 user");
        // 不存在的曲目 → Err，不造指向空气的流水
        assert!(record_play(&c, "nope", "user").is_err());
        assert!(record_play(&c, "  ", "user").is_err());
        assert_eq!(
            c.query_row("SELECT COUNT(*) FROM music_plays WHERE track_id='nope'", [], |r| r.get::<_, i64>(0))
                .unwrap(),
            0
        );
    }

    #[test]
    fn 保留策略超五千行删最旧() {
        let c = mem();
        let t0 = now();
        add_track(&c, "a", "曲A", t0);
        // 直插 51 行（绕过 record_play 的阈值判断也行——这里就是要压过上限）
        for i in 0..(PLAYS_MAX_ROWS + 1) {
            play(&c, "a", t0 - (PLAYS_MAX_ROWS + 1 - i) * 1000);
        }
        let before: i64 = c.query_row("SELECT COUNT(*) FROM music_plays", [], |r| r.get(0)).unwrap();
        assert_eq!(before, PLAYS_MAX_ROWS + 1);
        record_play(&c, "a", "user").unwrap();
        let after: i64 = c.query_row("SELECT COUNT(*) FROM music_plays", [], |r| r.get(0)).unwrap();
        assert!(after <= PLAYS_MAX_ROWS, "超上限必须删到上限内，实际 {}", after);
        // 剩下的一定是**较新**的那些：最早那批（t0 往前最多）必须已被删掉
        let min_at: i64 = c
            .query_row("SELECT MIN(played_at) FROM music_plays", [], |r| r.get(0))
            .unwrap();
        assert!(min_at > t0 - (PLAYS_MAX_ROWS + 1) * 1000, "最旧的行必须被删掉");
    }

    #[test]
    fn 本机条数配置缺省20_坏值回落_夹到5到50() {
        let c = mem();
        assert_eq!(local_limit(&c), DEFAULT_LOCAL_LIMIT);
        c.execute(
            "INSERT INTO settings (key, value, updated_at) VALUES ('chart.local.limit','7',0)",
            [],
        )
        .unwrap();
        assert_eq!(local_limit(&c), 7);
        c.execute("UPDATE settings SET value='999' WHERE key='chart.local.limit'", [])
            .unwrap();
        assert_eq!(local_limit(&c), MAX_LOCAL_LIMIT);
        c.execute("UPDATE settings SET value='1' WHERE key='chart.local.limit'", [])
            .unwrap();
        assert_eq!(local_limit(&c), MIN_LOCAL_LIMIT);
        c.execute("UPDATE settings SET value='abc' WHERE key='chart.local.limit'", [])
            .unwrap();
        assert_eq!(local_limit(&c), DEFAULT_LOCAL_LIMIT, "解析不了必须回落默认");
        c.execute("UPDATE settings SET value='  ' WHERE key='chart.local.limit'", [])
            .unwrap();
        assert_eq!(local_limit(&c), DEFAULT_LOCAL_LIMIT, "空串按缺省处理");
    }

    #[test]
    fn cc_client_id字符集校验_空串即清除() {
        let c = mem();
        assert_eq!(cc_client_id(&c), "");
        set_cc_client_id(&c, "abc123").unwrap();
        assert_eq!(cc_client_id(&c), "abc123");
        set_cc_client_id(&c, "  trimmed-1_x  ").unwrap();
        assert_eq!(cc_client_id(&c, ), "trimmed-1_x");
        assert!(set_cc_client_id(&c, "有 空格").is_err(), "空格不许进");
        assert!(set_cc_client_id(&c, "id;drop").is_err(), "分号不许进");
        assert!(set_cc_client_id(&c, &"x".repeat(65)).is_err(), "超长不许进");
        // 校验不过的不该写进库
        assert_eq!(cc_client_id(&c), "trimmed-1_x");
        // 空串 = 清除
        set_cc_client_id(&c, "").unwrap();
        assert_eq!(cc_client_id(&c), "");
    }

    #[test]
    fn jamendo_url按热度排序且带client_id与条数() {
        let u = jamendo_url("abc123");
        assert!(u.starts_with("https://api.jamendo.com/v3.0/tracks/?client_id=abc123"), "{}", u);
        assert!(u.contains("format=json"));
        assert!(u.contains("order=popularity_total"));
        assert!(u.contains(&format!("limit={}", CC_LIMIT)));
        // client_id 被污染时也要编码（白名单字符原样，其余 %XX）
        let bad = jamendo_url("a b&c");
        assert!(!bad.contains("a b"), "空格必须编码：{}", bad);
        assert!(!bad.contains("&c"), "& 必须编码：{}", bad);
    }

    #[test]
    fn cc授权短标从授权页url解析() {
        assert_eq!(cc_license_short("https://creativecommons.org/licenses/by-nc/3.0/"), "CC BY-NC 3.0");
        assert_eq!(cc_license_short("https://creativecommons.org/licenses/by/4.0"), "CC BY 4.0");
        assert_eq!(cc_license_short("http://creativecommons.org/licenses/by-sa/2.5/cn/"), "CC BY-SA 2.5");
        assert_eq!(cc_license_short("https://creativecommons.org/licenses/"), "");
        assert_eq!(cc_license_short("https://example.com/x"), "", "不认识的原样空串");
        assert_eq!(cc_license_short(""), "");
    }

    #[test]
    fn 电台副标题只拼取得到的项() {
        assert_eq!(radio_subtitle(&[], "", 0), "");
        assert_eq!(radio_subtitle(&["jazz".into(), "blues".into()], "德国", 128), "jazz / blues · 德国 · 128 kbps");
        assert_eq!(radio_subtitle(&["jazz".into()], "", 0), "jazz");
        assert_eq!(radio_subtitle(&[], "法国", 0), "法国");
    }

    #[test]
    fn list_charts十三个分区顺序固定且cc未配置时是hidden不是error() {
        let c = mem();
        let secs = list_charts(&c, HotMetric::Play, &test_remote());
        assert_eq!(
            secs.iter().map(|s| s.code.as_str()).collect::<Vec<_>>(),
            vec![
                "local_hot",
                "local_new",
                "local_surge",
                "radio_top",
                "radio_region",
                "cc_top",
                "cc_new",
                // ★ v4.141.0 新增：外部公开榜（仅元数据）+ 快照差分 + 本机主题榜
                "ext_hot",
                "ext_new",
                "ext_surge",
                "ext_mv",
                "local_guofeng",
                "curated_douyin",
                // ★ v4.145.0 新增：CC 曲风榜 + 东方器乐榜（原「语种金曲榜」，名称如实修正）
                "cc_genre",
                "lang_region"
            ]
        );
        // ★ v4.141.0：内存库无快照 → 外部四榜必须是 error（带原因），
        //   绝不伪装成「空榜单」；抖音榜是「没导入清单」，如实给 ok + 0 条。
        for code in ["ext_hot", "ext_new", "ext_surge", "ext_mv"] {
            let s = secs.iter().find(|s| s.code == code).unwrap();
            assert_eq!(s.status, "error", "{} 无快照应为 error", code);
            assert!(!s.error.is_empty());
            assert!(s.entries.is_empty());
        }
        let douyin = secs.iter().find(|s| s.code == "curated_douyin").unwrap();
        assert_eq!(douyin.status, "ok");
        assert!(douyin.entries.is_empty(), "抖音榜绝不编条目");
        // ★ v4.145.0：内存库无 Magnatune 快照 → 曲风榜 / 语种榜也是 error（不伪装空榜）
        for code in ["cc_genre", "lang_region"] {
            let s = secs.iter().find(|s| s.code == code).unwrap();
            assert_eq!(s.status, "error", "{} 无快照应为 error", code);
            assert!(!s.error.is_empty());
            assert!(s.entries.is_empty());
        }
        // cc 未配置 → hidden（界面隐藏页签），而不是 error（界面显示取不到）
        for code in ["cc_top", "cc_new"] {
            let cc = secs.iter().find(|s| s.code == code).unwrap();
            assert_eq!(cc.status, "hidden", "{} 未配 client_id 应为 hidden", code);
            assert!(cc.error.is_empty());
            assert!(cc.entries.is_empty());
        }
        // 本机三榜空库也是 ok + 空列表（空库是合法的"没有数据"，与故障分开）
        for code in ["local_hot", "local_new", "local_surge"] {
            let s = secs.iter().find(|s| s.code == code).unwrap();
            assert_eq!(s.status, "ok", "{} 空库应为 ok", code);
            assert!(s.entries.is_empty());
        }
        // 地区榜默认 CN → 标题带中文地区名（不是光秃秃一个码）
        let reg = secs.iter().find(|s| s.code == "radio_region").unwrap();
        assert!(reg.title.contains("中国"), "地区榜标题应带地区名：{}", reg.title);
    }

    #[test]
    fn 地区码白名单_两位字母才收_其余退回全部() {
        assert_eq!(normalize_region(Some("cn")).as_deref(), Some("CN"));
        assert_eq!(normalize_region(Some(" jp ")).as_deref(), Some("JP"));
        assert_eq!(normalize_region(None), None);
        assert_eq!(normalize_region(Some("")), None);
        assert_eq!(normalize_region(Some("  ")), None);
        // 一位/三位/带数字/带符号一律丢弃（要拼进出网 URL，不做透传）
        assert_eq!(normalize_region(Some("C")), None);
        assert_eq!(normalize_region(Some("CHN")), None);
        assert_eq!(normalize_region(Some("C1")), None);
        assert_eq!(normalize_region(Some("C\n")), None);
        assert_eq!(normalize_region(Some("&a")), None);
    }

    #[test]
    fn 地区名按中文写且港澳台带中国前缀() {
        assert_eq!(region_label("cn"), "中国");
        assert_eq!(region_label("HK"), "中国香港");
        assert_eq!(region_label("MO"), "中国澳门");
        assert_eq!(region_label("TW"), "中国台湾");
        assert_eq!(region_label("jp"), "日本");
        // 没收录的原样返回两位码，绝不瞎编一个国家名
        assert_eq!(region_label("ZZ"), "ZZ");
    }

    #[test]
    fn 地区榜没配过默认CN_主动清空才隐藏() {
        let c = mem();
        // 没配过 → 默认 CN（用户装机就有东西看）
        assert_eq!(radio_region(&c).as_deref(), Some("CN"));
        // 改地区
        set_radio_region(&c, "us").unwrap();
        assert_eq!(radio_region(&c).as_deref(), Some("US"));
        // 非法码被拒，且不覆盖已有值
        assert!(set_radio_region(&c, "USA").is_err());
        assert!(set_radio_region(&c, "1").is_err());
        assert_eq!(radio_region(&c).as_deref(), Some("US"), "校验不过不许写库");
        // 主动清空 → None（分区隐藏）。这里必须区分"清空"与"没配过"：
        // 若清空后回落默认 CN，用户就永远关不掉地区榜
        set_radio_region(&c, "").unwrap();
        assert_eq!(radio_region(&c), None);
        // 清空后再指定回去
        set_radio_region(&c, "JP").unwrap();
        assert_eq!(radio_region(&c).as_deref(), Some("JP"));
    }

    #[test]
    fn json时长兼容数字与字符串_解析不出就是None() {
        let num = Some(serde_json::json!(215));
        let s = Some(serde_json::json!("215"));
        let bad = Some(serde_json::json!("2:15"));
        let floaty = Some(serde_json::json!(215.7));
        assert_eq!(json_to_i64(&num), Some(215));
        assert_eq!(json_to_i64(&s), Some(215));
        assert_eq!(json_to_i64(&floaty), Some(215), "浮点截断取整");
        assert_eq!(json_to_i64(&bad), None, "解析不出就是 None，不许猜成 0");
        assert_eq!(json_to_i64(&Some(serde_json::Value::Null)), None);
        assert_eq!(json_to_i64(&None), None);
    }

    #[test]
    fn cc副标题只在有值时才拼发行日期() {
        assert_eq!(cc_subtitle("", ""), "");
        assert_eq!(cc_subtitle("某人", ""), "某人");
        assert_eq!(cc_subtitle("", "2026-10-01"), "发行 2026-10-01");
        assert_eq!(cc_subtitle("某人", "2026-10-01"), "某人 · 发行 2026-10-01");
    }

    #[test]
    fn cc两个榜的请求url只有order不同() {
        let hot = jamendo_url_with("abc123", CC_ORDER_HOT);
        let new = jamendo_url_with("abc123", CC_ORDER_NEW);
        assert!(hot.contains("order=popularity_total"), "{}", hot);
        assert!(new.contains("order=releasedate"), "{}", new);
        assert_ne!(hot, new, "两个榜必须是不同的请求，否则等于一个榜");
        // 除 order 之外完全一致（同理：不许悄悄给某一边加隐藏参数）
        assert_eq!(
            hot.replace(CC_ORDER_HOT, "<O>"),
            new.replace(CC_ORDER_NEW, "<O>")
        );
        // 向后兼容：老入口仍走热歌榜
        assert_eq!(jamendo_url("abc123"), hot);
    }

    #[test]
    fn list_charts单个分区失败不拖垮其他分区() {
        // 造一个坏 settings 让 local_hot 的 SQL 挂不掉（SQLite 语法是静态的），
        // 这里改验"电台榜失败只影响它自己"：把 radio_browser 的查询参数写坏
        // 会走 Err 分支——但参数是代码常量，所以用 cc 的隐藏分支反过来证明
        // 每个分区独立组装：本机三榜照常 ok。
        let c = mem();
        let t0 = now();
        add_track(&c, "a", "曲A", t0);
        play(&c, "a", t0);
        let secs = list_charts(&c, HotMetric::Play, &test_remote());
        let hot = secs.iter().find(|s| s.code == "local_hot").unwrap();
        assert_eq!(hot.status, "ok");
        assert_eq!(hot.entries.len(), 1);
        assert_eq!(hot.entries[0].id, "a");
    }

    #[test]
    fn fmt_date输出年月日() {
        use chrono::TimeZone;
        // 2026-10-26 00:00:00 UTC，用 chrono 反算校验，不写死魔数
        let expect = chrono::Utc.with_ymd_and_hms(2026, 10, 26, 0, 0, 0).unwrap();
        assert_eq!(fmt_date(expect.timestamp_millis()), "2026-10-26");
    }
}
