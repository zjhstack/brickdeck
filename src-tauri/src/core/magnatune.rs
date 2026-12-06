// ★ v4.143.0：Magnatune 可播榜（唯一 keyless / 有真实音频直链 / 带官方热度排序的 CC 源）
//
// ══════════════════════════════════════════════════════════════
// 为什么需要它（用户反馈）：v4.141/4.142 的「热门歌曲榜 / 新歌入榜」只来自 Apple RSS
// 元数据，条目 kind='meta' 没有音频地址，点开榜单一首都播不了；「古风 / 抖音 / 飙升」
// 又长期为空。用户明确要求「排行榜里的音乐能播放、榜单里要有音乐」。
//
// 合规口径（2026-11-15 全网复核 + 本机实测，别放宽）：
//  1. 官方 `https://magnatune.com/info/api` 原文：
//     "Magnatune's whole catalog is open: use it in your app, site, player or AI agent."
//     "Free, no key needed, 120 requests a minute."
//  2. 免费音频授权 = **CC BY-NC-SA 1.0**（非商用 + 署名 + 相同方式共享）。
//     本应用是个人自用、非商用 ✅。每条必须显示 artist / Magnatune / 官方专辑页。
//     API 自带 `credit` 字段（完整署名串），本模块原样落库、界面显示短标。
//  3. **免费版是整曲，但每 30 秒叠一段 Magnatune 口播水印**（官方 previews_note 原文）。
//     必须在条目上如实标注，绝不冒充「无水印商业曲库」。
//  4. 商业曲库 / 30s preview / 洛雪源 / MusicFree / Listen1 / yt-dlp / B 站音频提取
//     仍然全部排除。Magnatune 是**自有 CC 目录**，不是「解锁」任何平台。
//  5. 官方 API 返回 `preview_mp3` 直链（实测 HTTP 200 audio/mpeg）。本项目只做在线播放，
//     不下载、不缓存音频字节、不 re-host；CSP `media-src https:` 已允许。
//  6. 「古风」没有专名合法曲库：实测 q=guzheng / q=guqin = 0，q=chinese = 391 首
//     （中式古典题材）、genre=world = 3945 首。→ 只做**中式古典 / World 近似**，
//     每条如实标注，绝不叫「抖音古风榜」。抖音榜仍无合法自动源，保持清单路径。
//
// 三态纪律（继承 charts.rs）：
//   - 一类清单一次都没拉到 → 该类返回 Err，合并时不拖垮其它分区；
//   - 拉到过但条目为空 → Ok + 空列表；
//   - 飙升首次只有一批 → **如实标注后展示当前热度榜**，绝不伪造名次差。
//
// ★ Apple 教训照搬：**按 list_code 分别判 6 小时新鲜期**，不能用全局 MAX(fetched_at)，
//   否则某一类成功会把其它三类全部挡住。串行 + 节流 + 失败退避一次。
// ══════════════════════════════════════════════════════════════

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use rusqlite::{params, Connection};
use serde_json::Value;

use crate::core::charts::ChartEntry;
use crate::core::web;

pub const SRC: &str = "magnatune";
pub const OFFICIAL_URL: &str = "https://magnatune.com/info/api";
pub const LICENSE_URL: &str = "https://creativecommons.org/licenses/by-nc-sa/1.0/";
pub const LICENSE: &str = "CC BY-NC-SA 1.0";

const API_BASE: &str = "https://magnatune.com/api/tracks";
const AUDIO_HOST: &str = "https://magnatune.com/";
const TIMEOUT_SECS: u64 = 15;
const MAX_BYTES: u64 = 4 * 1024 * 1024;
const FRESH_MS: i64 = 6 * 3600 * 1000;
const KEEP_MS: i64 = 30 * 24 * 3600 * 1000;
const THROTTLE_MS: u64 = 1500;
const PER_LIST: usize = 40;

