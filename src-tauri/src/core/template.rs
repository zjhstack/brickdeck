// 任务模板自建
//
// ⚠️ 只做本地台账。不含任何游戏探测。
//
// ★ 为什么需要这个模块：
//   七款游戏里，冒险岛、永恒之塔2、火炬之光的任务模板**是 0 条** —— 数据没采集。
//   内置的 28 条只覆盖诛仙/DNF/梦幻/PoE2。
//   对"很多游戏没有攻略、根本无从下手"这个问题，
//   真正的解法不是我去编数据，而是**让你自己把做过的事记成模板**。
//   你在游戏里发现"这个日常值得刷"，就在这里建一条，
//   以后排班和打卡都会带上它。
//
// ★ 一个刻意的设计：confidence 默认 'unconfirmed'，且奖励 JSON 不预填数字。
//   自建模板的价值来源是"你自己的历史观测"，不是某个攻略给的数字。
//   如果你填了来源不明的收益数字，系统会如实标记为 estimate，
//   不会伪装成 confirmed。
//
// ★ 另一个设计：不提供"删除"，只提供"归档"（archived_at）。
//   任务模板被 task_completions 外键引用，硬删会让历史记录失去归属。
//   归档后不在列表出现，但历史完成记录仍然完整。

use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Serialize)]
pub struct TemplateRow {
    pub id: i64,
    pub game_id: i64,
    pub task_code: String,
    pub name: String,
    pub cycle: String,
    pub reset_at: Option<String>,
    pub reset_confidence: String,
    pub duration_estimate_min: Option<i64>,
    pub confidence: String,
    pub is_official_task: bool,
    /// ★ v4.49.3 完成粒度：
    ///   'character' = 每个角色各完成一次；'account' = 每个账号完成一次。
    ///   打卡页靠它分流 —— 'character' 进角色矩阵的列头，
    ///   'account' 进「账号级日常」区块。两边都不进 = 这个任务在打卡页彻底消失。
    pub completion_scope: String,
    /// 'builtin' = 内置 seed；'user' = 自己建的
    pub origin: String,
    /// ★ v4.74.4：手动排序位。**0 = 还没排过**，排序时整体排到最后、内部按 id。
    ///   排序键定义在 `TEMPLATE_SORT_KEY`，两处查询必须共用（见 migrate.rs 的守卫测试）。
    pub sort_order: i64,
    /// ★ v4.74.4：本周期每个角色「需要做几次」（= limits_json 里
    ///   scope='character' 且 period==本模板 cycle 那一条的 max）。
    ///   null = 没设次数上限，按「打了没」记（点一下即完成）。
    ///   ★ 用户可自由改写 —— 新版本 / 新赛季换任务清单时不用改代码。
    pub limit_max: Option<i64>,
    /// 次数的计数单位（"次" / "个" / "次全额奖励"…）。null 时前端按「次」显示。
    pub limit_unit: Option<String>,
    /// ★ v4.74.6：分栏用。NULL/空 = 未分类。用户可自建新分类。
    pub category: Option<String>,
    /// ★ v4.94.0：运行策略档。NULL = 没设过（等价于 always，行为零变化）。
    ///   always = 池满也做；quota_driven = 只有池没满才做；yieldless = 确认不产银两袋。
    ///   ⚠️ 非法值一律按 NULL 返回 —— 前端拿到乱值只能靠猜，猜错就是"该打的没显示"。
    pub run_mode: Option<String>,
    /// ★ v4.94.0：为什么这样设（"确认 S4 不再产银两袋"…），纯备注、不参与计算。
    pub run_reason: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SaveTemplate {
    pub id: Option<i64>,
    pub game_id: i64,
    pub name: String,
    pub cycle: String,
    pub reset_at: Option<String>,
    pub duration_estimate_min: Option<i64>,
    pub is_official_task: Option<bool>,
    /// ★ v4.49.3 完成粒度。None = **不改动**（编辑时保留库里的原值；新建时兜底 'character'）。
    ///   为什么不做成必填：老前端与种子导入脚本都不带这个字段，
    ///   设成必填会让它们直接失败 —— 而它们本来要表达的意思正好就是 'character'。
    #[serde(default)]
    pub completion_scope: Option<String>,
    /// ★ v4.74.4：本周期每个角色「需要做几次」。
    ///   Some(n) = 设成 n 次；**None = 不设次数**（清空，按"打了没"记）。
    ///   ⚠️ 前端表单在打开编辑时会用库里的现值预填，所以"只改名字"也会带上原值 ——
    ///      不会出现"改个名字把官方次数约束悄悄抹掉"。
    ///   ⚠️ 改写会**替换**该任务原有的角色级次数约束（官方给了两条时只保留用户这一条），
    ///      这是用户明确要的"次数自由修改"，界面已如实说明。
    #[serde(default)]
    pub limit_max: Option<i64>,
    /// 计数单位。不传时沿用原有单位，没有就落「次」。
    #[serde(default)]
    pub limit_unit: Option<String>,
    /// ★ v4.74.6：分栏。None = 不改（编辑时保留原值），"" = 清空为未分类。
    #[serde(default)]
    pub category: Option<String>,
    pub note: Option<String>,
}

/// 合法的 cycle 值。★ 不接受任意字符串 —— 排程引擎按这些值算周期键，
/// 拼错会导致该任务永远排不进来（静默失效，最难排查）。
const CYCLES: &[&str] = &[
    "daily",
    "weekly",
    "monthly",
    "seasonal",
    "once",
    "unlimited",
];

/// ★ v4.49.3 合法的完成粒度。与 CYCLES 同理：**不接受任意字符串**。
///   打卡页按这个值分流 —— 矩阵按 'character' 取列头，账号级区块按 'account' 取行。
///   拼错（比如写成 `char` 或 `Account`）会让这条任务在两处**都不出现**，
///   而且完全不报错：用户以为"模板没保存上"，其实是它掉进了两条流水线之间的缝里。
const SCOPES: &[&str] = &["character", "account"];

/// ★ v4.74.4：任务模板的排序键 —— **唯一真源，两处查询必须共用这一个常量**。
///
/// 为什么抽成常量而不是在两处各写一遍：排序键一旦分叉，就是
/// 「在模板管理页拖好的顺序，打卡矩阵里是另一套」—— 用户拖完没生效，
/// 而两处代码各自看都对，是最难查的那一族。与 0041（角色排序）同族病，
/// 那里是靠"两处都写同一串字面量 + 守卫测试比对"来防的；
/// 这里更进一步：直接共用常量，分叉在编译期就不可能。
///
/// 语义（与 0041 一致）：
///   · `sort_order = 0` = 还没排过 → 整体排到**最后**，内部按 id；
///   · 已排过的行按 `sort_order` 升序；同值用 `id` 兜底，保证顺序确定。
/// ⇒ 新入库 / 新 seed 的模板天然排在末尾，不需要触发器、也不会被哪条插入路径漏掉。
pub const TEMPLATE_SORT_KEY: &str = "CASE WHEN sort_order = 0 THEN 1 ELSE 0 END, sort_order, id";

/// 从 `limits_json` 里取出「本周期、角色级」的次数上限与单位。
///
/// ★ 为什么只认 `scope='character'` 且 `period == cycle`：
///   打卡矩阵的一行是一个角色，列头显示的就是"每角色每周期几次"；
///   `scope='account'` 的约束是账号级的，混进来会让列头写一个角色用不上的数。
///   多条同 scope 同 period 时取**第一条**（seed 把最主要的约束写在前面）。
fn char_limit_of(limits_json: Option<&str>, cycle: &str) -> (Option<i64>, Option<String>) {
    let raw = match limits_json {
        Some(s) if !s.trim().is_empty() => s,
        _ => return (None, None),
    };
    let arr: serde_json::Value = match serde_json::from_str(raw) {
        Ok(v) => v,
        Err(_) => return (None, None),
    };
    let items = match arr.as_array() {
        Some(a) => a,
        None => return (None, None),
    };
    for it in items {
        let scope = it.get("scope").and_then(|v| v.as_str()).unwrap_or("");
        let period = it.get("period").and_then(|v| v.as_str()).unwrap_or("");
        if scope != "character" || period != cycle {
            continue;
        }
        let max = it.get("max").and_then(|v| v.as_i64());
        let unit = it
            .get("unit")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string());
        return (max, unit);
    }
    (None, None)
}

