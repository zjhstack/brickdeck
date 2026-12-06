// v4.92.0 阶段 A（P0）：音乐歌单存储迁移到 SQLite（C1/M1）
//
// ⚠️ 边界（与 docs/16 一致）：
//   - 本地音频：字节落 <LOCALAPPDATA>/BrickDeck/music/<id>.<ext>，DB 只存元数据 + 相对路径。
//   - 远程/电台：只存 url（SomaFM 等已核实直链），不抓取、不破解、不绕过会员。
//   - 与 brickdeck.db 同库，统一备份；播放设置（音量/模式/进度）仍留 localStorage（体量极小）。
use rusqlite::Connection;
use serde::{Deserialize, Serialize};

use crate::core::gallery::{b64_encode, music_dir};

#[derive(Debug, Clone, Serialize)]
pub struct MusicTrackRow {
    pub id: String,
    pub title: String,
    pub kind: String,
    pub url: Option<String>,
    pub mime: String,
    pub source: String,
    pub channel: Option<String>,
    pub favorite: bool,
    /// ★ v4.95.0（B4）：是否直播流。直播无时长/进度条、seek 无意义，
    ///   前端据此切渲染（详见 MusicPlayerPanel 的 isLive 分支）。
    pub live: bool,
    pub created_at: i64,
    pub updated_at: i64,
    pub order_index: i64,
    /// 用户打的标签（JSON 数组字符串），用于歌单按标签筛选（v4.108.0 / M5）
    pub tags: String,
    /// ★ v4.128.0（音乐板块 · 热门榜指标）：用户评分（0=未评，1~5 星）。热门榜可按评分排序。
    pub rating: i64,
}

#[derive(Debug, Clone, Deserialize)]
pub struct AddMusicTrack {
    pub id: String,
    pub title: String,
    pub kind: String,
    #[serde(default)]
    pub url: Option<String>,
    #[serde(default)]
    pub data: Option<Vec<u8>>, // 本地音频字节
    #[serde(default = "default_audio_mime")]
    pub mime: String,
    #[serde(default = "default_source")]
    pub source: String,
    #[serde(default)]
    pub channel: Option<String>,
    #[serde(default)]
    pub favorite: Option<bool>,
    /// ★ v4.95.0（B4）：直播标记。Radio Browser 电台与内置源库电台都传 true。
    #[serde(default)]
    pub live: Option<bool>,
    #[serde(default)]
    pub order_index: Option<i64>,
    /// 用户打的标签（JSON 数组字符串），v4.108.0（M5）
    #[serde(default)]
    pub tags: Option<String>,
    /// ★ v4.128.0（音乐板块 · 热门榜指标）：用户评分（0=未评，1~5 星）。缺省 0。
    #[serde(default)]
    pub rating: Option<i64>,
}

fn default_audio_mime() -> String {
    "audio/mpeg".to_string()
}
fn default_source() -> String {
    "user".to_string()
}

#[derive(Debug, Clone, Deserialize)]
pub struct UpdateMusicTrack {
    pub id: String,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub favorite: Option<bool>,
    #[serde(default)]
    pub url: Option<String>,
    #[serde(default)]
    pub order_index: Option<i64>,
    /// 用户打的标签（JSON 数组字符串），v4.108.0（M5）
    #[serde(default)]
    pub tags: Option<String>,
    /// ★ v4.128.0（音乐板块 · 热门榜指标）：用户评分（0=未评，1~5 星）。缺省 0。
    #[serde(default)]
    pub rating: Option<i64>,
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn audio_ext(mime: &str) -> &'static str {
    match mime {
        "audio/wav" | "audio/x-wav" => "wav",
        "audio/ogg" => "ogg",
        "audio/flac" => "flac",
        "audio/aac" => "aac",
        "audio/mp4" | "audio/m4a" | "audio/x-m4a" => "m4a",
        "audio/webm" => "webm",
        _ => "mp3",
    }
}

