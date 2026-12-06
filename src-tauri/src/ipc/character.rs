// 角色名录 IPC
//
// ⚠️ 只做本地台账的增删改查，不做任何游戏探测。
//
// ★ 为什么会有这个模块：
//    characters 表早就建好、18 个诛仙角色也已入库，
//    但**前端没有任何一处展示它**——用户明明提供了名单，界面上却看不到。
//    数据存在 ≠ 用户能看见。凡是入库的数据，必须有对应的展示入口。

use rusqlite::Connection;
use std::sync::Mutex;
use tauri::State;

type Db = Mutex<Connection>;

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct CharacterRow {
    pub id: i64,
    pub account_id: i64,
    pub account_label: String,
    pub server_name: Option<String>,
    pub name: String,
    pub level: Option<i64>,
    pub power: Option<i64>,
    pub profession: Option<String>,
    pub is_main: bool,
    pub status: String,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct UpsertCharacter {
    pub id: Option<i64>,
    pub account_id: i64,
    pub name: String,
    pub level: Option<i64>,
    pub power: Option<i64>,
    pub profession: Option<String>,
    pub is_main: Option<bool>,
}

/// 列出某账号下的角色；account_id <= 0 时列出全部
///
/// ★ v4.73.3：排序改走 `sort_order`（手动排序，用户可拖拽/上移下移调整）。
///   原来是 `a.label, ch.is_main DESC, ch.name`：
///     · `ch.name` 是 SQLite BINARY 排序，对中文按 UTF-8 码点排，
///       既不是拼音也没有业务含义，用户观感就是"名称排序混乱"；
///     · 打卡矩阵（core/checklist.rs）用的是另一套 `a.label, ch.name`，
///       同一批角色在两个页面顺序不一致。
///   现在两处都用同一套排序键，顺序以用户手动调整为唯一真源。
///
/// ★ 排序键里的哨兵分支（0 = 「还没手动排过」→ 整体排到最后、内部按 id）：
///   这样新角色天然落在末尾，**不需要在每个 INSERT 里写 MAX+1** ——
///   仓库里有 8 处 INSERT INTO characters，漏一处的后果就是新角色抢到
///   本账号第一位、顶乱用户排好的顺序，而且不报错。
///   键的本体在 `core::account::CHARACTER_SORT_KEY`，本文件只许引用。
///
/// ★ v4.75.0：账号（分组）顺序同样可调（accounts.sort_order）——
///   排序键统一引用 core::account 的两个常量；谁在这里再抄一份字面量，
///   矩阵与名录的顺序就会再次分裂（migrate.rs 里有断言钉着这件事）。
#[tauri::command]
pub fn list_characters(db: State<Db>, account_id: i64) -> Result<Vec<CharacterRow>, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;

    let sql = format!(
        "SELECT ch.id, ch.account_id, a.label, s.name, ch.name,
               ch.level, ch.power, ch.profession, ch.is_main, ch.status
          FROM characters ch
          JOIN accounts a ON a.id = ch.account_id
          LEFT JOIN servers s ON s.id = a.server_id
         WHERE (?1 <= 0 OR ch.account_id = ?1)
         ORDER BY {}, {}",
        crate::core::account::ACCOUNT_SORT_KEY,
        crate::core::account::CHARACTER_SORT_KEY,
    );

    let mut stmt = conn.prepare(&sql).map_err(|e| e.to_string())?;

    // ★ 同 auto_fill.rs：两个分支统一用函数指针，避免闭包类型不兼容 (E0308)
    fn to_row(r: &rusqlite::Row) -> rusqlite::Result<CharacterRow> {
        Ok(CharacterRow {
            id: r.get(0)?,
            account_id: r.get(1)?,
            account_label: r.get(2)?,
            server_name: r.get(3)?,
            name: r.get(4)?,
            level: r.get(5)?,
            power: r.get(6)?,
            profession: r.get(7)?,
            is_main: r.get::<_, i64>(8)? != 0,
            status: r.get(9)?,
        })
    }

    let rows = stmt
        .query_map([account_id], to_row)
        .map_err(|e| e.to_string())?;
    rows.collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())
}