/// 八类清单。全部实测 200（2026-11-16 用官方 keyless API 复核）：
///   `popular` 30197 / `new` / `q=chinese` 391 / `genre=world` 3945
///   `genre=jazz` 1727 / `genre=classical` 7454 / `genre=rock` 3039（曲风榜）
///   `q=japanese` 524（语种榜；按官方关键词检索，近似非精确语种分类）
/// ★ v4.145.0：新增 4 类供「CC 曲风榜」「语种榜」使用。全部有真实条目，
///   仍是官方 CC BY-NC-SA 可播 MP3，零元数据伪装、零编造。
const LISTS: [(&str, &str); 8] = [
    ("popular", "sort=popular&limit=40"),
    ("new", "sort=new&limit=40"),
    ("chinese", "q=chinese&limit=40"),
    ("world", "genre=world&sort=popular&limit=40"),
    ("jazz", "genre=jazz&sort=popular&limit=40"),
    ("classical", "genre=classical&sort=popular&limit=40"),
    ("rock", "genre=rock&sort=popular&limit=40"),
    ("japanese", "q=japanese&limit=40"),
];

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

struct Row {
    rank: i64,
    track_key: String,
    title: String,
    artist: String,
    album: String,
    genres: String,
    audio_url: String,
    cover_url: String,
    web_url: String,
    credit: String,
    duration_sec: Option<i64>,
}

fn s(v: &Value, key: &str) -> String {
    v.get(key).and_then(Value::as_str).unwrap_or("").trim().to_string()
}

