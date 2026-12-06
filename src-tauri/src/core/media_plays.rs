// ★ v4.150.0：统一播放流水（视频 / 直播 / 短视频 / MV / 音乐 / 有声书）
//
// 为什么需要它：
//   v4.149 之前只有 music_plays / audiobook_plays，视频板块一条记录都没有
//   （只有 videos.position_secs 续播位）。「所有播放板块增加列表式播放记录」
//   需要同一套读模型，故新建 media_plays 一张表，六类共用。
//
// 设计口径：
//   · 只记「用户点了播放」这一事实：kind / item_id / 标题 / 来源 / 播放时刻。
//   · url 只作回放线索，不保证长期有效：在线直链带时效，失效后前端如实报错，
//     绝不拿旧 url 冒充「还能播」。
//   · 列表按 (kind,item_id) 去重取最近一次：同一条看五遍不该在历史里刷五屏。
//   · 行数上限 3000（全表），插入后按 played_at 裁剪，避免无限膨胀。
//   · 写库失败必须把 Err 向上抛（IPC 层转成可见提示），不 `let _ =` 吞掉。
//
// 锁纪律：本模块只接收 &Connection，不自己开连接、不持全局锁；调用方在 IPC 层
// 已拿到短命连接（见 ipc/media.rs 的 solo_conn 用法）。

use rusqlite::{params, Connection};

/// 全表行数上限。历史是「最近播放」，不是审计日志。
pub const MAX_ROWS: i64 = 3000;

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// 允许的播放板块。写库前白名单校验 —— 拼错 kind 会让「最近播放」永远查不到。
pub const KINDS: [&str; 6] = ["video", "live", "short", "mv", "music", "abook"];