/// 新增或更新角色
#[tauri::command]
pub fn upsert_character(db: State<Db>, req: UpsertCharacter) -> Result<i64, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    let now = chrono::Utc::now().timestamp_millis();

    if let Some(id) = req.id {
        conn.execute(
            "UPDATE characters
                SET account_id=?1, name=?2, level=?3, power=?4,
                    profession=?5, is_main=?6, updated_at=?7
              WHERE id=?8",
            rusqlite::params![
                req.account_id,
                req.name,
                req.level,
                req.power,
                req.profession,
                req.is_main.unwrap_or(false) as i64,
                now,
                id
            ],
        )
        .map_err(|e| e.to_string())?;
        return Ok(id);
    }

    // ★ v4.73.3：sort_order 不在这里算 —— 由 0041 迁移里的触发器
    //   `trg_characters_append_sort` 统一赋「末尾序号」。
    //   仓库里有 8 处 INSERT INTO characters，每处各写一遍 MAX+1 必然漏；
    //   漏一处的后果是新角色抢到本账号第一位、顶乱用户排好的顺序，且不报错。
    conn.execute(
        "INSERT INTO characters
           (uuid, account_id, name, level, power, profession, is_main, status, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 'active', ?8, ?8)",
        rusqlite::params![
            format!("c-{}", uuid_simple()),
            req.account_id,
            req.name,
            req.level,
            req.power,
            req.profession,
            req.is_main.unwrap_or(false) as i64,
            now
        ],
    )
    .map_err(|e| e.to_string())?;

    Ok(conn.last_insert_rowid())
}

/// 重排角色顺序（手动排序落库）
///
/// ★ v4.75.0：本体迁到 `core::account::reorder_characters`（那里有单测），
///   并修掉一个从 v4.73.3 活到现在的真 bug：
///   旧实现 `sort_order = i`（i 从 0 开始）与排序键的哨兵语义相冲 ——
///   提交列表第一条拿到 0 → 被判成「没排过」→ 跳到整组最后。
///   用户把角色拖到第一位，回读后它出现在最后一位。
///   现在序号从 1 开始写（与 reorder_templates 一致）。
///
/// ★ v4.73.3：这是「名称排序混乱」的修复入口。前端把**当前完整顺序**的
///   角色 id 列表传进来，后端按下标重写 sort_order。
///
/// 为什么传整个列表而不是「把 A 移到 B 前面」：
///   ① 拖拽/上移下移在前端已经是完整的新顺序，再让后端反推一次位移
///      等于两处各算一遍排序，必然漂移（本项目反复踩过的坑）；
///   ② 幂等：同一份顺序重复提交，结果完全一致（重试不会把顺序越推越乱）；
///   ③ 一条命令覆盖所有入口（拖拽 / 上移 / 下移 / 后续可能的批量整理）。
///
/// ★ 校验：id 必须全部存在、且不许重复。
///   重复 id 会让两个目标位置抢同一个 sort_order，顺序不可预期 ——
///   这种"看起来成功了但顺序是乱的"正是本项目最忌讳的那一族缺陷，
///   所以直接报错，不静默去重。
#[tauri::command]
pub fn reorder_characters(db: State<Db>, ids: Vec<i64>) -> Result<usize, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    crate::core::account::reorder_characters(&conn, &ids)
}

/// 删除角色
#[tauri::command]
pub fn delete_character(db: State<Db>, id: i64) -> Result<(), String> {
    let conn = db.lock().map_err(|e| e.to_string())?;

    // ★ 必须显式清理关联记录，不能只靠外键。
    //
    //   task_completions.character_id 与 player_observations.character_id
    //   都是 `REFERENCES characters(id) ON DELETE SET NULL`。
    //   如果只删角色，这两批记录的 character_id 会变成 NULL ——
    //   而「账号级任务 / 账号级样本」的判定条件**正是** `character_id IS NULL`。
    //   于是已删除角色的历史数据会混进账号级统计：
    //     · 打卡矩阵里冒出无法勾选的幽灵完成记录
    //     · 滚动均值被不属于任何角色的样本污染（越用越不准）
    //   所以在删角色前先把它们一起删掉。
    //
    //   character_cooldowns 是 ON DELETE CASCADE，会自动清理，不用管。
    conn.execute("DELETE FROM task_completions WHERE character_id=?1", [id])
        .map_err(|e| e.to_string())?;
    conn.execute(
        "DELETE FROM player_observations WHERE character_id=?1",
        [id],
    )
    .map_err(|e| e.to_string())?;
    // play_sessions 同理：置空后会变成"账号级时长"，污染按角色分摊的时薪
    conn.execute("DELETE FROM play_sessions WHERE character_id=?1", [id])
        .map_err(|e| e.to_string())?;

    conn.execute("DELETE FROM characters WHERE id=?1", [id])
        .map_err(|e| e.to_string())?;
    Ok(())
}