/// 解析官方 `songs[]`。字段缺失 / 音频不是官方域名 / 标题为空 → 该条直接丢弃。
/// 绝不因为一条脏数据把整批丢掉，也绝不把编造的地址塞进榜单。
fn parse_list(body: &str) -> Result<Vec<Row>, String> {
    let v: Value = serde_json::from_str(body).map_err(|e| format!("Magnatune 返回的不是 JSON：{}", e))?;
    if v.get("ok").and_then(Value::as_bool) != Some(true) {
        return Err("Magnatune 返回 ok=false".into());
    }
    let songs = v
        .get("songs")
        .and_then(Value::as_array)
        .ok_or_else(|| "Magnatune 返回里没有 songs 数组".to_string())?;
    let mut out = Vec::with_capacity(songs.len().min(PER_LIST));
    for (i, song) in songs.iter().enumerate().take(PER_LIST) {
        let title = s(song, "name");
        let audio = s(song, "preview_mp3");
        if title.is_empty() || !audio.starts_with(AUDIO_HOST) || !audio.starts_with("https://") {
            continue;
        }
        let sku = s(song, "sku");
        let track_no = song.get("track_no").and_then(Value::as_i64).unwrap_or(i as i64 + 1);
        let key = if sku.is_empty() {
            format!("anon-{}-{}", i, track_no)
        } else {
            format!("{}#{}", sku, track_no)
        };
        let artist = song
            .get("artist")
            .and_then(|a| a.get("name"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string();
        let genres = song
            .get("genres")
            .and_then(Value::as_array)
            .map(|a| a.iter().filter_map(Value::as_str).collect::<Vec<_>>().join("/"))
            .unwrap_or_default();
        let cover = s(song, "cover");
        out.push(Row {
            rank: i as i64 + 1,
            track_key: key,
            title,
            artist,
            album: s(song, "album"),
            genres,
            audio_url: audio,
            // 封面与出处也只认官方域名，避免把第三方图片塞进 CSP 白名单之外的地址。
            cover_url: if cover.starts_with(AUDIO_HOST) { cover } else { String::new() },
            web_url: {
                let u = s(song, "web_url");
                if u.starts_with(AUDIO_HOST) { u } else { String::new() }
            },
            credit: s(song, "credit"),
            duration_sec: song.get("duration_seconds").and_then(Value::as_i64).filter(|n| *n > 0),
        });
    }
    if out.is_empty() {
        return Err("Magnatune 这批里没有一条同时满足「有标题 + 官方音频直链」；按纪律不把它当成空榜。".into());
    }
    Ok(out)
}

fn fetch_list(url: &str) -> Result<Vec<Row>, String> {
    let body = web::http_get_text(url, TIMEOUT_SECS, MAX_BYTES)?;
    parse_list(&body)
}

fn fresh(conn: &Connection, code: &str, now: i64) -> bool {
    conn.query_row(
        "SELECT MAX(batch_at) FROM magnatune_snapshots WHERE list_code=?1",
        [code],
        |r| r.get::<_, Option<i64>>(0),
    )
    .ok()
    .flatten()
    .map(|t| now.saturating_sub(t) < FRESH_MS)
    .unwrap_or(false)
}

fn insert_batch(conn: &Connection, code: &str, batch_at: i64, rows: &[Row]) -> Result<(), String> {
    let tx = conn.unchecked_transaction().map_err(|e| format!("快照事务失败：{}", e))?;
    {
        let mut stmt = tx
            .prepare(
                "INSERT OR IGNORE INTO magnatune_snapshots
                 (batch_at, list_code, rank, track_key, title, artist, album, genres,
                  audio_url, cover_url, web_url, credit, duration_sec)
                 VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13)",
            )
            .map_err(|e| format!("快照写入准备失败：{}", e))?;
        for r in rows {
            stmt.execute(params![
                batch_at,
                code,
                r.rank,
                r.track_key,
                r.title,
                r.artist,
                r.album,
                r.genres,
                r.audio_url,
                r.cover_url,
                r.web_url,
                r.credit,
                r.duration_sec,
            ])
            .map_err(|e| format!("快照写入失败：{}", e))?;
        }
    }
    tx.commit().map_err(|e| format!("快照提交失败：{}", e))
}

/// 用户打开榜单时调用。**按类分别判新鲜期**，只补拉过期/缺失的那一类。
/// 单类失败不影响其它类；全部失败才返回 Err（IPC 层吞掉，其它分区照常可用）。
pub fn ensure_fresh(conn: &Connection, force: bool) -> Result<(), String> {
    let now = now_ms();
    let mut first_fetch = true;
    let mut ok_count = 0usize;
    let mut err = String::new();
    for (code, query) in LISTS {
        if !force && fresh(conn, code, now) {
            ok_count += 1;
            continue;
        }
        if !first_fetch {
            std::thread::sleep(Duration::from_millis(THROTTLE_MS));
        }
        first_fetch = false;
        let url = format!("{}?{}", API_BASE, query);
        // 失败退避一次（与 Apple RSS 同样的 IP 级限流教训）。
        let got = match fetch_list(&url) {
            Ok(v) => Ok(v),
            Err(e1) => {
                std::thread::sleep(Duration::from_millis(THROTTLE_MS * 2));
                fetch_list(&url).map_err(|_| e1)
            }
        };
        match got {
            Ok(rows) => match insert_batch(conn, code, now_ms(), &rows) {
                Ok(()) => ok_count += 1,
                Err(e) => {
                    if err.is_empty() {
                        err = e;
                    }
                }
            },
            Err(e) => {
                if err.is_empty() {
                    err = format!("{}：{}", code, e);
                }
            }
        }
    }
    let _ = conn.execute(
        "DELETE FROM magnatune_snapshots WHERE batch_at < ?1",
        [now.saturating_sub(KEEP_MS)],
    );
    if ok_count > 0 {
        Ok(())
    } else if err.is_empty() {
        Ok(())
    } else {
        Err(err)
    }
}

/// 手动刷新（跳过 6 小时新鲜期）。失败保留旧快照，绝不删旧数据再显示空榜。
pub fn refresh_now(conn: &Connection) -> Result<(), String> {
    ensure_fresh(conn, true)
}

fn latest_batch(conn: &Connection, code: &str) -> Option<i64> {
    conn.query_row(
        "SELECT MAX(batch_at) FROM magnatune_snapshots WHERE list_code=?1",
        [code],
        |r| r.get::<_, Option<i64>>(0),
    )
    .ok()
    .flatten()
}

fn rows_of(conn: &Connection, code: &str, at: i64, limit: usize) -> Result<Vec<Row>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT rank, track_key, title, artist, album, genres, audio_url,
                    cover_url, web_url, credit, duration_sec
             FROM magnatune_snapshots WHERE list_code=?1 AND batch_at=?2
             ORDER BY rank ASC LIMIT ?3",
        )
        .map_err(|e| format!("可播榜读取失败：{}", e))?;
    let rows = stmt
        .query_map(params![code, at, limit as i64], |r| {
            Ok(Row {
                rank: r.get(0)?,
                track_key: r.get(1)?,
                title: r.get(2)?,
                artist: r.get(3)?,
                album: r.get(4)?,
                genres: r.get(5)?,
                audio_url: r.get(6)?,
                cover_url: r.get(7)?,
                web_url: r.get(8)?,
                credit: r.get(9)?,
                duration_sec: r.get(10)?,
            })
        })
        .map_err(|e| format!("可播榜查询失败：{}", e))?
        .filter_map(Result::ok)
        .collect::<Vec<_>>();
    Ok(rows)
}

