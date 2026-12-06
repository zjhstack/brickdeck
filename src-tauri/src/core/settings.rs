// 通用设置持久化（`settings` 表）
//
// ★ 为什么单独开这个模块：
//   `settings` 表（key TEXT PRIMARY KEY, value TEXT, updated_at INTEGER）早就存在，
//   但读写它的 helper 一直是**每个模块各写一份私有的**：
//   core::version.rs 里有 setting()/set_setting()，core::notifier.rs 里又有一份，
//   后面接手的模块还会再抄一遍。抄的过程中最容易丢的就是 `updated_at`
//   （版本 A 写了、版本 B 忘写），而"设置改没改过"全靠这一列。
//   所以这里给出唯一一份实现，新代码一律走它。
//
// ⚠️ 为什么不顺手把 core::version.rs 里那份换掉：
//   version.rs 的 set_setting 签名是 `rusqlite::Result<()>`（内部错误类型不同），
//   改它的签名会牵动调用方；本次交付不动它，避免与并行改动互相踩。
//   两份实现写的是同一张表、同一套 UPSERT 语义，不会打架。
//
// ★ 只做「键值读写」这一件事：不做默认值、不做业务解释。
//   默认值是各业务模块自己的事（例如 core::cache::autoclean 有自己的钳制规则），
//   塞进这里就会变成"谁都不敢改的一坨 switch"。

use rusqlite::Connection;
use serde::{Deserialize, Serialize};

/// 一行设置（界面「设置」页可整表查看，也用于排查"某个开关到底存成了什么"）
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SettingRow {
    pub key: String,
    pub value: String,
    pub updated_at: i64,
}

/// 读一个键。不存在返回 Ok(None) —— 「没设过」是正常状态，不是错误。
pub fn get(conn: &Connection, key: &str) -> Result<Option<String>, String> {
    let k = key.trim();
    if k.is_empty() {
        return Err("设置的 key 不能为空".to_string());
    }
    match conn.query_row("SELECT value FROM settings WHERE key=?1", [k], |r| r.get(0)) {
        Ok(v) => Ok(Some(v)),
        Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
        Err(e) => Err(format!("读取设置 {} 失败: {}", k, e)),
    }
}

/// 写一个键（UPSERT，同时刷新 updated_at）。
pub fn set(conn: &Connection, key: &str, value: &str) -> Result<(), String> {
    let k = key.trim();
    if k.is_empty() {
        return Err("设置的 key 不能为空".to_string());
    }
    let now = chrono::Utc::now().timestamp_millis();
    conn.execute(
        "INSERT INTO settings (key, value, updated_at) VALUES (?1,?2,?3)
         ON CONFLICT(key) DO UPDATE SET value=excluded.value, updated_at=excluded.updated_at",
        rusqlite::params![k, value, now],
    )
    .map_err(|e| format!("写入设置 {} 失败: {}", k, e))?;
    Ok(())
}

/// 列举设置行。
///
/// prefix 为 None / 空串 → 全量；否则只返回以该前缀开头的键（前缀分组的约定：
/// 模块前缀 + 点号，例如 `cache.auto.`）。按 key 排序，界面顺序稳定。
pub fn list(conn: &Connection, prefix: Option<&str>) -> Result<Vec<SettingRow>, String> {
    let p = prefix.unwrap_or("").trim();
    // ★ 用 LIKE + 转义而不是取回全表再字符串过滤：settings 表会越攒越多，
    //   而且"前缀"这条规则只有一处实现才不会走样。
    //   ⚠️ LIKE 里 % 和 _ 是通配符，必须转义，否则 `a_b` 会误匹配 `axb`。
    let like: Option<String> = if p.is_empty() {
        None
    } else {
        Some(format!("{}%", escape_like(p)))
    };
    let sql = if like.is_some() {
        "SELECT key, value, updated_at FROM settings WHERE key LIKE ?1 ESCAPE '\\' ORDER BY key"
    } else {
        "SELECT key, value, updated_at FROM settings ORDER BY key"
    };

    let mut stmt = conn.prepare(sql).map_err(|e| format!("查询设置失败: {}", e))?;
    let rows = match &like {
        Some(v) => stmt.query_map([v], map_row),
        None => stmt.query_map([], map_row),
    }
    .map_err(|e| format!("读取设置失败: {}", e))?;
    rows.collect::<Result<Vec<_>, _>>()
        .map_err(|e| format!("读取设置失败: {}", e))
}

fn map_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<SettingRow> {
    Ok(SettingRow {
        key: r.get(0)?,
        value: r.get(1)?,
        updated_at: r.get(2)?,
    })
}