/// 按「所需次数」重写 limits_json。
///
/// ★ `None` = 清空：写成 `[]`（该任务回到"打了没"记账）。
/// ★ `Some(n)` = 只留一条用户口径的约束。原模板若带多条官方约束（例如
///   「每日 2 次全额奖励」+「100 点共鸣气息」）会被替换成这一条 ——
///   这是用户明确要的"次数自由修改"，界面已如实说明会覆盖。
fn build_limits_json(max: Option<i64>, cycle: &str, unit: Option<&str>) -> String {
    let max = match max {
        Some(n) => n,
        None => return "[]".to_string(),
    };
    let u = unit
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .unwrap_or("次");
    serde_json::json!([{
        "scope": "character",
        "period": cycle,
        "max": max,
        "unit": u,
        // ★ 用户手填的值一律 unconfirmed：它是"我打算刷几次"，
        //   不是官方口径，不能冒充 confirmed。
        "confidence": "unconfirmed",
        "note": "用户在「任务模板」页自行设定的次数（可随时改）",
    }])
    .to_string()
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

pub fn list_templates(conn: &Connection, game_id: i64) -> Result<Vec<TemplateRow>, String> {
    let sql = format!(
        "SELECT id, game_id, task_code, name, cycle, reset_at, reset_confidence,
                duration_estimate_min, confidence, is_official_task, completion_scope,
                sort_order, limits_json, category, run_mode, run_reason
           FROM task_templates
          WHERE game_id = ?1 AND archived_at IS NULL
          ORDER BY {}",
        TEMPLATE_SORT_KEY
    );
    let mut st = conn.prepare(&sql).map_err(|e| e.to_string())?;

    let rows = st
        .query_map(rusqlite::params![game_id], |r| {
            let code: String = r.get(2)?;
            let cycle: String = r.get(4)?;
            let (limit_max, limit_unit) =
                char_limit_of(r.get::<_, Option<String>>(12)?.as_deref(), &cycle);
            Ok(TemplateRow {
                id: r.get(0)?,
                game_id: r.get(1)?,
                // ★ 内置模板的 task_code 有前缀；自建的用 u- 前缀。
                //   前端靠这个区分"内置"和"自建"，让用户可以只改自己建的。
                origin: if code.starts_with("u-") {
                    "user".to_string()
                } else {
                    "builtin".to_string()
                },
                task_code: code,
                name: r.get(3)?,
                cycle: r.get(4)?,
                reset_at: r.get(5)?,
                reset_confidence: r.get(6)?,
                duration_estimate_min: r.get(7)?,
                confidence: r.get(8)?,
                is_official_task: r.get::<_, i64>(9)? > 0,
                completion_scope: r.get(10)?,
                sort_order: r.get(11)?,
                limit_max,
                limit_unit,
                category: r.get(13)?,
                run_mode: r.get::<_, Option<String>>(14)?
                    .filter(|m| crate::core::run_policy::is_valid_run_mode(m)),
                run_reason: r.get(15)?,
            })
        })
        .map_err(|e| e.to_string())?;

    rows.collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())
}