fn to_entry(r: &Row, note: &str) -> ChartEntry {
    let mut sub = format!(
        "{} · {} · Magnatune · CC BY-NC-SA 1.0 免费版（每 30 秒口播水印）",
        if r.artist.is_empty() { "佚名" } else { &r.artist },
        if r.album.is_empty() { "单曲" } else { &r.album },
    );
    if !note.is_empty() {
        sub = format!("{} · {}", note, sub);
    }
    ChartEntry {
        // 固定 id：重复点「加入歌单」幂等，不会塞进几十条同曲。
        id: format!("mt:{}", r.track_key),
        kind: "cc".into(),
        title: r.title.clone(),
        subtitle: sub,
        url: r.audio_url.clone(),
        favicon: String::new(),
        metric: r.rank,
        // 没有真实热度数值就留空；界面绝不显示 0 冒充有数据。
        metric_label: String::new(),
        delta: None,
        live: false,
        channel: String::new(),
        license: format!("{} · 署名 Magnatune", LICENSE),
        duration_sec: r.duration_sec,
        image: r.cover_url.clone(),
        detail_url: r.web_url.clone(),
        rating: None,
    }
}

/// 取某类清单的**可播**条目。没拉到过 → Err（不是空榜）。
pub fn entries(conn: &Connection, code: &str, limit: usize, note: &str) -> Result<Vec<ChartEntry>, String> {
    let at = latest_batch(conn, code).ok_or_else(|| {
        "尚未成功载入 Magnatune 可播榜（keyless CC BY-NC-SA）。点「↻ 刷新外部榜」重试；这不是「没有上榜曲目」。"
            .to_string()
    })?;
    let rows = rows_of(conn, code, at, limit)?;
    Ok(rows.iter().map(|r| to_entry(r, note)).collect())
}

/// ★ v4.145.0：CC 曲风榜——聚合 jazz / classical / rock 三类可播清单，按 track_key 去重。
/// 每一条都是 Magnatune 官方 CC BY-NC-SA 可播 MP3（不是元数据）；subtitle 标注曲风名。
/// 三类全没拉到 → Err（不伪装空榜）；部分拉到 → 用拉到的，仍 ok。
pub fn genre_entries(conn: &Connection, limit: usize) -> Result<Vec<ChartEntry>, String> {
    let specs = [("jazz", "爵士"), ("classical", "古典"), ("rock", "摇滚")];
    let per = (limit / specs.len()).max(1);
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    let mut ok = 0usize;
    for (code, label) in specs {
        let at = match latest_batch(conn, code) {
            Some(a) => a,
            None => continue,
        };
        let rows = match rows_of(conn, code, at, per) {
            Ok(r) => r,
            Err(_) => continue,
        };
        for r in rows {
            if !seen.insert(r.track_key.clone()) {
                continue;
            }
            out.push(to_entry(&r, &format!("{}曲风 · Magnatune 官方分类", label)));
        }
        ok += 1;
    }
    if ok == 0 {
        return Err("尚未成功载入 Magnatune 曲风榜（爵士/古典/摇滚）。点「↻ 刷新外部榜」重试；这不是「没有上榜曲目」。".into());
    }
    out.truncate(limit);
    Ok(out)
}

