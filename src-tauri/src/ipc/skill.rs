// 技能库 IPC（只读 + 本地规则执行）
//
// ★ 本模块不发起任何网络请求。AI 增强层若要启用，
//   由前端显式调用且必须用户已配置；本文件保持零网络依赖。

use crate::core::skill::{self, SkillHit};
use tauri::State;

type Db = std::sync::Mutex<rusqlite::Connection>;

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct UpsertSkill {
    pub skill_id: String,
    pub name: String,
    pub description: Option<String>,
    pub metric: String,
    pub op: String,
    pub value: i64,
    pub severity: String,
    pub advice: Option<String>,
    pub enabled: bool,
}

/// 列出全部技能（内置 + 用户自定义）
///
/// ★ v4.7.0：先 `ensure_builtin` 把内置技能落库再查。
///   此前内置技能只存在于代码里、库里 0 行，界面显示「没有技能」
///   而规则其实在跑 —— 界面在说谎。落库后两边唯一真源都是 `skills` 表。
#[tauri::command]
pub fn list_skills(db: State<Db>) -> Result<Vec<serde_json::Value>, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    skill::ensure_builtin(&conn).map_err(|e| e.to_string())?;
    let mut stmt = conn
        .prepare("SELECT skill_id, name, description, metric, op, value, severity, advice, enabled, origin
                    FROM skills ORDER BY origin DESC, skill_id")
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([], |r| {
            Ok(serde_json::json!({
                "skill_id": r.get::<_, String>(0)?,
                "name": r.get::<_, String>(1)?,
                "description": r.get::<_, Option<String>>(2)?,
                "metric": r.get::<_, String>(3)?,
                "op": r.get::<_, String>(4)?,
                "value": r.get::<_, i64>(5)?,
                "severity": r.get::<_, String>(6)?,
                "advice": r.get::<_, Option<String>>(7)?,
                "enabled": r.get::<_, i64>(8)? != 0,
                "origin": r.get::<_, String>(9)?,
            }))
        })
        .map_err(|e| e.to_string())?;
    rows.collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())
}

/// 运行全部已启用技能，返回命中结果
#[tauri::command]
pub fn run_skills(db: State<Db>, today: String) -> Result<Vec<SkillHit>, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    // ★ 与「生成建议」共用同一份技能集合（落库 + 去重一次做完）
    let all = skill::effective_skills(&conn).map_err(|e| e.to_string())?;
    Ok(skill::run_all(&conn, &all, &today))
}

/// 新增或更新技能（用户自定义）
#[tauri::command]
pub fn upsert_skill(db: State<Db>, req: UpsertSkill) -> Result<(), String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    let now = chrono::Utc::now().timestamp_millis();
    conn.execute(
        "INSERT INTO skills (uuid, skill_id, name, description, kind, metric, op, value,
                             severity, advice, enabled, origin, created_at, updated_at)
         VALUES (?1,?2,?3,?4,'threshold',?5,?6,?7,?8,?9,?10,'user',?11,?11)
         ON CONFLICT(skill_id) DO UPDATE SET
           name=excluded.name, description=excluded.description,
           metric=excluded.metric, op=excluded.op, value=excluded.value,
           severity=excluded.severity, advice=excluded.advice,
           enabled=excluded.enabled, updated_at=excluded.updated_at",
        rusqlite::params![
            format!("sk-{}", now),
            req.skill_id,
            req.name,
            req.description,
            req.metric,
            req.op,
            req.value,
            req.severity,
            req.advice,
            req.enabled as i64,
            now,
        ],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

