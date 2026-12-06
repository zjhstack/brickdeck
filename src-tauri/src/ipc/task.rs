// T-TASK-02/03/04 IPC 命令层：任务看板、自动填入、完成回流
//
// ⚠️ 本文件只允许「查询、记录、提醒」三类命令。
//    不得出现任何向游戏发送按键或鼠标操作的命令，也不得引用具备此类能力的工具。

use rusqlite::Connection;
use serde::Serialize;
use tauri::State;

use crate::core::auto_fill::{resolve_all_rewards, FillResult};
use crate::core::completion::{self, ConfirmRequest, FeedbackResult};
use crate::core::earnings;
use crate::core::health;

type Db = std::sync::Mutex<Connection>;

/// ★ #56 B1：打卡增删后，重算该账号今天的「单角色完成率」每日快照。
/// 失败只记日志，绝不阻断打卡命令本身。
fn reconcile_char_health_today(conn: &Connection, account_id: i64) {
    let today = chrono::Local::now().date_naive().format("%Y-%m-%d").to_string();
    if let Err(e) = health::reconcile_character_health(conn, account_id, &today) {
        eprintln!("[B1] 打卡后角色级完成率快照刷新失败（已忽略）: {e}");
    }
}

/// 任务模板视图（前端看板用）
#[derive(Debug, Clone, Serialize)]
pub struct TaskView {
    pub id: i64,
    pub task_code: String,
    pub name: String,
    pub cycle: String,
    pub reset_at: Option<String>,
    pub reset_confidence: String,
    pub confidence: String,
    pub is_official_task: bool,
    pub duration_estimate_min: Option<i64>,
    pub reward_count: usize,
    /// ★ v4.49.3 完成粒度（'character' | 'account'）。
    ///   看板此前拿不到这个值，于是无法解释"这条为什么不在打卡矩阵里"。
    pub completion_scope: String,
    pub completed: bool,
    /// 官方未给清单时前端需展示的提示
    pub empty_hint: Option<String>,
    /// ★ v4.73.0：本模板的「角色级·本周限 N 次」解析结果（与打卡矩阵列头
    ///   headline_limits 同一个解析真源 `checklist::extract_char_limit`）。
    ///   看板此前拿不到这个值 → 完成弹窗问不出"该填几次"、上限是多少，
    ///   烽行险道这类"每周 10 次"任务就只能记 1 次然后被幂等跳过。
    pub char_limit_max: Option<i64>,
    pub char_limit_unit: Option<String>,
    pub char_limit_note: Option<String>,
}

