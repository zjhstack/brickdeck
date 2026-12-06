// 账号（分组）与角色的手动排序 —— 数据层唯一真源
//
// ★ 为什么把这个文件拆出来（v4.75.0）：
//   ① `reorder_characters` 原来直接长在 `ipc/character.rs` 里，**没有单测**
//      （IPC 命令拿的是 `State<Db>`，测试里构造不出来）。而它身上正压着一个
//      真 bug：按下标 `i` 从 0 落库，排序键却把 `sort_order = 0` 当
//      「还没手动排过」的哨兵 → 每次重排后，提交列表的**第一条**当场跳到
//      整组最后。用户把角色拖到第一位，回读后它跑到了最后一位
//      —— 正是「看起来能拖、实际顺序是错的」那一族缺陷。
//      `core/template.rs::reorder_templates` 的注释里点名过这个坑
//      （「reorder_characters 就是按下标直接落库的」），但一直没人修。
//   ② 账号（分组）顺序此前写死在 `ORDER BY a.label`，用户改不了。
//      按 0041/0043 的同一套方案补 `accounts.sort_order` + 本文件的
//      `reorder_accounts`。
//
// ★ 两条命令共用同一套语义（改一处必须同步另一处）：
//   · 提交的是**完整顺序**（前端拖拽 / ↑↓ 算出来的就是全序）——
//     不传「谁移到谁前面」，避免两处各算一遍排序必然漂移；
//   · 序号从 **1** 开始写：0 是「没排过」的哨兵，第一条写成 0 会掉到末尾；
//   · 全部存在、不许重复，否则整体报错不部分落库（半套顺序比旧顺序更糟）；
//   · 同值用 id 兜底，排序永远确定。

use rusqlite::Connection;
use serde::{Deserialize, Serialize};

/// 账号排序键（与角色/模板同一套哨兵语义）。
///
/// 用在任何「账号分组」的查询上：打卡矩阵的角色查询、账号级任务查询、
/// 角色名录、顶部账号切换器。**另写一套口径，两页顺序就会对不上。**
pub const ACCOUNT_SORT_KEY: &str =
    "CASE WHEN a.sort_order = 0 THEN 1 ELSE 0 END, a.sort_order, a.id";

/// 角色排序键（ accounts 之后用）。见 0041_character_sort_order.sql。
pub const CHARACTER_SORT_KEY: &str =
    "CASE WHEN ch.sort_order = 0 THEN 1 ELSE 0 END, ch.sort_order, ch.id";

/// 校验一份「完整顺序」提交：非空、id 全为正、不许重复。
fn validate_ids(ids: &[i64], what: &str) -> Result<(), String> {
    if ids.is_empty() {
        return Err(format!("没有要排序的{what}"));
    }
    let mut seen = std::collections::HashSet::with_capacity(ids.len());
    for id in ids {
        if *id <= 0 {
            return Err(format!("{what} id 非法：{id}"));
        }
        if !seen.insert(*id) {
            return Err(format!("{what} id 重复：{id}"));
        }
    }
    Ok(())
}

fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

