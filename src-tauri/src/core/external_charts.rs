// ★ v4.141.0（内容源与榜单扩展）：外部公开榜快照 + 本机主题榜
//
// ══════════════════════════════════════════════════════════════
// 合规口径（2026-11-13 全网复核，别放宽）
// ──────────────────────────────────────────────────────────────
//  1. 唯一可自动采集的「单曲热门榜」= Apple Marketing Tools RSS v2
//     https://rss.marketingtools.apple.com/api/v2/{storefront}/music/most-played/{limit}/{kind}.json
//     keyless、每日更新、含 cn / us 等 storefront。**只有元数据**：实测 JSON 里
//     没有 preview / audio / 任何音频字段，有 artworkUrl100（Apple CDN 缩略图）。
//     feed.copyright = "Copyright © 2026 Apple Inc. All rights reserved."
//     → 不是 CC0，本项目只做本地个人展示，不做再分发、不把封面当可自由使用的原图。
//  2. 该服务无 SLA、无明文授权长期缓存/再分发，且实测有 IP 级限流
//     （快速连拉会 502 / 超时，间隔 2~3 秒重试才 200）→ 串行 + 节流 + 6 小时新鲜期
//     + 失败保留旧快照 + 90 天滚动清理，绝不并发猛拉。
//  3. Apple RSS **无 Access-Control-Allow-Origin** → 前端 fetch 会被拦；
//     本模块跑在 Rust 侧，复用 core::web 的 is_public_http SSRF 守卫。
//  4. 「新歌入榜」「飙升」不是去抓各平台的新歌榜/飙升榜（那些没有面向个人开发者的
//     开放授权 API），而是拿**本地两批快照的差分**自算。首次只有一批 → 如实为空，
//     绝不复制一份相同数据造出「差分为 0」的假榜。
//  5. MV 榜同样只取 music-videos 元数据。官方 MV **不可播、不可下载**，
//     条目 kind='meta'（url 为空），前端不显示播放按钮、不显示加入歌单。
//  6. 古风榜走**本机曲库关键词 + 本机播放量**，零外部授权风险，数据必须是用户
//     自己库里真实存在的曲目；抖音热歌没有任何可合法自动接入的开放 API
//     （开放平台 billboard_music 权限 2024-11-05 起停发、11-29 起回收），
//     因此在用户导入带出处的清单之前**保持空**，绝不编造条目。
//
// 三态纪律（继承 charts.rs，不得放宽）：
//   - 一次都没成功拉到过 → status='error' + 具体原因，**不返回空列表冒充「没有上榜」**；
//   - 拉到过但本分区没有条目 → status='ok' + 0 条（如首次快照的差分榜）；
//   - 故意不提供的分区 → status='hidden'。
// ══════════════════════════════════════════════════════════════

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use rusqlite::{params, Connection};
use serde::Deserialize;

use crate::core::charts::ChartEntry;
use crate::core::curated;
use crate::core::web;

const APPLE_RSS_BASE: &str = "https://rss.marketingtools.apple.com/api/v2";
const APPLE_TIMEOUT_SECS: u64 = 12;
const APPLE_MAX_BYTES: u64 = 2 * 1024 * 1024;
/// 6 小时内不重复打 Apple（实测有限流；也避免每次打开榜单都等网络）。
const FRESH_MS: i64 = 6 * 3600 * 1000;
/// 快照保留 90 天（R1 / R7 复核周期配套）。
const KEEP_MS: i64 = 90 * 24 * 3600 * 1000;
/// 两次请求之间的节流间隔。
/// ★ 2026-11-13 实机自检实测：1200ms 时 songs 拉完紧接着拉 music-videos 常返 502
///   （Apple IP 级限流），单独间隔请求稳定 200。提到 2500ms；MV 失败再退避 2 倍（5s）。
const THROTTLE_MS: u64 = 2500;

pub const SRC: &str = "apple_rss";