/// LIKE 通配符转义（'%' '_' '\'）
fn escape_like(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '\\' | '%' | '_' => {
                out.push('\\');
                out.push(c);
            }
            _ => out.push(c),
        }
    }
    out
}

/// 删除某个前缀下的所有键，返回删除条数（界面「恢复默认」用）。
///
/// ⚠️ 只删**设置**，不碰任何业务表。空前缀视为「拒绝执行」——
///   一次误调用会把整张 settings 表清空（含最后启动版本、提醒开关等），
///   那不是"恢复默认"，那是事故。
pub fn reset(conn: &Connection, prefix: &str) -> Result<usize, String> {
    let p = prefix.trim();
    if p.is_empty() {
        return Err("拒绝清空全部设置：必须指定前缀（例如 cache.auto.）".to_string());
    }
    let n = conn
        .execute(
            "DELETE FROM settings WHERE key LIKE ?1 ESCAPE '\\'",
            [format!("{}%", escape_like(p))],
        )
        .map_err(|e| format!("重置设置失败: {}", e))?;
    Ok(n)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mem() -> Connection {
        let c = Connection::open_in_memory().unwrap();
        crate::data::migrate::run(&c).unwrap();
        c
    }

    #[test]
    fn 读写往返且不存在的键返回None() {
        let c = mem();
        assert_eq!(get(&c, "unit.k").unwrap(), None, "没设过应该是 None 而不是报错");
        set(&c, "unit.k", "v1").unwrap();
        assert_eq!(get(&c, "unit.k").unwrap(), Some("v1".into()));
        set(&c, "unit.k", "v2").unwrap();
        assert_eq!(get(&c, "unit.k").unwrap(), Some("v2".into()), "同名写入必须是覆盖不是报冲突");
        // 写空值是合法的（= 关掉某项），不能被当成"没设过"
        set(&c, "unit.k", "").unwrap();
        assert_eq!(get(&c, "unit.k").unwrap(), Some(String::new()));
    }

    #[test]
    fn 空key直接报错而不是写进表里() {
        let c = mem();
        assert!(set(&c, "  ", "x").is_err());
        assert!(get(&c, "").is_err());
    }

    #[test]
    fn 前缀列举只返回该前缀下的键() {
        let c = mem();
        set(&c, "cache.auto.enabled", "1").unwrap();
        set(&c, "cache.auto.interval_days", "7").unwrap();
        set(&c, "cache.other", "x").unwrap();
        set(&c, "notify_cfg", "{}").unwrap();

        let all = list(&c, None).unwrap();
        assert!(all.iter().any(|r| r.key == "notify_cfg"), "不传前缀应返回全量");

        let sub = list(&c, Some("cache.auto.")).unwrap();
        let keys: Vec<&str> = sub.iter().map(|r| r.key.as_str()).collect();
        assert_eq!(keys, vec!["cache.auto.enabled", "cache.auto.interval_days"]);
        assert!(sub.iter().all(|r| !r.value.is_empty() && r.updated_at > 0));
    }

    #[test]
    fn 前缀里的通配符被转义不会被当成模糊匹配() {
        let c = mem();
        set(&c, "a_b", "1").unwrap();
        set(&c, "axb", "2").unwrap();
        let rows = list(&c, Some("a_b")).unwrap();
        assert_eq!(rows.len(), 1, "`_` 是 LIKE 通配符，必须转义，实际 {:?}", rows);
        assert_eq!(rows[0].key, "a_b");
    }

    #[test]
    fn 按前缀重置返回删除条数且只删该前缀() {
        let c = mem();
        set(&c, "cache.auto.enabled", "1").unwrap();
        set(&c, "cache.auto.interval_days", "7").unwrap();
        set(&c, "notify_cfg", "{}").unwrap();

        assert_eq!(reset(&c, "cache.auto.").unwrap(), 2);
        assert_eq!(list(&c, Some("cache.auto.")).unwrap().len(), 0);
        // ★ 别的模块的配置必须还在 —— "恢复默认"只恢复自己在管的那一段
        assert_eq!(get(&c, "notify_cfg").unwrap(), Some("{}".into()));
        // 不存在的前缀 → 0 条，不报错
        assert_eq!(reset(&c, "cache.nope.").unwrap(), 0);
    }

    #[test]
    fn 空前缀拒绝执行不许清空整表() {
        let c = mem();
        set(&c, "notify_cfg", "{}").unwrap();
        let e = reset(&c, "").unwrap_err();
        assert!(e.contains("拒绝"), "实际: {}", e);
        assert!(e.contains("前缀"));
        assert_eq!(get(&c, "notify_cfg").unwrap(), Some("{}".into()), "被拒绝的操作不能产生副作用");
    }

}