/// 重排账号（分组）顺序。
///
/// `ids` = 用户看到的**新顺序**（可能只是当前筛选下可见的那部分账号）。
///
/// ★ 为什么允许只提交可见子集、还要在后端补齐（v4.75.0）：
///   打卡矩阵按账号分组渲染，但「只看未完成 / 搜索 / 选了单个账号」时
///   可见分组只是全集的一个子集。若只按子集重编号，没提交的账号保留旧值，
///   新旧序号会互相插队（下次它带角色出现时位置莫名其妙）。
///   所以：提交的按给定顺序写 1..n，**没提交的接在后面**（各自旧相对顺序），
///   最终整个游戏下的账号是一条密集的 1..N —— 不重号、不插队、可预期。
///
/// ★ 为什么补齐放在 Rust 里算而不是写一条自引用 UPDATE：
///   `UPDATE accounts SET sort_order=(SELECT ... FROM accounts ...)` 这种
///   自引用语句，子查询读到的会是**本语句已经改过的值** —— 行与行之间
///   的处理顺序不定，能构造出两个账号拿到同一序号的现象（实测可复现）。
///   账号量级是个位到几十，读全量→在 Rust 里排→写回，确定且可测。
///
/// ⚠️ 只接受属于 `game_id` 的账号：跨游戏提交说明前端读到的列表已经过期。
pub fn reorder_accounts(conn: &Connection, game_id: i64, ids: &[i64]) -> Result<usize, String> {
    if game_id <= 0 {
        return Err("游戏 id 非法".to_string());
    }
    validate_ids(ids, "账号")?;

    let submitted: std::collections::HashSet<i64> = ids.iter().copied().collect();

    // ① 先确认提交的 id 全都属于这个游戏（有一个不算数就整体不落库）
    let ts = now_ms();
    let mut n = 0usize;
    for id in ids {
        let changed = conn
            .execute(
                "UPDATE accounts SET sort_order = ?1, updated_at = ?2
                  WHERE id = ?3 AND game_id = ?4",
                rusqlite::params![(n + 1) as i64, ts, id, game_id],
            )
            .map_err(|e| e.to_string())?;
        if changed == 0 {
            return Err(format!("账号不存在或不属于该游戏（id={id}），排序未保存"));
        }
        n += 1;
    }

    // ② 补齐：读该游戏全部账号（此刻提交的已是 1..n，未提交的持旧值），
    //    未提交的按当前相对顺序接在后面，继续编号成密集的 1..N。
    let mut stmt = conn
        .prepare(&format!(
            "SELECT id FROM accounts a WHERE a.game_id = ?1 ORDER BY {}",
            ACCOUNT_SORT_KEY
        ))
        .map_err(|e| e.to_string())?;
    let rest: Vec<i64> = stmt
        .query_map(rusqlite::params![game_id], |r| r.get::<_, i64>(0))
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;
    for (i, id) in rest.iter().enumerate() {
        if submitted.contains(id) {
            continue;
        }
        conn.execute(
            "UPDATE accounts SET sort_order = ?1, updated_at = ?2 WHERE id = ?3",
            rusqlite::params![(n + i + 1) as i64, ts, id],
        )
        .map_err(|e| e.to_string())?;
    }

    Ok(n)
}

/// ★ v4.76.1 (P1-2)：把该游戏下**全部**账号的 `sort_order` 复位为 0
///   （「没排过」的哨兵）—— 即「↺ 恢复默认顺序」。
///
/// 与 `reorder_accounts` 互补：
/// · `reorder_accounts` 是「排可见子集 + 后端接尾」，针对用户拖拽产生的局部新序；
/// · `restore_account_order` 是「全量回默认」，针对「恢复默认」按钮。
///
/// ★ 为什么需要单独的命令、不能复用 `reorder_accounts`（P1-2 缺陷根因）：
///   旧前端 `restoreAccountOrder` 调 `reorder_accounts({ ids: 可见子集.sort_by_id })`。
///   一旦用户用「只看未完成 / 搜索 / 选单个账号」筛掉了部分账号，被筛掉的账号
///   不在提交里、保留旧手动序；下次它们带着角色回来时，位置停留在被篡改过的手动序，
///   而不是真正的「默认」。所以恢复默认必须是**全量**复位，与当前可见性无关。
///
/// 复位后，排序键 `(sort_order=0 → 哨兵排末组, sort_order, id)` 让它们回到
/// `ORDER BY id` —— 即最初入库时的默认顺序。
pub fn restore_account_order(conn: &Connection, game_id: i64) -> Result<usize, String> {
    if game_id <= 0 {
        return Err("游戏 id 非法".to_string());
    }
    let ts = now_ms();
    let n = conn
        .execute(
            "UPDATE accounts SET sort_order = 0, updated_at = ?1 WHERE game_id = ?2",
            rusqlite::params![ts, game_id],
        )
        .map_err(|e| e.to_string())?;
    Ok(n)
}