// ── Apple RSS v2 返回结构（未知字段 serde 自动忽略） ────────────

#[derive(Debug, Deserialize)]
struct AppleFeed {
    feed: AppleFeedBody,
}

#[derive(Debug, Deserialize)]
struct AppleFeedBody {
    #[serde(default)]
    results: Vec<AppleResult>,
}

#[derive(Debug, Deserialize)]
struct AppleResult {
    id: String,
    name: String,
    // 这几个字段在 songs / music-videos 里偶尔缺失或为 null —— 一律 Option + default，
    // 绝不因为一个可选字段就把整份榜单判成「结构异常」。
    #[serde(rename = "artistName", default)]
    artist_name: Option<String>,
    #[serde(default)]
    url: Option<String>,
    #[serde(rename = "artworkUrl100", default)]
    artwork_url: Option<String>,
    #[serde(rename = "releaseDate", default)]
    release_date: Option<String>,
}

/// 拉取后规范化的一行（还没落库）。
#[derive(Debug, Clone)]
struct AppleRow {
    rank: i64,
    entry_id: String,
    title: String,
    artist: String,
    detail_url: String,
    image_url: String,
    release_date: String,
}

/// 从快照表读出的一行。
#[derive(Debug, Clone)]
struct SnapRow {
    rank: i64,
    entry_id: String,
    title: String,
    artist: String,
    detail_url: String,
    image_url: String,
    release_date: String,
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn fetch_apple(storefront: &str, kind: &str, limit: usize) -> Result<Vec<AppleRow>, String> {
    // storefront / kind / limit 都是本模块内部的固定白名单值，不接收用户输入拼 URL。
    let url = format!(
        "{}/{}/music/most-played/{}/{}.json",
        APPLE_RSS_BASE, storefront, limit, kind
    );
    let text = web::http_get_text(&url, APPLE_TIMEOUT_SECS, APPLE_MAX_BYTES)
        .map_err(|e| format!("Apple 公开榜（{}/{}）拉取失败：{}", storefront, kind, e))?;
    let parsed: AppleFeed = serde_json::from_str(&text)
        .map_err(|e| format!("Apple 公开榜返回结构异常（{}/{}）：{}", storefront, kind, e))?;
    let mut out = Vec::with_capacity(parsed.feed.results.len());
    for (i, r) in parsed.feed.results.into_iter().enumerate() {
        out.push(AppleRow {
            rank: (i + 1) as i64,
            entry_id: r.id,
            title: r.name,
            artist: r.artist_name.unwrap_or_default(),
            detail_url: r.url.unwrap_or_default(),
            image_url: r.artwork_url.unwrap_or_default(),
            release_date: r.release_date.unwrap_or_default(),
        });
    }
    if out.is_empty() {
        return Err(format!(
            "Apple 公开榜（{}/{}）返回 0 条；按纪律不把「取不到」当成空榜",
            storefront, kind
        ));
    }
    Ok(out)
}

fn insert_batch(conn: &Connection, storefront: &str, kind: &str, at: i64, rows: &[AppleRow]) -> Result<(), String> {
    let tx = conn
        .unchecked_transaction()
        .map_err(|e| format!("开快照事务失败：{}", e))?;
    for r in rows {
        tx.execute(
            "INSERT INTO chart_snapshots
             (source, storefront, kind, fetched_at, rank, entry_id, title, artist, detail_url, image_url, release_date)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11)",
            params![SRC, storefront, kind, at, r.rank, r.entry_id, r.title, r.artist, r.detail_url, r.image_url, r.release_date],
        )
        .map_err(|e| format!("写快照失败：{}", e))?;
    }
    tx.commit().map_err(|e| format!("提交快照失败：{}", e))
}

/// 由 IPC 层在 `list_music_charts` 之前调用：6 小时内只拉一次，失败**不抛给用户**
/// （调用方吞掉 Err，让榜单按「尚无快照」的 error 态如实展示）。
/// songs 失败 = 整体失败（不写半批）；music-videos 失败 = 不影响歌曲榜，MV 分区如实报错。
pub fn ensure_fresh(conn: &Connection) -> Result<(), String> {
    ensure_fresh_inner(conn, false)
}