pub fn is_valid_kind(kind: &str) -> bool {
    KINDS.contains(&kind)
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct MediaPlay {
    pub id: i64,
    pub kind: String,
    pub item_id: String,
    pub title: String,
    pub subtitle: String,
    pub source: String,
    pub cover: String,
    pub url: String,
    pub position_secs: i64,
    pub duration_secs: i64,
    pub played_at: i64,
}

#[derive(Debug, Clone, serde::Deserialize)]
pub struct RecordPlay {
    pub kind: String,
    #[serde(default)]
    pub item_id: String,
    pub title: String,
    #[serde(default)]
    pub subtitle: String,
    #[serde(default)]
    pub source: String,
    #[serde(default)]
    pub cover: String,
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub position_secs: i64,
    #[serde(default)]
    pub duration_secs: i64,
}

/// 记一条播放。返回新行 id。
///
/// 去重策略：同一 (kind,item_id) 在 30 分钟内重复播放 → 更新原行的时间/进度，
/// 不再插新行；超过 30 分钟视为「又看了一次」，允许新行（历史里能看到两次）。
pub fn record_play(conn: &Connection, req: RecordPlay) -> Result<i64, String> {
    let kind = req.kind.trim();
    if !is_valid_kind(kind) {
        return Err(format!("未知播放板块：{}", kind));
    }
    let title = req.title.trim();
    if title.is_empty() {
        return Err("播放记录缺标题".into());
    }
    let ts = now_ms();
    let item_id = req.item_id.trim();
    if !item_id.is_empty() {
        let recent: Option<(i64, i64)> = conn
            .query_row(
                "SELECT id, played_at FROM media_plays
                  WHERE kind=?1 AND item_id=?2
                  ORDER BY played_at DESC LIMIT 1",
                params![kind, item_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .ok();
        if let Some((id, played_at)) = recent {
            if ts.saturating_sub(played_at) <= 30 * 60 * 1000 {
                conn.execute(
                    "UPDATE media_plays
                        SET played_at=?1,
                            position_secs=?2,
                            duration_secs=CASE WHEN ?3>0 THEN ?3 ELSE duration_secs END,
                            url=CASE WHEN ?4<>'' THEN ?4 ELSE url END,
                            cover=CASE WHEN ?5<>'' THEN ?5 ELSE cover END
                      WHERE id=?6",
                    params![
                        ts,
                        req.position_secs.max(0),
                        req.duration_secs.max(0),
                        req.url.trim(),
                        req.cover.trim(),
                        id
                    ],
                )
                .map_err(|e| format!("更新播放记录失败：{}", e))?;
                return Ok(id);
            }
        }
    }
    conn.execute(
        "INSERT INTO media_plays
           (kind,item_id,title,subtitle,source,cover,url,position_secs,duration_secs,played_at)
         VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)",
        params![
            kind,
            item_id,
            title,
            req.subtitle.trim(),
            req.source.trim(),
            req.cover.trim(),
            req.url.trim(),
            req.position_secs.max(0),
            req.duration_secs.max(0),
            ts
        ],
    )
    .map_err(|e| format!("写入播放记录失败：{}", e))?;
    let id = conn.last_insert_rowid();
    prune(conn)?;
    Ok(id)
}

/// 裁剪到 MAX_ROWS（按 played_at 保留最近）。
fn prune(conn: &Connection) -> Result<(), String> {
    let n: i64 = conn
        .query_row("SELECT COUNT(*) FROM media_plays", [], |r| r.get(0))
        .map_err(|e| format!("统计播放记录失败：{}", e))?;
    if n <= MAX_ROWS {
        return Ok(());
    }
    conn.execute(
        "DELETE FROM media_plays WHERE id IN (
           SELECT id FROM media_plays ORDER BY played_at ASC LIMIT ?1
         )",
        params![n - MAX_ROWS],
    )
    .map_err(|e| format!("裁剪播放记录失败：{}", e))?;
    Ok(())
}

/// 历史列表：按 (kind,item_id) 去重，保留最近一次播放。
/// `kind=None` 表示全部板块。空 item_id 的行按 id 当去重键，避免互相覆盖。
pub fn list_plays(conn: &Connection, kind: Option<&str>, limit: usize) -> Result<Vec<MediaPlay>, String> {
    if let Some(k) = kind {
        if !is_valid_kind(k) {
            return Err(format!("未知播放板块：{}", k));
        }
    }
    let lim = limit.clamp(1, 200) as i64;
    let sql = "SELECT id,kind,item_id,title,subtitle,source,cover,url,position_secs,duration_secs,played_at
                 FROM media_plays m
                WHERE (?1 IS NULL OR kind=?1)
                  AND played_at = (
                    SELECT MAX(played_at) FROM media_plays x
                     WHERE x.kind=m.kind
                       AND ((x.item_id<>'' AND x.item_id=m.item_id)
                            OR (x.item_id='' AND m.item_id='' AND x.id=m.id))
                  )
                ORDER BY played_at DESC
                LIMIT ?2";
    let mut stmt = conn.prepare(sql).map_err(|e| format!("准备播放历史查询失败：{}", e))?;
    let rows = stmt
        .query_map(params![kind, lim], |r| {
            Ok(MediaPlay {
                id: r.get(0)?,
                kind: r.get(1)?,
                item_id: r.get(2)?,
                title: r.get(3)?,
                subtitle: r.get(4)?,
                source: r.get(5)?,
                cover: r.get(6)?,
                url: r.get(7)?,
                position_secs: r.get(8)?,
                duration_secs: r.get(9)?,
                played_at: r.get(10)?,
            })
        })
        .map_err(|e| format!("查询播放历史失败：{}", e))?;
    let mut out = Vec::new();
    for r in rows {
        out.push(r.map_err(|e| format!("读取播放历史行失败：{}", e))?);
    }
    Ok(out)
}

/// 各板块条数（界面显示「视频 12 · 直播 3」用）。
pub fn counts(conn: &Connection) -> Result<Vec<(String, i64)>, String> {
    let mut stmt = conn
        .prepare("SELECT kind, COUNT(*) FROM media_plays GROUP BY kind")
        .map_err(|e| format!("统计各板块播放数失败：{}", e))?;
    let rows = stmt
        .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))
        .map_err(|e| format!("统计各板块播放数失败：{}", e))?;
    let mut out = Vec::new();
    for r in rows {
        out.push(r.map_err(|e| format!("读取板块计数失败：{}", e))?);
    }
    Ok(out)
}