/// ★ v4.145.0：语种榜——基于 Magnatune 官方关键词检索（japanese / chinese）。
/// ⚠️ q= 是官方全文检索的**近似**语种归集（按曲目元数据命中），不是精确的语言分类；
///   每条 subtitle 如实标注，绝不冒充「精确语种榜」。全部是可播 MP3。
pub fn lang_entries(conn: &Connection, limit: usize) -> Result<Vec<ChartEntry>, String> {
    let specs = [("japanese", "日语"), ("chinese", "中文")];
    let per = (limit / specs.len()).max(1);
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    let mut ok = 0usize;
    for (code, label) in specs {
        let at = match latest_batch(conn, code) {
            Some(a) => a,
            None => continue,
        };
        let rows = match rows_of(conn, code, at, per) {
            Ok(r) => r,
            Err(_) => continue,
        };
        for r in rows {
            if !seen.insert(r.track_key.clone()) {
                continue;
            }
            out.push(to_entry(&r, &format!("{}近似语种 · 官方关键词检索", label)));
        }
        ok += 1;
    }
    if ok == 0 {
        return Err("尚未成功载入 Magnatune 语种榜（日语/中文近似）。点「↻ 刷新外部榜」重试；这不是「没有上榜曲目」。".into());
    }
    out.truncate(limit);
    Ok(out)
}