/// 手动「刷新外部榜」：跳过 6 小时新鲜期，立刻重拉一批。
pub fn refresh_now(conn: &Connection) -> Result<(), String> {
    ensure_fresh_inner(conn, true)
}

fn ensure_fresh_inner(conn: &Connection, force: bool) -> Result<(), String> {
    let now = now_ms();
    // ★ 按「类型」分别判新鲜期，不用全局 MAX(fetched_at)。
    //   实测 Apple 有 IP 级限流：songs 拉完紧接着拉 music-videos 常被 502/超时。
    //   分开判之后，videos 那次失败不会把 songs 一起锁住 6 小时 —— 下次进来只补拉 videos。
    let songs_last = batches(conn, "cn", "songs").0;
    let videos_last = batches(conn, "us", "music-videos").0;
    let stale = |t: Option<i64>| force || t.map_or(true, |x| now.saturating_sub(x) >= FRESH_MS);
    let need_songs = stale(songs_last);
    let need_videos = stale(videos_last);
    if !need_songs && !need_videos {
        return Ok(());
    }

    let batch_at = now_ms();
    let mut first_err: Option<String> = None;

    if need_songs {
        match fetch_apple("cn", "songs", 100) {
            Ok(rows) => insert_batch(conn, "cn", "songs", batch_at, &rows)?,
            Err(e) => first_err = Some(e),
        }
        // 串行 + 节流：实测快速连拉会 502 / 超时。
        std::thread::sleep(Duration::from_millis(THROTTLE_MS));
    }
    if need_videos {
        // MV 榜是「锦上添花」，第一次被限流就退避重试一次；
        // 仍失败也不回滚已成功的歌曲榜，MV 分区按「尚无快照」的 error 态如实展示。
        let mut v = fetch_apple("us", "music-videos", 50);
        if v.is_err() {
            std::thread::sleep(Duration::from_millis(THROTTLE_MS * 2));
            v = fetch_apple("us", "music-videos", 50);
        }
        match v {
            Ok(rows) => {
                // ★ v4.148.0（三态纪律）：MV 榜写库失败同样必须上报，
                //   原来 `let _ = ...` 吞掉 Err，导致无历史快照时界面走空态而非 error。
                if let Err(e) = insert_batch(conn, "us", "music-videos", batch_at, &rows) {
                    if first_err.is_none() {
                        first_err = Some(e);
                    }
                }
            }
            Err(e) => {
                if first_err.is_none() {
                    first_err = Some(e);
                }
            }
        }
    }

    let _ = conn.execute(
        "DELETE FROM chart_snapshots WHERE fetched_at < ?1",
        [batch_at.saturating_sub(KEEP_MS)],
    );
    // 一条都没拉到过且两种都失败 → Err（由 IPC 层吞掉，界面走 error 态）；
    // 只要有任何一批成功（含历史快照），就保留旧数据正常展示。
    if !has_snapshot(conn, "cn", "songs") && !has_snapshot(conn, "us", "music-videos") {
        if let Some(e) = first_err {
            return Err(e);
        }
    }
    Ok(())
}

/// 该类型是否至少有一批快照。没有 → list_charts 必须给 error 态，不能给空 ok。
pub fn has_snapshot(conn: &Connection, storefront: &str, kind: &str) -> bool {
    conn.query_row(
        "SELECT 1 FROM chart_snapshots WHERE source=?1 AND storefront=?2 AND kind=?3 LIMIT 1",
        params![SRC, storefront, kind],
        |_| Ok(()),
    )
    .is_ok()
}