/// 单账号在一段日期内的任务完成汇总（用于周报/月报的「分账号周期完成率」）。
///
/// ★ v4.76.2 (A)：按 `account_health_daily` 在 `[from, to]` 区间聚合 `tasks_done/tasks_total`。
///   数据全是数据库里真实存在的每日快照，没有就 SUM=0 → rate=0，**绝不编造**。
///   `game_id <= 0` 表示跨全部游戏（不分游戏汇总每个账号）。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AccountPeriodCompletion {
    pub account_id: i64,
    pub account_label: String,
    pub done: i64,
    pub total: i64,
    /// 0~100；total=0 时为 0（没有数据 ≠ 100% 完成）
    pub rate: i64,
}

pub fn account_completion_period(
    conn: &Connection,
    game_id: i64,
    from: &str,
    to: &str,
) -> Result<Vec<AccountPeriodCompletion>, String> {
    if from.is_empty() || to.is_empty() {
        return Err("日期范围不能为空".to_string());
    }
    let mut stmt = conn
        .prepare(
            "SELECT a.id, a.label,
                    COALESCE(SUM(h.tasks_done), 0),
                    COALESCE(SUM(h.tasks_total), 0)
             FROM accounts a
             LEFT JOIN account_health_daily h
               ON h.account_id = a.id AND h.date BETWEEN ?2 AND ?3
             WHERE (?1 <= 0 OR a.game_id = ?1)
             GROUP BY a.id, a.label
             ORDER BY a.label",
        )
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map(rusqlite::params![game_id, from, to], |r| {
            let done: i64 = r.get(2)?;
            let total: i64 = r.get(3)?;
            let rate = if total > 0 { (done * 100 / total) as i64 } else { 0 };
            Ok(AccountPeriodCompletion {
                account_id: r.get(0)?,
                account_label: r.get(1)?,
                done,
                total,
                rate,
            })
        })
        .map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    for row in rows {
        out.push(row.map_err(|e| e.to_string())?);
    }
    Ok(out)
}

/// 重排角色顺序（手动排序落库）。
///
/// ★ v4.75.0：从 `ipc/character.rs` 迁到本文件并**修掉 0 基序号 bug**。
///   旧写法 `sort_order = i`（i 从 0 开始）与排序键的哨兵语义相冲：
///   提交列表第一条拿到 0 → 被判成「没排过」→ 跳到整组最后。
///   现在写 `i + 1`，与 `reorder_templates` 完全一致。
///
/// `ids` = 该账号下角色的**完整新顺序**（前端在未过滤的全序上换算后传来）。
pub fn reorder_characters(conn: &Connection, ids: &[i64]) -> Result<usize, String> {
    validate_ids(ids, "角色")?;

    let ts = now_ms();
    let mut n = 0usize;
    for (i, id) in ids.iter().enumerate() {
        let changed = conn
            .execute(
                "UPDATE characters SET sort_order = ?1, updated_at = ?2 WHERE id = ?3",
                rusqlite::params![(i + 1) as i64, ts, id],
            )
            .map_err(|e| e.to_string())?;
        if changed == 0 {
            // 前端传了不存在的 id：说明它读到的列表已经过期。
            // 此时**不部分落库** —— 半套顺序比旧顺序更糟。
            return Err(format!("角色不存在（id={id}），排序未保存"));
        }
        n += changed;
    }
    Ok(n)
}

/// 账号（分组）的新增 / 更新（Upsert）。
///
/// ★ 为什么账号要有显式 CRUD：
///   在此之前 `accounts` 只在批量导入角色时作为副作用被创建 —— 用户既不能
///   手动建一个空账号，也删不掉不要的分组。删不掉的账号会让它名下的角色 /
///   凭据 / 场次永远跟着，霸占顶部切换器和打卡矩阵。排序命令早已有
///   （reorder_accounts / restore_account_order），这里补上增删改。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpsertAccount {
    /// Some = 更新该 id；None = 新建
    pub id: Option<i64>,
    pub game_id: i64,
    pub server_id: Option<i64>,
    pub label: String,
    pub note: Option<String>,
}