/// 列出某游戏在某账号下的任务（按 cycle 分组由前端处理）
#[tauri::command]
pub fn list_tasks(
    db: State<Db>,
    game_id: i64,
    account_id: i64,
    character_id: Option<i64>,
) -> Result<Vec<TaskView>, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    let mut stmt = conn
        .prepare(
            "SELECT id, task_code, name, cycle, reset_at, reset_confidence,
                    confidence, is_official_task, duration_estimate_min, rewards_json,
                    completion_scope, limits_json
             FROM task_templates WHERE game_id=?1 AND archived_at IS NULL
             ORDER BY CASE cycle WHEN 'daily' THEN 0 WHEN 'weekly' THEN 1
                                 WHEN 'monthly' THEN 2 WHEN 'seasonal' THEN 3 ELSE 4 END",
        )
        .map_err(|e| e.to_string())?;

    let rows = stmt
        .query_map([game_id], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, Option<String>>(4)?,
                r.get::<_, String>(5)?,
                r.get::<_, String>(6)?,
                r.get::<_, i64>(7)?,
                r.get::<_, Option<i64>>(8)?,
                r.get::<_, Option<String>>(9)?,
                r.get::<_, String>(10)?,
                r.get::<_, Option<String>>(11)?,
            ))
        })
        .map_err(|e| e.to_string())?;

    // ★ v4.147.0：先把行收齐，再一次批量查完成状态（旧版每行调 is_completed = 3 查询 × N，
    //   全在全局 DB 锁内；真库 59 模板 = 177 次查询，切一次看板全重跑）。
    let all: Vec<(i64, String, String, String, Option<String>, String, String, i64, Option<i64>, Option<String>, String, Option<String>)> = rows
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;

    // 完成状态按每个模板自己声明的粒度取 probe（账号级 → character_id IS NULL）。
    // 与旧 is_completed 完全同口径；game_id 用入参（本批模板都过滤自该游戏）。
    let tpl_ids: Vec<i64> = all.iter().map(|r| r.0).collect();
    let cycles: Vec<String> = all.iter().map(|r| r.3.clone()).collect();
    let probes: Vec<Option<i64>> = all
        .iter()
        .map(|r| if r.10 == "account" { None } else { character_id })
        .collect();
    let completed_flags = completion::completed_for_templates(
        &conn, game_id, account_id, &tpl_ids, &cycles, &probes,
    )
    .unwrap_or_else(|_| vec![false; all.len()]);

    let mut out = Vec::new();
    for (idx, row) in all.into_iter().enumerate() {
        let (id, code, name, cycle, reset_at, reset_conf, conf, official, dur, rewards, scope, limits_json) = row;
        let reward_count = rewards
            .as_deref()
            .and_then(|s| serde_json::from_str::<Vec<serde_json::Value>>(s).ok())
            .map(|v| v.len())
            .unwrap_or(0);
        let completed = completed_flags.get(idx).copied().unwrap_or(false);
        // ★ v4.73.0：角色级周期上限走同一个解析真源（打卡矩阵列头也是它），
        //   不允许看板自己再解析一遍 limits_json —— 两处解析必分叉。
        let char_limit = crate::core::checklist::extract_char_limit(&limits_json, &cycle);
        out.push(TaskView {
            id,
            task_code: code,
            name,
            cycle,
            reset_at,
            reset_confidence: reset_conf,
            confidence: conf,
            is_official_task: official != 0,
            duration_estimate_min: dur,
            reward_count,
            completion_scope: scope,
            completed,
            empty_hint: None,
            char_limit_max: char_limit.as_ref().and_then(|l| l.max),
            char_limit_unit: char_limit.as_ref().and_then(|l| l.unit.clone()),
            char_limit_note: char_limit.and_then(|l| l.note),
        });
    }

    // ★ 任务数为 0 属正常（部分游戏官方无完整清单），前端需展示提示而非空白
    if out.is_empty() {
        // 返回空数组，由前端根据 game 的 task_policy 展示对应文案
    }
    Ok(out)
}

/// 预览自动填入值（不落库，供前端弹确认框展示）
#[tauri::command]
pub fn preview_fill(
    db: State<Db>,
    template_id: i64,
    account_id: i64,
    character_id: Option<i64>,
) -> Result<Vec<FillResult>, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    resolve_all_rewards(&conn, template_id, account_id, character_id).map_err(|e| e.to_string())
}

/// 记录完成草稿
///
/// ★ v4.73.0：`runs` = 本次记录代表本周期做了 N 次（缺省 1，越界返回中文错误、
///   不静默钳制）。为什么需要它：唯一索引决定一个角色一个周期只能有一条完成记录，
///   而烽行险道每周 10 次、用户实际打 3 次 —— 旧模型只能记 1 次，
///   第 2、3 次被幂等跳过，矩阵也只能显示「1/10」。
///   ⚠️ 注释写在参数列表外面：lib.rs 的 invoke 守卫按逗号切参数后
///     用 split_once(':') 取参数名，参数上的行注释会被吃进参数名导致该键被跳过
///     （守卫对那个参数失明）。实测 2026-10-14：record_completion 因此红过一次。
#[tauri::command]
pub fn record_completion(
    db: State<Db>,
    template_id: i64,
    account_id: i64,
    character_id: Option<i64>,
    cycle: String,
    prefilled: Vec<FillResult>,
    runs: Option<i64>,
) -> Result<String, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    let uuid = completion::record_completion_draft(
        &conn,
        template_id,
        account_id,
        character_id,
        &cycle,
        &prefilled,
        runs,
    )
    .map_err(|e| e.to_string())?;
    // ★ #56 B1：打卡写入后重算该账号今天的角色级完成率快照
    reconcile_char_health_today(&conn, account_id);
    Ok(uuid)
}