/// 最近一批的拉取时间（epoch ms）。没有数据返回 0 —— 界面据此标「缓存 / 更新于」。
pub fn latest_fetched_at(conn: &Connection) -> i64 {
    conn.query_row(
        "SELECT MAX(fetched_at) FROM chart_snapshots WHERE source=?1",
        [SRC],
        |r| r.get::<_, Option<i64>>(0),
    )
    .ok()
    .flatten()
    .unwrap_or(0)
}

fn batches(conn: &Connection, storefront: &str, kind: &str) -> (Option<i64>, Option<i64>) {
    let mut stmt = match conn.prepare(
        "SELECT DISTINCT fetched_at FROM chart_snapshots
         WHERE source=?1 AND storefront=?2 AND kind=?3
         ORDER BY fetched_at DESC LIMIT 2",
    ) {
        Ok(s) => s,
        Err(_) => return (None, None),
    };
    let rows: Vec<i64> = stmt
        .query_map(params![SRC, storefront, kind], |r| r.get(0))
        .map(|it| it.filter_map(Result::ok).collect())
        .unwrap_or_default();
    (rows.first().copied(), rows.get(1).copied())
}

fn query_rows(conn: &Connection, sql: &str, args: &[&dyn rusqlite::ToSql]) -> Result<Vec<SnapRow>, String> {
    let mut stmt = conn.prepare(sql).map_err(|e| format!("快照查询失败：{}", e))?;
    let out = stmt
        .query_map(args, |r| {
            Ok(SnapRow {
                rank: r.get(0)?,
                entry_id: r.get(1)?,
                title: r.get(2)?,
                artist: r.get(3)?,
                detail_url: r.get(4)?,
                image_url: r.get(5)?,
                release_date: r.get(6)?,
            })
        })
        .map_err(|e| format!("快照读取失败：{}", e))?
        .filter_map(Result::ok)
        .collect();
    Ok(out)
}

/// 把快照行转成榜单条目。kind='meta' = 仅元数据、无可播地址、不可加入歌单。
fn meta_entry(r: &SnapRow, note: &str) -> ChartEntry {
    // 榜位写进副标题：用户切换「标题 / 热度」排序后，列表序号会变，
    // 但这条在 Apple 榜上的原始名次不该跟着变。
    let mut parts = vec![format!("榜位 #{}", r.rank), r.artist.clone()];
    parts.push(r.release_date.get(..10).unwrap_or("").to_string());
    if !note.is_empty() {
        parts.push(note.to_string());
    }
    let subtitle = parts.into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · ");
    ChartEntry {
        id: format!("apple:{}", r.entry_id),
        kind: "meta".into(),
        title: r.title.clone(),
        subtitle,
        url: String::new(),
        favicon: String::new(),
        // 名次就是列表里的序号（前端已渲染 i+1），这里不摆一个「1 名次」的数字冒充热度。
        metric: 0,
        metric_label: String::new(),
        delta: None,
        live: false,
        channel: String::new(),
        license: "仅元数据".into(),
        duration_sec: None,
        image: r.image_url.clone(),
        detail_url: r.detail_url.clone(),
        rating: None,
    }
}

/// 热门歌曲榜：Apple Music 中国区 Top 100（仅元数据）。
pub fn hot_entries(conn: &Connection, limit: usize) -> Result<Vec<ChartEntry>, String> {
    let (cur, _) = batches(conn, "cn", "songs");
    let Some(at) = cur else {
        return Err("尚未成功拉取过 Apple 公开榜（仅元数据）。点「刷新外部榜」重试；这不是「没有上榜内容」。".into());
    };
    let rows = query_rows(
        conn,
        "SELECT rank, entry_id, title, artist, detail_url, image_url, release_date
         FROM chart_snapshots WHERE source=?1 AND storefront='cn' AND kind='songs' AND fetched_at=?2
         ORDER BY rank ASC LIMIT ?3",
        params![SRC, at, limit as i64],
    )?;
    Ok(rows.iter().map(|r| meta_entry(r, "Apple 中国区热门榜")).collect())
}

