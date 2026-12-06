// ★ v4.142.0：带出处的人工精选清单（抖音榜 / 古风榜）
//
// 合规口径（别放宽）：
//   · 抖音开放平台音乐榜权限 2024-11-05 停发、11-29 回收；国内其它平台无面向
//     个人开发者的开放授权 API → **没有任何可自动采集的合法源**。
//   · 因此榜单只能由用户导入「人工摘录清单」，且每条必须带出处名 + 出处 URL
//     + 摘录日期。缺一项就整批拒收，绝不让来源不明的条目进榜。
//   · 本模块只存元数据，不碰音频、不抓网页、不代用户填内容。全新库默认 0 条。

use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};

use crate::core::web;

pub const CODES: [&str; 2] = ["douyin", "guofeng"];
pub const MAX_IMPORT: usize = 200;

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct CuratedInput {
    pub chart_code: String,
    pub title: String,
    #[serde(default)]
    pub artist: String,
    pub source_name: String,
    pub source_url: String,
    pub captured_at: String,
    #[serde(default)]
    pub note: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct CuratedRow {
    pub id: i64,
    pub chart_code: String,
    pub title: String,
    pub artist: String,
    pub source_name: String,
    pub source_url: String,
    pub captured_at: String,
    pub note: String,
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn valid_date(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 10
        && b[4] == b'-'
        && b[7] == b'-'
        && b.iter().enumerate().all(|(i, c)| i == 4 || i == 7 || c.is_ascii_digit())
}

fn validate(items: &[CuratedInput]) -> Result<(), String> {
    if items.is_empty() {
        return Err("清单是空的。请提供至少 1 条带出处的条目。".into());
    }
    if items.len() > MAX_IMPORT {
        return Err(format!("一次最多导入 {} 条，本批 {} 条", MAX_IMPORT, items.len()));
    }
    for (i, x) in items.iter().enumerate() {
        let n = i + 1;
        if !CODES.contains(&x.chart_code.as_str()) {
            return Err(format!("第 {} 条 chart_code 非法：只允许 douyin / guofeng", n));
        }
        if x.title.trim().is_empty() {
            return Err(format!("第 {} 条缺标题", n));
        }
        if x.source_name.trim().is_empty() {
            return Err(format!("第 {} 条缺出处名（source_name）", n));
        }
        if x.source_url.trim().is_empty() {
            return Err(format!("第 {} 条缺出处链接（source_url）", n));
        }
        web::is_public_http(x.source_url.trim())
            .map_err(|e| format!("第 {} 条出处链接不合法：{}", n, e))?;
        if !valid_date(x.captured_at.trim()) {
            return Err(format!("第 {} 条摘录日期须为 YYYY-MM-DD", n));
        }
        if x.title.len() > 200 || x.source_name.len() > 200 || x.note.len() > 500 {
            return Err(format!("第 {} 条字段过长", n));
        }
    }
    Ok(())
}

/// 整批导入。任何一条不合规 → 整批不写（事务回滚）；重复条目按唯一索引忽略。
/// 返回实际新增条数。
pub fn import_entries(conn: &Connection, items: &[CuratedInput]) -> Result<usize, String> {
    validate(items)?;
    let at = now_ms();
    let tx = conn
        .unchecked_transaction()
        .map_err(|e| format!("开清单事务失败：{}", e))?;
    let mut added = 0usize;
    for x in items {
        let n = tx
            .execute(
                "INSERT OR IGNORE INTO curated_chart_entries
                 (chart_code, title, artist, source_name, source_url, captured_at, note, created_at)
                 VALUES (?1,?2,?3,?4,?5,?6,?7,?8)",
                params![
                    x.chart_code.trim(),
                    x.title.trim(),
                    x.artist.trim(),
                    x.source_name.trim(),
                    x.source_url.trim(),
                    x.captured_at.trim(),
                    x.note.trim(),
                    at
                ],
            )
            .map_err(|e| format!("写清单失败：{}", e))?;
        added += n;
    }
    tx.commit().map_err(|e| format!("提交清单失败：{}", e))?;
    Ok(added)
}

/// 列清单。`code=None` 列全部；传入非白名单 code 直接报错（不静默返回空）。
pub fn list_entries(conn: &Connection, code: Option<&str>) -> Result<Vec<CuratedRow>, String> {
    if let Some(c) = code {
        if !CODES.contains(&c) {
            return Err(format!("chart_code 非法：{}", c));
        }
    }
    // 用「?1 IS NULL」把「列全部」与「只列某个 code」合成一条 SQL，
    // 避免为两个分支各写一遍 query_map（也避开借用局部 &str 的生命周期坑）。
    let sql = "SELECT id, chart_code, title, artist, source_name, source_url, captured_at, note
               FROM curated_chart_entries
               WHERE (?1 IS NULL OR chart_code = ?1)
               ORDER BY id DESC LIMIT 500";
    let owned: Option<String> = code.map(|s| s.to_string());
    let mut stmt = conn.prepare(sql).map_err(|e| format!("清单查询失败：{}", e))?;
    let rows: Vec<CuratedRow> = stmt
        .query_map(rusqlite::params![owned], |r| {
            Ok(CuratedRow {
                id: r.get(0)?,
                chart_code: r.get(1)?,
                title: r.get(2)?,
                artist: r.get(3)?,
                source_name: r.get(4)?,
                source_url: r.get(5)?,
                captured_at: r.get(6)?,
                note: r.get(7)?,
            })
        })
        .map_err(|e| format!("清单读取失败：{}", e))?
        .filter_map(Result::ok)
        .collect();
    Ok(rows)
}

/// 清空某一榜的清单（只清该 code，不波及其它榜）。
pub fn clear_entries(conn: &Connection, code: &str) -> Result<usize, String> {
    if !CODES.contains(&code) {
        return Err(format!("chart_code 非法：{}", code));
    }
    conn.execute("DELETE FROM curated_chart_entries WHERE chart_code=?1", [code])
        .map_err(|e| format!("清空清单失败：{}", e))
}

/// 两榜当前条数（界面显示「抖音 N 条 / 古风 N 条」）。
pub fn counts(conn: &Connection) -> (usize, usize) {
    let one = |c: &str| -> usize {
        conn.query_row(
            "SELECT COUNT(*) FROM curated_chart_entries WHERE chart_code=?1",
            [c],
            |r| r.get::<_, i64>(0),
        )
        .unwrap_or(0) as usize
    };
    (one("douyin"), one("guofeng"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mem() -> Connection {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch(include_str!("../data/migrations/0065_curated_chart.sql")).unwrap();
        c
    }

    fn item(code: &str, title: &str) -> CuratedInput {
        CuratedInput {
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
    fn 迁移后清单表必须为空_不污染seed门控() {
        let c = mem();
        assert_eq!(counts(&c), (0, 0));
        assert!(list_entries(&c, None).unwrap().is_empty());
    }

    #[test]
    fn 无出处或非法日期整批拒收() {
        let c = mem();
        let mut bad = item("douyin", "歌 A");
        bad.source_url = String::new();
        assert!(import_entries(&c, &[bad, item("douyin", "歌 B")]).is_err());
        assert_eq!(counts(&c), (0, 0), "整批必须回滚，不许只写合规的那条");

        let mut bad2 = item("douyin", "歌 A");
        bad2.captured_at = "昨天".into();
        assert!(import_entries(&c, &[bad2]).is_err());
        assert_eq!(counts(&c), (0, 0));
    }

    #[test]
    fn 非法chart_code与非公网URL都拒收() {
        let c = mem();
        assert!(import_entries(&c, &[item("spotify", "X")]).is_err());
        let mut x = item("douyin", "X");
        x.source_url = "http://127.0.0.1/x".into();
        assert!(import_entries(&c, &[x]).is_err());
        assert_eq!(counts(&c), (0, 0));
    }

    #[test]
    fn 重复导入幂等且清空只清指定榜() {
        let c = mem();
        assert_eq!(import_entries(&c, &[item("douyin", "A"), item("guofeng", "B")]).unwrap(), 2);
        assert_eq!(import_entries(&c, &[item("douyin", "A")]).unwrap(), 0);
        assert_eq!(counts(&c), (1, 1));
        assert_eq!(clear_entries(&c, "douyin").unwrap(), 1);
        assert_eq!(counts(&c), (0, 1));
        let rows = list_entries(&c, Some("guofeng")).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].source_name, "抖音音乐榜 · 人工摘录");
        assert!(list_entries(&c, Some("bad")).is_err());
    }
}