/// 飙升：两批 popular 快照的名次差。★ 首次只有一批时**如实标注**后展示当前热度榜，
/// 绝不复制同一批造出「差分为 0」的假飙升，也不给用户一个空榜。
pub fn surge_entries(conn: &Connection, limit: usize) -> Result<Vec<ChartEntry>, String> {
    let cur = latest_batch(conn, "popular").ok_or_else(|| {
        "尚未成功载入 Magnatune 可播榜（keyless CC BY-NC-SA）。点「↻ 刷新外部榜」重试；这不是「没有飙升」。"
            .to_string()
    })?;
    let prev: Option<i64> = conn
        .query_row(
            "SELECT MAX(batch_at) FROM magnatune_snapshots WHERE list_code='popular' AND batch_at < ?1",
            [cur],
            |r| r.get::<_, Option<i64>>(0),
        )
        .ok()
        .flatten();
    let Some(old) = prev else {
        return entries(
            conn,
            "popular",
            limit,
            "暂无两批可比数据 · 先按当前热度展示",
        );
    };
    let now_rows = rows_of(conn, "popular", cur, PER_LIST)?;
    let mut old_rank = std::collections::HashMap::new();
    for r in rows_of(conn, "popular", old, PER_LIST)? {
        old_rank.insert(r.track_key.clone(), r.rank);
    }
    let mut out: Vec<ChartEntry> = now_rows
        .iter()
        .filter_map(|r| {
            let before = *old_rank.get(&r.track_key)?;
            let mut e = to_entry(r, "");
            e.delta = Some(before - r.rank);
            e.metric_label = String::new();
            Some(e)
        })
        .collect();
    // 名次上升优先，其次榜位靠前。
    out.sort_by(|a, b| b.delta.unwrap_or(0).cmp(&a.delta.unwrap_or(0)).then(a.metric.cmp(&b.metric)));
    out.truncate(limit);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mem() -> Connection {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch(include_str!("../data/migrations/0066_magnatune_charts.sql"))
            .unwrap();
        c
    }

    fn put(c: &Connection, at: i64, code: &str, rank: i64, key: &str, title: &str) {
        c.execute(
            "INSERT INTO magnatune_snapshots
             (batch_at,list_code,rank,track_key,title,artist,album,genres,audio_url,cover_url,web_url,credit,duration_sec)
             VALUES (?1,?2,?3,?4,?5,'艺人','专辑','Classical','https://magnatune.com/music/x.mp3',
                     'https://magnatune.com/music/cover.jpg','https://magnatune.com/artists/albums/x/',
                     '\"x\" by 艺人 (Magnatune), CC BY-NC-SA 1.0',223)",
            params![at, code, rank, key, title],
        )
        .unwrap();
    }

    #[test]
    fn 迁移后快照表必须为空_不污染seed门控() {
        let c = mem();
        let n: i64 = c.query_row("SELECT COUNT(*) FROM magnatune_snapshots", [], |r| r.get(0)).unwrap();
        assert_eq!(n, 0);
        assert!(entries(&c, "popular", 20, "").is_err());
    }

    #[test]
    fn 解析只认官方音频直链且保留署名() {
        let body = r#"{"ok":true,"songs":[
          {"sku":"a-b","track_no":1,"name":"Good","artist":{"name":"Artist"},
           "preview_mp3":"https://magnatune.com/music/a/good.mp3","cover":"https://magnatune.com/music/c.jpg",
           "web_url":"https://magnatune.com/artists/albums/a-b/","credit":"credit text",
           "duration_seconds":210,"genres":["Classical"]},
          {"sku":"evil","track_no":2,"name":"Bad","preview_mp3":"https://evil.example/x.mp3"},
          {"sku":"none","track_no":3,"name":"NoAudio"}]}"#;
        let rows = parse_list(body).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].track_key, "a-b#1");
        assert_eq!(rows[0].credit, "credit text");
        assert_eq!(rows[0].duration_sec, Some(210));
        assert!(parse_list(r#"{"ok":true,"songs":[]}"#).is_err());
    }

    #[test]
    fn 可播条目字段齐全_kind是cc_带音频直链() {
        let c = mem();
        put(&c, 1000, "popular", 1, "a-b#1", "Good");
        let v = entries(&c, "popular", 20, "").unwrap();
        assert_eq!(v.len(), 1);
        assert_eq!(v[0].kind, "cc");
        assert!(v[0].url.starts_with("https://magnatune.com/"));
        assert!(v[0].subtitle.contains("CC BY-NC-SA 1.0"));
        assert!(v[0].subtitle.contains("口播水印"));
        assert_eq!(v[0].license, "CC BY-NC-SA 1.0 · 署名 Magnatune");
        assert_eq!(v[0].detail_url, "https://magnatune.com/artists/albums/x/");
        assert_eq!(v[0].duration_sec, Some(223));
        assert!(v[0].metric_label.is_empty());
    }

    #[test]
    fn 只取最新一批() {
        let c = mem();
        put(&c, 1000, "popular", 1, "old#1", "Old");
        put(&c, 2000, "popular", 1, "new#1", "New");
        let v = entries(&c, "popular", 20, "").unwrap();
        assert_eq!(v.len(), 1);
        assert_eq!(v[0].title, "New");
    }

    #[test]
    fn 首次只有一批时飙升如实标注_不伪造差分() {
        let c = mem();
        put(&c, 1000, "popular", 1, "a#1", "A");
        let v = surge_entries(&c, 20).unwrap();
        assert_eq!(v.len(), 1);
        assert!(v[0].subtitle.contains("暂无两批可比数据"));
        assert!(v[0].delta.is_none());
    }

    #[test]
    fn 两批名次差才给delta() {
        let c = mem();
        put(&c, 1000, "popular", 3, "c#1", "C");
        put(&c, 1000, "popular", 2, "b#1", "B");
        put(&c, 2000, "popular", 1, "c#1", "C");
        put(&c, 2000, "popular", 2, "b#1", "B");
        let v = surge_entries(&c, 20).unwrap();
        assert_eq!(v.len(), 2);
        assert_eq!(v[0].title, "C");
        assert_eq!(v[0].delta, Some(2));
        assert_eq!(v[1].delta, Some(0));
    }
}