/// 新歌入榜（v4.142.0）：按 **Apple 官方 releaseDate** 倒序取近期发行的上榜曲。
///
/// 为什么改：v4.141.0 用「两批快照差分」，首次只有一批 → 新歌榜必然为空，
/// 用户看到的就是一个空榜。Apple RSS 每条结果本来就带 `releaseDate`（真实字段），
/// 用它排序既不需要差分、也不需要去抓任何平台的新歌榜，且完全只用元数据。
/// 差分能力保留在 `surge_entries`（飙升必须靠名次变化，发行日替不了）。
/// 若某批 Apple 完全没给发行日 → 回退按榜位展示并如实标注，绝不编日期。
pub fn new_entries(conn: &Connection, limit: usize) -> Result<Vec<ChartEntry>, String> {
    let (cur, _) = batches(conn, "cn", "songs");
    let Some(at) = cur else {
        return Err("尚未成功拉取过 Apple 公开榜（仅元数据）。点「刷新外部榜」重试；这不是「没有上榜内容」。".into());
    };
    let dated = query_rows(
        conn,
        "SELECT rank, entry_id, title, artist, detail_url, image_url, release_date
         FROM chart_snapshots WHERE source=?1 AND storefront='cn' AND kind='songs' AND fetched_at=?2
           AND release_date <> ''
         ORDER BY release_date DESC, rank ASC LIMIT ?3",
        params![SRC, at, limit as i64],
    )?;
    if !dated.is_empty() {
        return Ok(dated.iter().map(|r| meta_entry(r, "按官方发行日排序")).collect());
    }
    // Apple 这一批全都没给发行日：如实标注口径后按榜位展示，不伪造「新」。
    let rows = query_rows(
        conn,
        "SELECT rank, entry_id, title, artist, detail_url, image_url, release_date
         FROM chart_snapshots WHERE source=?1 AND storefront='cn' AND kind='songs' AND fetched_at=?2
         ORDER BY rank ASC LIMIT ?3",
        params![SRC, at, limit as i64],
    )?;
    Ok(rows
        .iter()
        .map(|r| meta_entry(r, "Apple 未提供发行日，按榜位展示"))
        .collect())
}

/// 飙升榜：上一批名次 − 当前批名次 > 0（上升），按升幅降序。首次如实为空。
pub fn surge_entries(conn: &Connection, limit: usize) -> Result<Vec<ChartEntry>, String> {
    let (cur, prev) = batches(conn, "cn", "songs");
    let Some(at) = cur else {
        return Err("尚未成功拉取过 Apple 公开榜（仅元数据）。点「刷新外部榜」重试；这不是「没有上榜内容」。".into());
    };
    let Some(old) = prev else {
        return Ok(Vec::new());
    };
    let mut stmt = conn
        .prepare(
            "SELECT c.rank, c.entry_id, c.title, c.artist, c.detail_url, c.image_url, c.release_date,
                    p.rank - c.rank AS rise
             FROM chart_snapshots c
             JOIN chart_snapshots p
               ON p.source=c.source AND p.storefront=c.storefront AND p.kind=c.kind
              AND p.entry_id=c.entry_id AND p.fetched_at=?3
             WHERE c.source=?1 AND c.storefront='cn' AND c.kind='songs' AND c.fetched_at=?2
               AND p.rank > c.rank
             ORDER BY rise DESC, c.rank ASC LIMIT ?4",
        )
        .map_err(|e| format!("飙升差分失败：{}", e))?;
    let rows: Vec<(SnapRow, i64)> = stmt
        .query_map(params![SRC, at, old, limit as i64], |r| {
            Ok((
                SnapRow {
                    rank: r.get(0)?,
                    entry_id: r.get(1)?,
                    title: r.get(2)?,
                    artist: r.get(3)?,
                    detail_url: r.get(4)?,
                    image_url: r.get(5)?,
                    release_date: r.get(6)?,
                },
                r.get::<_, i64>(7)?,
            ))
        })
        .map_err(|e| format!("飙升差分读取失败：{}", e))?
        .filter_map(Result::ok)
        .collect();
    Ok(rows
        .iter()
        .map(|(r, rise)| meta_entry(r, &format!("较上一批 ↑{} 位", rise)))
        .collect())
}