/// ★ 确认并回流：用户修正后的真实值写入观测样本
#[tauri::command]
pub fn confirm_completion(db: State<Db>, req: ConfirmRequest) -> Result<FeedbackResult, String> {
    let account_id = req.account_id;
    let conn = db.lock().map_err(|e| e.to_string())?;
    let fb = completion::confirm_and_feedback(&conn, req).map_err(|e| e.to_string())?;
    // ★ #56 B1：确认回流后重算角色级完成率快照
    reconcile_char_health_today(&conn, account_id);
    Ok(fb)
}

/// ★ T-TASK-09 批量记账：一次事务把 N 个 (任务 × 角色) 记成完成，并带上产出值。
///
/// 为什么不是在前端循环调用 `record_completion`：
///   ① 旧路径传的是 `prefilled: []` → 收益永远为空（本次要修的根因）
///   ② 106 角色 × 10 任务 = 1060 次 IPC，每次都过一遍锁 + 一次 SQL
///   ③ 半途失败会留下"记了一半"的状态，用户看不出差在哪
///
/// ⚠️ 仍然只是**记账**：不探测游戏、不判断任务是否真的完成。
#[tauri::command]
pub fn record_completion_batch(
    db: State<Db>,
    req: earnings::BatchRequest,
) -> Result<earnings::BatchResult, String> {
    let mut conn = db.lock().map_err(|e| e.to_string())?;
    let res = earnings::record_batch(&mut conn, &req).map_err(|e| e.to_string())?;
    // ★ #56 B1：批量记账后重算涉及账号今天的角色级完成率快照
    // ★ v4.147.0：按账号去重（原本 N 个 target 重算 N 次，一次全账号批量打卡 100+ 次，
    //   每次内部含 GROUP BY + 每角色一条 UPSERT）。同一账号只需重算一次。
    let mut accounts: Vec<i64> = req.targets.iter().map(|t| t.account_id).collect();
    accounts.sort_unstable();
    accounts.dedup();
    for aid in accounts {
        reconcile_char_health_today(&conn, aid);
    }
    Ok(res)
}

/// ★ v4.3.0：批量**撤销**完成 —— `record_completion_batch` 的对称面。
///
/// 为什么必须有它：以前撤销只有 `delete_today_completion`（单格、cycle_key 由前端传），
/// 于是「整行 / 整列撤销」做不了 —— 只能补不能撤，自动检测误判时用户没法纠正，
/// 这正是需求里「手动与自动状态双向一致」缺的那一半。
///
/// ⚠️ 与写入共用同一个周期键算法（`earnings::batch_cycle_key`）：
///    写进去的键就是撤掉的键，不允许两边各算一遍。
#[tauri::command]
pub fn undo_completion_batch(
    db: State<Db>,
    req: earnings::BatchRequest,
) -> Result<earnings::UndoResult, String> {
    let mut conn = db.lock().map_err(|e| e.to_string())?;
    let res = earnings::undo_batch(&mut conn, &req).map_err(|e| e.to_string())?;
    // ★ #56 B1：批量撤销后重算涉及账号今天的角色级完成率快照
    // ★ v4.147.0：同 record_completion_batch，按账号去重。
    let mut accounts: Vec<i64> = req.targets.iter().map(|t| t.account_id).collect();
    accounts.sort_unstable();
    accounts.dedup();
    for aid in accounts {
        reconcile_char_health_today(&conn, aid);
    }
    Ok(res)
}

/// ★ Phase 2 导入式自动打卡：解析预览（纯查询，绝不写库）。
///
/// 前端把用户粘贴/拖入的导出文本送进来，这里只做"解析 → 匹配角色与任务模板"，
/// 返回命中 / 未识别角色 / 未识别任务 / 丢弃行，等用户**点一次确认**后才由
/// 父层调 `record_completion_batch` 落库。
///
/// ⚠️ 仍然只是"记账"：不探测游戏、不替用户判断任务做没做。
#[tauri::command]
pub fn import_checkin_preview(
    db: State<Db>,
    game_id: i64,
    cycle: String,
    text: String,
) -> Result<crate::core::import_parser::CheckinImportPreview, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    crate::core::import_parser::preview(&conn, game_id, &cycle, &text).map_err(|e| e.to_string())
}