/// 统计：按游戏汇总角色数，用于顶部概览
#[tauri::command]
pub fn character_stats(db: State<Db>) -> Result<Vec<(String, i64)>, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    let mut stmt = conn
        .prepare(
            "SELECT g.name_cn, COUNT(ch.id)
               FROM games g
               LEFT JOIN accounts a ON a.game_id = g.id
               LEFT JOIN characters ch ON ch.account_id = a.id
              GROUP BY g.id, g.name_cn
              ORDER BY g.name_cn",
        )
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))
        .map_err(|e| e.to_string())?;
    rows.collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())
}

/// 简易唯一 id（避免为此引入 uuid 依赖）
fn uuid_simple() -> String {
    use std::time::{SystemTime, UNIX_EPOCH};
    let n = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    format!("{:x}", n)
}

/// 批量导入预览：解析粘贴文本，不写库
#[tauri::command]
pub fn preview_character_import(
    db: State<Db>,
    game_id: i64,
    text: String,
) -> Result<crate::core::bulk_import::ImportPreview, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    crate::core::bulk_import::preview(&conn, game_id, &text).map_err(|e| e.to_string())
}

/// 批量导入落库
#[tauri::command]
pub fn commit_character_import(
    db: State<Db>,
    game_id: i64,
    text: String,
) -> Result<crate::core::bulk_import::CommitResult, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    crate::core::bulk_import::commit(&conn, game_id, &text).map_err(|e| e.to_string())
}

/// 批量更新角色字段（名望 / 等级 / 职业）
///
/// ★ 为什么需要：100 多个角色逐个填名望，要点 100 多次保存。
///   而大部分角色的名望其实差不多（比如都在 8 万上下），
///   这里允许一次给一批角色设同一个值。
///
/// ★ 一个刻意的设计：`only_empty` 为真时**只填空着的**，
///   不覆盖你已经仔细填过的值。默认开启，避免"一键填完"把手工校准的数据冲掉。
#[tauri::command]
pub fn bulk_update_characters(
    db: State<Db>,
    ids: Vec<i64>,
    power: Option<i64>,
    level: Option<i64>,
    profession: Option<String>,
    only_empty: bool,
) -> Result<usize, String> {
    if ids.is_empty() {
        return Err("没有选中任何角色".to_string());
    }
    if power.is_none() && level.is_none() && profession.is_none() {
        return Err("没有要更新的字段".to_string());
    }
    let conn = db.lock().map_err(|e| e.to_string())?;
    let now = chrono::Utc::now().timestamp_millis();

    let mut n = 0usize;
    for id in ids {
        let mut sets: Vec<String> = Vec::new();
        let mut vals: Vec<rusqlite::types::Value> = Vec::new();

        if let Some(p) = power {
            if only_empty {
                // 只填空着的：power IS NULL
                let changed = conn
                    .execute(
                        "UPDATE characters SET power = ?1, updated_at = ?2
                          WHERE id = ?3 AND power IS NULL",
                        rusqlite::params![p, now, id],
                    )
                    .map_err(|e| e.to_string())?;
                n += changed;
            } else {
                sets.push("power = ?".to_string());
                vals.push(rusqlite::types::Value::Integer(p));
            }
        }
        if let Some(l) = level {
            if only_empty {
                let changed = conn
                    .execute(
                        "UPDATE characters SET level = ?1, updated_at = ?2
                          WHERE id = ?3 AND level IS NULL",
                        rusqlite::params![l, now, id],
                    )
                    .map_err(|e| e.to_string())?;
                n += changed;
            } else {
                sets.push("level = ?".to_string());
                vals.push(rusqlite::types::Value::Integer(l));
            }
        }
        if let Some(ref pf) = profession {
            if only_empty {
                let changed = conn
                    .execute(
                        "UPDATE characters SET profession = ?1, updated_at = ?2
                          WHERE id = ?3 AND (profession IS NULL OR profession = '')",
                        rusqlite::params![pf, now, id],
                    )
                    .map_err(|e| e.to_string())?;
                n += changed;
            } else {
                sets.push("profession = ?".to_string());
                vals.push(rusqlite::types::Value::Text(pf.clone()));
            }
        }

        // 非 only_empty 模式：把所有字段合成一条 UPDATE
        if !sets.is_empty() {
            sets.push("updated_at = ?".to_string());
            vals.push(rusqlite::types::Value::Integer(now));
            vals.push(rusqlite::types::Value::Integer(id));
            let sql = format!("UPDATE characters SET {} WHERE id = ?", sets.join(", "));
            n += conn
                .execute(&sql, rusqlite::params_from_iter(vals))
                .map_err(|e| e.to_string())?;
        }
    }
    Ok(n)
}