/// MV 排行榜：Apple Music 美国区 Top Music Videos（仅元数据，不含可播流）。
pub fn mv_entries(conn: &Connection, limit: usize) -> Result<Vec<ChartEntry>, String> {
    let (cur, _) = batches(conn, "us", "music-videos");
    let Some(at) = cur else {
        return Err("尚未成功拉取过 Apple Top Videos（仅元数据）。点「刷新外部榜」重试；官方 MV 不提供可播地址。".into());
    };
    let rows = query_rows(
        conn,
        "SELECT rank, entry_id, title, artist, detail_url, image_url, release_date
         FROM chart_snapshots WHERE source=?1 AND storefront='us' AND kind='music-videos' AND fetched_at=?2
         ORDER BY rank ASC LIMIT ?3",
        params![SRC, at, limit as i64],
    )?;
    Ok(rows.iter().map(|r| meta_entry(r, "Apple Top Videos · 仅元数据")).collect())
}

/// 古风歌曲榜：**本机曲库**里标题命中主题词的曲目，按本机播放量排序。
/// 不接任何外部榜、不编条目 —— 用户库里没有就是没有。
pub fn guofeng_entries(conn: &Connection, limit: usize) -> Result<Vec<ChartEntry>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT t.id, t.title, COUNT(p.id) AS plays
             FROM music_tracks t
             LEFT JOIN music_plays p ON p.track_id = t.id
             WHERE t.deleted_at IS NULL
               AND (t.title LIKE '%古风%' OR t.title LIKE '%国风%' OR t.title LIKE '%中国风%'
                    OR t.title LIKE '%戏腔%' OR t.title LIKE '%仙侠%' OR t.title LIKE '%江湖%'
                    OR t.title LIKE '%水墨%' OR t.title LIKE '%古韵%' OR t.title LIKE '%古装%')
             GROUP BY t.id, t.title
             ORDER BY plays DESC, t.created_at DESC
             LIMIT ?1",
        )
        .map_err(|e| format!("本机主题榜查询失败：{}", e))?;
    let rows: Vec<(String, String, i64)> = stmt
        .query_map([limit as i64], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .map_err(|e| format!("本机主题榜读取失败：{}", e))?
        .filter_map(Result::ok)
        .collect();
    let mut out: Vec<ChartEntry> = rows
        .into_iter()
        .map(|(id, title, plays)| ChartEntry {
            id,
            kind: "local".into(),
            title,
            subtitle: "本机曲库 · 古风/国风主题词命中".into(),
            url: String::new(),
            favicon: String::new(),
            metric: plays,
            metric_label: "次播放".into(),
            delta: None,
            live: false,
            channel: String::new(),
            license: String::new(),
            duration_sec: None,
            image: String::new(),
            detail_url: String::new(),
            rating: None,
        })
        .collect();
    // ★ v4.142.0：本机真实曲目之后追加用户导入的带出处人工清单（仅元数据）。
    //   清单查询失败只跳过这一段，绝不把已有本机榜一起拖成 error（加性纪律）。
    if let Ok(picks) = curated::list_entries(conn, Some("guofeng")) {
        let room = limit.saturating_sub(out.len());
        out.extend(picks.into_iter().take(room).map(curated_meta_entry));
    }
    Ok(out)
}