/// ★ T-TASK-09 本期收益汇总（按物品聚合，并拆分实测/估算）
///
/// account_id 传 None 表示该游戏全部账号。game_id 传 <= 0 表示跨游戏。
/// period_start_ms / period_end_ms 为**必填**时间区间（毫秒），无默认值 ——
/// 避免"永远固定 30 天"的隐含口径。前端默认传近 30 天。
#[tauri::command]
pub fn earnings_summary(
    db: State<Db>,
    game_id: i64,
    cycle: String,
    account_id: Option<i64>,
    period_start_ms: i64,
    period_end_ms: i64,
) -> Result<earnings::EarningsSummary, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    earnings::summarize(&conn, game_id, &cycle, account_id, period_start_ms, period_end_ms)
        .map_err(|e| e.to_string())
}

/// 自校准进度：每个任务还差几次观测才能启用滚动均值
#[tauri::command]
pub fn calibration_progress(db: State<Db>, game_id: i64) -> Result<serde_json::Value, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    let rows = crate::core::calibration::progress(&conn, game_id).map_err(|e| e.to_string())?;
    let sum = crate::core::calibration::summary(&rows);
    Ok(serde_json::json!({ "rows": rows, "summary": sum }))
}

/// 查询 DNF 额度状态
#[tauri::command]
pub fn dnf_quota_status(highest_fame: i64, used: i64) -> crate::core::dnf_quota::QuotaStatus {
    crate::core::dnf_quota::QuotaStatus::compute(highest_fame, used)
}

/// ★ 游戏列表（顶部切换器用）
///
/// 带上 base_currency：汇率台账要知道"这款游戏的基准通货是哪个 code"，
/// 否则它只能让人手打币种 —— 打错一个字母就永远查不到汇率（而且不报错）。
/// ★ v4.74.0 排序调整：**有账号的游戏排前面**（按账号数降序），再按 id。
///   切换器的用途是"切到我在玩的那个游戏"——用户已建账号的几款应该浮顶，
///   没建账号的新游/观望游戏沉底。原来纯按 id（=种子插入序），
///   新游戏一律追加在末尾，找主力游戏要翻完整列表。
#[tauri::command]
pub fn list_games(db: State<Db>) -> Result<Vec<serde_json::Value>, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    let mut stmt = conn
        .prepare(
            "SELECT g.id, g.code, g.name_cn, g.base_currency
               FROM games g
              ORDER BY (SELECT COUNT(*) FROM accounts a WHERE a.game_id = g.id) DESC, g.id ASC",
        )
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([], |r| {
            Ok(serde_json::json!({
                "id": r.get::<_, i64>(0)?,
                "code": r.get::<_, String>(1)?,
                "name_cn": r.get::<_, String>(2)?,
                "base_currency": r.get::<_, Option<String>>(3)?,
            }))
        })
        .map_err(|e| e.to_string())?;
    rows.collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())
}

/// ★ 账号列表（顶部切换器用）
///
/// ⚠️ 绝不返回任何凭证字段——本库本来也不存。
///
/// ★ v4.89.0：补出 `server_id` / `note`。此前只有 id / label / game_id，
///   而 `save_account` 的更新是**全量 upsert**（没传的字段就覆盖成空）——
///   前端想改个账号名，手里只有 label，一发请求备注就被抹掉。
///   现在改名通道能先取到原值再原样带回，杜绝"改个名字丢一段备注"。
///
/// ★ v4.75.0：排序改走 `accounts.sort_order`（用户在打卡矩阵 / 角色名录里
///   拖拽账号分组即落库）。原来是 `game_id, id` —— 顶部切换器与矩阵分组
///   各按各的，用户在一处调完顺序，另一处不跟着变。
#[tauri::command]
pub fn list_accounts(db: State<Db>) -> Result<Vec<serde_json::Value>, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    let sql = format!(
        "SELECT id, label, game_id, server_id, note FROM accounts a ORDER BY a.game_id, {}",
        crate::core::account::ACCOUNT_SORT_KEY
    );
    let mut stmt = conn.prepare(&sql).map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([], |r| {
            Ok(serde_json::json!({
                "id": r.get::<_, i64>(0)?,
                "label": r.get::<_, String>(1)?,
                "game_id": r.get::<_, i64>(2)?,
                "server_id": r.get::<_, Option<i64>>(3)?,
                "note": r.get::<_, Option<String>>(4)?,
            }))
        })
        .map_err(|e| e.to_string())?;
    rows.collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())
}

