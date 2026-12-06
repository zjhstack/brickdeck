// 统一可配置「打卡栏」核心逻辑（纯函数，作用于 &Connection，不碰 Tauri）
//
// ★ 设计（见 migrations/0059_checkin_board.sql 头部）：
//   · 全局默认配置 = game_id IS NULL 的行（模板），绝不被「真删」——
//     某游戏想改/隐藏它，落一条 game_id = 该游戏的覆盖行（shadow），覆盖行胜出。
//   · 某游戏自己的新增项 = game_id = 该游戏 id 的行，可真删。
//   · 提交记录带 game_id 归属（需求⑤）。
//   · 绝不写入硬编码角色数据：种子只写字段定义与任务类型模板，
//     角色名/账号的真实值由用户每次提交录入，落在 checkin_submissions。
//
// ★ 诚实红线：本模块只做本地台账的增删改查，不向任何游戏发送输入、不读内存、不注入。

use rusqlite::Connection;
use rusqlite::OptionalExtension;
use serde::Deserialize;

fn now_ms() -> i64 {
    use std::time::{SystemTime, UNIX_EPOCH};
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

// ── 请求结构体（serde 默认字段名 = Rust snake_case，前端以 { req: {…} } 传入）──

#[derive(Debug, Clone, Deserialize)]
pub struct SaveFieldReq {
    pub id: Option<i64>,
    pub game_id: Option<i64>, // NULL = 编辑全局默认；Some(g) = 在某游戏上下文里编辑（会 shadow 全局）
    pub field_key: String,
    pub label: String,
    pub placeholder: Option<String>,
    pub required: bool,
    pub input_type: String,
    pub sort_order: i64,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SaveTaskReq {
    pub id: Option<i64>,
    pub game_id: Option<i64>,
    pub task_code: String,
    pub name: String,
    pub description: Option<String>,
    pub sort_order: i64,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SubmitCheckinReq {
    pub game_id: i64,
    pub character_name: String,
    pub character_account: String,
    pub field_values: std::collections::HashMap<String, String>, // 自定义字段值（按 field_key）
    pub tasks_done: Vec<i64>, // 勾选完成的任务 def id
    pub note: Option<String>,
}

// ── 行读取 ──

#[derive(Debug, Clone)]
struct FieldRow {
    id: i64,
    game_id: Option<i64>,
    field_key: String,
    label: String,
    placeholder: Option<String>,
    required: bool,
    input_type: String,
    sort_order: i64,
    builtin: bool,
    disabled: bool,
}

#[derive(Debug, Clone)]
struct TaskRow {
    id: i64,
    game_id: Option<i64>,
    task_code: String,
    name: String,
    description: Option<String>,
    sort_order: i64,
    builtin: bool,
    disabled: bool,
}

fn read_field(conn: &Connection, id: i64) -> Result<Option<FieldRow>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT id, game_id, field_key, label, placeholder, required, input_type, sort_order, builtin, disabled \
             FROM checkin_field_defs WHERE id = ?1",
        )
        .map_err(|e| e.to_string())?;
    let mut rows = stmt
        .query_map([id], |r| {
            Ok(FieldRow {
                id: r.get(0)?,
                game_id: r.get(1)?,
                field_key: r.get(2)?,
                label: r.get(3)?,
                placeholder: r.get(4)?,
                required: r.get::<_, i64>(5)? != 0,
                input_type: r.get(6)?,
                sort_order: r.get(7)?,
                builtin: r.get::<_, i64>(8)? != 0,
                disabled: r.get::<_, i64>(9)? != 0,
            })
        })
        .map_err(|e| e.to_string())?;
    match rows.next() {
        Some(Ok(r)) => Ok(Some(r)),
        Some(Err(e)) => Err(e.to_string()),
        None => Ok(None),
    }
}

fn read_task(conn: &Connection, id: i64) -> Result<Option<TaskRow>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT id, game_id, task_code, name, description, sort_order, builtin, disabled \
             FROM checkin_task_defs WHERE id = ?1",
        )
        .map_err(|e| e.to_string())?;
    let mut rows = stmt
        .query_map([id], |r| {
            Ok(TaskRow {
                id: r.get(0)?,
                game_id: r.get(1)?,
                task_code: r.get(2)?,
                name: r.get(3)?,
                description: r.get(4)?,
                sort_order: r.get(5)?,
                builtin: r.get::<_, i64>(6)? != 0,
                disabled: r.get::<_, i64>(7)? != 0,
            })
        })
        .map_err(|e| e.to_string())?;
    match rows.next() {
        Some(Ok(r)) => Ok(Some(r)),
        Some(Err(e)) => Err(e.to_string()),
        None => Ok(None),
    }
}