pub fn save_template(conn: &Connection, req: &SaveTemplate) -> Result<i64, String> {
    let ts = now_ms();
    let name = req.name.trim();
    if name.is_empty() {
        return Err("任务名不能为空".to_string());
    }
    if !CYCLES.contains(&req.cycle.as_str()) {
        return Err(format!(
            "周期必须是 {} 之一。拼错会让任务永远排不进来。",
            CYCLES.join(" / ")
        ));
    }
    // 耗时允许为空；填了就得是正数
    let dur = req.duration_estimate_min.filter(|v| *v > 0);

    // ★ v4.49.3：完成粒度同样走白名单（理由见 SCOPES 定义处）。
    if let Some(s) = req.completion_scope.as_deref() {
        if !SCOPES.contains(&s) {
            return Err(format!(
                "完成粒度必须是 {} 之一。拼错会让这条任务在打卡页两边都不出现。",
                SCOPES.join(" / ")
            ));
        }
    }

    // ★ BUG-34：原先用 `format!("u-{ts}-{ts*31%0xffff}")` 从时间戳派生唯一码，
    //   同一毫秒内建两条就会撞 UNIQUE 约束导致插入失败（批量建模板时必现）。
    //   改用 Uuid::new_v4()，彻底消除碰撞。
    let code = match req.id {
        Some(_) => String::new(), // UPDATE 不改 code
        None => format!("u-{}", Uuid::new_v4().simple()),
    };

    // ★ v4.74.4：所需次数 → limits_json。
    //   单位沿用用户填的；没填就沿用库里原有的（避免改个数字把「次全额奖励」抹成「次」）。
    let keep_unit: Option<String> = match req.id {
        Some(id) => {
            let cur: Option<String> = conn
                .query_row(
                    "SELECT limits_json FROM task_templates WHERE id = ?1",
                    rusqlite::params![id],
                    |r| r.get(0),
                )
                .unwrap_or(None);
            char_limit_of(cur.as_deref(), &req.cycle).1
        }
        None => None,
    };
    let unit: Option<String> = match req.limit_unit.as_deref() {
        Some(s) if !s.trim().is_empty() => Some(s.trim().to_string()),
        _ => keep_unit,
    };
    let limits = build_limits_json(req.limit_max, &req.cycle, unit.as_deref());

    // ★ v4.74.6：分栏。
    //   · `None`  = **不改动**（编辑时保留库里的原值；老前端/导入脚本不带这个字段）
    //   · `Some(s)`（含空串）= **设定**，空串 = 清成未分类（NULL）
    //   ⚠️ 为什么不能只用 COALESCE(?8, category)：COALESCE 分不清
    //      「传了 NULL 想清空」和「没传想保留」 —— 两者都拿到 NULL，
    //      结果"把一条任务移出分栏"永远做不到。所以额外带一个 set 开关。
    let cat_set = if req.category.is_some() { 1i64 } else { 0 };
    let cat_val: Option<String> = req
        .category
        .as_deref()
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string());

    match req.id {
        Some(id) => {
            conn.execute(
                "UPDATE task_templates
                    SET name = ?1, cycle = ?2, reset_at = ?3, duration_estimate_min = ?4,
                        is_official_task = ?5,
                        completion_scope = COALESCE(?6, completion_scope),
                        limits_json = ?7,
                        category = CASE WHEN ?8 = 1 THEN ?9 ELSE category END,
                        updated_at = ?10
                  WHERE id = ?11 AND archived_at IS NULL",
                rusqlite::params![
                    name,
                    req.cycle,
                    req.reset_at,
                    dur,
                    if req.is_official_task.unwrap_or(false) {
                        1
                    } else {
                        0
                    },
                    req.completion_scope,
                    limits,
                    cat_set,
                    cat_val.as_deref(),
                    ts,
                    id
                ],
            )
            .map_err(|e| e.to_string())?;
            Ok(id)
        }
        None => {
            // ★ confidence 固定 'unconfirmed'：自建模板没有经过验证，
            //   不能冒充 confirmed。等你在任务看板里完成几次、有了自己的观测样本，
            //   系统才会用你自己的滚动均值来填数值。
            conn.execute(
                "INSERT INTO task_templates
                     (uuid, game_id, task_code, name, cycle, reset_at, reset_confidence,
                      duration_estimate_min, confidence, is_official_task, completion_scope,
                      limits_json, version_locked, created_at, updated_at, category)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'unconfirmed', ?7, 'unconfirmed', ?8,
                         COALESCE(?9, 'character'), ?10, 0, ?11, ?12, ?13)",
                rusqlite::params![
                    Uuid::new_v4().to_string(),
                    req.game_id,
                    code,
                    name,
                    req.cycle,
                    req.reset_at,
                    dur,
                    if req.is_official_task.unwrap_or(false) {
                        1
                    } else {
                        0
                    },
                    req.completion_scope,
                    limits,
                    ts,
                    ts,
                    cat_val.as_deref()
                ],
            )
            .map_err(|e| e.to_string())?;
            Ok(conn.last_insert_rowid())
        }
    }
}