/// ★ v4.75.0：重排账号（分组）顺序 —— 打卡矩阵分组表头 / 角色名录账号卡
///   拖拽或 ↑↓ 后走这条落库。语义与 `reorder_characters` 同宗：
///   提交完整新序、序号从 1 开始、幂等；细则见 `core::account::reorder_accounts`
///   （允许只提交当前筛选下可见的子集，后端会把其余账号接尾补齐）。
/// 新增 / 更新账号（分组）。id=None 新建、Some 更新。本体在 core::account::upsert_account。
#[tauri::command]
pub fn save_account(db: State<Db>, req: crate::core::account::UpsertAccount) -> Result<i64, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    crate::core::account::upsert_account(&conn, &req)
}

/// 删除账号（分组）及其名下角色 / 观测 / 场次等。本体在 core::account::delete_account。
#[tauri::command]
pub fn delete_account(db: State<Db>, id: i64) -> Result<(), String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    crate::core::account::delete_account(&conn, id)
}

#[tauri::command]
pub fn reorder_accounts(db: State<Db>, game_id: i64, ids: Vec<i64>) -> Result<usize, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    crate::core::account::reorder_accounts(&conn, game_id, &ids)
}

/// ★ v4.76.1 (P1-2)：把某游戏下全部账号顺序恢复默认（sort_order 复位 0）。
///   与 reorder_accounts 互补：reorder 是「排可见子集+接尾」，restore 是
///   「全量回默认」，确保被当前筛选隐藏的账号也一起复位，不再残留手动序。
#[tauri::command]
pub fn restore_account_order(db: State<Db>, game_id: i64) -> Result<usize, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    crate::core::account::restore_account_order(&conn, game_id)
}

/// ★ v4.76.2 (A)：某游戏（或全部，`game_id<=0`）下每个账号在 `[from, to]` 区间的任务完成率汇总。
///   只读聚合 `account_health_daily`，用于周报/月报的「分账号周期完成率」；无数据则 rate=0，绝不编造。
#[tauri::command]
pub fn account_completion_period(
    db: State<Db>,
    game_id: i64,
    from: String,
    to: String,
) -> Result<Vec<crate::core::account::AccountPeriodCompletion>, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    crate::core::account::account_completion_period(&conn, game_id, &from, &to)
}

// ══════════════════════════════════════════════════════════════════════
// v4.94.0 副本运行策略：长期策略改档 + 本周手动覆盖
// ══════════════════════════════════════════════════════════════════════

use serde::Deserialize;

/// 改一条副本的长期运行策略
#[derive(Debug, Deserialize)]
pub struct SetRunPolicyReq {
    pub template_id: i64,
    /// always | quota_driven | yieldless
    pub mode: String,
    pub priority: Option<i64>,
    /// 为什么这样设（"确认 S4 不再产银两袋"…），留白也行但建议填 —— 三个月后你会忘记
    pub reason: Option<String>,
}

#[tauri::command]
pub fn set_task_run_policy(db: State<Db>, req: SetRunPolicyReq) -> Result<(), String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    crate::core::run_policy::set_run_policy(
        &conn,
        req.template_id,
        &req.mode,
        req.priority,
        req.reason.as_deref(),
    )
}

/// 「本周仍要打」/ 取消覆盖
#[derive(Debug, Deserialize)]
pub struct SetTaskOverrideReq {
    pub template_id: i64,
    pub character_id: i64,
    pub cycle_key: String,
    /// true = 本周仍要打（取消自动跳过）；false = 交回自动策略
    pub enable: bool,
}

#[tauri::command]
pub fn set_task_override(db: State<Db>, req: SetTaskOverrideReq) -> Result<(), String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    // ★ account_id 由角色反查，不信前端传的：
    //   覆盖行的唯一索引含 account_id，前端传错就会写进另一个账号的名下
    //   —— 那种错不会报错，只会让"我给 A 号开的覆盖"悄悄落到 B 号上。
    let account_id: i64 = conn
        .query_row(
            "SELECT account_id FROM characters WHERE id=?1",
            rusqlite::params![req.character_id],
            |r| r.get(0),
        )
        .map_err(|_| format!("角色不存在: {}", req.character_id))?;
    crate::core::run_policy::set_override(
        &conn,
        req.template_id,
        req.character_id,
        account_id,
        &req.cycle_key,
        req.enable,
    )
}
