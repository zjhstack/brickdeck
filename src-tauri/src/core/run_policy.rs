// 副本运行策略（v4.94.0）
//
// ★ 三档策略（长期，挂在 task_templates 上）：
//   always       —— 池满不满都做（池满时它也不再产银两袋，界面如实说）
//   quota_driven —— **只有池没满才做**；这是"打满后其余副本不再产出"的机器表达
//   yieldless    —— 已确认不再产出银两袋 → 默认不出现在搬砖清单，但保留手动入口
//
// ★ 两态分离（本模块最重要的设计）：
//   长期策略 = 模板上的列（跨周有效，用户改一次就一直生效）；
//   本周覆盖 = `task_overrides` 表（带 cycle_key，跨过重置点自动失效）。
//   自动跳过**不落库** —— 它是派生状态（池满 + quota_driven，或 yieldless），
//   每次渲染现算；天然随周重置失效、不留脏行、不需要清理任务。
//
// 🔴 三条不可破的口径（改这段前先读）：
//   1. 跳过态绝不写进 `task_completions` —— 池的已用量 = SUM(units × runs)，
//      写一条 runs=1 的记录会被当成"真打过一次"，池当场超额。
//   2. 池是否打满只信 `checklist::quota_status()`，本模块不另算一套
//      （两处各算一套就会出现"一处说打满、一处说没打满"）。
//   3. run_mode 为 NULL 时等价于 `always` —— 老库 800+ 行没这一列，
//      默认成别的值会让矩阵一夜之间少一半列。

use rusqlite::Connection;
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use uuid::Uuid;

pub const RUN_MODE_ALWAYS: &str = "always";
pub const RUN_MODE_QUOTA: &str = "quota_driven";
pub const RUN_MODE_YIELDLESS: &str = "yieldless";

pub const SKIP_POOL_EXHAUSTED: &str = "pool_exhausted";
pub const SKIP_NO_YIELD: &str = "no_yield";
pub const OVERRIDE_MANUAL: &str = "manual_override";

/// 三档策略的合法值（写入前校验，防止前端拼错字符串落库）
pub fn is_valid_run_mode(m: &str) -> bool {
    m == RUN_MODE_ALWAYS || m == RUN_MODE_QUOTA || m == RUN_MODE_YIELDLESS
}

pub fn run_mode_err(m: &str) -> String {
    format!(
        "未知运行策略: {}（只能是 {} / {} / {}）",
        m, RUN_MODE_ALWAYS, RUN_MODE_QUOTA, RUN_MODE_YIELDLESS
    )
}

/// 取一批模板的「运行策略」与「所属配额池」。
///
/// ★ NULL → `always`：老库零变化，见文件头第 3 条口径。
pub fn load_run_policy(
    conn: &Connection,
    template_ids: &[i64],
) -> Result<HashMap<i64, (String, Option<String>)>, String> {
    let mut out = HashMap::new();
    if template_ids.is_empty() {
        return Ok(out);
    }
    let ph: Vec<String> = (0..template_ids.len()).map(|i| format!("?{}", i + 1)).collect();
    let sql = format!(
        "SELECT id, COALESCE(run_mode, '{}'), quota_pool_code FROM task_templates WHERE id IN ({})",
        RUN_MODE_ALWAYS,
        ph.join(",")
    );
    let mut st = conn.prepare(&sql).map_err(|e| e.to_string())?;
    let rows = st
        .query_map(
            rusqlite::params_from_iter(template_ids.iter().map(|v| rusqlite::types::Value::Integer(*v))),
            |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, Option<String>>(2)?)),
        )
        .map_err(|e| e.to_string())?;
    for r in rows {
        let (id, mode, pool) = r.map_err(|e| e.to_string())?;
        // 库里若存了非法值（老数据/手工改库）→ 退回 always，不静默按非法值渲染
        let mode = if is_valid_run_mode(&mode) { mode } else { RUN_MODE_ALWAYS.to_string() };
        out.insert(id, (mode, pool));
    }
    Ok(out)
}