/// 从 JSON 批量导入技能（社区分享的技能包）
#[tauri::command]
pub fn import_skills_cmd(db: State<Db>, json: String) -> Result<i64, String> {
    let defs = skill::parse_skills(&json)?;
    let conn = db.lock().map_err(|e| e.to_string())?;
    let now = chrono::Utc::now().timestamp_millis();
    let mut n = 0i64;
    for d in defs {
        conn.execute(
            "INSERT INTO skills (uuid, skill_id, name, description, kind, metric, op, value,
                                 severity, advice, enabled, origin, created_at, updated_at)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,'community',?12,?12)
             ON CONFLICT(skill_id) DO UPDATE SET
               name=excluded.name, description=excluded.description,
               metric=excluded.metric, op=excluded.op, value=excluded.value,
               severity=excluded.severity, advice=excluded.advice,
               updated_at=excluded.updated_at",
            rusqlite::params![
                format!("sk-imp-{}", now),
                d.id,
                d.name,
                d.desc,
                d.kind,
                d.metric,
                d.op,
                d.value,
                d.severity,
                d.advice,
                d.enabled as i64,
                now,
            ],
        )
        .map_err(|e| e.to_string())?;
        n += 1;
    }
    Ok(n)
}

/// 导出技能为 JSON（分享给别人）
#[tauri::command]
pub fn export_skills_cmd(db: State<Db>) -> Result<String, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    let mut stmt = conn
        .prepare(
            "SELECT skill_id, name, description, kind, metric, op, value, severity, advice, enabled
                    FROM skills WHERE origin IN ('user','community') ORDER BY skill_id",
        )
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([], |r| {
            Ok(serde_json::json!({
                "id": r.get::<_, String>(0)?,
                "name": r.get::<_, String>(1)?,
                "desc": r.get::<_, Option<String>>(2)?.unwrap_or_default(),
                "kind": r.get::<_, String>(3)?,
                "metric": r.get::<_, String>(4)?,
                "op": r.get::<_, String>(5)?,
                "value": r.get::<_, i64>(6)?,
                "severity": r.get::<_, String>(7)?,
                "advice": r.get::<_, Option<String>>(8)?.unwrap_or_default(),
                "enabled": r.get::<_, i64>(9)? != 0,
            }))
        })
        .map_err(|e| e.to_string())?;
    let vals: Vec<serde_json::Value> = rows
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;
    serde_json::to_string_pretty(&vals).map_err(|e| e.to_string())
}

/// 启用/禁用技能
#[tauri::command]
pub fn set_skill_enabled(db: State<Db>, skill_id: String, enabled: bool) -> Result<(), String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    let now = chrono::Utc::now().timestamp_millis();
    conn.execute(
        "UPDATE skills SET enabled=?1, updated_at=?2 WHERE skill_id=?3",
        rusqlite::params![enabled as i64, now, skill_id],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

/// 删除技能（内置技能不允许删）
#[tauri::command]
pub fn delete_skill(db: State<Db>, skill_id: String) -> Result<(), String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    conn.execute(
        "DELETE FROM skills WHERE skill_id=?1 AND origin<>'builtin'",
        [&skill_id],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

// ════════════ v4.7.0：建议闭环（规则产出 → 用户拍板）════════════
//
// ★ 为什么补这一段：0011 迁移建了 `ai_suggestions` 表并写明
//   「AI 只产出建议，必须用户确认才生效」，但全仓没有任何地方往这张表插过一行
//   （真库实测 0 行）——功能从未发生。这里先把「本地规则 → 建议」这条链接上，
//   零 AI、离线可用；将来接了模型，AI 建议走同一张表、同一套确认流程。

/// 把当前命中的规则转写成待处理建议（幂等）
#[tauri::command]
pub fn sync_suggestions(db: State<Db>, today: String) -> Result<usize, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    skill::sync_suggestions(&conn, &today).map_err(|e| e.to_string())
}

/// 列出建议（待处理在前）
#[tauri::command]
pub fn list_suggestions(db: State<Db>) -> Result<Vec<skill::SuggestionRow>, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    skill::list_suggestions(&conn).map_err(|e| e.to_string())
}

/// 采纳 / 忽略一条建议。★ 只改状态，绝不自动执行任何动作。
#[tauri::command]
pub fn resolve_suggestion(db: State<Db>, id: i64, status: String) -> Result<(), String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    skill::resolve_suggestion(&conn, id, &status).map_err(|e| e.to_string())
}