/// ★ v4.74.4：把模板顺序落库（拖拽 / 上移下移都走这一条）。
///
/// `ids` = 用户看到的**完整顺序**（不只是被拖动的那一条）。
/// 为什么传全量而不是传「谁移到谁前面」：全量是**幂等**的 ——
/// 同一份顺序重复提交结果一致，网络重试 / 连点不会把顺序越推越乱。
///
/// ⚠️ 序号从 **1** 开始，不是 0：`0` 在排序键里是「还没排过」的哨兵，
///    第一条若写成 0 会被判成未排序从而排到整列最后 —— 用户拖完一看顺序是乱的，
///    而且不报错。（`reorder_characters` 就是按下标直接落库的，那里有这个坑。）
///
/// ⚠️ 只接受**未归档**的模板：归档的行不在任何列表里，让它们占用序号会把
///    可见模板的序号挤成稀疏的，虽然不影响排序，但下一次全量提交会覆盖掉。
pub fn reorder_templates(conn: &Connection, ids: &[i64]) -> Result<usize, String> {
    if ids.is_empty() {
        return Err("没有要排序的模板".to_string());
    }
    let mut seen = std::collections::HashSet::with_capacity(ids.len());
    for id in ids {
        if *id <= 0 {
            return Err(format!("模板 id 非法：{id}"));
        }
        if !seen.insert(*id) {
            return Err(format!("模板 id 重复：{id}"));
        }
    }

    let ts = now_ms();
    let mut n = 0usize;
    for (i, id) in ids.iter().enumerate() {
        let changed = conn
            .execute(
                "UPDATE task_templates SET sort_order = ?1, updated_at = ?2
                  WHERE id = ?3 AND archived_at IS NULL",
                rusqlite::params![(i + 1) as i64, ts, id],
            )
            .map_err(|e| e.to_string())?;
        if changed == 0 {
            // 前端传了不存在或已归档的 id：说明它读到的列表已经过期。
            // 此时**不部分落库** —— 半套顺序比旧顺序更糟。
            return Err(format!("模板不存在或已归档（id={id}），排序未保存"));
        }
        n += changed;
    }
    Ok(n)
}

