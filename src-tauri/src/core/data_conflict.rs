// M-A0 数据冲突复核（下一步开发规划里程碑 A0）
//
// ★ 目的：把「库内实测值」与「外部公开参考值」摆在一起，让用户逐条核对。
// ★ 铁律：**只核对、只记录决策，绝不自动改用户数据。**
//   外部参考值只作对照，不覆盖 task_templates 里的用户值。
//   用户选「改为外部值」时，仅把决策与所选值记进 data_conflict_resolutions，
//   真正的改值由用户据此重新生成种子（规划 deliverable ②）。
//
// ★ 为什么不做自动改值：
//   1. 这些差异可能是版本差异 / 口径差异 / 单房间 vs 满疲劳，不能粗暴覆盖；
//   2. 项目反复强调「每个数字可溯源」，系统替用户改数会破坏这条信任基础；
//   3. staleness 模块已确立先例——扫描只做标记，用户核对一次就不吵了。

use rusqlite::Connection;
use serde::Serialize;
use std::time::{SystemTime, UNIX_EPOCH};

/// 单条冲突的对外结构（前端渲染用）
#[derive(Debug, Clone, Serialize)]
pub struct ConflictRecord {
    pub id: String,
    pub task_code: String,
    pub item: String,
    /// 库内当前值（来自 task_templates.rewards_json 对应 item 的 min/max）
    pub db_min: Option<i64>,
    pub db_max: Option<i64>,
    pub db_note: Option<String>,
    pub db_confidence: Option<String>,
    /// 外部公开参考值（来源：知识库 05）
    pub external_min: i64,
    pub external_max: i64,
    pub external_unit: String,
    pub external_source: String,
    pub external_as_of: String,
    /// 给用户看的核对引导问题（已写明可能的口径/版本差异）
    pub question: String,
    /// 已有决议：keep | adopt | pending | null（未核对）
    pub resolution: Option<String>,
    pub chosen_min: Option<i64>,
    pub chosen_max: Option<i64>,
    pub decided_note: Option<String>,
}

/// 已知冲突注册表（硬编码）。新增冲突只需在此追加一项。
/// 数据来源：知识库 05_外部数据_通货行情.md
struct ConflictSpec {
    id: &'static str,
    task_code: &'static str,
    /// rewards_json 里的 item 名（用于定位库内值）
    item: &'static str,
    external_min: i64,
    external_max: i64,
    external_unit: &'static str,
    external_source: &'static str,
    external_as_of: &'static str,
    question: &'static str,
}

const SPECS: &[ConflictSpec] = &[
    ConflictSpec {
        id: "dnf_life_pilgrimage",
        task_code: "dnf_d_life_pilgrimage",
        item: "金币",
        external_min: 1_800_000,
        external_max: 2_100_000,
        external_unit: "金币（满疲劳）",
        external_source: "攻略站 2026-09（米歇尔版本，跨版本后）",
        external_as_of: "2026-09",
        question:
            "库内记 40~50 万（注：2026-04 玩家实测满疲劳，非官方保底）。外部 2026-09 普遍报 180~210 万，相差约 4 倍。可能是版本差异（4 月 vs 9 月）或当时记的是单房间收益。请确认保留还是更新。",
    },
    ConflictSpec {
        id: "zsx_huoyue",
        task_code: "zsx_w_huoyue",
        item: "银两",
        external_min: 15_000,
        external_max: 15_000,
        external_unit: "银两（每角色·每日 600 活跃度口径）",
        external_source: "玩家攻略 2026-07（星历活跃度 600 封顶）",
        external_as_of: "2026-07",
        question:
            "库内记 6 万银两（每周 2000 活跃度口径，S2 改版后）。外部攻略按「600 活跃度/角色·日」报 1.5 万。两者口径不同（周·2000 vs 日·600），并非直接可比。请确认你游戏内实际是哪种口径。",
    },
];

/// rewards_json 里的产出项（只取比对所需字段）
#[derive(Debug, serde::Deserialize)]
struct RewardLite {
    item: String,
    min_qty: Option<i64>,
    max_qty: Option<i64>,
    #[serde(default)]
    confidence: String,
    #[serde(default)]
    note: Option<String>,
}

/// 前端提交核对结论的请求
#[derive(Debug, Clone, serde::Deserialize)]
pub struct ResolveRequest {
    pub conflict_id: String,
    /// keep | adopt | pending
    pub resolution: String,
    pub chosen_min: Option<i64>,
    pub chosen_max: Option<i64>,
    pub note: Option<String>,
}