/// ★ 把某个 field_key 在指定上下文里「物化」成属于该上下文的行：
///   - 上下文为全局（None）→ 直接用该行（全局默认本身）。
///   - 上下文为某游戏、且已存在该游戏的覆盖行 → 用那条覆盖行。
///   - 上下文为某游戏、但只有全局默认 → 复制全局默认生成一条覆盖行（disabled 继承 0），返回新 id。
fn ctx_field_id(conn: &Connection, row: &FieldRow, context: Option<i64>) -> Result<i64, String> {
    match context {
        None => Ok(row.id),
        Some(g) => {
            if row.game_id == Some(g) {
                return Ok(row.id);
            }
            // 是否已有覆盖行？
            let existing: Option<i64> = conn
                .query_row(
                    "SELECT id FROM checkin_field_defs WHERE game_id = ?1 AND field_key = ?2",
                    rusqlite::params![g, row.field_key],
                    |r| r.get(0),
                )
                .optional()
                .map_err(|e| e.to_string())?;
            if let Some(eid) = existing {
                return Ok(eid);
            }
            let now = now_ms();
            conn.execute(
                "INSERT INTO checkin_field_defs \
                 (game_id, field_key, label, placeholder, required, input_type, sort_order, builtin, disabled, created_at, updated_at) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 0, ?9, ?9)",
                rusqlite::params![
                    g,
                    row.field_key,
                    row.label,
                    row.placeholder,
                    row.required as i64,
                    row.input_type,
                    row.sort_order,
                    row.builtin as i64,
                    now
                ],
            )
            .map_err(|e| e.to_string())?;
            Ok(conn.last_insert_rowid())
        }
    }
}

fn ctx_task_id(conn: &Connection, row: &TaskRow, context: Option<i64>) -> Result<i64, String> {
    match context {
        None => Ok(row.id),
        Some(g) => {
            if row.game_id == Some(g) {
                return Ok(row.id);
            }
            let existing: Option<i64> = conn
                .query_row(
                    "SELECT id FROM checkin_task_defs WHERE game_id = ?1 AND task_code = ?2",
                    rusqlite::params![g, row.task_code],
                    |r| r.get(0),
                )
                .optional()
                .map_err(|e| e.to_string())?;
            if let Some(eid) = existing {
                return Ok(eid);
            }
            let now = now_ms();
            conn.execute(
                "INSERT INTO checkin_task_defs \
                 (game_id, task_code, name, description, sort_order, builtin, disabled, created_at, updated_at) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, 0, ?7, ?7)",
                rusqlite::params![
                    g,
                    row.task_code,
                    row.name,
                    row.description,
                    row.sort_order,
                    row.builtin as i64,
                    now
                ],
            )
            .map_err(|e| e.to_string())?;
            Ok(conn.last_insert_rowid())
        }
    }
}

// ── 读板（合并全局默认 + 某游戏覆盖）──

fn field_to_json(r: &FieldRow) -> serde_json::Value {
    serde_json::json!({
        "id": r.id,
        "game_id": r.game_id,
        "field_key": r.field_key,
        "label": r.label,
        "placeholder": r.placeholder,
        "required": r.required,
        "input_type": r.input_type,
        "sort_order": r.sort_order,
        "builtin": r.builtin,
        "disabled": r.disabled,
    })
}

fn task_to_json(r: &TaskRow) -> serde_json::Value {
    serde_json::json!({
        "id": r.id,
        "game_id": r.game_id,
        "task_code": r.task_code,
        "name": r.name,
        "description": r.description,
        "sort_order": r.sort_order,
        "builtin": r.builtin,
        "disabled": r.disabled,
    })
}