pub fn music_list(conn: &Connection) -> Result<Vec<MusicTrackRow>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT id, title, kind, url, mime, source, channel, favorite, live, created_at, updated_at, order_index, tags, rating \
             FROM music_tracks WHERE deleted_at IS NULL ORDER BY order_index ASC, created_at ASC",
        )
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([], |r| {
            Ok(MusicTrackRow {
                id: r.get(0)?,
                title: r.get(1)?,
                kind: r.get(2)?,
                url: r.get(3)?,
                mime: r.get(4)?,
                source: r.get(5)?,
                channel: r.get(6)?,
                favorite: r.get::<_, i64>(7)? != 0,
                live: r.get::<_, i64>(8)? != 0,
                created_at: r.get(9)?,
                updated_at: r.get(10)?,
                order_index: r.get(11)?,
                tags: r.get(12).unwrap_or_else(|_| "[]".to_string()),
                rating: r.get(13).unwrap_or(0),
            })
        })
        .map_err(|e| e.to_string())?;
    rows.collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string())
}

pub fn music_get(conn: &Connection, id: &str) -> Result<MusicTrackRow, String> {
    let row = conn
        .query_row(
            "SELECT id, title, kind, url, mime, source, channel, favorite, live, created_at, updated_at, order_index, tags, rating \
             FROM music_tracks WHERE id=?1 AND deleted_at IS NULL",
            [id],
            |r| {
                Ok(MusicTrackRow {
                    id: r.get(0)?,
                    title: r.get(1)?,
                    kind: r.get(2)?,
                    url: r.get(3)?,
                    mime: r.get(4)?,
                    source: r.get(5)?,
                    channel: r.get(6)?,
                    favorite: r.get::<_, i64>(7)? != 0,
                    live: r.get::<_, i64>(8)? != 0,
                    created_at: r.get(9)?,
                    updated_at: r.get(10)?,
                    order_index: r.get(11)?,
                    tags: r.get(12).unwrap_or_else(|_| "[]".to_string()),
                    rating: r.get(13).unwrap_or(0),
                })
            },
        )
        .map_err(|e| format!("音乐曲目不存在 {}: {}", id, e))?;
    Ok(row)
}

pub fn music_add(conn: &Connection, req: AddMusicTrack) -> Result<MusicTrackRow, String> {
    let now = now_ms();
    // ★ v4.95.0（B4）：kind 三档 + radio。radio = Radio Browser 在线电台，
    //   与 soma（内置源库电台）同义都是直播，但来源不同、channel 前缀不同
    //   （soma=频道 id；radio=rb:<stationuuid>），便于换源与 ICY 轮询区分。
    let kind = if req.kind == "local" {
        "local"
    } else if req.kind == "soma" {
        "soma"
    } else if req.kind == "radio" {
        "radio"
    } else {
        "remote"
    };
    let storage_path: Option<String>;

    if kind == "local" {
        let data = req.data.ok_or("本地音频缺少字节（data）")?;
        if data.is_empty() {
            return Err("本地音频字节为空".into());
        }
        let ext = audio_ext(&req.mime);
        let fname = format!("{}.{}", req.id, ext);
        let path = music_dir().join(&fname);
        std::fs::write(&path, &data).map_err(|e| format!("写入音频文件失败: {}", e))?;
        storage_path = Some(fname);
    } else {
        req.url
            .as_ref()
            .filter(|u| !u.is_empty())
            .ok_or("远程/电台曲目缺少 url")?;
        storage_path = None;
    }

    // order_index：显式指定用指定值（迁移/导入），否则 = 当前最大值 + 1（新曲目沉底）
    let order_index: i64 = match req.order_index {
        Some(v) => v,
        None => {
            let max: i64 = conn
                .query_row(
                    "SELECT COALESCE(MAX(order_index), -1) FROM music_tracks WHERE deleted_at IS NULL",
                    [],
                    |r| r.get(0),
                )
                .unwrap_or(-1);
            max + 1
        }
    };

    let tags_val = req
        .tags
        .clone()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "[]".to_string());
    conn.execute(
        "INSERT INTO music_tracks \
         (id, title, kind, url, storage_path, mime, source, channel, tags, favorite, live, order_index, rating, created_at, updated_at) \
         VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15)",
        rusqlite::params![
            req.id,
            req.title,
            kind,
            req.url,
            storage_path,
            req.mime,
            req.source,
            req.channel,
            tags_val,
            if req.favorite.unwrap_or(false) { 1 } else { 0 },
            if req.live.unwrap_or(false) { 1 } else { 0 },
            order_index,
            req.rating.unwrap_or(0).clamp(0, 5),
            now,
            now
        ],
    )
    .map_err(|e| e.to_string())?;
    music_get(conn, &req.id)
}