/// 人工清单条目 → 榜单条目。kind='meta'（只给元数据，没有可播地址，
/// 前端不显示 ▶ / ＋），出处与摘录日期写进副标题，官方依据链接可点。
fn curated_meta_entry(r: curated::CuratedRow) -> ChartEntry {
    let sub = [
        format!("出处：{}", r.source_name),
        format!("摘录 {}", r.captured_at),
        if r.artist.is_empty() { String::new() } else { r.artist.clone() },
    ]
    .into_iter()
    .filter(|s| !s.is_empty())
    .collect::<Vec<_>>()
    .join(" · ");
    ChartEntry {
        id: format!("curated:{}:{}", r.chart_code, r.id),
        kind: "meta".into(),
        title: r.title,
        subtitle: sub,
        url: String::new(),
        favicon: String::new(),
        metric: 0,
        metric_label: String::new(),
        delta: None,
        live: false,
        channel: String::new(),
        license: "人工清单 · 仅元数据".into(),
        duration_sec: None,
        image: String::new(),
        detail_url: r.source_url,
        rating: None,
    }
}

/// 抖音歌曲榜（v4.142.0）：**只**展示用户导入的带出处人工清单。
/// 依据：抖音开放平台 `data.external.billboard_music` 需企业认证 + scope，
/// 且官方公告 2024-11-05 起停止申请、2024-11-29 起分批回收已开通权限；
/// 国内其它平台无开放授权 API。绝不拿 Apple 热门榜改名冒充「抖音榜」。
/// 未导入任何清单 → ok + 0 条（真实的「尚未导入」，不是数据源故障）。
pub fn douyin_entries(conn: &Connection, limit: usize) -> Result<Vec<ChartEntry>, String> {
    let rows = curated::list_entries(conn, Some("douyin"))
        .map_err(|e| format!("人工清单读取失败：{}；这不是「没有上榜内容」", e))?;
    Ok(rows.into_iter().take(limit).map(curated_meta_entry).collect())
}

/// 外部榜来源标注（给界面如实展示「这是谁的数据、能不能播」）。
pub const SOURCE_NOTE: &str =
    "来源：Apple Marketing Tools RSS v2（keyless / 每日更新 / 仅元数据）。非商业曲库，不提供音频；封面版权归 Apple。";

#[cfg(test)]
mod tests {
    use super::*;

    fn mem() -> Connection {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch(include_str!("../data/migrations/0064_content_charts.sql")).unwrap();
        c.execute_batch(include_str!("../data/migrations/0065_curated_chart.sql")).unwrap();
        c
    }

    fn seed(c: &Connection, at: i64, rows: &[(&str, &str, i64)]) {
        for (id, title, rank) in rows {
            c.execute(
                "INSERT INTO chart_snapshots
                 (source, storefront, kind, fetched_at, rank, entry_id, title, artist, detail_url, image_url, release_date)
                 VALUES ('apple_rss','cn','songs',?1,?2,?3,?4,'artist','https://music.apple.com/x','','2026-11-13')",
                params![at, rank, id, title],
            )
            .unwrap();
        }
    }

    fn seed_dated(c: &Connection, at: i64, rows: &[(&str, &str, i64, &str)]) {
        for (id, title, rank, date) in rows {
            c.execute(
                "INSERT INTO chart_snapshots
                 (source, storefront, kind, fetched_at, rank, entry_id, title, artist, detail_url, image_url, release_date)
                 VALUES ('apple_rss','cn','songs',?1,?2,?3,?4,'artist','https://music.apple.com/x','',?5)",
                params![at, rank, id, title, date],
            )
            .unwrap();
        }
    }

    fn pick(code: &str, title: &str) -> curated::CuratedInput {
        curated::CuratedInput {
            chart_code: code.into(),
            title: title.into(),
            artist: "艺人".into(),
            source_name: "抖音音乐榜 · 人工摘录".into(),
            source_url: "https://www.douyin.com/hot".into(),
            captured_at: "2026-11-14".into(),
            note: String::new(),
        }
    }

    #[test]
    fn 迁移后快照表与清单表必须为空_不污染seed门控() {
        let c = mem();
        let n: i64 = c.query_row("SELECT COUNT(*) FROM chart_snapshots", [], |r| r.get(0)).unwrap();
        assert_eq!(n, 0);
        assert!(!has_snapshot(&c, "cn", "songs"));
        assert_eq!(curated::counts(&c), (0, 0));
    }