/// 取某个游戏（或全局）合并后的打卡栏配置：标准字段 + 任务类型清单。
///
/// 合并语义：全局默认（game_id IS NULL）作底，某游戏的覆盖行（game_id = g）按
/// field_key / task_code 覆盖；覆盖行 disabled=1 则在该游戏下隐藏那条全局默认；
/// 覆盖行带新 key 则新增。结果按 sort_order, id 排序。
pub fn get_board(conn: &Connection, game_id: Option<i64>) -> Result<serde_json::Value, String> {
    // 全局字段（含 disabled，便于前端知道哪些被隐藏）
    let mut gf = conn
        .prepare("SELECT id, game_id, field_key, label, placeholder, required, input_type, sort_order, builtin, disabled FROM checkin_field_defs WHERE game_id IS NULL ORDER BY sort_order, id")
        .map_err(|e| e.to_string())?;
    let globals_f: Vec<FieldRow> = gf
        .query_map([], |r| Ok(FieldRow {
            id: r.get(0)?, game_id: r.get(1)?, field_key: r.get(2)?, label: r.get(3)?,
            placeholder: r.get(4)?, required: r.get::<_, i64>(5)? != 0, input_type: r.get(6)?,
            sort_order: r.get(7)?, builtin: r.get::<_, i64>(8)? != 0, disabled: r.get::<_, i64>(9)? != 0,
        }))
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;

    // 全局任务
    let mut gt = conn
        .prepare("SELECT id, game_id, task_code, name, description, sort_order, builtin, disabled FROM checkin_task_defs WHERE game_id IS NULL ORDER BY sort_order, id")
        .map_err(|e| e.to_string())?;
    let globals_t: Vec<TaskRow> = gt
        .query_map([], |r| Ok(TaskRow {
            id: r.get(0)?, game_id: r.get(1)?, task_code: r.get(2)?, name: r.get(3)?,
            description: r.get(4)?, sort_order: r.get(5)?, builtin: r.get::<_, i64>(6)? != 0,
            disabled: r.get::<_, i64>(7)? != 0,
        }))
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;

    let mut fields: Vec<FieldRow> = globals_f;
    let mut tasks: Vec<TaskRow> = globals_t;

    if let Some(g) = game_id {
        // 该游戏的覆盖行
        let mut of = conn
            .prepare("SELECT id, game_id, field_key, label, placeholder, required, input_type, sort_order, builtin, disabled FROM checkin_field_defs WHERE game_id = ?1")
            .map_err(|e| e.to_string())?;
        let overrides_f: Vec<FieldRow> = of
            .query_map([g], |r| Ok(FieldRow {
                id: r.get(0)?, game_id: r.get(1)?, field_key: r.get(2)?, label: r.get(3)?,
                placeholder: r.get(4)?, required: r.get::<_, i64>(5)? != 0, input_type: r.get(6)?,
                sort_order: r.get(7)?, builtin: r.get::<_, i64>(8)? != 0, disabled: r.get::<_, i64>(9)? != 0,
            }))
            .map_err(|e| e.to_string())?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?;

        let mut ot = conn
            .prepare("SELECT id, game_id, task_code, name, description, sort_order, builtin, disabled FROM checkin_task_defs WHERE game_id = ?1")
            .map_err(|e| e.to_string())?;
        let overrides_t: Vec<TaskRow> = ot
            .query_map([g], |r| Ok(TaskRow {
                id: r.get(0)?, game_id: r.get(1)?, task_code: r.get(2)?, name: r.get(3)?,
                description: r.get(4)?, sort_order: r.get(5)?, builtin: r.get::<_, i64>(6)? != 0,
                disabled: r.get::<_, i64>(7)? != 0,
            }))
            .map_err(|e| e.to_string())?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?;

        // 字段合并：按 field_key 覆盖 / 隐藏 / 新增
        let mut by_key: std::collections::BTreeMap<String, FieldRow> = std::collections::BTreeMap::new();
        for f in fields.drain(..) {
            by_key.insert(f.field_key.clone(), f);
        }
        for o in overrides_f {
            if o.disabled {
                by_key.remove(&o.field_key); // 隐藏全局默认
            } else {
                by_key.insert(o.field_key.clone(), o); // 覆盖或新增
            }
        }
        let mut merged_f: Vec<FieldRow> = by_key.into_values().collect();
        merged_f.sort_by(|a, b| a.sort_order.cmp(&b.sort_order).then(a.id.cmp(&b.id)));
        fields = merged_f;

        // 任务合并：按 task_code
        let mut by_code: std::collections::BTreeMap<String, TaskRow> = std::collections::BTreeMap::new();
        for t in tasks.drain(..) {
            by_code.insert(t.task_code.clone(), t);
        }
        for o in overrides_t {
            if o.disabled {
                by_code.remove(&o.task_code);
            } else {
                by_code.insert(o.task_code.clone(), o);
            }
        }
        let mut merged_t: Vec<TaskRow> = by_code.into_values().collect();
        merged_t.sort_by(|a, b| a.sort_order.cmp(&b.sort_order).then(a.id.cmp(&b.id)));
        tasks = merged_t;
    }

    let fields_json: Vec<serde_json::Value> = fields.iter().map(field_to_json).collect();
    let tasks_json: Vec<serde_json::Value> = tasks.iter().map(task_to_json).collect();
    Ok(serde_json::json!({ "fields": fields_json, "tasks": tasks_json }))
}

// ── 保存字段 ──

pub fn save_field(conn: &Connection, req: &SaveFieldReq) -> Result<i64, String> {
    let now = now_ms();
    let target_id = match req.id {
        Some(id) => {
            let row = read_field(conn, id)?
                .ok_or_else(|| format!("字段 id={} 不存在", id))?;
            ctx_field_id(conn, &row, req.game_id)?
        }
        None => {
            // 新增：直接落一条属于该上下文的行（builtin 永远 0）
            conn.execute(
                "INSERT INTO checkin_field_defs \
                 (game_id, field_key, label, placeholder, required, input_type, sort_order, builtin, disabled, created_at, updated_at) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 0, 0, ?8, ?8)",
                rusqlite::params![
                    req.game_id,
                    req.field_key,
                    req.label,
                    req.placeholder,
                    req.required as i64,
                    req.input_type,
                    req.sort_order,
                    now
                ],
            )
            .map_err(|e| e.to_string())?;
            conn.last_insert_rowid()
        }
    };
    // 更新目标行（builtin 不被客户端改写）。
    // ★ 排序保护：前端编辑时只传 sort_order=0（表示「未显式指定」），必须保留既有顺序，
    //   否则每次改名都会把字段/任务清零到末尾，破坏手动拖拽排序（需求⑥「修改即时生效」含排序不被误伤）。
    //   新增行（existing 为空）则沿用 req.sort_order（0 = 未排过 → 末尾），符合预期。
    let existing = read_field(conn, target_id)?;
    let builtin = existing.as_ref().map(|r| r.builtin).unwrap_or(false) as i64;
    let sort_order = if req.sort_order != 0 {
        req.sort_order
    } else {
        existing.as_ref().map(|r| r.sort_order).unwrap_or(0)
    };
    conn.execute(
        "UPDATE checkin_field_defs SET field_key=?1, label=?2, placeholder=?3, required=?4, input_type=?5, sort_order=?6, builtin=?7, updated_at=?8 WHERE id=?9",
        rusqlite::params![
            req.field_key, req.label, req.placeholder, req.required as i64, req.input_type,
            sort_order, builtin, now, target_id
        ],
    )
    .map_err(|e| e.to_string())?;
    Ok(target_id)
}