/// 清空历史。`kind=None` 清全部。
pub fn clear_plays(conn: &Connection, kind: Option<&str>) -> Result<usize, String> {
    if let Some(k) = kind {
        if !is_valid_kind(k) {
            return Err(format!("未知播放板块：{}", k));
        }
        conn.execute("DELETE FROM media_plays WHERE kind=?1", params![k])
            .map_err(|e| format!("清空播放记录失败：{}", e))
    } else {
        conn.execute("DELETE FROM media_plays", [])
            .map_err(|e| format!("清空播放记录失败：{}", e))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn db() -> Connection {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch(include_str!("../data/migrations/0068_media_plays.sql"))
            .unwrap();
        c
    }

    fn req(kind: &str, id: &str, title: &str) -> RecordPlay {
        RecordPlay {
            kind: kind.into(),
            item_id: id.into(),
            title: title.into(),
            subtitle: String::new(),
            source: "test".into(),
            cover: String::new(),
            url: String::new(),
            position_secs: 0,
            duration_secs: 0,
        }
    }

    #[test]
    fn 记一条播放并能读回() {
        let c = db();
        let id = record_play(&c, req("video", "nasa-1", "地球延时")).unwrap();
        assert!(id > 0);
        let list = list_plays(&c, Some("video"), 10).unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].title, "地球延时");
        assert_eq!(list[0].kind, "video");
    }

    #[test]
    fn 同一条短时间内重复播放只更新不新增() {
        let c = db();
        record_play(&c, req("mv", "h1", "晴天")).unwrap();
        record_play(&c, req("mv", "h1", "晴天")).unwrap();
        let list = list_plays(&c, Some("mv"), 10).unwrap();
        assert_eq!(list.len(), 1, "30 分钟内同一条重复播放不该刷两行");
    }

    #[test]
    fn 不同板块互不干扰且按板块过滤() {
        let c = db();
        record_play(&c, req("video", "a", "视频")).unwrap();
        record_play(&c, req("live", "b", "直播")).unwrap();
        record_play(&c, req("short", "c", "短片")).unwrap();
        assert_eq!(list_plays(&c, Some("video"), 10).unwrap().len(), 1);
        assert_eq!(list_plays(&c, Some("live"), 10).unwrap().len(), 1);
        assert_eq!(list_plays(&c, None, 10).unwrap().len(), 3);
        let cs = counts(&c).unwrap();
        assert!(cs.iter().any(|(k, n)| k == "short" && *n == 1));
    }

    #[test]
    fn 未知板块拒绝写入_不静默拼错() {
        let c = db();
        assert!(record_play(&c, req("vidoe", "x", "拼错")).is_err());
        assert!(list_plays(&c, Some("vidoe"), 10).is_err());
        assert!(clear_plays(&c, Some("vidoe")).is_err());
    }

    #[test]
    fn 空标题拒绝写入() {
        let c = db();
        assert!(record_play(&c, req("video", "x", "   ")).is_err());
    }

    #[test]
    fn 清空只影响指定板块() {
        let c = db();
        record_play(&c, req("video", "a", "视频")).unwrap();
        record_play(&c, req("music", "b", "歌")).unwrap();
        assert_eq!(clear_plays(&c, Some("video")).unwrap(), 1);
        assert_eq!(list_plays(&c, None, 10).unwrap().len(), 1);
        assert_eq!(clear_plays(&c, None).unwrap(), 1);
        assert!(list_plays(&c, None, 10).unwrap().is_empty());
    }

    #[test]
    fn 无item_id的多条记录不会被去重吞掉() {
        let c = db();
        record_play(&c, req("live", "", "频道 A")).unwrap();
        record_play(&c, req("live", "", "频道 B")).unwrap();
        assert_eq!(list_plays(&c, Some("live"), 10).unwrap().len(), 2);
    }

    #[test]
    fn 超过上限会裁剪最旧行() {
        let c = db();
        c.execute_batch(&format!(
            "INSERT INTO media_plays(kind,item_id,title,played_at) VALUES ('video','x','旧',1);"
        ))
        .unwrap();
        // 直接塞到 MAX_ROWS+5，验证 prune 后不多于上限
        let tx_sql = (0..MAX_ROWS + 5)
            .map(|i| format!("INSERT INTO media_plays(kind,item_id,title,played_at) VALUES ('video','i{i}','t{i}',{});", 1000 + i))
            .collect::<Vec<_>>()
            .join("\n");
        c.execute_batch(&tx_sql).unwrap();
        record_play(&c, req("video", "newest", "最新")).unwrap();
        let n: i64 = c
            .query_row("SELECT COUNT(*) FROM media_plays", [], |r| r.get(0))
            .unwrap();
        assert!(n <= MAX_ROWS, "裁剪后应为 <= {}，实测 {}", MAX_ROWS, n);
    }
}