    #[test]
    fn 首次只有一批时_新歌按官方发行日就有内容_飙升如实为空() {
        let c = mem();
        seed_dated(&c, 1000, &[
            ("a", "A", 1, "2026-10-20"),
            ("b", "B", 2, "2026-11-13"),
            ("c", "C", 3, "2026-11-01"),
        ]);
        let new = new_entries(&c, 10).unwrap();
        assert_eq!(new.len(), 3, "新歌榜不该再等第二批快照");
        assert_eq!(new[0].title, "B", "必须按官方发行日倒序");
        assert_eq!(new[1].title, "C");
        assert!(new[0].subtitle.contains("按官方发行日排序"));
        assert_eq!(hot_entries(&c, 10).unwrap().len(), 3);
        assert_eq!(surge_entries(&c, 10).unwrap().len(), 0, "飙升仍需要两批差分");
    }

    #[test]
    fn 整批没有发行日时按榜位展示且如实标注_绝不编日期() {
        let c = mem();
        for (id, title, rank) in [("a", "A", 1), ("b", "B", 2)] {
            c.execute(
                "INSERT INTO chart_snapshots
                 (source,storefront,kind,fetched_at,rank,entry_id,title,artist,detail_url,image_url,release_date)
                 VALUES ('apple_rss','cn','songs',1000,?1,?2,?3,'','','','')",
                params![rank, id, title],
            ).unwrap();
        }
        let new = new_entries(&c, 10).unwrap();
        assert_eq!(new.len(), 2);
        assert_eq!(new[0].title, "A");
        assert!(new[0].subtitle.contains("未提供发行日"));
    }

    #[test]
    fn 飙升差分只认上一批_升幅正确() {
        let c = mem();
        seed(&c, 1000, &[("a", "A", 1), ("b", "B", 2), ("c", "C", 3)]);
        // 第二批：c 从 3 升到 1（+2），b 从 2 升到 2（0），a 从 1 掉到 3。
        seed(&c, 2000, &[("c", "C", 1), ("b", "B", 2), ("a", "A", 3)]);
        let surge = surge_entries(&c, 10).unwrap();
        assert_eq!(surge.len(), 1);
        assert_eq!(surge[0].title, "C");
        assert!(surge[0].subtitle.contains("↑2"));
    }

    #[test]
    fn 没有快照时热门榜必须报错_不许当成空榜() {
        let c = mem();
        assert!(hot_entries(&c, 10).is_err());
        assert!(new_entries(&c, 10).is_err());
        assert!(surge_entries(&c, 10).is_err());
        assert!(mv_entries(&c, 10).is_err());
    }

    #[test]
    fn 元数据条目不带可播地址也不带假热度() {
        let c = mem();
        seed(&c, 1000, &[("a", "A", 1)]);
        let e = &hot_entries(&c, 10).unwrap()[0];
        assert_eq!(e.kind, "meta");
        assert!(e.url.is_empty());
        assert!(e.metric_label.is_empty());
        assert_eq!(e.metric, 0);
        assert!(!e.live);
        assert!(!e.detail_url.is_empty());
    }

    #[test]
    fn 抖音榜未导入清单时不编条目_导入后每条都带出处且不可播() {
        let c = mem();
        assert!(douyin_entries(&c, 10).unwrap().is_empty(), "默认必须为空");
        assert_eq!(curated::import_entries(&c, &[pick("douyin", "歌 A")]).unwrap(), 1);
        let rows = douyin_entries(&c, 10).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].kind, "meta");
        assert!(rows[0].url.is_empty(), "人工清单没有可播地址");
        assert!(rows[0].subtitle.contains("出处："));
        assert!(rows[0].subtitle.contains("2026-11-14"));
        assert_eq!(rows[0].detail_url, "https://www.douyin.com/hot");
    }
}