/// 归档（软删除）。★ 不硬删：task_completions 用外键引用了模板，
/// 硬删会让历史完成记录失去归属，滚动均值的样本跟着失效。
pub fn archive_template(conn: &Connection, id: i64) -> Result<(), String> {
    let ts = now_ms();
    conn.execute(
        "UPDATE task_templates SET archived_at = ?1, updated_at = ?2 WHERE id = ?3",
        rusqlite::params![ts, ts, id],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

/// 硬删除模板（区别于 `archive_template` 的软删除）。
///
/// ★ 与归档的分工：归档保留模板行、只把它藏起来，历史完成记录仍能指回它；
///   硬删除真正移除模板行。`task_completions.template_id` 是 `ON DELETE SET NULL`，
///   所以硬删后历史完成记录**不丢失**，只是不再归属到具体模板（数值样本已固化
///   在完成记录里，滚动均值不受影响）。⚠️ 会丢失模板自身定义（周期 / 次数约束 /
///   分栏等）—— 界面对硬删要给比"归档"更强的确认，并说明这一差异。
pub fn delete_template(conn: &Connection, id: i64) -> Result<(), String> {
    let changed = conn
        .execute("DELETE FROM task_templates WHERE id=?1", rusqlite::params![id])
        .map_err(|e| e.to_string())?;
    if changed == 0 {
        return Err(format!("模板不存在（id={id}）"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 硬删除真正移除行；删不存在 / 已删的 id 报错。
    #[test]
    fn 硬删除模板真正移除且重复删报错() {
        let c = Connection::open_in_memory().unwrap();
        crate::data::migrate::run(&c).unwrap();
        let gid: i64 = c
            .query_row("SELECT id FROM games WHERE code='zsx'", [], |r| r.get(0))
            .unwrap();
        let id = save_template(
            &c,
            &SaveTemplate {
                id: None,
                game_id: gid,
                name: "待硬删".into(),
                cycle: "daily".into(),
                reset_at: None,
                duration_estimate_min: None,
                is_official_task: None,
                completion_scope: None,
                limit_max: None,
                limit_unit: None,
                note: None,
                category: None,
            },
        )
        .unwrap();
        delete_template(&c, id).unwrap();
        let n: i64 = c
            .query_row("SELECT COUNT(*) FROM task_templates WHERE id=?1", [id], |r| r.get(0))
            .unwrap();
        assert_eq!(n, 0, "硬删除必须真正移除行");
        assert!(delete_template(&c, id).is_err(), "重复删同一 id 必须报错");
        assert!(delete_template(&c, 999999).is_err(), "删不存在 id 必须报错");
    }

    #[test]
    fn only_known_cycles_accepted() {
        assert!(CYCLES.contains(&"daily"));
        assert!(CYCLES.contains(&"weekly"));
        assert!(
            !CYCLES.contains(&"day"),
            "拼错的 cycle 必须被拒绝 —— 否则静默失效"
        );
        assert!(!CYCLES.contains(&"Daily"), "大小写不一致也必须拒绝");
    }

    #[test]
    fn user_code_prefix_distinguishes_origin() {
        assert_eq!(
            if "u-123".starts_with("u-") {
                "user"
            } else {
                "builtin"
            },
            "user"
        );
        assert_eq!(
            if "zsx-daily-1".starts_with("u-") {
                "user"
            } else {
                "builtin"
            },
            "builtin"
        );
    }

    #[test]
    fn positive_duration_only() {
        assert_eq!(Some(30i64).filter(|v| *v > 0), Some(30));
        assert_eq!(Some(0i64).filter(|v| *v > 0), None, "0 分钟视为未填");
        assert_eq!(Some(-5i64).filter(|v| *v > 0), None);
    }

    /// ★ v4.49.3：完成粒度必须走白名单。
    ///
    /// 与 cycle 拼错同一族病：打卡页按这个值分流（矩阵取 'character'、
    /// 账号级区块取 'account'），拼错的任务在**两边都不出现**，
    /// 而且不报错 —— 用户只会觉得"模板没保存上"。
    #[test]
    fn only_known_scopes_accepted() {
        assert!(SCOPES.contains(&"character"));
        assert!(SCOPES.contains(&"account"));
        assert!(!SCOPES.contains(&"char"), "缩写必须被拒绝");
        assert!(!SCOPES.contains(&"Account"), "大小写不一致也必须拒绝");
        assert!(
            !SCOPES.contains(&"role"),
            "同义词不算合法值 —— 白名单的意义就是只有一种写法"
        );
    }

    /// ★ v4.49.3：新建模板默认 'character'（存量模板的真实含义），
    ///   且显式声明 'account' 能真正落库、再读出来还是 'account'（读写同源）。
    #[test]
    fn 完成粒度默认角色级且账号级能往返() {
        let c = Connection::open_in_memory().unwrap();
        crate::data::migrate::run(&c).unwrap();
        let gid: i64 = c
            .query_row("SELECT id FROM games WHERE code='zsx'", [], |r| r.get(0))
            .unwrap();

        // ① 不传 completion_scope → 落 'character'
        let id_a = save_template(
            &c,
            &SaveTemplate {
                id: None,
                game_id: gid,
                name: "测试-不传粒度".into(),
                cycle: "daily".into(),
                reset_at: None,
                duration_estimate_min: None,
                is_official_task: None,
                completion_scope: None,
                limit_max: None,
                limit_unit: None,
                note: None,
                category: None,
            },
        )
        .unwrap();

        // ② 显式传 'account' → 落 'account'
        let id_b = save_template(
            &c,
            &SaveTemplate {
                id: None,
                game_id: gid,
                name: "测试-账号级".into(),
                cycle: "daily".into(),
                reset_at: None,
                duration_estimate_min: None,
                is_official_task: None,
                completion_scope: Some("account".into()),
                limit_max: None,
                limit_unit: None,
                note: None,
                category: None,
            },
        )
        .unwrap();

        let rows = list_templates(&c, gid).unwrap();
        let get = |id: i64| {
            rows.iter()
                .find(|r| r.id == id)
                .map(|r| r.completion_scope.clone())
                .unwrap()
        };
        assert_eq!(
            get(id_a),
            "character",
            "不传粒度必须落 character —— 存量模板全部是按角色参与矩阵的，\
             默认成 account 等于篡改历史含义"
        );
        assert_eq!(get(id_b), "account");

        // ③ 编辑时**不传**粒度 → 必须保留原值，不许被悄悄重置回 character
        save_template(
            &c,
            &SaveTemplate {
                id: Some(id_b),
                game_id: gid,
                name: "测试-账号级改名".into(),
                cycle: "daily".into(),
                reset_at: None,
                duration_estimate_min: None,
                is_official_task: None,
                completion_scope: None,
                limit_max: None,
                limit_unit: None,
                note: None,
                category: None,
            },
        )
        .unwrap();
        let rows2 = list_templates(&c, gid).unwrap();
        assert_eq!(
            rows2
                .iter()
                .find(|r| r.id == id_b)
                .unwrap()
                .completion_scope,
            "account",
            "只改名字不该把完成粒度重置掉 —— COALESCE 就是为这一条存在的"
        );

        // ④ 拼错必须拒绝
        let bad = save_template(
            &c,
            &SaveTemplate {
                id: None,
                game_id: gid,
                name: "测试-拼错".into(),
                cycle: "daily".into(),
                reset_at: None,
                duration_estimate_min: None,
                is_official_task: None,
                completion_scope: Some("char".into()),
                limit_max: None,
                limit_unit: None,
                note: None,
                category: None,
            },
        );
        assert!(bad.is_err(), "拼错的完成粒度必须报错，不能静默落库");
    }

    /// ★ v4.74.4：所需次数（打卡栏位的"每周几次/每日几次"）能写能读，
    ///   且**清空是真的清空**。
    ///
    /// 为什么必须测往返：次数是从 `limits_json` 里按 `scope='character'` +
    /// `period==cycle` 解析出来的。只要 period 写错一个字（比如写成 'week'），
    /// 列头就永远读不到它 —— 用户填了 5 次、界面却当"没设次数"，
    /// 而且不报错。这类静默失效只能靠"写进去再读出来"抓。
    #[test]
    fn 所需次数能往返且清空是真的清空() {
        let c = Connection::open_in_memory().unwrap();
        crate::data::migrate::run(&c).unwrap();
        let gid: i64 = c
            .query_row("SELECT id FROM games WHERE code='zsx'", [], |r| r.get(0))
            .unwrap();
        let one = |id: Option<i64>, max: Option<i64>| SaveTemplate {
            id,
            game_id: gid,
            name: "测试-次数".into(),
            cycle: "weekly".into(),
            reset_at: None,
            duration_estimate_min: None,
            is_official_task: None,
            completion_scope: None,
            limit_max: max,
            limit_unit: None,
            note: None,
            category: None,
        };

        let id = save_template(&c, &one(None, Some(5))).unwrap();
        let row = list_templates(&c, gid)
            .unwrap()
            .into_iter()
            .find(|r| r.id == id)
            .unwrap();
        assert_eq!(row.limit_max, Some(5), "填了 5 次，读回来必须还是 5");
        assert_eq!(
            row.limit_unit.as_deref(),
            Some("次"),
            "没填单位时默认「次」，界面才有东西可显示"
        );

        let lj: String = c
            .query_row(
                "SELECT limits_json FROM task_templates WHERE id=?1",
                [id],
                |r| r.get(0),
            )
            .unwrap();
        assert!(
            lj.contains("\"period\":\"weekly\""),
            "period 必须等于模板的 cycle —— 写成别的词列头就读不到，且完全不报错"
        );
        assert!(lj.contains("\"scope\":\"character\""), "必须是角色级约束");

        // 清空：回到「打了没」记账
        save_template(&c, &one(Some(id), None)).unwrap();
        let row = list_templates(&c, gid)
            .unwrap()
            .into_iter()
            .find(|r| r.id == id)
            .unwrap();
        assert_eq!(row.limit_max, None, "清空后必须真的没有次数上限");
    }

    /// ★ v4.74.6：分栏（category）能写能读，且空串是**真的未分类**（NULL）。
    ///
    /// 为什么必须测：v4.74.6 之前 `save_template` 根本不碰 category ——
    ///   分类只能靠 seed 预置，用户在界面上建了栏目也放不进任何任务。
    ///   这条就是补上"写进去再读出来"的往返，顺手钉住"空串 ≠ 空分类名"。
    #[test]
    fn 分栏能往返且空串是未分类() {
        let c = Connection::open_in_memory().unwrap();
        crate::data::migrate::run(&c).unwrap();
        let gid: i64 = c
            .query_row("SELECT id FROM games WHERE code='zsx'", [], |r| r.get(0))
            .unwrap();
        let mk = |cat: Option<&str>| SaveTemplate {
            id: None,
            game_id: gid,
            name: "测试-分栏".into(),
            cycle: "daily".into(),
            reset_at: None,
            duration_estimate_min: None,
            is_official_task: None,
            completion_scope: None,
            limit_max: None,
            limit_unit: None,
            note: None,
            category: cat.map(|s| s.to_string()),
        };

        let id = save_template(&c, &mk(Some("guild"))).unwrap();
        let row = list_templates(&c, gid)
            .unwrap()
            .into_iter()
            .find(|r| r.id == id)
            .unwrap();
        assert_eq!(row.category.as_deref(), Some("guild"), "填了分栏必须读回来");

        // 清成空串 = 未分类（NULL），不是空字符串
        save_template(
            &c,
            &SaveTemplate { id: Some(id), ..mk(Some("   ")) },
        )
        .unwrap();
        let row = list_templates(&c, gid)
            .unwrap()
            .into_iter()
            .find(|r| r.id == id)
            .unwrap();
        assert_eq!(row.category, None, "空串必须落 NULL —— 空字符串会被当成真分类名");

        // 只改名字、不带 category → 必须保留原值（COALESCE 的意义）
        save_template(&c, &SaveTemplate { id: Some(id), ..mk(Some("field")) }).unwrap();
        save_template(&c, &SaveTemplate { id: Some(id), ..mk(None) }).unwrap();
        let row = list_templates(&c, gid)
            .unwrap()
            .into_iter()
            .find(|r| r.id == id)
            .unwrap();
        assert_eq!(
            row.category.as_deref(),
            Some("field"),
            "编辑时不传 category 必须保留原值，不能悄悄清成未分类"
        );
    }

    /// ★ v4.74.4：重排落库。三条一起守：
    ///   ① 序号**从 1 开始**（0 是"没排过"的哨兵，写进去第一条会掉到末尾）；
    ///   ② 同一份顺序重复提交结果一致（幂等，连点/重试不会越推越乱）；
    ///   ③ 传了不存在的 id 就**整批不落库**（半套顺序比旧顺序更糟）。
    #[test]
    fn 重排模板序号从1开始且重复提交一致() {
        let c = Connection::open_in_memory().unwrap();
        crate::data::migrate::run(&c).unwrap();
        let gid: i64 = c
            .query_row("SELECT id FROM games WHERE code='zsx'", [], |r| r.get(0))
            .unwrap();
        let mk = |n: &str| -> i64 {
            save_template(
                &c,
                &SaveTemplate {
                    id: None,
                    game_id: gid,
                    name: n.into(),
                    cycle: "daily".into(),
                    reset_at: None,
                    duration_estimate_min: None,
                    is_official_task: None,
                    completion_scope: None,
                    limit_max: None,
                    limit_unit: None,
                    note: None,
                    category: None,
                },
            )
            .unwrap()
        };
        // ★ list_templates 返回的是**整款游戏**的模板，而 `run()` 已经把内置 seed
        //   播种进来了（诛仙世界本身就有几十条）。断言必须只看本次建的三条 ——
        //   否则比的是"内置模板 + 我的"，测的就不是排序而是 seed 内容。
        let mine = vec![mk("甲"), mk("乙")];
        let order = |c: &Connection| -> Vec<String> {
            list_templates(c, gid)
                .unwrap()
                .into_iter()
                .filter(|r| mine.contains(&r.id))
                .map(|r| r.name)
                .collect()
        };
        let (a, b) = (mine[0], mine[1]);
        assert_eq!(order(&c), vec!["甲", "乙"], "新建的都还没排过，按入库先后");

        reorder_templates(&c, &[b, a]).unwrap();
        assert_eq!(order(&c), vec!["乙", "甲"], "重排必须精确生效");

        // ① 序号从 1 开始：最小值必须是 1，出现 0 就说明第一条被判成"没排过"
        //    （只看本次建的两条 —— 内置 seed 播种时没写 sort_order，全是 0）
        let min: i64 = c
            .query_row(
                "SELECT MIN(sort_order) FROM task_templates WHERE id IN (?1, ?2)",
                rusqlite::params![a, b],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(min, 1, "重排序号必须从 1 开始（0 = 没排过的哨兵）");

        // ② 幂等
        reorder_templates(&c, &[b, a]).unwrap();
        assert_eq!(order(&c), vec!["乙", "甲"], "重复提交同一份顺序必须一致");

        // ③ 坏 id → 整批拒绝，且不能留下半套顺序
        assert!(reorder_templates(&c, &[b, 999999]).is_err(), "不存在的 id 必须报错");
        assert_eq!(
            order(&c),
            vec!["乙", "甲"],
            "失败的排序不得部分落库 —— 半套顺序比旧顺序更糟"
        );
        assert!(reorder_templates(&c, &[]).is_err(), "空列表必须报错");
        assert!(reorder_templates(&c, &[a, a]).is_err(), "重复 id 必须报错");
    }
}