pub fn upsert_account(conn: &Connection, req: &UpsertAccount) -> Result<i64, String> {
    let label = req.label.trim();
    if label.is_empty() {
        return Err("账号名不能为空".to_string());
    }
    if req.game_id <= 0 {
        return Err("游戏 id 非法".to_string());
    }
    let ts = now_ms();

    if let Some(id) = req.id {
        let changed = conn
            .execute(
                "UPDATE accounts
                    SET game_id=?1, server_id=?2, label=?3, note=?4, updated_at=?5
                  WHERE id=?6",
                rusqlite::params![req.game_id, req.server_id, label, req.note, ts, id],
            )
            .map_err(|e| e.to_string())?;
        if changed == 0 {
            return Err(format!("账号不存在（id={id}），未保存"));
        }
        return Ok(id);
    }

    // 新建：server_id 必须属于同一游戏（前端读到的区服列表可能已过期）
    if let Some(sid) = req.server_id {
        let n: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM servers WHERE id=?1 AND game_id=?2",
                rusqlite::params![sid, req.game_id],
                |r| r.get(0),
            )
            .map_err(|e| e.to_string())?;
        if n == 0 {
            return Err("所选区服不属于该游戏".to_string());
        }
    }
    conn.execute(
        "INSERT INTO accounts (uuid, game_id, server_id, label, status, note, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, 'active', ?5, ?6, ?6)",
        rusqlite::params![
            uuid::Uuid::new_v4().to_string(),
            req.game_id,
            req.server_id,
            label,
            req.note,
            ts
        ],
    )
    .map_err(|e| e.to_string())?;
    Ok(conn.last_insert_rowid())
}

