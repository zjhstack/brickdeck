// 角色冷却 / 次数追踪
//
// ⚠️ 只做本地台账。不读游戏进程、不读内存、不探测任何客户端状态（红线 R1/R3）。
//
// ★ 为什么需要这个模块：
//   排程引擎（schedule.rs）此前完全不管角色状态 —— 它只按模板和周期排。
//   但对 106 个角色来说，每天真正要盯的是：
//     "这个号疲劳用完没？""周本还剩几次？""今天能不能刷？"
//   排班表告诉你"该做什么"，冷却表告诉你"现在能做什么"。两者是互补的。
//
// ★ 一个刻意的设计：reset_at 允许为空。
//   各游戏重置时间并不固定（冒险岛 9/10 周三、9/15 周二、9/16 周三都停过机），
//   强行套一个默认重置时间会给出错误的倒计时。
//   宁可显示"未设重置"，也不给一个看起来对、实际错的答案。

use rusqlite::Connection;

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct CooldownRow {
    pub id: i64,
    pub character_id: i64,
    pub character_name: String,
    pub account_label: String,
    pub kind: String,
    pub label: String,
    pub limit_total: Option<i64>,
    pub used: i64,
    pub reset_at: Option<i64>,
    pub note: Option<String>,
    // 派生字段（前端直接用，不用再算一遍）
    pub remaining: Option<i64>,   // limit_total - used，无上限时为 None
    pub exhausted: bool,          // 是否已用完
    pub reset_in_ms: Option<i64>, // 距重置还有多久；已过期或未设时为 None
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct UpsertCooldown {
    pub id: Option<i64>,
    pub character_id: i64,
    pub kind: String,
    pub label: String,
    pub limit_total: Option<i64>,
    pub used: Option<i64>,
    pub reset_at: Option<i64>,
    pub note: Option<String>,
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

const SELECT_SQL: &str = "
    SELECT cd.id, cd.character_id, ch.name, a.label, cd.kind, cd.label,
           cd.limit_total, cd.used, cd.reset_at, cd.note
      FROM character_cooldowns cd
      JOIN characters ch ON ch.id = cd.character_id
      JOIN accounts   a  ON a.id  = ch.account_id
";

fn map_row(r: &rusqlite::Row) -> rusqlite::Result<CooldownRow> {
    let limit_total: Option<i64> = r.get(6)?;
    let used: i64 = r.get(7)?;
    let reset_at: Option<i64> = r.get(8)?;

    let remaining = limit_total.map(|t| t - used);
    let exhausted = match remaining {
        Some(r) => r <= 0,
        None => false, // 没设上限就无法判断是否用完
    };
    let reset_in_ms = reset_at.and_then(|t| {
        let d = t - now_ms();
        if d > 0 {
            Some(d)
        } else {
            None
        }
    });

    Ok(CooldownRow {
        id: r.get(0)?,
        character_id: r.get(1)?,
        character_name: r.get(2)?,
        account_label: r.get(3)?,
        kind: r.get(4)?,
        label: r.get(5)?,
        limit_total,
        used,
        reset_at,
        note: r.get(9)?,
        remaining,
        exhausted,
        reset_in_ms,
    })
}

/// 列出冷却项。character_id <= 0 时列出全部；only_active = true 只列未用完的。
pub fn list_cooldowns(
    conn: &Connection,
    character_id: i64,
    only_active: bool,
) -> Result<Vec<CooldownRow>, String> {
    let mut sql = SELECT_SQL.to_string();
    sql.push_str(" WHERE (?1 <= 0 OR cd.character_id = ?1) ");
    if only_active {
        // 未用完 = 没设上限(limit_total IS NULL) 或 还有剩余
        sql.push_str(" AND (cd.limit_total IS NULL OR cd.used < cd.limit_total) ");
    }
    sql.push_str(" ORDER BY a.label, ch.name, cd.kind, cd.label");

    let mut stmt = conn.prepare(&sql).map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map(rusqlite::params![character_id], map_row)
        .map_err(|e| e.to_string())?;
    rows.collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())
}

/// 新增或更新一条冷却记录。label 在角色内唯一，重复写入走 UPDATE。
pub fn upsert_cooldown(conn: &Connection, req: &UpsertCooldown) -> Result<i64, String> {
    let ts = now_ms();
    let label = req.label.trim();
    if label.is_empty() {
        return Err("冷却名称不能为空".to_string());
    }

    // 已用数量不能为负；没传就当 0
    let used = req.used.unwrap_or(0).max(0);
    let limit_total = req.limit_total.filter(|v| *v > 0);

    match req.id {
        Some(id) => {
            conn.execute(
                "UPDATE character_cooldowns
                    SET kind = ?1, label = ?2, limit_total = ?3, used = ?4,
                        reset_at = ?5, note = ?6, updated_at = ?7
                  WHERE id = ?8",
                rusqlite::params![
                    req.kind,
                    label,
                    limit_total,
                    used,
                    req.reset_at,
                    req.note,
                    ts,
                    id
                ],
            )
            .map_err(|e| e.to_string())?;
            Ok(id)
        }
        None => {
            // ★ 用 (character_id, label) 做业务主键。
            //   SQLite 的 ON CONFLICT 对含 NULL 的唯一键会失效，但这里两列都非 NULL，
            //   所以 ON CONFLICT 是安全的。（此前 BUG-31 就是栽在 NULL 上。）
            conn.execute(
                "INSERT INTO character_cooldowns
                     (character_id, kind, label, limit_total, used, reset_at, note, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
                 ON CONFLICT(character_id, label) DO UPDATE SET
                     kind = excluded.kind,
                     limit_total = excluded.limit_total,
                     used = excluded.used,
                     reset_at = excluded.reset_at,
                     note = excluded.note,
                     updated_at = excluded.updated_at",
                rusqlite::params![
                    req.character_id, req.kind, label, limit_total, used,
                    req.reset_at, req.note, ts, ts
                ],
            )
            .map_err(|e| e.to_string())?;
            Ok(conn.last_insert_rowid())
        }
    }
}

/// 把 used + delta 夹到 [0, limit_total]。
/// ★ 抽成纯函数是为了能写单测 —— 边界最容易出 bug，必须可验证。
fn clamp_used(used: i64, limit: Option<i64>, delta: i64) -> i64 {
    let mut next = used + delta;
    if next < 0 {
        next = 0;
    }
    if let Some(t) = limit {
        if next > t {
            next = t;
        }
    }
    next
}

/// 消耗 / 回填次数。delta 可正（消耗）可负（撤销）。
/// 结果夹在 [0, limit_total] 之间，不会越界。
pub fn bump_cooldown(conn: &Connection, id: i64, delta: i64) -> Result<i64, String> {
    let ts = now_ms();
    let cur: (i64, Option<i64>) = conn
        .query_row(
            "SELECT used, limit_total FROM character_cooldowns WHERE id = ?1",
            rusqlite::params![id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .map_err(|e| format!("找不到该冷却项：{}", e))?;

    let next = clamp_used(cur.0, cur.1, delta);

    conn.execute(
        "UPDATE character_cooldowns SET used = ?1, updated_at = ?2 WHERE id = ?3",
        rusqlite::params![next, ts, id],
    )
    .map_err(|e| e.to_string())?;
    Ok(next)
}

pub fn delete_cooldown(conn: &Connection, id: i64) -> Result<(), String> {
    conn.execute(
        "DELETE FROM character_cooldowns WHERE id = ?1",
        rusqlite::params![id],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

/// 把某角色所有冷却的已用数清零（手动重置）。
/// ★ 为什么不做全局自动重置：各游戏重置时间不固定，自动重置会给出错误的清零时机。
///   用户看到重置发生了，自己点一下 —— 这才是对的做法。
pub fn reset_cooldowns(conn: &Connection, character_id: i64) -> Result<usize, String> {
    let ts = now_ms();
    let n = conn
        .execute(
            "UPDATE character_cooldowns SET used = 0, updated_at = ?1
              WHERE (?2 <= 0 OR character_id = ?2)",
            rusqlite::params![ts, character_id],
        )
        .map_err(|e| e.to_string())?;
    Ok(n)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clamp_never_below_zero() {
        // 撤销过头时夹到 0，绝不出现负的已用数
        assert_eq!(clamp_used(5, Some(156), -999), 0);
        assert_eq!(clamp_used(5, None, -999), 0);
    }

    #[test]
    fn clamp_never_above_limit() {
        // 超额消耗时夹到上限，不能刷出超过 156 的疲劳
        assert_eq!(clamp_used(100, Some(156), 999), 156);
    }

    #[test]
    fn clamp_no_limit_means_no_upper_bound() {
        // 没设上限时只夹下限，不夹上限
        assert_eq!(clamp_used(3, None, 10), 13);
    }

    #[test]
    fn clamp_normal_cases() {
        assert_eq!(clamp_used(30, Some(156), 50), 80);
        assert_eq!(clamp_used(80, Some(156), -10), 70);
        assert_eq!(clamp_used(0, Some(3), 3), 3);
    }

    #[test]
    fn exhausted_requires_limit() {
        // 没设上限时无法判断"用完"，必须返回 false —— 不能误报
        let remaining: Option<i64> = None;
        let exhausted = match remaining {
            Some(r) => r <= 0,
            None => false,
        };
        assert!(!exhausted);

        // 有上限且用满时才判为用完
        let remaining = Some(0);
        assert!(match remaining {
            Some(r) => r <= 0,
            None => false,
        });
    }
}