pub fn music_update(conn: &Connection, req: UpdateMusicTrack) -> Result<(), String> {
    let now = now_ms();
    if let Some(title) = &req.title {
        conn.execute(
            "UPDATE music_tracks SET title=?1, updated_at=?2 WHERE id=?3",
            rusqlite::params![title, now, req.id],
        )
        .map_err(|e| e.to_string())?;
    }
    if let Some(fav) = req.favorite {
        conn.execute(
            "UPDATE music_tracks SET favorite=?1, updated_at=?2 WHERE id=?3",
            rusqlite::params![if fav { 1 } else { 0 }, now, req.id],
        )
        .map_err(|e| e.to_string())?;
    }
    if let Some(url) = &req.url {
        conn.execute(
            "UPDATE music_tracks SET url=?1, updated_at=?2 WHERE id=?3",
            rusqlite::params![url, now, req.id],
        )
        .map_err(|e| e.to_string())?;
    }
    if let Some(ord) = req.order_index {
        conn.execute(
            "UPDATE music_tracks SET order_index=?1, updated_at=?2 WHERE id=?3",
            rusqlite::params![ord, now, req.id],
        )
        .map_err(|e| e.to_string())?;
    }
    if let Some(tags) = &req.tags {
        conn.execute(
            "UPDATE music_tracks SET tags=?1, updated_at=?2 WHERE id=?3",
            rusqlite::params![tags, now, req.id],
        )
        .map_err(|e| e.to_string())?;
    }
    if let Some(rating) = req.rating {
        let v = rating.clamp(0, 5);
        conn.execute(
            "UPDATE music_tracks SET rating=?1, updated_at=?2 WHERE id=?3",
            rusqlite::params![v, now, req.id],
        )
        .map_err(|e| e.to_string())?;
    }
    Ok(())
}

pub fn music_remove(conn: &Connection, id: &str) -> Result<(), String> {
    let path: Option<String> = conn
        .query_row(
            "SELECT storage_path FROM music_tracks WHERE id=?1",
            [id],
            |r| r.get(0),
        )
        .ok()
        .flatten();
    conn.execute("DELETE FROM music_tracks WHERE id=?1", [id])
        .map_err(|e| e.to_string())?;
    if let Some(p) = path {
        let _ = std::fs::remove_file(music_dir().join(p));
    }
    Ok(())
}

/// ★ v4.116.0：按「完整新顺序」批量重排歌单。
///
/// 为什么必须传**完整顺序**而不是「把 A 移到 B 前面」：
///   前端拖拽/上移下移算出来的已经是完整新序；再让后端按位移反推一次，
///   等于两处各算一遍排序，必然漂移（本项目反复踩的「同一件事两份定义」坑，见
///   `core/character.rs` 的 reorder 同款注释）。而且同一份顺序重复提交结果一致
///   （幂等），失败重试不会越推越乱。
///
/// 为什么单独开一条命令而不是逐条 `music_update(order_index)`：
///   ① N 首曲子 = N 次 IPC + N 个事务，中间失败会留下**半新半旧**的顺序；
///   ② 逐条改无法判断「传进来的 id 集合是否就是当前全部曲目」，
///      漏传/多传都不会报错，顺序静默错位。
///
/// 三条硬校验（都不许静默跳过 —— 跳过就意味着界面上的顺序和库里不一致）：
///   ① 空数组 → Err（清空歌单是 `remove_music_track` 的职责，不是排序）；
///   ② 有重复 id → Err（同一首出现两次，落库后必然错位）；
///   ③ 任一 id 不存在或已软删 → Err。**要求传全部曲目**，少传也算错。
pub fn music_reorder(conn: &Connection, ids: &[String]) -> Result<usize, String> {
    if ids.is_empty() {
        return Err("顺序不能为空（清空歌单请用删除）".into());
    }
    let mut seen = std::collections::HashSet::new();
    for id in ids {
        let id = id.trim();
        if id.is_empty() {
            return Err("顺序里有空 id".into());
        }
        if !seen.insert(id) {
            return Err(format!("顺序里有重复的曲目 id：{}", id));
        }
    }
    // 有效曲目数必须与传入条数完全相等：少传 = 漏了某首，等于把它挤到最后，
    // 用户看到的顺序和拖出来的不一致。
    let alive: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM music_tracks WHERE deleted_at IS NULL",
            [],
            |r| r.get(0),
        )
        .map_err(|e| format!("查询歌单数量失败: {}", e))?;
    if alive != ids.len() as i64 {
        return Err(format!(
            "顺序条数与歌单不符：歌单 {} 首，传了 {} 首（请传完整顺序，避免顺序错位）",
            alive,
            ids.len()
        ));
    }
    for id in ids {
        let hit: bool = conn
            .query_row(
                "SELECT 1 FROM music_tracks WHERE id=?1 AND deleted_at IS NULL",
                [id.trim()],
                |_| Ok(()),
            )
            .is_ok();
        if !hit {
            return Err(format!("曲目不存在或已删除：{}", id.trim()));
        }
    }

    let now = now_ms();
    // 整批在一个事务里：要么全对、要么全不动（半新半旧的顺序比不排序更难查）
    let tx = conn.unchecked_transaction().map_err(|e| format!("开启事务失败: {}", e))?;
    for (i, id) in ids.iter().enumerate() {
        tx.execute(
            "UPDATE music_tracks SET order_index=?1, updated_at=?2 WHERE id=?3",
            rusqlite::params![i as i64, now, id.trim()],
        )
        .map_err(|e| format!("写入顺序失败: {}", e))?;
    }
    tx.commit().map_err(|e| format!("提交顺序失败: {}", e))?;
    Ok(ids.len())
}