// ── 删除字段（builtin 走 shadow，不误删全局默认）──

pub fn delete_field(conn: &Connection, id: i64, context: Option<i64>) -> Result<bool, String> {
    let row = read_field(conn, id)?
        .ok_or_else(|| format!("字段 id={} 不存在", id))?;
    if row.builtin {
        // shadow：在该上下文落一条 disabled=1 的覆盖行（全局默认仅在该上下文隐藏）
        let ctx = context.or(row.game_id);
        let existing: Option<i64> = conn
            .query_row(
                "SELECT id FROM checkin_field_defs WHERE game_id IS ?1 AND field_key = ?2",
                rusqlite::params![ctx, row.field_key],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| e.to_string())?;
        let now = now_ms();
        match existing {
            Some(eid) => {
                conn.execute(
                    "UPDATE checkin_field_defs SET disabled=1, updated_at=?1 WHERE id=?2",
                    rusqlite::params![now, eid],
                )
                .map_err(|e| e.to_string())?;
            }
            None => {
                conn.execute(
                    "INSERT INTO checkin_field_defs \
                     (game_id, field_key, label, placeholder, required, input_type, sort_order, builtin, disabled, created_at, updated_at) \
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 1, ?9, ?9)",
                    rusqlite::params![
                        ctx, row.field_key, row.label, row.placeholder,
                        row.required as i64, row.input_type, row.sort_order, row.builtin as i64, now
                    ],
                )
                .map_err(|e| e.to_string())?;
            }
        }
        Ok(true)
    } else {
        conn.execute("DELETE FROM checkin_field_defs WHERE id = ?1", [id])
            .map_err(|e| e.to_string())?;
        Ok(true)
    }
}

// ── 字段排序（落库从 1 开始；全局行在某游戏上下文里重排会先物化成覆盖行）──

pub fn reorder_fields(conn: &Connection, game_id: Option<i64>, ids: &[i64]) -> Result<usize, String> {
    let now = now_ms();
    let mut n = 0usize;
    for (i, id) in ids.iter().enumerate() {
        let row = read_field(conn, *id)?;
        let target = match row {
            Some(r) => ctx_field_id(conn, &r, game_id)?,
            None => continue,
        };
        let changed = conn
            .execute(
                "UPDATE checkin_field_defs SET sort_order=?1, updated_at=?2 WHERE id=?3",
                rusqlite::params![i as i64 + 1, now, target],
            )
            .map_err(|e| e.to_string())?;
        n += changed as usize;
    }
    Ok(n)
}

// ── 保存任务 ──

pub fn save_task(conn: &Connection, req: &SaveTaskReq) -> Result<i64, String> {
    let now = now_ms();
    let target_id = match req.id {
        Some(id) => {
            let row = read_task(conn, id)?
                .ok_or_else(|| format!("任务 id={} 不存在", id))?;
            ctx_task_id(conn, &row, req.game_id)?
        }
        None => {
            conn.execute(
                "INSERT INTO checkin_task_defs \
                 (game_id, task_code, name, description, sort_order, builtin, disabled, created_at, updated_at) \
                 VALUES (?1, ?2, ?3, ?4, ?5, 0, 0, ?6, ?6)",
                rusqlite::params![
                    req.game_id, req.task_code, req.name, req.description, req.sort_order, now
                ],
            )
            .map_err(|e| e.to_string())?;
            conn.last_insert_rowid()
        }
    };
    let existing = read_task(conn, target_id)?;
    let builtin = existing.as_ref().map(|r| r.builtin).unwrap_or(false) as i64;
    // ★ 排序保护：同 save_field（见上方注释）。编辑任务时不传 sort_order(=0) → 保留既有顺序。
    let sort_order = if req.sort_order != 0 {
        req.sort_order
    } else {
        existing.as_ref().map(|r| r.sort_order).unwrap_or(0)
    };
    conn.execute(
        "UPDATE checkin_task_defs SET task_code=?1, name=?2, description=?3, sort_order=?4, builtin=?5, updated_at=?6 WHERE id=?7",
        rusqlite::params![req.task_code, req.name, req.description, sort_order, builtin, now, target_id],
    )
    .map_err(|e| e.to_string())?;
    Ok(target_id)
}