/// 列出全部已知冲突，并附上库内当前值（实时读取）与已有的核对结论。
pub fn list_conflicts(conn: &Connection) -> rusqlite::Result<Vec<ConflictRecord>> {
    let mut out = Vec::with_capacity(SPECS.len());

    for spec in SPECS {
        // ── 读库内当前值（取最新未归档的一条任务模板）──
        let tpl_json: Option<String> = conn
            .query_row(
                "SELECT rewards_json FROM task_templates
                 WHERE task_code = ?1 AND archived_at IS NULL
                 ORDER BY id DESC LIMIT 1",
                rusqlite::params![spec.task_code],
                |r| r.get::<_, String>(0),
            )
            .ok();

        let (db_min, db_max, db_note, db_confidence) = match tpl_json {
            Some(json) => match serde_json::from_str::<Vec<RewardLite>>(&json) {
                Ok(rewards) => match rewards.iter().find(|x| x.item == spec.item) {
                    Some(rw) => (rw.min_qty, rw.max_qty, rw.note.clone(), Some(rw.confidence.clone())),
                    None => (None, None, None, None),
                },
                Err(_) => (None, None, None, None),
            },
            None => (None, None, None, None),
        };

        // ── 读已有核对结论 ──
        let res_row: Option<(String, Option<i64>, Option<i64>, Option<String>)> = conn
            .query_row(
                "SELECT resolution, chosen_min, chosen_max, note
                 FROM data_conflict_resolutions WHERE conflict_id = ?1",
                rusqlite::params![spec.id],
                |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, Option<i64>>(1)?,
                        r.get::<_, Option<i64>>(2)?,
                        r.get::<_, Option<String>>(3)?,
                    ))
                },
            )
            .ok();

        let (resolution, chosen_min, chosen_max, decided_note) = match res_row {
            Some((res, cmin, cmax, n)) => (Some(res), cmin, cmax, n),
            None => (None, None, None, None),
        };

        out.push(ConflictRecord {
            id: spec.id.to_string(),
            task_code: spec.task_code.to_string(),
            item: spec.item.to_string(),
            db_min,
            db_max,
            db_note,
            db_confidence,
            external_min: spec.external_min,
            external_max: spec.external_max,
            external_unit: spec.external_unit.to_string(),
            external_source: spec.external_source.to_string(),
            external_as_of: spec.external_as_of.to_string(),
            question: spec.question.to_string(),
            resolution,
            chosen_min,
            chosen_max,
            decided_note,
        });
    }

    Ok(out)
}

/// 记录一条核对结论。**只写 data_conflict_resolutions，绝不改 task_templates。**
pub fn resolve_conflict(conn: &Connection, req: ResolveRequest) -> rusqlite::Result<i64> {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0);

    conn.execute(
        "INSERT INTO data_conflict_resolutions
           (conflict_id, resolution, chosen_min, chosen_max, note, decided_at)
         VALUES (?1,?2,?3,?4,?5,?6)
         ON CONFLICT(conflict_id) DO UPDATE SET
           resolution = excluded.resolution,
           chosen_min = excluded.chosen_min,
           chosen_max = excluded.chosen_max,
           note = excluded.note,
           decided_at = excluded.decided_at",
        rusqlite::params![
            req.conflict_id,
            req.resolution,
            req.chosen_min,
            req.chosen_max,
            req.note,
            now
        ],
    )?;

    Ok(now)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mem() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        // 最小可用 schema：本模块只依赖这两张表
        conn.execute_batch(
            "CREATE TABLE task_templates (
               id INTEGER PRIMARY KEY AUTOINCREMENT,
               task_code TEXT NOT NULL,
               rewards_json TEXT,
               archived_at INTEGER
             );
             CREATE TABLE data_conflict_resolutions (
               id INTEGER PRIMARY KEY AUTOINCREMENT,
               conflict_id TEXT NOT NULL UNIQUE,
               resolution TEXT NOT NULL,
               chosen_min INTEGER,
               chosen_max INTEGER,
               note TEXT,
               decided_at INTEGER NOT NULL
             );",
        )
        .unwrap();
        conn
    }

    #[test]
    fn lists_known_conflicts_with_empty_db_values() {
        let conn = mem();
        let recs = list_conflicts(&conn).unwrap();
        assert_eq!(recs.len(), SPECS.len());
        // 库内无对应任务时，db_min/db_max 应为 None，但外部参考仍在
        let dnf = recs.iter().find(|r| r.id == "dnf_life_pilgrimage").unwrap();
        assert!(dnf.db_min.is_none());
        assert_eq!(dnf.external_min, 1_800_000);
        assert!(dnf.resolution.is_none());
    }

    #[test]
    fn reads_live_db_value_and_resolution() {
        let conn = mem();
        conn.execute(
            "INSERT INTO task_templates (task_code, rewards_json, archived_at)
             VALUES ('dnf_d_life_pilgrimage',
                     '[{\"item\":\"金币\",\"min_qty\":400000,\"max_qty\":500000,\"confidence\":\"estimate\",\"note\":\"x\"}]',
                     NULL)",
            [],
        )
        .unwrap();

        let recs = list_conflicts(&conn).unwrap();
        let dnf = recs.iter().find(|r| r.id == "dnf_life_pilgrimage").unwrap();
        assert_eq!(dnf.db_min, Some(400000));
        assert_eq!(dnf.db_max, Some(500000));

        // 记录一条决议
        let t = resolve_conflict(
            &conn,
            ResolveRequest {
                conflict_id: "dnf_life_pilgrimage".to_string(),
                resolution: "keep".to_string(),
                chosen_min: Some(400000),
                chosen_max: Some(500000),
                note: Some("保留实测值".to_string()),
            },
        )
        .unwrap();
        assert!(t > 0);

        // 重新读取应带决议
        let recs2 = list_conflicts(&conn).unwrap();
        let dnf2 = recs2.iter().find(|r| r.id == "dnf_life_pilgrimage").unwrap();
        assert_eq!(dnf2.resolution.as_deref(), Some("keep"));
        assert_eq!(dnf2.chosen_min, Some(400000));
    }
}