/// 取本地音频字节并包成 data URL（远程/电台直接返回 url，交给 <audio src>）。
pub fn music_data(conn: &Connection, id: &str) -> Result<String, String> {    let row: (Option<String>, String, Option<String>) = conn
        .query_row(
            "SELECT storage_path, mime, url FROM music_tracks WHERE id=?1 AND deleted_at IS NULL",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .map_err(|e| format!("音乐曲目不存在 {}: {}", id, e))?;
    if let (Some(sp), mime, _) = row {
        let bytes = std::fs::read(music_dir().join(&sp))
            .map_err(|e| format!("读取音频文件失败: {}", e))?;
        return Ok(format!("data:{};base64,{}", mime, b64_encode(&bytes)));
    }
    // 远程/电台：直接回传 url
    row.2.ok_or_else(|| "该曲目既无本地文件也无远程地址".into())
}

/// ★ v4.131.0（A1）：取本地音频的绝对路径（前端 convertFileSrc 用）。
/// 文件不在盘上 → Err，界面显示"文件不见了"而不是黑屏播放器。
/// 与 audiobook 的 `chapter_local_path` 同构，保证本地媒体统一走 asset 协议直读盘，
/// 不再把整份文件 base64 成 data URL 塞进 JS 内存（大文件 33% 体积膨胀 + 内存峰值）。
pub fn music_path(conn: &Connection, id: &str) -> Result<String, String> {
    let sp: Option<String> = conn
        .query_row(
            "SELECT storage_path FROM music_tracks WHERE id=?1 AND deleted_at IS NULL",
            [id],
            |r| r.get(0),
        )
        .map_err(|e| format!("音乐曲目不存在 {}: {}", id, e))?;
    let Some(sp) = sp else {
        return Err("该曲目是远程/电台源，没有本地文件".into());
    };
    let path = music_dir().join(&sp);
    if !path.is_file() {
        return Err(format!(
            "音频文件不在盘上（{}）—— 可能被外部移动或删除了，可以删掉这条记录重新导入",
            path.display()
        ));
    }
    Ok(path.to_string_lossy().into_owned())
}

// ══════════════════════════════════════════════════════════════
// 单测：本地音频「写盘 → 读回 → 包 data URL」这条链必须真通。
// 为什么必须测（M1）：这条链一旦断，界面表现是「加入成功但播不出声」——
// 比直接报错更难查。字节落盘 + base64 编码 + DB 相对路径三处任一处错都会是同一个症状。
// ══════════════════════════════════════════════════════════════
#[cfg(test)]
mod tests {
    use super::*;
    use rusqlite::Connection;

    fn mem() -> Connection {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch(include_str!("../data/migrations/0048_gallery_music.sql"))
            .unwrap();
        // ★ v4.95.0（B4）：live 列在 0050，测试库必须跟真库同一 schema
        c.execute_batch(include_str!("../data/migrations/0050_music_live.sql"))
            .unwrap();
        // ★ v4.108.0（M5）：tags 列在 0056，测试库必须跟真库同一 schema
        c.execute_batch(include_str!("../data/migrations/0056_music_tags.sql"))
            .unwrap();
        // ★ v4.128.0：rating 列在 0062，测试库必须跟真库同一 schema（否则 music_add 插 rating 会报 no column）
        c.execute_batch(include_str!("../data/migrations/0062_music_rating.sql"))
            .unwrap();
        c
    }

    #[test]
    fn base64编码对已知向量正确() {
        // 标准向量（RFC 4648），手写编码器最容易在结尾填充上错
        assert_eq!(b64_encode(b""), "");
        assert_eq!(b64_encode(b"f"), "Zg==");
        assert_eq!(b64_encode(b"fo"), "Zm8=");
        assert_eq!(b64_encode(b"foo"), "Zm9v");
        assert_eq!(b64_encode(b"foob"), "Zm9vYg==");
        assert_eq!(b64_encode(b"fooba"), "Zm9vYmE=");
        assert_eq!(b64_encode(b"foobar"), "Zm9vYmFy");
    }

    #[test]
    fn 本地音频字节写盘后能原样读回并包成data_url() {
        let conn = mem();
        let id = format!("t_musictest_{}", now_ms());
        // 含 0 / 255 边界字节：手写编码器在符号位上出错的话这里会抓到
        let data: Vec<u8> = vec![0, 1, 127, 128, 200, 255, 0];
        let row = music_add(
            &conn,
            AddMusicTrack {
                id: id.clone(),
                title: "测试曲".to_string(),
                kind: "local".to_string(),
                url: None,
                data: Some(data.clone()),
                mime: "audio/mpeg".to_string(),
                source: "local".to_string(),
                channel: None,
                favorite: Some(false),
                live: None,
                order_index: None,
                rating: None,
                tags: None,
            },
        )
        .unwrap();
        assert_eq!(row.kind, "local");
        assert_eq!(row.title, "测试曲");

        // 读回：必须是 data:audio/mpeg;base64,<原字节编码>
        let url = music_data(&conn, &id).unwrap();
        assert_eq!(url, format!("data:audio/mpeg;base64,{}", b64_encode(&data)));

        // 清理：删行 + 删文件，不留垃圾
        music_remove(&conn, &id).unwrap();
        assert!(music_get(&conn, &id).is_err());
    }

    #[test]
    fn 远程曲目必须有url_本地必须有字节() {
        let conn = mem();
        // 远程缺 url → 必须报错，不能写进库变成一条永远播不了的死记录
        assert!(music_add(
            &conn,
            AddMusicTrack {
                id: "r_no_url".into(),
                title: "缺地址".into(),
                kind: "remote".into(),
                url: None,
                data: None,
                mime: "audio/mpeg".into(),
                source: "user".into(),
                channel: None,
                favorite: None,
                live: None,
                order_index: None,
                rating: None,
                tags: None,
            },
        )
        .is_err());
        // 本地缺字节 → 必须报错（不然后端会写出一个 0 字节文件）
        assert!(music_add(
            &conn,
            AddMusicTrack {
                id: "l_no_data".into(),
                title: "缺字节".into(),
                kind: "local".into(),
                url: None,
                data: None,
                mime: "audio/mpeg".into(),
                source: "local".into(),
                channel: None,
                favorite: None,
                live: None,
                order_index: None,
                rating: None,
                tags: None,
            },
        )
        .is_err());
    }

    #[test]
    fn radio类型与live标记落库且能读回() {
        // ★ v4.95.0（B4）：Radio Browser 电台 kind='radio' + live=true。
        //   这条链一断，界面就把直播当点播渲染（假进度条 = 界面在说谎）。
        let conn = mem();
        let id = "rb_test_station".to_string();
        let row = music_add(
            &conn,
            AddMusicTrack {
                id: id.clone(),
                title: "测试电台".to_string(),
                kind: "radio".to_string(),
                url: Some("https://stream.example/live.mp3".to_string()),
                data: None,
                mime: "audio/mpeg".to_string(),
                source: "radio_browser".to_string(),
                channel: Some("rb:78012206-1aa1-11e9-a80b-52543be04c81".to_string()),
                favorite: Some(false),
                live: Some(true),
                order_index: None,
                rating: None,
                tags: None,
            },
        )
        .unwrap();
        assert_eq!(row.kind, "radio", "kind='radio' 必须原样落库，不能被归一成 remote");
        assert!(row.live, "live 必须为 true");

        // 读回一致（list 与 get 两条路径都带 live）
        let listed = music_list(&conn).unwrap();
        assert_eq!(listed.len(), 1);
        assert!(listed[0].live);
        assert!(music_get(&conn, &id).unwrap().live);

        // 点播曲目不带 live（默认 0）：用户贴的直链照旧当点播渲染
        let od = music_add(
            &conn,
            AddMusicTrack {
                id: "r_ondemand".into(),
                title: "点播".into(),
                kind: "remote".into(),
                url: Some("https://x/a.mp3".into()),
                data: None,
                mime: "audio/mpeg".into(),
                source: "user".into(),
                channel: None,
                favorite: None,
                live: None,
                order_index: None,
                rating: None,
                tags: None,
            },
        )
        .unwrap();
        assert!(!od.live, "没标 live 的点播曲目不能默认成直播");

        music_remove(&conn, &id).unwrap();
        music_remove(&conn, "r_ondemand").unwrap();
    }

    #[test]
    fn 新增曲目按order_index升序沉底() {
        let conn = mem();
        for i in 0..3 {
            music_add(
                &conn,
                AddMusicTrack {
                    id: format!("r{}", i),
                    title: format!("T{}", i),
                    kind: "remote".into(),
                    url: Some(format!("https://x/{}.mp3", i)),
                    data: None,
                    mime: "audio/mpeg".into(),
                    source: "user".into(),
                    channel: None,
                    favorite: None,
                    live: None,
                    order_index: None,
                    rating: None,
                tags: None,
                },
            )
            .unwrap();
        }
        let list = music_list(&conn).unwrap();
        let titles: Vec<String> = list.iter().map(|r| r.title.clone()).collect();
        // 新曲目沉底 = 与界面「追加到列表末尾」一致，不能反过来
        assert_eq!(titles, vec!["T0", "T1", "T2"]);

        // 手动上移：把 T2 的 order_index 改到 T0 之前，列表顺序必须跟着变
        music_update(
            &conn,
            UpdateMusicTrack {
                id: "r2".into(),
                title: None,
                favorite: None,
                url: None,
                order_index: Some(-1),
                rating: None,
                tags: None,
            },
        )
        .unwrap();
        let list2 = music_list(&conn).unwrap();
        let titles2: Vec<String> = list2.iter().map(|r| r.title.clone()).collect();
        assert_eq!(titles2, vec!["T2", "T0", "T1"]);
    }

    #[test]
    fn 曲目标签随新增与更新落库且能读回() {
        // ★ v4.108.0（M5）：标签必须真进 DB 再读回，否则界面「按标签筛选」是空摆设。
        let conn = mem();
        let row = music_add(
            &conn,
            AddMusicTrack {
                id: "r_tag".into(),
                title: "带标签的曲".into(),
                kind: "remote".into(),
                url: Some("https://x/tag.mp3".into()),
                data: None,
                mime: "audio/mpeg".into(),
                source: "user".into(),
                channel: None,
                favorite: None,
                live: None,
                order_index: None,
                rating: None,
                tags: Some("[\"lofi\",\"工作\"]".into()),
            },
        )
        .unwrap();
        assert_eq!(row.tags, "[\"lofi\",\"工作\"]", "新增时 tags 必须原样落库");

        // get / list 两条读路径都要带 tags
        assert_eq!(music_get(&conn, "r_tag").unwrap().tags, "[\"lofi\",\"工作\"]");
        assert_eq!(music_list(&conn).unwrap()[0].tags, "[\"lofi\",\"工作\"]");

        // 更新标签
        music_update(
            &conn,
            UpdateMusicTrack {
                id: "r_tag".into(),
                title: None,
                favorite: None,
                url: None,
                order_index: None,
                rating: None,
                tags: Some("[\"摇滚\"]".into()),
            },
        )
        .unwrap();
        assert_eq!(
            music_get(&conn, "r_tag").unwrap().tags,
            "[\"摇滚\"]",
            "更新时 tags 必须被改写，不能停在新增值"
        );

        // 不传 tags（None）时旧值不能被清空
        music_update(
            &conn,
            UpdateMusicTrack {
                id: "r_tag".into(),
                title: Some("改名".into()),
                favorite: None,
                url: None,
                order_index: None,
                rating: None,
                tags: None,
            },
        )
        .unwrap();
        assert_eq!(
            music_get(&conn, "r_tag").unwrap().tags,
            "[\"摇滚\"]",
            "只改名不传 tags 时，绝不能把已有标签清掉"
        );

        music_remove(&conn, "r_tag").unwrap();
    }
    /// 造一首远程曲目（只需 id/标题/排序位，用于排序单测）
    fn seed_track(c: &Connection, id: &str, order: i64) {
        music_add(
            c,
            AddMusicTrack {
                id: id.into(),
                title: format!("曲 {}", id),
                kind: "remote".into(),
                url: Some(format!("https://x/{}.mp3", id)),
                data: None,
                mime: "audio/mpeg".into(),
                source: "user".into(),
                channel: None,
                favorite: None,
                live: None,
                order_index: Some(order),
                rating: None,
                tags: None,
            },
        )
        .unwrap();
    }

    fn order_of(c: &Connection) -> Vec<String> {
        music_list(c).unwrap().into_iter().map(|r| r.id).collect()
    }

    #[test]
    fn 重排歌单按完整新顺序落库且读回一致() {
        // ★ v4.116.0：拖拽排序的落库通道。守的是「界面顺序 = 库里顺序」。
        let c = mem();
        for (i, id) in ["a", "b", "c", "d"].iter().enumerate() {
            seed_track(&c, id, i as i64);
        }
        assert_eq!(order_of(&c), vec!["a", "b", "c", "d"]);

        let n = music_reorder(&c, &["d".into(), "b".into(), "a".into(), "c".into()]).unwrap();
        assert_eq!(n, 4);
        // 必须**从库里读回来**核对，只看返回值等于自己证明自己
        assert_eq!(order_of(&c), vec!["d", "b", "a", "c"]);
        // order_index 必须是紧凑的 0..n（留空洞会让后续「最大值+1」沉底逻辑漂）
        let idx: Vec<i64> = music_list(&c).unwrap().iter().map(|r| r.order_index).collect();
        assert_eq!(idx, vec![0, 1, 2, 3]);

        // 幂等：同一份顺序再提交一次，结果不变
        music_reorder(&c, &["d".into(), "b".into(), "a".into(), "c".into()]).unwrap();
        assert_eq!(order_of(&c), vec!["d", "b", "a", "c"]);
    }

    #[test]
    fn 重排歌单拒绝重复_缺失_空与条数不符() {
        let c = mem();
        for (i, id) in ["a", "b", "c"].iter().enumerate() {
            seed_track(&c, id, i as i64);
        }
        // 空：清空不是排序的职责
        assert!(music_reorder(&c, &[]).is_err());
        // 重复 id：同一首出现两次，落库必然错位
        assert!(music_reorder(&c, &["a".into(), "a".into(), "b".into()]).is_err());
        // 不存在的 id
        assert!(music_reorder(&c, &["a".into(), "zzz".into(), "b".into()]).is_err());
        // 条数不符（少传一首）—— 少传等于把漏掉那首挤到最后，用户看到的顺序会和拖的不一致。
        // ⚠️ 这一条最容易漏：只判「每个 id 都存在」时，少传照样全绿。
        assert!(music_reorder(&c, &["a".into(), "b".into()]).is_err());
        // 多传一条（重复计数的另一种形态）
        assert!(music_reorder(&c, &["a".into(), "b".into(), "c".into(), "d".into()]).is_err());
        // 空白 id
        assert!(music_reorder(&c, &["a".into(), "  ".into(), "b".into()]).is_err());

        // 全部失败情形都不许改动库里的顺序（上面那一串必须一个字节没动）
        assert_eq!(order_of(&c), vec!["a", "b", "c"]);
    }

    #[test]
    fn 重排歌单不把已软删的曲目算进来() {
        // 软删行仍留在表里（deleted_at 非空）。若 COUNT 不过滤它，条数校验会永远失败。
        let c = mem();
        seed_track(&c, "a", 0);
        seed_track(&c, "gone", 1);
        seed_track(&c, "b", 2);
        c.execute(
            "UPDATE music_tracks SET deleted_at=1 WHERE id='gone'",
            [],
        )
        .unwrap();
        assert_eq!(order_of(&c), vec!["a", "b"]);
        music_reorder(&c, &["b".into(), "a".into()]).unwrap();
        assert_eq!(order_of(&c), vec!["b", "a"]);
    }
}