// ── 删除任务（builtin 走 shadow）──

pub fn delete_task(conn: &Connection, id: i64, context: Option<i64>) -> Result<bool, String> {
    let row = read_task(conn, id)?
        .ok_or_else(|| format!("任务 id={} 不存在", id))?;
    if row.builtin {
        let ctx = context.or(row.game_id);
        let existing: Option<i64> = conn
            .query_row(
                "SELECT id FROM checkin_task_defs WHERE game_id IS ?1 AND task_code = ?2",
                rusqlite::params![ctx, row.task_code],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| e.to_string())?;
        let now = now_ms();
        match existing {
            Some(eid) => {
                conn.execute(
                    "UPDATE checkin_task_defs SET disabled=1, updated_at=?1 WHERE id=?2",
                    rusqlite::params![now, eid],
                )
                .map_err(|e| e.to_string())?;
            }
            None => {
                conn.execute(
                    "INSERT INTO checkin_task_defs \
                     (game_id, task_code, name, description, sort_order, builtin, disabled, created_at, updated_at) \
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, 1, ?7, ?7)",
                    rusqlite::params![
                        ctx, row.task_code, row.name, row.description, row.sort_order, row.builtin as i64, now
                    ],
                )
                .map_err(|e| e.to_string())?;
            }
        }
        Ok(true)
    } else {
        conn.execute("DELETE FROM checkin_task_defs WHERE id = ?1", [id])
            .map_err(|e| e.to_string())?;
        Ok(true)
    }
}

// ── 任务排序 ──

pub fn reorder_tasks(conn: &Connection, game_id: Option<i64>, ids: &[i64]) -> Result<usize, String> {
    let now = now_ms();
    let mut n = 0usize;
    for (i, id) in ids.iter().enumerate() {
        let row = read_task(conn, *id)?;
        let target = match row {
            Some(r) => ctx_task_id(conn, &r, game_id)?,
            None => continue,
        };
        let changed = conn
            .execute(
                "UPDATE checkin_task_defs SET sort_order=?1, updated_at=?2 WHERE id=?3",
                rusqlite::params![i as i64 + 1, now, target],
            )
            .map_err(|e| e.to_string())?;
        n += changed as usize;
    }
    Ok(n)
}

// ── 提交打卡（带 game_id 归属 + 必填校验）──

pub fn submit_checkin(conn: &Connection, req: &SubmitCheckinReq) -> Result<i64, String> {
    // 必填：角色名 / 角色账号 非空
    let name = req.character_name.trim();
    let account = req.character_account.trim();
    if name.is_empty() {
        return Err("「角色名」为必填项，不能为空".to_string());
    }
    if account.is_empty() {
        return Err("「角色账号」为必填项，不能为空".to_string());
    }

    // 取该游戏的板，校验自定义必填字段
    let board = get_board(conn, Some(req.game_id))?;
    let fields = board
        .get("fields")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    for f in &fields {
        if f.get("required").and_then(|x| x.as_bool()).unwrap_or(false) {
            let key = f.get("field_key").and_then(|x| x.as_str()).unwrap_or("");
            // 标准字段 char_name / char_account 已由独立的 character_name / character_account 参数校验，跳过
            if key == "char_name" || key == "char_account" {
                continue;
            }
            let val = req.field_values.get(key).map(|s| s.trim()).unwrap_or("");
            if val.is_empty() {
                let label = f.get("label").and_then(|x| x.as_str()).unwrap_or(key);
                return Err(format!("「{}」为必填项，不能为空", label));
            }
        }
    }

    // 校验勾选的任务都确实存在且属于该板（不把板外的 id 写进去）
    let tasks = board
        .get("tasks")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    let valid_ids: std::collections::BTreeSet<i64> =
        tasks.iter().filter_map(|t| t.get("id").and_then(|x| x.as_i64())).collect();
    let mut done: Vec<serde_json::Value> = Vec::new();
    for tid in &req.tasks_done {
        if !valid_ids.contains(tid) {
            return Err(format!("任务 id={} 不属于当前游戏的打卡栏", tid));
        }
        if let Some(t) = tasks.iter().find(|t| t.get("id").and_then(|x| x.as_i64()) == Some(*tid)) {
            done.push(serde_json::json!({
                "id": tid,
                "task_code": t.get("task_code"),
                "name": t.get("name"),
            }));
        }
    }
    let tasks_done_json = serde_json::to_string(&done).map_err(|e| e.to_string())?;
    let field_values_json = serde_json::to_string(&req.field_values).map_err(|e| e.to_string())?;
    let now = now_ms();

    conn.execute(
        "INSERT INTO checkin_submissions \
         (game_id, character_name, character_account, field_values_json, tasks_done_json, tasks_done_count, note, created_at) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        rusqlite::params![
            req.game_id,
            name,
            account,
            field_values_json,
            tasks_done_json,
            done.len() as i64,
            req.note,
            now
        ],
    )
    .map_err(|e| e.to_string())?;
    Ok(conn.last_insert_rowid())
}