/// 删除账号（分组）及其名下一切。
///
/// ★ 为什么必须显式清理 player_observations：
///   `player_observations.character_id` 是 `ON DELETE SET NULL`。账号删了 →
///   名下角色跟着 CASCADE 删 → 这些观测的 character_id 变 NULL，而「账号级样本」
///   的判定条件正是 `character_id IS NULL`。于是已删账号的观测会混进账号级统计，
///   污染滚动均值 —— 与 `delete_character` 清同一批表是同一条因果链。
///   其余 `account_id` 外键均为 ON DELETE CASCADE（characters / task_templates /
///   task_completions / play_sessions / account_health_daily / roi / xingyuan），
///   外键开启时由 SQLite 自动清理，无需逐表删。
pub fn delete_account(conn: &Connection, id: i64) -> Result<(), String> {
    if id <= 0 {
        return Err("账号 id 非法".to_string());
    }
    conn.execute(
        "DELETE FROM player_observations
          WHERE character_id IN (SELECT id FROM characters WHERE account_id=?1)",
        rusqlite::params![id],
    )
    .map_err(|e| e.to_string())?;
    conn.execute("DELETE FROM accounts WHERE id=?1", rusqlite::params![id])
        .map_err(|e| e.to_string())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    // ── 账号增删改（v4.89.0 补齐的显式 CRUD）─────────────────────

    /// 新建可往返（名字 trim 落库）、改名走更新路径、三种非法输入报错。
    #[test]
    fn 账号新建可往返且改名落库() {
        let c = setup();
        let g = add_game(&c, "acct-crud");
        let id = upsert_account(
            &c,
            &UpsertAccount {
                id: None,
                game_id: g,
                server_id: None,
                label: "  一区 ".into(),
                note: Some("主号".into()),
            },
        )
        .unwrap();
        assert!(id > 0);
        let label: String = c
            .query_row("SELECT label FROM accounts WHERE id=?1", [id], |r| r.get(0))
            .unwrap();
        assert_eq!(label, "一区", "账号名要 trim，前后空格不该入库");

        upsert_account(
            &c,
            &UpsertAccount {
                id: Some(id),
                game_id: g,
                server_id: None,
                label: "一区·改".into(),
                note: None,
            },
        )
        .unwrap();
        let label2: String = c
            .query_row("SELECT label FROM accounts WHERE id=?1", [id], |r| r.get(0))
            .unwrap();
        assert_eq!(label2, "一区·改");

        assert!(upsert_account(&c, &UpsertAccount { id: None, game_id: g, server_id: None, label: "  ".into(), note: None }).is_err(), "空名必须报错");
        assert!(upsert_account(&c, &UpsertAccount { id: None, game_id: 0, server_id: None, label: "x".into(), note: None }).is_err(), "非法游戏必须报错");
        assert!(upsert_account(&c, &UpsertAccount { id: Some(999999), game_id: g, server_id: None, label: "x".into(), note: None }).is_err(), "更新不存在的 id 必须报错");
    }

    /// ★ 删账号的硬约束：连角色的 player_observations 一起删，
    ///   不许留下 character_id=NULL 的「账号级幽灵样本」污染滚动均值。
    #[test]
    fn 删账号清掉角色观测_不留下账号级幽灵样本() {
        let c = setup();
        let g = add_game(&c, "acct-del");
        let a = add_account(&c, g, "待删");
        let ch = add_character(&c, a, "小号");
        c.execute(
            "INSERT INTO player_observations
               (game_id, template_id, item_code, qty, observed_at, server_id, character_id, created_at)
             VALUES (?1, NULL, 'test_item', 1, 0, NULL, ?2, 0)",
            rusqlite::params![g, ch],
        )
        .unwrap();
        assert_eq!(
            c.query_row("SELECT COUNT(*) FROM player_observations WHERE character_id=?1", [ch], |r| r.get::<_, i64>(0)).unwrap(),
            1
        );

        delete_account(&c, a).unwrap();

        assert_eq!(c.query_row("SELECT COUNT(*) FROM accounts WHERE id=?1", [a], |r| r.get::<_, i64>(0)).unwrap(), 0);
        assert_eq!(
            c.query_row("SELECT COUNT(*) FROM characters WHERE id=?1", [ch], |r| r.get::<_, i64>(0)).unwrap(),
            0,
            "角色应随账号 CASCADE 删除"
        );
        let ghost: i64 = c
            .query_row("SELECT COUNT(*) FROM player_observations WHERE character_id IS NULL AND game_id=?1", [g], |r| r.get(0))
            .unwrap();
        assert_eq!(ghost, 0, "删账号必须连角色的观测一起删，否则污染账号级滚动均值");
    }

    /// 建内存库 + 一个游戏 + 若干账号/角色（绕开 seed，只测排序本身）
    fn setup() -> Connection {
        let c = Connection::open_in_memory().unwrap();
        crate::data::migrate::run(&c).unwrap();
        c
    }

    fn add_game(c: &Connection, code: &str) -> i64 {
        let ts = now_ms();
        c.execute(
            "INSERT INTO games (uuid, code, name_cn, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?4)",
            rusqlite::params![format!("g-{code}"), code, code, ts],
        )
        .unwrap();
        c.last_insert_rowid()
    }

    fn add_account(c: &Connection, game_id: i64, label: &str) -> i64 {
        let ts = now_ms();
        c.execute(
            "INSERT INTO accounts (uuid, game_id, label, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?4)",
            rusqlite::params![format!("a-{label}-{game_id}"), game_id, label, ts],
        )
        .unwrap();
        c.last_insert_rowid()
    }

    fn add_character(c: &Connection, account_id: i64, name: &str) -> i64 {
        let ts = now_ms();
        c.execute(
            "INSERT INTO characters (uuid, account_id, name, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?4)",
            rusqlite::params![format!("c-{name}-{account_id}"), account_id, name, ts],
        )
        .unwrap();
        c.last_insert_rowid()
    }

    fn account_order(c: &Connection, game_id: i64) -> Vec<i64> {
        let mut stmt = c
            .prepare(&format!(
                "SELECT id FROM accounts a WHERE a.game_id=?1 ORDER BY {}",
                ACCOUNT_SORT_KEY
            ))
            .unwrap();
        let rows = stmt
            .query_map(rusqlite::params![game_id], |r| r.get::<_, i64>(0))
            .unwrap();
        rows.collect::<Result<Vec<_>, _>>().unwrap()
    }

    fn character_order(c: &Connection, account_id: i64) -> Vec<i64> {
        let mut stmt = c
            .prepare(&format!(
                "SELECT id FROM characters ch WHERE ch.account_id=?1 ORDER BY {}",
                CHARACTER_SORT_KEY
            ))
            .unwrap();
        let rows = stmt
            .query_map(rusqlite::params![account_id], |r| r.get::<_, i64>(0))
            .unwrap();
        rows.collect::<Result<Vec<_>, _>>().unwrap()
    }

    // ── 角色排序：v4.75.0 修掉的 0 基 bug ─────────────────────────

    /// ★ 回归守卫（这个 bug 从 v4.73.3 活到 v4.75.0）：
    ///   把第一个角色拖到第一位后，回读必须还是第一位。
    ///   旧实现写 sort_order=0 → 哨兵语义 → 它跑到最后一位。
    ///   红验证方式：把 `(i + 1)` 改回 `i`，本例必红。
    #[test]
    fn 角色重排后第一条不许掉到末尾() {
        let c = setup();
        let g = add_game(&c, "t1");
        let a = add_account(&c, g, "acc");
        let x = add_character(&c, a, "云澈");
        let y = add_character(&c, a, "凌澈");
        let z = add_character(&c, a, "青澜");
        assert_eq!(character_order(&c, a), vec![x, y, z], "初始按入库先后");

        // 用户把青澜拖到第一位
        reorder_characters(&c, &[z, x, y]).unwrap();
        assert_eq!(
            character_order(&c, a),
            vec![z, x, y],
            "拖到第一位的角色回读后必须还在第一位（0 基序号会把它送到末尾）"
        );

        // 连续两次：幂等，同一份顺序重复提交结果一致
        reorder_characters(&c, &[z, x, y]).unwrap();
        assert_eq!(character_order(&c, a), vec![z, x, y]);
    }

    #[test]
    fn 角色重排的校验三态() {
        let c = setup();
        let g = add_game(&c, "t2");
        let a = add_account(&c, g, "acc");
        let x = add_character(&c, a, "甲");
        let y = add_character(&c, a, "乙");
        assert!(reorder_characters(&c, &[]).is_err(), "空列表必须报错");
        assert!(reorder_characters(&c, &[x, x]).is_err(), "重复 id 必须报错");
        assert!(reorder_characters(&c, &[x, 999999]).is_err(), "不存在的 id 必须报错");
        // 报错后不许部分落库：顺序保持原样
        assert_eq!(character_order(&c, a), vec![x, y]);
    }

    // ── 账号排序 ──────────────────────────────────────────────────

    #[test]
    fn 账号重排按提交顺序落库() {
        let c = setup();
        let g = add_game(&c, "t3");
        let a1 = add_account(&c, g, "一区");
        let a2 = add_account(&c, g, "二区");
        let a3 = add_account(&c, g, "三区");
        assert_eq!(account_order(&c, g), vec![a1, a2, a3]);

        reorder_accounts(&c, g, &[a3, a1, a2]).unwrap();
        assert_eq!(account_order(&c, g), vec![a3, a1, a2], "必须严格按提交顺序");
        // 幂等
        reorder_accounts(&c, g, &[a3, a1, a2]).unwrap();
        assert_eq!(account_order(&c, g), vec![a3, a1, a2]);
    }

    /// 只提交可见子集时，没提交的账号接在后面且彼此相对顺序不变
    /// （否则筛选视图下排一次，隐藏账号的位置就莫名其妙地插队）。
    #[test]
    fn 账号重排允许子集提交未提交的接尾() {
        let c = setup();
        let g = add_game(&c, "t4");
        let a1 = add_account(&c, g, "甲");
        let a2 = add_account(&c, g, "乙");
        let a3 = add_account(&c, g, "丙");
        let a4 = add_account(&c, g, "丁");
        // 用户在矩阵里只看到甲乙丙（丁被筛选挡掉），把丙提到最前
        reorder_accounts(&c, g, &[a3, a1, a2]).unwrap();
        assert_eq!(
            account_order(&c, g),
            vec![a3, a1, a2, a4],
            "未提交的丁必须接在末尾，且不插队"
        );
        // 再次全量提交可把丁也排进来
        reorder_accounts(&c, g, &[a4, a2, a1, a3]).unwrap();
        assert_eq!(account_order(&c, g), vec![a4, a2, a1, a3]);
    }

    #[test]
    fn 账号重排拒绝跨游戏与非法id() {
        let c = setup();
        let g1 = add_game(&c, "t5a");
        let g2 = add_game(&c, "t5b");
        let a1 = add_account(&c, g1, "甲");
        let b1 = add_account(&c, g2, "乙");
        assert!(reorder_accounts(&c, g1, &[b1]).is_err(), "别的游戏的 id 必须报错");
        assert!(reorder_accounts(&c, g1, &[a1, a1]).is_err(), "重复 id 必须报错");
        assert!(reorder_accounts(&c, g1, &[a1, 999999]).is_err(), "不存在的 id 必须报错");
        assert!(reorder_accounts(&c, 0, &[a1]).is_err(), "game_id 非法必须报错");
    }

    /// 不同游戏的账号互不干扰（补齐逻辑按 game_id 隔离）。
    #[test]
    fn 账号排序按游戏隔离() {
        let c = setup();
        let g1 = add_game(&c, "t6a");
        let g2 = add_game(&c, "t6b");
        let a1 = add_account(&c, g1, "甲");
        let a2 = add_account(&c, g1, "乙");
        let b1 = add_account(&c, g2, "丙");
        let b2 = add_account(&c, g2, "丁");
        reorder_accounts(&c, g1, &[a2, a1]).unwrap();
        assert_eq!(account_order(&c, g1), vec![a2, a1]);
        assert_eq!(account_order(&c, g2), vec![b1, b2], "另一个游戏一根头发都不许动");
    }

    // ── 账号恢复默认（v4.76.1 P1-2）─────────────────────────────

    /// v4.76.1：恢复默认 = 把该游戏全部账号 sort_order 复位 0。
    #[test]
    fn 账号恢复默认全量复位() {
        let c = setup();
        let g = add_game(&c, "r1");
        let a1 = add_account(&c, g, "甲");
        let a2 = add_account(&c, g, "乙");
        let a3 = add_account(&c, g, "丙");
        // 先手动调成 乙/丙/甲
        reorder_accounts(&c, g, &[a2, a3, a1]).unwrap();
        assert_eq!(account_order(&c, g), vec![a2, a3, a1]);
        // 恢复默认：全部回到 id 升序（入库先后）
        let n = restore_account_order(&c, g).unwrap();
        assert_eq!(n, 3);
        assert_eq!(account_order(&c, g), vec![a1, a2, a3], "复位后必须回到默认 id 序");
    }

    /// ★ 真正的 P1-2 修复点：恢复默认也覆盖被筛选隐藏的账号。
    ///   先只排可见子集（丁被筛掉），再整游戏复位，隐藏的丁也必须回到默认，
    ///   不能残留旧手动序。
    #[test]
    fn 账号恢复默认覆盖隐藏账号() {
        let c = setup();
        let g = add_game(&c, "r2");
        let a1 = add_account(&c, g, "甲");
        let a2 = add_account(&c, g, "乙");
        let a3 = add_account(&c, g, "丙");
        let a4 = add_account(&c, g, "丁");
        // 用户只在可见甲乙丙里把丙提到最前（丁被筛选挡掉）
        reorder_accounts(&c, g, &[a3, a1, a2]).unwrap();
        assert_eq!(account_order(&c, g), vec![a3, a1, a2, a4]);
        // 点「恢复默认」—— 全量复位，包括隐藏的丁
        restore_account_order(&c, g).unwrap();
        assert_eq!(account_order(&c, g), vec![a1, a2, a3, a4], "隐藏的丁也必须回到默认");
    }

    /// 恢复默认按 game_id 隔离：只复位本游戏的，另一个游戏一根头发都不许动。
    #[test]
    fn 账号恢复默认按游戏隔离() {
        let c = setup();
        let g1 = add_game(&c, "r3a");
        let g2 = add_game(&c, "r3b");
        let a1 = add_account(&c, g1, "甲");
        let a2 = add_account(&c, g1, "乙");
        let b1 = add_account(&c, g2, "丙");
        let b2 = add_account(&c, g2, "丁");
        reorder_accounts(&c, g1, &[a2, a1]).unwrap();
        reorder_accounts(&c, g2, &[b2, b1]).unwrap();
        restore_account_order(&c, g1).unwrap();
        assert_eq!(account_order(&c, g1), vec![a1, a2], "本游戏回到默认");
        assert_eq!(account_order(&c, g2), vec![b2, b1], "另一个游戏保持手动序不动");
    }

    #[test]
    fn 账号恢复默认拒绝非法game_id() {
        let c = setup();
        let g = add_game(&c, "r4");
        add_account(&c, g, "甲");
        assert!(restore_account_order(&c, 0).is_err(), "game_id=0 必须报错");
        assert!(restore_account_order(&c, -1).is_err(), "game_id 为负必须报错");
    }

    /// ★ v4.76.2 (A)：按周期聚合每个账号的 tasks_done/tasks_total，且按游戏隔离、区间外不计、空区间报错。
    #[test]
    fn 分账号周期完成率按区间聚合且按游戏隔离() {
        let c = setup();
        let g1 = add_game(&c, "pc1");
        let g2 = add_game(&c, "pc2");
        let a1 = add_account(&c, g1, "甲");
        let a2 = add_account(&c, g1, "乙");
        let b1 = add_account(&c, g2, "丙");

        // g1 甲：两天 3/5 + 2/5 → done=5 total=10 rate=50
        c.execute(
            "INSERT INTO account_health_daily (account_id,date,tasks_done,tasks_total,created_at) \
             VALUES (?1,'2026-10-01',3,5,0),(?1,'2026-10-02',2,5,0)",
            rusqlite::params![a1],
        )
        .unwrap();
        // g1 乙：一天 4/4 → done=4 total=4 rate=100
        c.execute(
            "INSERT INTO account_health_daily (account_id,date,tasks_done,tasks_total,created_at) \
             VALUES (?1,'2026-10-01',4,4,0)",
            rusqlite::params![a2],
        )
        .unwrap();
        // g2 丙：1/2，查询限定 g1 时应被隔离
        c.execute(
            "INSERT INTO account_health_daily (account_id,date,tasks_done,tasks_total,created_at) \
             VALUES (?1,'2026-10-01',1,2,0)",
            rusqlite::params![b1],
        )
        .unwrap();

        let rows = account_completion_period(&c, g1, "2026-10-01", "2026-10-02").unwrap();
        assert_eq!(rows.len(), 2, "只返回 g1 的两个账号，g2 的丙被隔离");
        let by_label: std::collections::HashMap<_, _> = rows
            .iter()
            .map(|r| (r.account_label.as_str(), (r.done, r.total, r.rate)))
            .collect();
        assert_eq!(by_label.get("甲"), Some(&(5, 10, 50)), "甲：5/10=50%");
        assert_eq!(by_label.get("乙"), Some(&(4, 4, 100)), "乙：4/4=100%");
        assert!(by_label.get("丙").is_none(), "g2 的丙必须被隔离在外");

        // 区间外不计入：只查 10-03 应全 0
        let empty = account_completion_period(&c, g1, "2026-10-03", "2026-10-03").unwrap();
        assert_eq!(empty.len(), 2);
        assert!(
            empty.iter().all(|r| r.done == 0 && r.total == 0 && r.rate == 0),
            "区间外 SUM=0 → rate=0"
        );

        // 非法区间
        assert!(
            account_completion_period(&c, g1, "", "2026-10-02").is_err(),
            "空 from 必须报错"
        );
    }

}