/// 本周已打满的池（复用 `checklist::quota_status`，绝不另算一套）。
///
/// 返回 `(已打满的池 code 集合, 池状态是否真的取到了)`。
pub fn exhausted_pools(conn: &Connection, game_id: i64) -> (HashSet<String>, bool) {
    match crate::core::checklist::quota_status(conn, game_id) {
        Ok(v) => (
            v.into_iter().filter(|q| q.exhausted).map(|q| q.code).collect(),
            true,
        ),
        Err(_) => (HashSet::new(), false),
    }
}

/// ⚠️ 上面这条 Err(_) → 空集 是刻意的：
///   池状态读失败时若当成"全部打满"，界面会把所有副本标成"已跳过" ——
///   那是把失败画成"你不用打了"，比画成"取不到"危险得多。
///   宁可少跳（用户可能白跑一趟），不可假跳（用户以为不用打、收益凭空少一截）。

/// 本周期所有「手动覆盖」的 (template_id, character_id) 集合
pub fn load_overrides(
    conn: &Connection,
    template_ids: &[i64],
    cycle_key: &str,
) -> Result<HashSet<(i64, i64)>, String> {
    let mut out = HashSet::new();
    if template_ids.is_empty() {
        return Ok(out);
    }
    let ph: Vec<String> = (0..template_ids.len()).map(|i| format!("?{}", i + 1)).collect();
    let sql = format!(
        "SELECT template_id, character_id FROM task_overrides
          WHERE cycle_key = ?{} AND template_id IN ({})",
        template_ids.len() + 1,
        ph.join(",")
    );
    let mut st = conn.prepare(&sql).map_err(|e| e.to_string())?;
    let mut prms: Vec<rusqlite::types::Value> = template_ids
        .iter()
        .map(|v| rusqlite::types::Value::Integer(*v))
        .collect();
    prms.push(rusqlite::types::Value::Text(cycle_key.to_string()));
    let rows = st
        .query_map(rusqlite::params_from_iter(prms), |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?))
        })
        .map_err(|e| e.to_string())?;
    for r in rows {
        let (t, c) = r.map_err(|e| e.to_string())?;
        out.insert((t, c));
    }
    Ok(out)
}

/// 一个格子该不该跳过（**派生计算**，不落库）。
///
/// 优先级：已完成 > 手动覆盖 > 自动跳过。
/// ★ 已完成最优先：打过的格子不该被"池满"改写成跳过 —— 那是在抹掉用户已经做的事。
pub fn skip_reason_for(
    done: bool,
    manual: bool,
    mode: &str,
    pool: &Option<String>,
    exhausted: &HashSet<String>,
) -> Option<String> {
    if done || manual {
        return None;
    }
    match mode {
        m if m == RUN_MODE_YIELDLESS => Some(SKIP_NO_YIELD.to_string()),
        m if m == RUN_MODE_QUOTA => match pool {
            Some(code) if exhausted.contains(code) => Some(SKIP_POOL_EXHAUSTED.to_string()),
            _ => None, // 没挂池 ≠ 池满，不能因为"找不到池"就跳过
        },
        _ => None,
    }
}

/// 批量算一批格子的跳过原因（与 `skip_reason_for` 同一份判定，避免两处真源）
pub fn skip_reasons(
    modes: &HashMap<i64, (String, Option<String>)>,
    exhausted: &HashSet<String>,
    overrides: &HashSet<(i64, i64)>,
    cells: &[(i64, i64, bool)], // (template_id, character_id, done)
) -> HashMap<(i64, i64), String> {
    let mut out = HashMap::new();
    for (t, c, done) in cells {
        let manual = overrides.contains(&(*t, *c));
        let (mode, pool) = match modes.get(t) {
            Some(v) => (v.0.clone(), v.1.clone()),
            None => (RUN_MODE_ALWAYS.to_string(), None),
        };
        if let Some(r) = skip_reason_for(*done, manual, &mode, &pool, exhausted) {
            out.insert((*t, *c), r);
        }
    }
    out
}

// ══════════════════════════════════════════════════════════════════════
// 写入端
// ══════════════════════════════════════════════════════════════════════