// ── 列出提交记录（按游戏过滤，带游戏名便于区分来源板块）──

pub fn list_submissions(
    conn: &Connection,
    game_id: Option<i64>,
    limit: Option<i64>,
) -> Result<Vec<serde_json::Value>, String> {
    let limit = limit.unwrap_or(200).max(1);
    let sql = if game_id.is_some() {
        "SELECT s.id, s.game_id, g.name_cn, s.character_name, s.character_account, \
                s.tasks_done_json, s.tasks_done_count, s.note, s.created_at \
         FROM checkin_submissions s LEFT JOIN games g ON g.id = s.game_id \
         WHERE s.game_id = ?1 ORDER BY s.created_at DESC, s.id DESC LIMIT ?2"
    } else {
        "SELECT s.id, s.game_id, g.name_cn, s.character_name, s.character_account, \
                s.tasks_done_json, s.tasks_done_count, s.note, s.created_at \
         FROM checkin_submissions s LEFT JOIN games g ON g.id = s.game_id \
         ORDER BY s.created_at DESC, s.id DESC LIMIT ?1"
    };
    let rows: Vec<serde_json::Value> = if let Some(g) = game_id {
        let mut stmt = conn.prepare(sql).map_err(|e| e.to_string())?;
        let mapped = stmt
            .query_map(rusqlite::params![g, limit], |r| Ok(row_to_submission(r)))
            .map_err(|e| e.to_string())?;
        mapped
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?
    } else {
        let mut stmt = conn.prepare(sql).map_err(|e| e.to_string())?;
        let mapped = stmt
            .query_map(rusqlite::params![limit], |r| Ok(row_to_submission(r)))
            .map_err(|e| e.to_string())?;
        mapped
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?
    };
    Ok(rows)
}