/// 改一条模板的长期策略（run_mode / run_priority / run_reason）
pub fn set_run_policy(
    conn: &Connection,
    template_id: i64,
    mode: &str,
    priority: Option<i64>,
    reason: Option<&str>,
) -> Result<(), String> {
    if !is_valid_run_mode(mode) {
        return Err(run_mode_err(mode));
    }
    let now = now_ms();
    let n = conn
        .execute(
            "UPDATE task_templates SET run_mode=?1, run_priority=?2, run_reason=?3, updated_at=?4
              WHERE id=?5",
            rusqlite::params![mode, priority, reason, now, template_id],
        )
        .map_err(|e| e.to_string())?;
    if n == 0 {
        return Err(format!("模板不存在: {}", template_id));
    }
    Ok(())
}

/// 写入/取消「本周仍要打」的手动覆盖。
///
/// ★ 幂等：唯一索引 (template_id, account_id, character_id, cycle_key)，
///   重复点「本周仍要打」不会写两行；取消走 DELETE，也不留残行。
pub fn set_override(
    conn: &Connection,
    template_id: i64,
    character_id: i64,
    account_id: i64,
    cycle_key: &str,
    enable: bool,
) -> Result<(), String> {
    if !enable {
        conn.execute(
            "DELETE FROM task_overrides
              WHERE template_id=?1 AND character_id=?2 AND cycle_key=?3",
            rusqlite::params![template_id, character_id, cycle_key],
        )
        .map_err(|e| e.to_string())?;
        return Ok(());
    }
    conn.execute(
        "INSERT OR IGNORE INTO task_overrides
           (uuid, template_id, account_id, character_id, cycle_key, reason, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        rusqlite::params![
            Uuid::new_v4().to_string(),
            template_id,
            account_id,
            character_id,
            cycle_key,
            OVERRIDE_MANUAL,
            now_ms()
        ],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// 「本周策略执行」的可观测性视图（给界面那块小结用）
#[derive(Debug, Clone, Serialize, Default)]
pub struct PolicySummary {
    /// 已打满的池 code（空 = 没有池打满）
    pub exhausted_pools: Vec<String>,
    /// 因池满被跳过的格子数
    pub skipped_pool: i64,
    /// 因确认不产银两袋被跳过的格子数
    pub skipped_yieldless: i64,
    /// 用户手动覆盖（本周仍要打）的条数
    pub manual_count: i64,
    /// 手动覆盖明细（副本名），条数上限 20，超出的只给计数
    pub manual_items: Vec<String>,
    /// 池状态是否取不到（true 时上面的跳过数**不可信**，界面要显示"取不到"）
    pub quota_unavailable: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(done: bool, manual: bool, mode: &str, pool: Option<&str>) -> Option<String> {
        let mut ex = HashSet::new();
        ex.insert("zsx_silver_bag_1w".to_string());
        skip_reason_for(done, manual, mode, &pool.map(|s| s.to_string()), &ex)
    }

    #[test]
    fn 已完成与手动覆盖优先于自动跳过() {
        // 打过的格子不能被"池满"改写成跳过（那是在抹掉用户已经做的事）
        assert_eq!(r(true, false, RUN_MODE_QUOTA, Some("zsx_silver_bag_1w")), None);
        assert_eq!(r(true, false, RUN_MODE_YIELDLESS, None), None);
        // 手动覆盖优先级高于自动跳过
        assert_eq!(r(false, true, RUN_MODE_YIELDLESS, None), None);
        assert_eq!(r(false, true, RUN_MODE_QUOTA, Some("zsx_silver_bag_1w")), None);
    }

    #[test]
    fn 池满才跳过_没挂池不等于池满() {
        assert_eq!(
            r(false, false, RUN_MODE_QUOTA, Some("zsx_silver_bag_1w")),
            Some(SKIP_POOL_EXHAUSTED.to_string())
        );
        // 池没打满 → 不跳
        let mut ex = HashSet::new();
        assert_eq!(
            skip_reason_for(
                false,
                false,
                RUN_MODE_QUOTA,
                &Some("zsx_silver_bag_1w".to_string()),
                &ex
            ),
            None
        );
        ex.insert("other_pool".to_string());
        // 挂的是别的池、那个池满了 → 与自己的池无关，不跳
        assert_eq!(
            skip_reason_for(
                false,
                false,
                RUN_MODE_QUOTA,
                &Some("zsx_silver_bag_1w".to_string()),
                &ex
            ),
            None
        );
        // 没挂池 → 永远不因"池满"跳过（找不到池 ≠ 池满）
        assert_eq!(r(false, false, RUN_MODE_QUOTA, None), None);
    }

    #[test]
    fn yieldless无条件跳过() {
        assert_eq!(r(false, false, RUN_MODE_YIELDLESS, None), Some(SKIP_NO_YIELD.to_string()));
        assert_eq!(r(false, false, RUN_MODE_ALWAYS, None), None);
    }

    #[test]
    fn 非法模式值退回always而不是静默跳过() {
        // 库里被手工改成乱值时，宁可照常显示，也不能按未知的档位判跳过
        assert_eq!(r(false, false, "quota-driven", Some("zsx_silver_bag_1w")), None);
        assert_eq!(r(false, false, "", Some("zsx_silver_bag_1w")), None);
    }

    #[test]
    fn 写入非法策略必须报错() {
        let c = rusqlite::Connection::open_in_memory().unwrap();
        c.execute_batch(
            "CREATE TABLE task_templates (id INTEGER PRIMARY KEY, run_mode TEXT, run_priority INTEGER, run_reason TEXT, updated_at INTEGER);
             INSERT INTO task_templates (id) VALUES (1);",
        )
        .unwrap();
        let e = set_run_policy(&c, 1, "sometimes", None, None).unwrap_err();
        assert!(e.contains("未知运行策略"), "错误信息应说明合法值，实际: {}", e);
        // 合法值写入成功
        set_run_policy(&c, 1, RUN_MODE_QUOTA, Some(3), Some("池满即停")).unwrap();
        let (m, p): (Option<String>, Option<i64>) = c
            .query_row("SELECT run_mode, run_priority FROM task_templates WHERE id=1", [], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })
            .unwrap();
        assert_eq!(m.unwrap(), RUN_MODE_QUOTA);
        assert_eq!(p.unwrap(), 3);
        // 模板不存在 → 报错，不能假装成功
        assert!(set_run_policy(&c, 999, RUN_MODE_ALWAYS, None, None).is_err());
    }

    #[test]
    fn 手动覆盖幂等且可取消() {
        let c = rusqlite::Connection::open_in_memory().unwrap();
        c.execute_batch(
            "CREATE TABLE task_overrides (
                id INTEGER PRIMARY KEY AUTOINCREMENT, uuid TEXT UNIQUE NOT NULL,
                template_id INTEGER NOT NULL, account_id INTEGER NOT NULL,
                character_id INTEGER NOT NULL, cycle_key TEXT NOT NULL,
                reason TEXT NOT NULL, note TEXT, created_at INTEGER NOT NULL);
             CREATE UNIQUE INDEX idx_override_unique
               ON task_overrides(template_id, account_id, character_id, cycle_key);",
        )
        .unwrap();
        set_override(&c, 7, 42, 3, "2026-W43", true).unwrap();
        set_override(&c, 7, 42, 3, "2026-W43", true).unwrap(); // 重复点不写两行
        let n: i64 = c
            .query_row("SELECT COUNT(*) FROM task_overrides", [], |r| r.get(0))
            .unwrap();
        assert_eq!(n, 1, "重复点『本周仍要打』必须是幂等的");

        // 换周期 = 新的一行（上周的覆盖不影响本周）
        set_override(&c, 7, 42, 3, "2026-W44", true).unwrap();
        let n2: i64 = c
            .query_row("SELECT COUNT(*) FROM task_overrides WHERE cycle_key='2026-W43'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(n2, 1);

        set_override(&c, 7, 42, 3, "2026-W43", false).unwrap();
        let got = load_overrides(&c, &[7], "2026-W43").unwrap();
        assert!(got.is_empty(), "取消后必须查不到，不留残行");
        let got2 = load_overrides(&c, &[7], "2026-W44").unwrap();
        assert!(got2.contains(&(7, 42)), "只取消本周，不能连下周一起清掉");
    }
}