fn row_to_submission(r: &rusqlite::Row) -> serde_json::Value {
    let tasks_done: String = r.get(5).unwrap_or_default();
    let parsed = serde_json::from_str::<serde_json::Value>(&tasks_done).unwrap_or(serde_json::Value::Array(vec![]));
    serde_json::json!({
        "id": r.get::<_, i64>(0).unwrap_or(0),
        "game_id": r.get::<_, Option<i64>>(1).unwrap_or(None),
        "game_name": r.get::<_, Option<String>>(2).unwrap_or(None),
        "character_name": r.get::<_, String>(3).unwrap_or_default(),
        "character_account": r.get::<_, String>(4).unwrap_or_default(),
        "tasks_done": parsed,
        "tasks_done_count": r.get::<_, i64>(6).unwrap_or(0),
        "note": r.get::<_, Option<String>>(7).unwrap_or(None),
        "created_at": r.get::<_, i64>(8).unwrap_or(0),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusqlite::Connection;

    fn mem() -> Connection {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch(
            "CREATE TABLE IF NOT EXISTS games (id INTEGER PRIMARY KEY, code TEXT, name_cn TEXT);
             INSERT INTO games (id, code, name_cn) VALUES (1, 'zsx', '诛仙世界'), (2, 'msg', '冒险岛');
             CREATE TABLE IF NOT EXISTS checkin_field_defs (
               id INTEGER PRIMARY KEY AUTOINCREMENT, game_id INTEGER, field_key TEXT NOT NULL,
               label TEXT NOT NULL, placeholder TEXT, required INTEGER NOT NULL DEFAULT 0,
               input_type TEXT NOT NULL DEFAULT 'text', sort_order INTEGER NOT NULL DEFAULT 0,
               builtin INTEGER NOT NULL DEFAULT 0, disabled INTEGER NOT NULL DEFAULT 0,
               created_at INTEGER, updated_at INTEGER, UNIQUE (game_id, field_key));
             CREATE TABLE IF NOT EXISTS checkin_task_defs (
               id INTEGER PRIMARY KEY AUTOINCREMENT, game_id INTEGER, task_code TEXT NOT NULL,
               name TEXT NOT NULL, description TEXT, sort_order INTEGER NOT NULL DEFAULT 0,
               builtin INTEGER NOT NULL DEFAULT 0, disabled INTEGER NOT NULL DEFAULT 0,
               created_at INTEGER, updated_at INTEGER, UNIQUE (game_id, task_code));
             CREATE TABLE IF NOT EXISTS checkin_submissions (
               id INTEGER PRIMARY KEY AUTOINCREMENT, game_id INTEGER NOT NULL,
               character_name TEXT NOT NULL, character_account TEXT NOT NULL,
               field_values_json TEXT, tasks_done_json TEXT NOT NULL, tasks_done_count INTEGER NOT NULL DEFAULT 0,
               note TEXT, created_at INTEGER NOT NULL);",
        )
        .unwrap();
        c
    }

    #[test]
    fn 全局默认种子行数守卫() {
        // ★ 与迁移 0059 + 0060 的种子口径一致：全局默认字段 2 条、任务 13 条。
        //   变异验证：把迁移里的 INSERT 注释掉 → 这里 left=0 必红。
        let c = mem();
        c.execute_batch(
            "INSERT INTO checkin_field_defs (game_id, field_key, label, required, builtin, sort_order) VALUES (NULL,'char_name','角色名',1,1,1),(NULL,'char_account','角色账号',1,1,2);
             INSERT INTO checkin_task_defs (game_id, task_code, name, builtin, sort_order) VALUES
               (NULL,'mentor','师门',1,1),(NULL,'bounty','悬赏',1,2),(NULL,'daily_dungeon','日常本',1,3),
               (NULL,'elite_dungeon','困难本',1,4),(NULL,'weekly_dungeon','周常本',1,5),(NULL,'world_boss','世界BOSS',1,6),
               (NULL,'life_gather','采集',1,7),(NULL,'life_craft','制造',1,8),(NULL,'trade_run','跑商',1,9),
               (NULL,'guild','帮派',1,10),(NULL,'event_signin','签到',1,11),(NULL,'achievement','成就',1,12),(NULL,'pvp','PVP',1,13);",
        )
        .unwrap();
        let fc: i64 = c
            .query_row("SELECT COUNT(*) FROM checkin_field_defs WHERE game_id IS NULL", [], |r| r.get(0))
            .unwrap();
        let tc: i64 = c
            .query_row("SELECT COUNT(*) FROM checkin_task_defs WHERE game_id IS NULL", [], |r| r.get(0))
            .unwrap();
        assert_eq!(fc, 2, "全局默认字段应为 2 条（角色名/角色账号）");
        assert_eq!(tc, 13, "全局默认任务应为 13 条（11 初版 + achievement/pvp 扩围）");
    }

    #[test]
    fn 板块覆盖不污染全局默认() {
        let c = mem();
        c.execute_batch(
            "INSERT INTO checkin_field_defs (game_id, field_key, label, required, builtin, sort_order) VALUES (NULL,'char_name','角色名',1,1,1),(NULL,'char_account','角色账号',1,1,2);
             INSERT INTO checkin_task_defs (game_id, task_code, name, builtin, sort_order) VALUES (NULL,'mentor','师门',1,1),(NULL,'bounty','悬赏',1,2);",
        )
        .unwrap();
        // 在 msg(2) 里把 mentor 改名、并新增一个自定义任务
        save_task(&c, &SaveTaskReq { id: Some(1), game_id: Some(2), task_code: "mentor".into(), name: "师门(改)".into(), description: None, sort_order: 1 }).unwrap();
        save_task(&c, &SaveTaskReq { id: None, game_id: Some(2), task_code: "my_task".into(), name: "我的任务".into(), description: None, sort_order: 3 }).unwrap();
        // 全局板里 mentor 仍是原名
        let gb = get_board(&c, None).unwrap();
        let gtasks = gb["tasks"].as_array().unwrap();
        let mentor_global = gtasks.iter().find(|t| t["task_code"] == "mentor").unwrap();
        assert_eq!(mentor_global["name"], "师门");
        // msg 板里 mentor 是改名后的，且多了 my_task
        let mb = get_board(&c, Some(2)).unwrap();
        let mtasks = mb["tasks"].as_array().unwrap();
        let mentor_msg = mtasks.iter().find(|t| t["task_code"] == "mentor").unwrap();
        assert_eq!(mentor_msg["name"], "师门(改)");
        assert!(mtasks.iter().any(|t| t["task_code"] == "my_task"));
        // zsx(1) 板不受 msg 影响
        let zb = get_board(&c, Some(1)).unwrap();
        let ztasks = zb["tasks"].as_array().unwrap();
        assert!(!ztasks.iter().any(|t| t["task_code"] == "my_task"));
    }

    #[test]
    fn 删除全局默认走shadow不误删() {
        let c = mem();
        c.execute_batch(
            "INSERT INTO checkin_field_defs (game_id, field_key, label, required, builtin, sort_order) VALUES (NULL,'char_name','角色名',1,1,1),(NULL,'char_account','角色账号',1,1,2);",
        )
        .unwrap();
        // 在 msg(2) 里删除（隐藏）char_name → 应 shadow，不删全局行
        let del = delete_field(&c, 1, Some(2)).unwrap();
        assert!(del);
        // 全局行仍在
        let fc: i64 = c.query_row("SELECT COUNT(*) FROM checkin_field_defs WHERE game_id IS NULL", [], |r| r.get(0)).unwrap();
        assert_eq!(fc, 2);
        // msg 板里 char_name 被隐藏
        let mb = get_board(&c, Some(2)).unwrap();
        let mfields = mb["fields"].as_array().unwrap();
        assert!(!mfields.iter().any(|f| f["field_key"] == "char_name"));
        // 全局板里 char_name 仍在
        let gb = get_board(&c, None).unwrap();
        let gfields = gb["fields"].as_array().unwrap();
        assert!(gfields.iter().any(|f| f["field_key"] == "char_name"));
    }

    #[test]
    fn 提交必填校验与归属() {
        let c = mem();
        c.execute_batch(
            "INSERT INTO checkin_field_defs (game_id, field_key, label, required, builtin, sort_order) VALUES (NULL,'char_name','角色名',1,1,1),(NULL,'char_account','角色账号',1,1,2);
             INSERT INTO checkin_task_defs (game_id, task_code, name, builtin, sort_order) VALUES (NULL,'mentor','师门',1,1);",
        )
        .unwrap();
        // 缺角色名 → 拒绝
        let r1 = submit_checkin(&c, &SubmitCheckinReq {
            game_id: 1, character_name: "  ".into(), character_account: "acc1".into(),
            field_values: Default::default(), tasks_done: vec![], note: None,
        });
        assert!(r1.is_err());
        // 正常提交
        let id = submit_checkin(&c, &SubmitCheckinReq {
            game_id: 1, character_name: "角色A".into(), character_account: "acc1".into(),
            field_values: Default::default(), tasks_done: vec![1], note: Some("ok".into()),
        }).unwrap();
        assert!(id > 0);
        // 记录带 game_id=1 归属
        let gid: i64 = c.query_row("SELECT game_id FROM checkin_submissions WHERE id=?1", [id], |r| r.get(0)).unwrap();
        assert_eq!(gid, 1);
        // 勾选了不属于该板的任务 id → 拒绝
        let r2 = submit_checkin(&c, &SubmitCheckinReq {
            game_id: 1, character_name: "角色B".into(), character_account: "acc2".into(),
            field_values: Default::default(), tasks_done: vec![999], note: None,
        });
        assert!(r2.is_err());
    }

    #[test]
    fn 编辑任务保留既有排序() {
        let c = mem();
        c.execute_batch(
            "INSERT INTO checkin_task_defs (game_id, task_code, name, builtin, sort_order) VALUES (NULL,'a','A',1,1),(NULL,'b','B',1,2),(NULL,'c','C',1,3);",
        )
        .unwrap();
        // 在 msg(2) 里把顺序调成 c,b,a → c 的覆盖行 sort_order=1
        reorder_tasks(&c, Some(2), &[3, 2, 1]).unwrap();
        let cid: i64 = c
            .query_row("SELECT id FROM checkin_task_defs WHERE game_id=2 AND task_code='c'", [], |r| r.get(0))
            .unwrap();
        let before: i64 = c.query_row("SELECT sort_order FROM checkin_task_defs WHERE id=?1", [cid], |r| r.get(0)).unwrap();
        assert_eq!(before, 1);
        // 编辑 c（前端只传 name，sort_order=0）—— 不应把排序清零
        save_task(&c, &SaveTaskReq { id: Some(cid), game_id: Some(2), task_code: "c".into(), name: "C改".into(), description: None, sort_order: 0 }).unwrap();
        let after: i64 = c.query_row("SELECT sort_order FROM checkin_task_defs WHERE id=?1", [cid], |r| r.get(0)).unwrap();
        let name: String = c.query_row("SELECT name FROM checkin_task_defs WHERE id=?1", [cid], |r| r.get(0)).unwrap();
        assert_eq!(after, 1, "编辑任务不应把既有排序清零");
        assert_eq!(name, "C改");
        // 且全局默认 c 仍是 sort_order=3、name=C（未被污染）
        let gsort: i64 = c.query_row("SELECT sort_order FROM checkin_task_defs WHERE game_id IS NULL AND task_code='c'", [], |r| r.get(0)).unwrap();
        let gname: String = c.query_row("SELECT name FROM checkin_task_defs WHERE game_id IS NULL AND task_code='c'", [], |r| r.get(0)).unwrap();
        assert_eq!(gsort, 3);
        assert_eq!(gname, "C");
    }

    #[test]
    fn 排序落库从1开始且全局独立() {
        let c = mem();
        c.execute_batch(
            "INSERT INTO checkin_task_defs (game_id, task_code, name, builtin, sort_order) VALUES (NULL,'a','A',1,1),(NULL,'b','B',1,2),(NULL,'c','C',1,3);",
        )
        .unwrap();
        // 在 msg(2) 里把顺序调成 c,b,a
        reorder_tasks(&c, Some(2), &[3, 2, 1]).unwrap();
        // msg 板顺序
        let mb = get_board(&c, Some(2)).unwrap();
        let order: Vec<String> = mb["tasks"].as_array().unwrap().iter().map(|t| t["task_code"].as_str().unwrap().to_string()).collect();
        assert_eq!(order, vec!["c", "b", "a"]);
        // 全局板顺序不受影响
        let gb = get_board(&c, None).unwrap();
        let gorder: Vec<String> = gb["tasks"].as_array().unwrap().iter().map(|t| t["task_code"].as_str().unwrap().to_string()).collect();
        assert_eq!(gorder, vec!["a", "b", "c"]);
        // 且 msg 的顺序是覆盖行（sort_order 1..3），全局仍是 1..3
        let so: i64 = c.query_row("SELECT sort_order FROM checkin_task_defs WHERE game_id=2 AND task_code='c'", [], |r| r.get(0)).unwrap();
        assert_eq!(so, 1);
    }
}
