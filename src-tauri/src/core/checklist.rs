// 今日打卡 —— 106 个角色 × 今日任务的完成矩阵
//
// ⚠️ 纯查询，不做任何游戏探测。
//
// ★ 为什么需要这个模块：
//   「日程排班」给你一张**该做什么**的清单，但它不告诉你**做完了没有**。
//   对 106 个角色来说，每天最烦的一件事其实是：
//     "到底还有哪几个号没刷？"
//   靠记忆是靠不住的，靠翻排班表要一个个对。
//   这个模块把「角色 × 任务」摊成一张矩阵，谁没做一眼就看见。
//
// ★ 一个刻意的设计：矩阵只列**有角色**的组合。
//   角色级任务（completion_scope='character'）才进矩阵。账号级任务
//   （completion_scope='account'）在角色名录里找不到对应的人，混进来会变成
//   一堆无法勾选的幽灵行，所以单独走 `account_level` 字段返回，不在矩阵里出现。
//
// ★ v4.49.3：上面"账号级任务单独返回"这句以前是**一句空话** ——
//   因为"哪些模板算账号级"从来没有被声明过，只能靠
//   "有没有一条 character_id IS NULL 的完成记录"反推，而那是循环定义：
//   没打过卡 → 区块里看不到 → 打不了卡 → 永远没打过卡。
//   现在判定改为读模板自己的 `completion_scope`（见 0034 迁移），
//   并且账号级清单**按账号展开**（一行 = 一个账号 × 一条账号级任务）。
//   真实库取证与取舍写在 migrations/0034_task_completion_scope.sql 顶部。

use rusqlite::Connection;
use serde::Serialize;
use serde_json;

/// 单个任务模板的「本周期次数上限」视图（从 `limits_json` 提取）。
///
/// ★ 为什么只取 `scope='character'` 且 `period == 当前周期` 的那一条：
///   打卡矩阵每行是一个**角色**，所以只有「角色级 + 本周期」的上限对矩阵有意义。
///   账号级上限（如银两袋周池，已另走 `quota_status`）和别的周期的上限，
///   丢进来只会让列头显示一串无关的"限 N 次"，反而误导。
///
/// ★ 与 `quota_status` 的区别（刻意两条路径）：
///   - `quota_status` 是**跨副本共享**的池（银两袋每周 10 个），按单角色口径汇总；
///   - 这里是**单任务自身**的官方次数上限（百花劫煞每周 1 次、风云事件每周 10 次…），
///     直接来自任务模板的 `limits_json`，不做任何跨任务聚合。
#[derive(Debug, Clone, Serialize)]
pub struct TaskLimitView {
    pub scope: String,
    pub period: String,
    /// 本周期最多可领取次数；None = 官方未公布上限（如困难本"周限次"次数未定）
    pub max: Option<i64>,
    /// 计数单位（"次" / "个" / "活跃度点"…），用于列头文案
    pub unit: Option<String>,
    pub confidence: String,
    pub note: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct CheckCell {
    pub template_id: i64,
    pub done: bool,
    /// ★ v4.73.0：本周期该角色这条任务记了几次（默认 1）。
    ///
    /// 存在的理由：唯一索引 (模板, 账号, 角色, 周期键) 决定一周期只有一行，
    /// 而烽行险道每周 10 次、用户实际打 3 次 —— 没有这个字段，
    /// 矩阵对「周限 N 次」任务只能显示 1/N，做了 3 次也显示「已领 1/10」。
    /// 旧行（v4.73.0 之前录入）没有该列 → DEFAULT 1 = 1 次，行为零变化。
    pub runs: i64,
    /// ★ v4.94.0：本周期这条为什么被跳过（None = 不跳过）。
    ///   `pool_exhausted` = 银两袋池已打满、继续打也不再产出；
    ///   `no_yield`       = 已确认不再产出银两袋（run_mode='yieldless'）。
    ///   🔴 它是**派生状态**（每周期现算），不落 `task_completions`——
    ///      写进完成记录会被 `quota_status` 当成"真打过一次"计入池消耗。
    pub skip_reason: Option<String>,
    /// ★ v4.94.0：用户是否手动覆盖过（"本周仍要打"）。
    ///   有覆盖 → 即便池满或 yieldless 也不跳过，且只在本周期生效。
    pub manual: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct CheckRow {
    pub character_id: i64,
    pub character_name: String,
    pub account_id: i64,
    pub account_label: String,
    /// 与 headlines 一一对应：done = 该角色这项本周期已完成；runs = 记了几次
    pub cells: Vec<CheckCell>,
    pub done_count: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct AccountLevelTask {
    pub template_id: i64,
    pub name: String,
    /// ★ v4.49.3：账号级任务的完成是**按账号**记的（task_completions.account_id
    ///   是 NOT NULL），所以必须带上账号。此前这个结构体没有账号字段 ——
    ///   前端拿到的东西根本不够打卡：既不知道这条要记给谁，
    ///   也无法把"账号 A 做了"和"账号 B 没做"分开念。
    pub account_id: i64,
    pub account_label: String,
    pub done: bool,
}

/// 列头（一条模板 = 一个可独立完成/独立不做的动作）
#[derive(Debug, Clone, Serialize)]
pub struct Checklist {
    /// 列头（任务名），顺序与每行的 cells 一致
    pub headlines: Vec<String>,
    pub template_ids: Vec<i64>,
    /// ★ v4.0.0：与 headlines **等长**的分栏键，一一对应。
    ///   为什么另开一个数组而不是把 headlines 改成对象数组：
    ///   headlines 被前端当成 string[] 用了十几处（列宽测量、tooltip、批量提示…），
    ///   改类型会牵动一片；而"等长平行数组"这个约定本项目已经用过
    ///   （cells 与 headlines 等长），加一条同构的守卫比改类型安全得多。
    pub headline_categories: Vec<Option<String>>,
    /// ★ v4.71.0：与 headlines **等长**的「本任务本周期次数上限」视图。
    ///   取 `limits_json` 里 `scope='character'` 且 `period == 当前周期` 的那一条。
    ///   None = 该任务本周期没有角色级次数上限（纯"打了没"记录）。
    ///   前端据此在列头显示「周限 N 次」、在单元格显示「已领 (1/N)」，
    ///   把"百花劫煞每周仅首通有奖励"这类官方约束**如实呈现**，而不是一个普通 ✓。
    pub headline_limits: Vec<Option<TaskLimitView>>,
    /// ★ v4.94.0：与 headlines **等长的运行策略档**（always / quota_driven / yieldless）。
    ///   沿用 headline_categories / headline_limits 的「等长平行数组」约定：
    ///   改 headlines 的类型会牵动前端十几处用法，加一条同构数组最安全。
    ///   None = 老库没设过（等价于 always）。
    pub headline_run_modes: Vec<Option<String>>,
    pub rows: Vec<CheckRow>,
    pub account_level: Vec<AccountLevelTask>,
    pub cycle_key: String,
    /// ★ v4.94.0：本周策略执行小结（自动跳过多少、手动覆盖多少）。
    ///   放在这里而不是单独开一个 IPC：矩阵已经把每个格子算过一遍了，
    ///   再开一条命令各算一套就必然出现"两处计数不一致"。
    pub policy: crate::core::run_policy::PolicySummary,
}

/// 周限配额池的实时状态（跨副本共享）
#[derive(Debug, Clone, Serialize)]
pub struct QuotaStatus {
    pub code: String,
    pub name: String,
    pub unit: String,
    pub weekly_cap: i64,
    /// 本周已消耗（**单角色口径**：本周消耗最多的那个角色的值）
    pub used: i64,
    /// 全账号本周合计（供用户对照，不参与 exhausted 判断）
    pub used_total: i64,
    /// 本周有多少个角色在这个池里拿过东西
    pub characters_hit: i64,
    /// 是否已打满 —— 打满后**其余副本不再产出**
    pub exhausted: bool,
    pub source_url: Option<String>,
    pub verified_at: Option<String>,
    pub confidence: String,
    pub note: Option<String>,
    /// 逐条贡献明细，供前端展开查看"是谁吃掉的"
    pub members: Vec<QuotaMember>,
}

#[derive(Debug, Clone, Serialize)]
pub struct QuotaMember {
    pub template_id: i64,
    pub task_code: String,
    pub name: String,
    pub units_per_run: i64,
    /// 本周有几个角色在这条动作上打过卡
    pub hits: i64,
    pub consumed: i64,
}


/// 取某游戏在指定周期键下的完成矩阵
/// 合法周期。★ 用于校验入参：拼错必须明确报错，
///   否则 SQL 会查出空集，前端显示"全部刷完了"——那是最糟的假象。
pub const CYCLES: [&str; 4] = ["daily", "weekly", "monthly", "seasonal"];

pub fn is_valid_cycle(c: &str) -> bool {
    CYCLES.contains(&c)
}

/// ★ v4.49.4：周期拼错的错误文案**只有这一份**。
///
/// 原先它内联在 `build_checklist` 里，本轮 `core::readiness` 也要校验周期。
/// 让它俩各写一遍，就会出现「两边文案不一致时谁都对」的第二处真源 ——
/// 用户看到的报错取决于他先撞上哪个入口，排查时却只会盯着改过的那一个。
pub fn cycle_err(c: &str) -> String {
    format!("未知周期: {}（只能是 {}）", c, CYCLES.join(" / "))
}

/// ★ v4.71.0：从任务模板的 `limits_json` 里取出「角色级 + 本周期」那一条上限视图。
///
/// `limits_json` 形态：`[{"scope":"character","period":"weekly","max":1,"unit":"次",
/// confidence":"official","note":"..."}, ...]`
/// 只认 `scope='character'` 且 `period == 当前周期` 的那条 —— 账号级上限（银两袋周池）
/// 另走 `quota_status`，别的周期上限对本周期矩阵无意义，直接忽略。
/// 找不到或解析失败 → 返回 None（该任务本周期无角色级次数上限，前端按普通 ✓ 渲染）。
/// ★ v4.71.0：从 limits_json 解析「本任务本周期角色级次数上限」。
/// ★ v4.73.0：改为 pub —— `ipc::task::list_tasks` 的 TaskView 也要用它
///   （完成弹窗要知道「这条本周上限几次」才能显示次数输入框），
///   两处各写一套解析就是两处真源。
pub fn extract_char_limit(limits_json: &Option<String>, cycle: &str) -> Option<TaskLimitView> {
    let raw = limits_json.as_ref()?;
    let arr = serde_json::from_str::<serde_json::Value>(raw).ok()?;
    let arr = arr.as_array()?;
    for item in arr {
        let scope = item.get("scope").and_then(|v| v.as_str()).unwrap_or("");
        let period = item.get("period").and_then(|v| v.as_str()).unwrap_or("");
        if scope == "character" && period == cycle {
            let max = item.get("max").and_then(|v| v.as_i64());
            let unit = item
                .get("unit")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string());
            let confidence = item
                .get("confidence")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let note = item
                .get("note")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string());
            return Some(TaskLimitView {
                scope: scope.to_string(),
                period: period.to_string(),
                max,
                unit,
                confidence,
                note,
            });
        }
    }
    None
}

pub fn build_checklist(
    conn: &Connection,
    game_id: i64,
    cycle: &str,
    cycle_key: &str,
) -> Result<Checklist, String> {
    if !is_valid_cycle(cycle) {
        return Err(cycle_err(cycle));
    }

    // 1. 列头：该游戏**该周期**的任务模板（顺序 = 用户在模板页拖出来的顺序）
    //    ★ 之前这里硬编码 cycle='daily'，导致周常/月常任务永远打不了卡。
    //    ★ v4.74.4：原先 `ORDER BY id`（按入库先后）—— 用户想把常用的列挪到前面
    //      除了改代码没有第二条路。现在顺序由用户在模板页拖拽维护，
    //      且**排序键与 core/template.rs 共用同一个常量** —— 各写一套就会出现
    //      「管理页排好的顺序，矩阵里是另一套」，所以这里不许手写第二份。
    //
    //      其余的过滤条件（下面这些）一个都不能少：
    //      ★ 必须过滤 archived_at：否则用户在「任务模板」里归档了某个任务，
    //        打卡矩阵仍会显示这一列，而且去不掉 —— 用户会以为"归档没生效"。
    //      ★ v4.49.3：还必须排除 completion_scope='account' 的模板。
    //        矩阵的每一行是一个**角色**，而账号级任务记的是"这个账号做了没" ——
    //        让它留在列头，同一个动作会被按 39 个角色各记一次，收益跟着乘 39。
    //        这不是理论风险：加这一列之前，账号级模板确实在矩阵里占着一列。
    //      ★ v4.71.0：额外取 `limits_json`，解析出「本任务本周期角色级次数上限」，
    //        供前端在列头显示「周限 N 次」、单元格显示「已领 (1/N)」。
    //        （百花劫煞 weekly/max:1 这类官方约束此前完全没呈现给用户。）
    //      ★ v4.94.0：再取 `run_mode` 与 `quota_pool_code` —— 前者决定这一列
    //        「池满了还做不做 / 确认不产银两袋就默认收起」，后者决定它吃的是哪个池。
    //        两者都在同一条 SQL 里取，与 headlines 同一次查询 → 顺序天然一致，
    //        绝不允许"再查一次表然后按下标对上"（下标对不上就是列错位）。
    let tpl_sql = format!(
        "SELECT id, name, category, limits_json, run_mode, quota_pool_code FROM task_templates
          WHERE game_id = ?1 AND cycle = ?2 AND archived_at IS NULL
            AND completion_scope = 'character'
          ORDER BY {}",
        crate::core::template::TEMPLATE_SORT_KEY
    );
    let mut hs = conn
        .prepare(&tpl_sql)
        .map_err(|e| e.to_string())?;
    let tpls: Vec<(i64, String, Option<String>, Option<String>, Option<String>, Option<String>)> = hs
        .query_map(rusqlite::params![game_id, cycle], |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get(2)?,
                r.get::<_, Option<String>>(3)?,
                r.get::<_, Option<String>>(4)?,
                r.get::<_, Option<String>>(5)?,
            ))
        })
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;

    let template_ids: Vec<i64> = tpls.iter().map(|t| t.0).collect();
    let headlines: Vec<String> = tpls.iter().map(|t| t.1.clone()).collect();
    // ★ 与 headlines 等长，顺序严格一致（cells 也按 template_ids 生成，三者同源）
    let headline_categories: Vec<Option<String>> = tpls.iter().map(|t| t.2.clone()).collect();
    // ★ v4.71.0：与 headlines 等长的「本周期角色级次数上限」视图。
    //   取 limits_json 里 scope='character' 且 period==当前周期 的那一条；
    //   其余条目（账号级池 / 异周期）过滤掉，避免列头出现无关"限 N 次"。
    let headline_limits: Vec<Option<TaskLimitView>> = tpls
        .iter()
        .map(|t| extract_char_limit(&t.3, cycle))
        .collect();
    // ★ v4.94.0：与 headlines 等长的运行策略档。
    //   库里存了非法值时退回 None（前端按 always 渲染），
    //   **不把非法值原样透出去** —— 前端拿到乱值只能靠猜，猜错就是"该打的没显示"。
    let headline_run_modes: Vec<Option<String>> = tpls
        .iter()
        .map(|t| match t.4.as_deref() {
            Some(m) if crate::core::run_policy::is_valid_run_mode(m) => Some(m.to_string()),
            _ => None,
        })
        .collect();

    // 2. 行：该游戏下所有角色
    //    ★ v4.73.3：排序与「角色名录」共用同一套键（ipc::character.rs
    //      的 list_characters 用的是同一对常量）。原来是这里的
    //      `a.label, ch.name` 与名录的 `a.label, ch.is_main DESC, ch.name`
    //      两套口径 —— 同一批角色在两个页面顺序不同，就是"名称排序混乱"的根因。
    //      sort_order 由用户在名录里拖拽/上移下移维护（reorder_characters 落库）。
    //      `sort_order = 0` 是「还没排过」的哨兵，整体排最后、内部按 id，
    //      所以新角色天然落在末尾，任何 INSERT 路径都不需要特殊处理。
    //      `ch.id` 只作同值兜底，保证顺序确定。
    //    ★ v4.75.0：账号（分组）顺序也改为用户可调（accounts.sort_order，
    //      reorder_accounts 落库）—— 分组表头可拖拽/↑↓，与角色行同一套引擎。
    //      排序键统一引用 core::account 的两个常量，别处再抄一份就会分裂。
    let mut rs = conn
        .prepare(&format!(
            "SELECT ch.id, ch.name, a.id, a.label
               FROM characters ch
               JOIN accounts a ON a.id = ch.account_id
              WHERE a.game_id = ?1
              ORDER BY {}, {}",
            crate::core::account::ACCOUNT_SORT_KEY,
            crate::core::account::CHARACTER_SORT_KEY,
        ))
        .map_err(|e| e.to_string())?;
    let chars: Vec<(i64, String, i64, String)> = rs
        .query_map(rusqlite::params![game_id], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
        })
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;

    // 3. 已完成集合：一次性捞回，避免 N×M 次查询
    //    106 角色 × 10 模板 = 1060 次查询太慢，一次 WHERE IN 搞定
    //    ★ v4.73.0：value 从 bool 变成「这一行记了几次」（runs，默认 1）——
    //      矩阵单元格要显示 N/10，不能只知「打过没」。
    let mut done: std::collections::HashMap<(i64, i64), i64> = std::collections::HashMap::new();
    if !template_ids.is_empty() {
        // 构造占位符 ?1,?2,...
        let ph: Vec<String> = (0..template_ids.len())
            .map(|i| format!("?{}", i + 1))
            .collect();
        let sql = format!(
            "SELECT template_id, character_id, COALESCE(runs, 1) FROM task_completions
              WHERE cycle_key = ?{} AND character_id IS NOT NULL
                AND template_id IN ({})",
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
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, i64>(2)?,
                ))
            })
            .map_err(|e| e.to_string())?;
        for r in rows {
            let (t, c, n) = r.map_err(|e| e.to_string())?;
            done.insert((t, c), n);
        }
    }

    // ══ v4.94.0：策略三件套（只在本次调用里算一遍，rows 与 policy 共用同一份结果）══
    //
    // 🔴 为什么这里必须复用 `quota_status()` 而不是自己 SUM 一遍：
    //   池"打没打满"已经在 quota_status 里定义过一次（单角色口径的 max），
    //   前端池进度条读的就是它。这里若另写一条 SQL，只要口径差一点点，
    //   就会出现"进度条说 10/10 打满、矩阵却显示还能打"——同一件事两处说法。
    let modes = crate::core::run_policy::load_run_policy(conn, &template_ids).unwrap_or_default();
    let (exhausted, quota_ok) = crate::core::run_policy::exhausted_pools(conn, game_id);
    let overrides =
        crate::core::run_policy::load_overrides(conn, &template_ids, cycle_key).unwrap_or_default();

    let rows: Vec<CheckRow> = chars
        .into_iter()
        .map(|(cid, cname, aid, alabel)| {
            let cells: Vec<CheckCell> = template_ids
                .iter()
                .map(|t| {
                    let runs = done.get(&(*t, cid)).copied().unwrap_or(0);
                    let is_done = runs > 0;
                    let manual = overrides.contains(&(*t, cid));
                    let (mode, pool) = modes
                        .get(t)
                        .cloned()
                        .unwrap_or_else(|| (crate::core::run_policy::RUN_MODE_ALWAYS.to_string(), None));
                    // ★ 优先级：已完成 > 手动覆盖 > 自动跳过（见 run_policy::skip_reason_for）
                    let skip_reason = crate::core::run_policy::skip_reason_for(
                        is_done, manual, &mode, &pool, &exhausted,
                    );
                    CheckCell {
                        template_id: *t,
                        done: is_done,
                        runs,
                        skip_reason,
                        manual,
                    }
                })
                .collect();
            let done_count = cells.iter().filter(|c| c.done).count() as i64;
            CheckRow {
                character_id: cid,
                character_name: cname,
                account_id: aid,
                account_label: alabel,
                cells,
                done_count,
            }
        })
        .collect();

    // 4. 账号级日常（不绑角色）
    // ★ v2.13.1 修复：原来 t.cycle = ?2 —— 一是把周期和周期键比错了（永远是空集），
    //   二是 SQL 最大占位符只到 ?2，而下面绑了 3 个参数，
    //   rusqlite 直接报 InvalidParameterCount → today_checklist【必然失败】，
    //   前端永远弹「加载打卡数据失败」。改为 t.cycle = ?3 后占位符与参数对齐。
    //
    // ★★★ v4.49.3 重写（这一版修的是"整个区块永远不存在"）★★★
    //   旧 SQL 的 WHERE 里挂着这一句：
    //     AND EXISTS(SELECT 1 FROM task_completions x
    //                  WHERE x.template_id = t.id AND x.character_id IS NULL)
    //   读作"这条模板**曾经**被以账号级身份打过一次，才列出来"。
    //   而这个区块存在的唯一目的，就是让用户能把账号级任务打上卡 ——
    //   它自己把自己锁死了：
    //     没打过卡 → 区块里不列出 → 打不了卡 → 永远没打过卡 → 区块永远空。
    //   真实库取证（2026-10-05）：task_completions 0 行 ⇒ 该区块恒为空，
    //   连标题 `账号级日常（不绑角色）` 都不渲染（前端 length > 0 才渲染）。
    //   这不叫"功能没做好"，叫"功能从不发生"，而且不报错、测试全绿。
    //
    //   现在改为读模板自己的声明 completion_scope='account'，并按**账号**展开。
    //   为什么要按账号展开：完成记录是按账号落的（account_id NOT NULL），
    //   "账号 A 做了 / 账号 B 没做"必须能分开念 —— 旧 SQL 的 done 判定
    //   既不筛账号也不筛周期键以外的任何东西，等于把"某个账号做过"
    //   冒充成"全账号都做完了"。
    let mut as_ = conn
        .prepare(&format!(
            "SELECT a.id, a.label, t.id, t.name,
                    EXISTS(SELECT 1 FROM task_completions tc
                            WHERE tc.template_id = t.id AND tc.account_id = a.id
                              AND tc.cycle_key = ?2 AND tc.character_id IS NULL) AS done
               FROM accounts a
               JOIN task_templates t ON t.game_id = a.game_id
              WHERE a.game_id = ?1 AND t.cycle = ?3 AND t.archived_at IS NULL
                AND t.completion_scope = 'account'
              ORDER BY {}, t.id",
            crate::core::account::ACCOUNT_SORT_KEY,
        ))
        .map_err(|e| e.to_string())?;
    let account_level: Vec<AccountLevelTask> = as_
        .query_map(rusqlite::params![game_id, cycle_key, cycle], |r| {
            Ok(AccountLevelTask {
                account_id: r.get(0)?,
                account_label: r.get(1)?,
                template_id: r.get(2)?,
                name: r.get(3)?,
                done: r.get::<_, i64>(4)? > 0,
            })
        })
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;

    // ══ v4.94.0：本周策略执行小结（与上面格子用同一份 skip_reason，不另算）══
    //
    // ★ 为什么在这里算而不是另开 IPC：矩阵已经把每个格子判过一遍了，
    //   再开一条命令重算一遍，两处只要有一点口径差异就会"界面说跳过 5 条、
    //   日志说跳过 6 条"。同源计算是唯一的防呆办法。
    let mut skipped_pool = 0i64;
    let mut skipped_yieldless = 0i64;
    let mut manual_count = 0i64;
    let mut manual_seen: std::collections::HashSet<i64> = std::collections::HashSet::new();
    let mut manual_items: Vec<String> = Vec::new();
    for r in &rows {
        for (i, c) in r.cells.iter().enumerate() {
            match c.skip_reason.as_deref() {
                Some(crate::core::run_policy::SKIP_POOL_EXHAUSTED) => skipped_pool += 1,
                Some(crate::core::run_policy::SKIP_NO_YIELD) => skipped_yieldless += 1,
                _ => {}
            }
            if c.manual {
                manual_count += 1;
                // 明细按**副本**去重（18 个角色都覆盖同一条副本，只列一次名字），
                // 上限 20 条，超出的只留计数 —— 明细的作用是"知道覆盖了哪些副本"，
                // 不是把 106×N 个格子全铺出来。
                if manual_seen.insert(c.template_id) && manual_items.len() < 20 {
                    if let Some(name) = headlines.get(i) {
                        manual_items.push(name.clone());
                    }
                }
            }
        }
    }
    let policy = crate::core::run_policy::PolicySummary {
        exhausted_pools: exhausted.into_iter().collect(),
        skipped_pool,
        skipped_yieldless,
        manual_count,
        manual_items,
        // ★ 池状态取不到时，上面的跳过数**不可信**，界面必须显示"取不到"而不是 0
        quota_unavailable: !quota_ok,
    };

    Ok(Checklist {
        headlines,
        template_ids,
        headline_categories,
        headline_limits,
        headline_run_modes,
        rows,
        account_level,
        cycle_key: cycle_key.to_string(),
        policy,
    })
}

// ══════════════════════════════════════════════════════════════════════
// 周限配额池（v4.0.0）—— 跨副本共享
// ══════════════════════════════════════════════════════════════════════
//
// ★ 为什么必须有这一层：
//   官方微博 7/8 原文「大型银两袋（开启后获取 10000 银两，**每周可获取 10 次**）」——
//   这个 10 是所有产出该袋的副本**合计**的上限，不是单副本上限。
//   用户原话：「打满后其余副本不再产出」。
//   上一版把它写进**每一条**副本的 limits_json 里，
//   结果软件表达出来的是"每个副本各自 10 次" —— 池子的语义被摊平成了 N 个上限，
//   "打满后不再产出"这件事在界面上完全无法体现。
//
// ★ 口径说明（不写清楚就会变成下一个 bug）：
//   官方只说了"每周 10 次"，**没说是按角色还是按账号**。
//   掉落是个人宝箱 → 本软件按**单角色**口径显示（更保守：宁可显示"你没打满"，
//   也不要显示"你打满了"却其实还能拿）。
//   同时把全账号合计一并返回，供用户自己对照。

/// 一个周期窗口：当前周的「周期键集合」（周键 + 日键，两种周期都覆盖到）。
///
/// ★ 为什么要把日键也带上：池是**周**上限，但池里的动作既有 daily（5 人普通本）
///   也有 weekly（困难本 / 动态困难）。只比一个 cycle_key 会漏掉一半动作 ——
///   用户周三打了 3 个普通本，进度条纹丝不动，他会以为软件坏了。
///
/// ★ v4.3.0：窗口起点改由**重置规则**决定（有周规则 → 按规则的星期几+时刻；
///   无规则 → 周一，与既有行为完全一致）。否则池按周一~周日算、而周期按周三07:30换，
///   两者会对不上（同一件事两处口径）。
///
/// ★ v4.75.0：同周期可配多条规则后分两种口径：
///   · **单规则/无规则** → 旧行为逐字节不变：规则感知周键 + 7 个日键（日期格式）；
///   · **多规则** → 每个重置点各自成一个周期（键 = 周期起点 `YYYY-MM-DD@HH:MM`），
///     键集合 = 与「最近 7 天」有重叠的所有周期（含跨越窗口起点的那个）。
///     这正是多重置点游戏（如 DNF 周本 周一/二/四/六）下"本周消耗"的诚实口径：
///     周期变短了，7 天里滚过多个周期，就该按周期算，不能拿一个 ISO 周硬套。
pub fn week_window(conn: &Connection, game_id: i64, at_ms: i64) -> Vec<String> {
    use crate::core::completion::{cycle_key_at, load_reset_rules};
    use chrono::{DateTime, Datelike, Duration, FixedOffset, NaiveTime, Utc};
    const TZ_SECS: i32 = 8 * 3600; // 与 completion 保持同一时区口径
    let tz = FixedOffset::east_opt(TZ_SECS).expect("UTC+8 是合法偏移");
    let dt = DateTime::<Utc>::from_timestamp_millis(at_ms)
        .unwrap_or_else(Utc::now)
        .with_timezone(&tz);

    let weekly = load_reset_rules(conn, game_id, "weekly");
    let daily = load_reset_rules(conn, game_id, "daily");

    let mut out: Vec<String> = Vec::new();

    // ── 周键 ──
    if weekly.len() > 1 {
        out.extend(period_keys_in_window(&weekly, at_ms, 7));
    } else {
        out.push(cycle_key_at("weekly", at_ms, &weekly));
    }

    // ── 日键 ──
    if daily.len() > 1 {
        out.extend(period_keys_in_window(&daily, at_ms, 7));
    } else {
        // 旧行为：7 个日键（日期格式）。窗口起点：单周规则 → 规则的星期几+时刻；
        // 无规则 → 周一（与 v4.3.0 之前完全一致）。
        let rule = weekly.first();
        let start_date = match (
            rule.and_then(|r| r.reset_weekday),
            rule
                .and_then(|r| r.reset_time.as_deref())
                .and_then(|s| NaiveTime::parse_from_str(s, "%H:%M").ok()),
        ) {
            (Some(wd), Some(t)) if (1..=7).contains(&wd) => {
                let mut d = dt.date_naive();
                if dt.time() < t {
                    d -= Duration::days(1);
                }
                let mut back = d.weekday().num_days_from_monday() as i64 + 1 - wd;
                if back < 0 {
                    back += 7;
                }
                d - Duration::days(back)
            }
            _ => dt.date_naive() - Duration::days(dt.weekday().num_days_from_monday() as i64),
        };
        for i in 0..7 {
            out.push((start_date + Duration::days(i)).format("%Y-%m-%d").to_string());
        }
    }
    out
}

/// 多规则下，与「最近 `days` 天」有重叠的所有周期的键（升序去重）。
///
/// 算法：收集 `[at-(days+8)d, at]` 内全部重置点（daily 每天、weekly 按星期几），
/// 排序后取「下一个重置点仍 > 窗口起点」的点 —— 它的周期与窗口有重叠。
/// 最后一个点（下一个重置在未来）必然入选。
fn period_keys_in_window(rules: &[crate::core::completion::ResetRule], at_ms: i64, days: i64) -> Vec<String> {
    use chrono::{DateTime, Datelike, Duration, FixedOffset, NaiveTime, TimeZone, Utc};
    const DAY_MS: i64 = 86_400_000;
    let tz = FixedOffset::east_opt(8 * 3600).expect("UTC+8 是合法偏移");
    let at = DateTime::<Utc>::from_timestamp_millis(at_ms)
        .unwrap_or_else(Utc::now)
        .with_timezone(&tz);
    let from = at_ms - (days + 8) * DAY_MS;
    let window_start = at_ms - days * DAY_MS;

    let mut points: Vec<i64> = Vec::new();
    for r in rules {
        let Some(t) = r
            .reset_time
            .as_deref()
            .and_then(|s| NaiveTime::parse_from_str(s, "%H:%M").ok())
        else {
            continue;
        };
        let mut d = at.date_naive() - Duration::days(days + 8);
        let end = at.date_naive();
        while d <= end {
            let hit = match r.reset_weekday {
                Some(wd) => (1..=7).contains(&wd) && d.weekday().num_days_from_monday() as i64 + 1 == wd,
                None => true, // daily 规则：每天都算
            };
            if hit {
                if let Some(dt) = tz.from_local_datetime(&d.and_time(t)).single() {
                    let ts = dt.timestamp_millis();
                    if ts <= at_ms && ts >= from {
                        points.push(ts);
                    }
                }
            }
            d += Duration::days(1);
        }
    }
    points.sort_unstable();
    points.dedup();

    let mut out = Vec::new();
    for (i, p) in points.iter().enumerate() {
        let next = points.get(i + 1).copied().unwrap_or(i64::MAX);
        if next > window_start {
            if let Some(dt) = DateTime::<Utc>::from_timestamp_millis(*p) {
                out.push(dt.with_timezone(&tz).format("%Y-%m-%d@%H:%M").to_string());
            }
        }
    }
    out
}

/// 取某游戏的周限配额池状态（本周）
pub fn quota_status(conn: &Connection, game_id: i64) -> Result<Vec<QuotaStatus>, String> {
    // 池定义
    let mut ps = conn
        .prepare(
            "SELECT code, name, unit, weekly_cap, source_url, verified_at, confidence, note
               FROM quota_pools WHERE game_id = ?1 ORDER BY code",
        )
        .map_err(|e| e.to_string())?;
    let pools: Vec<(String, String, String, i64, Option<String>, Option<String>, String, Option<String>)> = ps
        .query_map(rusqlite::params![game_id], |r| {
            Ok((
                r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?,
                r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?,
            ))
        })
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;

    // 本周的周期键集合（周键 + 7 个日键），两种周期都覆盖到
    // （week_window 内部按单/多规则分口径，多规则时键是周期起点时刻）
    let keys: Vec<String> = week_window(conn, game_id, now_ms());

    let mut out = Vec::new();
    for (code, name, unit, cap, src, verified, conf, note) in pools {
        // ① 逐角色合计 → 单角色最高 / 全账号合计 / 有几个角色动过
        //    ★ v4.73.0：乘 COALESCE(tc.runs, 1) —— 一次记录可代表多次通关
        //      （如 3 次困难本 = 6 个大型银两袋）。旧口径只数行数，
        //      用户把 3 次合成一条记时会少算 2/3，池的进度条随之说谎。
        let sql1 = format!(
            "SELECT tc.character_id, SUM(COALESCE(t.quota_units_per_run, 0) * COALESCE(tc.runs, 1))
               FROM task_completions tc
               JOIN task_templates t ON t.id = tc.template_id
              WHERE t.game_id = ?1 AND t.quota_pool_code = ?2
                AND t.archived_at IS NULL AND tc.character_id IS NOT NULL
                AND tc.cycle_key IN ({})
              GROUP BY tc.character_id",
            placeholders(3, keys.len())
        );
        let mut s1 = conn.prepare(&sql1).map_err(|e| e.to_string())?;
        let mut prms: Vec<rusqlite::types::Value> = vec![
            rusqlite::types::Value::Integer(game_id),
            rusqlite::types::Value::Text(code.clone()),
        ];
        prms.extend(keys.iter().cloned().map(rusqlite::types::Value::Text));
        let per_char: Vec<i64> = s1
            .query_map(rusqlite::params_from_iter(prms), |r| r.get::<_, i64>(1))
            .map_err(|e| e.to_string())?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?;

        let used = per_char.iter().copied().max().unwrap_or(0);
        let used_total: i64 = per_char.iter().sum();
        let characters_hit = per_char.len() as i64;

        // ② 逐条动作的贡献（"是谁吃掉的"）
        //    ★ v4.73.0：hits 从 COUNT(tc.id) 改成 SUM(runs) ——
        //      一条 runs=3 的记录就是 3 次动作，明细里也要说 3，不说 1。
        //    ⚠️ 必须写 `COALESCE(SUM(tc.runs), 0)` 而不能写
        //      `SUM(COALESCE(tc.runs, 1))`：后者在 LEFT JOIN **未命中**的行上
        //      把 NULL 算成 1（COALESCE 先生效），于是"没打过卡的模板"也变成
        //      hits=1、consumed=units×1 —— 守卫测试实测：14 个空模板 × 1 + 5 = 19，
        //      池的已用量还是 5，两处口径当场分叉。SUM 本身忽略 NULL，外层再兜 0。
        let sql2 = format!(
            "SELECT t.id, t.task_code, t.name, COALESCE(t.quota_units_per_run, 0),
                    COALESCE(SUM(tc.runs), 0)
               FROM task_templates t
               LEFT JOIN task_completions tc ON tc.template_id = t.id
                    AND tc.character_id IS NOT NULL
                    AND tc.cycle_key IN ({})
              WHERE t.game_id = ?1 AND t.quota_pool_code = ?2 AND t.archived_at IS NULL
              GROUP BY t.id, t.task_code, t.name, t.quota_units_per_run
              ORDER BY t.id",
            placeholders(3, keys.len())
        );
        let mut s2 = conn.prepare(&sql2).map_err(|e| e.to_string())?;
        let mut prms2: Vec<rusqlite::types::Value> = vec![
            rusqlite::types::Value::Integer(game_id),
            rusqlite::types::Value::Text(code.clone()),
        ];
        prms2.extend(keys.iter().cloned().map(rusqlite::types::Value::Text));
        let members: Vec<QuotaMember> = s2
            .query_map(rusqlite::params_from_iter(prms2), |r| {
                let per: i64 = r.get(3)?;
                // 左侧连接可能给 NULL（没有完成记录的模板也列出来）→ 0
                let hits: i64 = r.get::<_, Option<i64>>(4)?.unwrap_or(0);
                Ok(QuotaMember {
                    template_id: r.get(0)?,
                    task_code: r.get(1)?,
                    name: r.get(2)?,
                    units_per_run: per,
                    hits,
                    consumed: per * hits,
                })
            })
            .map_err(|e| e.to_string())?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?;

        out.push(QuotaStatus {
            code,
            name,
            unit,
            weekly_cap: cap,
            used,
            used_total,
            characters_hit,
            exhausted: used >= cap,
            source_url: src,
            verified_at: verified,
            confidence: conf,
            note,
            members,
        });
    }
    Ok(out)
}

/// 生成 `?3,?4,...` 这样的占位符串（keys 从第 3 个参数开始）
fn placeholders(first: usize, n: usize) -> String {
    (first..first + n)
        .map(|i| format!("?{}", i))
        .collect::<Vec<_>>()
        .join(",")
}

/// 撤销今日某角色某项任务的完成记录。
/// ★ 为什么只删"今日"：打卡页只关心当天。误删历史记录会污染滚动均值的样本，
///   所以这里用 cycle_key 精确限定，绝不做"按 template 全删"。
pub fn undo_completion(
    conn: &Connection,
    template_id: i64,
    character_id: i64,
    cycle_key: &str,
) -> Result<usize, String> {
    let n = conn
        .execute(
            "DELETE FROM task_completions
              WHERE template_id = ?1 AND character_id = ?2 AND cycle_key = ?3",
            rusqlite::params![template_id, character_id, cycle_key],
        )
        .map_err(|e| e.to_string())?;
    Ok(n)
}

pub fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cells_align_with_headlines() {
        // cells 长度必须等于 headlines 长度，否则前端取列会错位
        // （这是最容易出的 bug：两处排序不一致 → 勾选显示到别人头上）
        let headlines = vec!["A".to_string(), "B".to_string()];
        let ids = vec![1i64, 2i64];
        let mut set = std::collections::HashMap::new();
        set.insert((1i64, 10i64), 3i64); // 模板1 记了 3 次
        let cells: Vec<CheckCell> = ids
            .iter()
            .map(|t| {
                let runs = set.get(&(*t, 10)).copied().unwrap_or(0);
                CheckCell {
                    template_id: *t,
                    done: runs > 0,
                    runs,
                    skip_reason: None,
                    manual: false,
                }
            })
            .collect();
        assert_eq!(cells.len(), headlines.len());
        assert!(cells[0].done);
        assert_eq!(cells[0].runs, 3);
        assert!(!cells[1].done);
        assert_eq!(cells[1].runs, 0);
    }

    #[test]
    fn empty_templates_gives_empty_cells() {
        let ids: Vec<i64> = vec![];
        let cells: Vec<CheckCell> = ids
            .iter()
            .map(|t| CheckCell {
                template_id: *t,
                done: false,
                runs: 0,
                skip_reason: None,
                manual: false,
            })
            .collect();
        assert!(cells.is_empty(), "没有模板时不该产出任何列");
    }

    /// ★ v4.0.0：headline_categories 必须与 headlines **严格等长**。
    ///
    /// 前端按 `headline_categories[i]` 决定第 i 列属于哪一栏。
    /// 一旦两处长度不一致（哪怕只差一个），分栏会整体错位 ——
    /// 「幻月归心劫 · 5人困难」跑到「普通本」栏下面，
    /// 而用户看到的不是报错，是"分类分错了"。这与 cells 错位是同一族缺陷，
    /// 所以用同一种方式钉住：把"等长"变成断言，而不是靠人记住。
    #[test]
    fn headline_categories必须与headlines等长() {
        let c = Connection::open_in_memory().unwrap();
        crate::data::migrate::run(&c).unwrap();
        let gid: i64 = c
            .query_row("SELECT id FROM games WHERE code='zsx'", [], |r| r.get(0))
            .unwrap();
        for cyc in ["daily", "weekly", "monthly", "seasonal"] {
            let cl = build_checklist(&c, gid, cyc, &cycle_key_for_test(cyc)).unwrap();
            assert_eq!(
                cl.headline_categories.len(),
                cl.headlines.len(),
                "{} 周期：headline_categories 与 headlines 长度不一致 → 前端分栏会整体错位",
                cyc
            );
            assert_eq!(cl.template_ids.len(), cl.headlines.len());
        }
    }

    /// ★ v4.71.0：headline_limits 必须与 headlines 严格等长，
    ///   且百花劫煞(weekly)能正确从 limits_json 解析出「角色级周限 1 次」。
    ///
    /// 这条守的是 #311 的根因：limits_json 已落库，但 build_checklist 不读它、
    /// 前端不展示 → 用户看不到"本周限 1 次/已领 1/N"。
    /// 一旦这里断了，列头周限会错位或与 headlines 不等长。
    #[test]
    fn headline_limits等长且百花劫煞周限为1() {
        let c = Connection::open_in_memory().unwrap();
        crate::data::migrate::run(&c).unwrap();
        let gid: i64 = c
            .query_row("SELECT id FROM games WHERE code='zsx'", [], |r| r.get(0))
            .unwrap();
        for cyc in ["daily", "weekly", "monthly", "seasonal"] {
            let cl = build_checklist(&c, gid, cyc, &cycle_key_for_test(cyc)).unwrap();
            assert_eq!(
                cl.headline_limits.len(),
                cl.headlines.len(),
                "{} 周期：headline_limits 与 headlines 长度不一致 → 列头周限会错位",
                cyc
            );
        }
        // 周常矩阵应含「百花劫煞 · 周常」，且其本周期角色级上限 = 1 次
        let wk = build_checklist(&c, gid, "weekly", &cycle_key_for_test("weekly")).unwrap();
        let idx = wk
            .headlines
            .iter()
            .position(|h| h.contains("百花劫煞"))
            .expect("周常列头应包含「百花劫煞 · 周常」");
        let lim = wk
            .headline_limits[idx]
            .as_ref()
            .expect("百花劫煞应有角色级周限视图");
        assert_eq!(lim.scope, "character");
        assert_eq!(lim.period, "weekly");
        assert_eq!(lim.max, Some(1), "百花劫煞每周仅限 1 次领取（官方+用户实测）");
        assert_eq!(lim.unit.as_deref(), Some("次"));
    }

    fn cycle_key_for_test(cyc: &str) -> String {
        crate::core::completion::cycle_key_calendar(cyc, now_ms())
    }

    /// ★ v4.0.0：配额池「跨副本共享」的核心断言 ——
    ///   同一个池下，daily（普通本）与 weekly（困难本）的完成都要计入**同一周**的消耗。
    ///
    /// 这条守的是最容易漏的一半：只比一个 cycle_key 的话，
    /// 用户周三打了 3 个普通本，进度条纹丝不动 —— 他会以为软件坏了。
    #[test]
    fn 配额池把同一个ISO周内的每日与每周完成一起算() {
        let c = Connection::open_in_memory().unwrap();
        crate::data::migrate::run(&c).unwrap();
        let gid: i64 = c
            .query_row("SELECT id FROM games WHERE code='zsx'", [], |r| r.get(0))
            .unwrap();

        let q = quota_status(&c, gid).unwrap();
        assert_eq!(q.len(), 1, "应恰好有 1 个池（大型银两袋 · 1万）");
        assert_eq!(q[0].weekly_cap, 10);
        assert_eq!(q[0].used, 0, "没有任何完成记录时用量必须是 0");
        assert!(!q[0].exhausted);

        // 取一个角色当挂载点
        let (cid, aid): (i64, i64) = c
            .query_row(
                "SELECT ch.id, ch.account_id FROM characters ch
                   JOIN accounts a ON a.id = ch.account_id
                  WHERE a.game_id = ?1 ORDER BY ch.id LIMIT 1",
                rusqlite::params![gid],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();

        // ★ v4.17.0 修：周键必须取自 `week_window`，不能自己用 ISO 日历周算。
        //   实测踩到（2026-09-28 周一凌晨）：ISO 周在周一翻页，但诛仙的周常重置
        //   不在周一 —— `week_window` 给出的游戏周键还是上一周，而日历周键已经是新的，
        //   两者错开 → 插入的 weekly 完成一条都匹配不上，本断言每个周一必红。
        //   这不是生产代码的 bug（生产一直用 week_window，口径自洽），
        //   是这条测试抄了另一套口径。测试必须与生产同源。
        // ★★ v4.24.0 再修一次同源问题（这次是**日键**）：
        //   原来这里写的是 cycle_key_calendar("daily", now_ms())，
        //   而生产 quota_status 用的是**规则感知**的日键（诛仙 06:00 重置）。
        //   于是每天 00:00 ~ 06:00 之间两者错开：日历日已经翻页，游戏日还是昨天
        //   → 插入的 daily 完成匹配不上 → used 得 4 而不是 5，**这段时间内必红**。
        //   （与上面 v4.17.0 修的周键是同一类病：测试抄了另一套口径。
        //    那个是周一必红，这个是每天凌晨必红，白天跑不出来所以一直没被发现。）
        //   cycle_key_calendar 只作兜底/测试，**造周期键必须走 cycle_key_for**。
        let day = crate::core::completion::cycle_key_for(&c, gid, "daily", now_ms());
        let wk = week_window(&c, gid, now_ms())
            .into_iter()
            .find(|k| !k.contains('@'))
            .expect("周键集合必须含规则感知周键");

        // 一次困难本（2 个）+ 一次动态困难（2 个）+ 一次普通本（1 个）= 5
        let picks: [(&str, &str, i64); 3] = [
            ("zsx_w_5r_huanyue", &wk, 2),
            ("zsx_w_dt_lingzun", &wk, 2),
            ("zsx_d_5n_huanyue", &day, 1),
        ];
        for (i, (code, key, _)) in picks.iter().enumerate() {
            c.execute(
                "INSERT INTO task_completions
                   (uuid, template_id, account_id, character_id, cycle_key, completed_at,
                    fill_source, fill_confidence, is_draft, outputs_json, created_at)
                 SELECT ?1, t.id, ?2, ?3, ?4, 0, 'manual', 'observed', 0, '[]', 0
                   FROM task_templates t WHERE t.task_code = ?5",
                rusqlite::params![format!("test-q-{}", i), aid, cid, key, code],
            )
            .unwrap();
        }

        let q2 = quota_status(&c, gid).unwrap();
        assert_eq!(
            q2[0].used, 5,
            "困难本 2 + 动态困难 2 + 普通本 1 = 5；\
             若得 4 说明每日口径的完成没被算进来，若得 2 说明只算了 weekly —— \
             「打满后其余副本不再产出」就变成了假的"
        );
        assert_eq!(q2[0].used_total, 5);
        assert_eq!(q2[0].characters_hit, 1);
        assert!(!q2[0].exhausted, "5 < 10，不该显示打满");
        assert_eq!(
            q2[0].members.iter().map(|m| m.consumed).sum::<i64>(),
            5,
            "逐条明细之和必须等于池的已用量（两处不一致说明有一处口径错了）"
        );

        // 补到打满：再加 3 个**不同**的困难副本（每个 2 个）= 6 → 共 11 ≥ 10 → 打满
        //   ⚠️ 必须换副本：idx_completion_unique 是
        //   (template_id, account_id, character_id, cycle_key) 唯一 ——
        //   同一角色同一周同一个副本只能有一条记录。
        for (i, code) in ["zsx_w_5r_zhanhen", "zsx_w_5r_huta", "zsx_w_5r_xueling"]
            .iter()
            .enumerate()
        {
            c.execute(
                "INSERT INTO task_completions
                   (uuid, template_id, account_id, character_id, cycle_key, completed_at,
                    fill_source, fill_confidence, is_draft, outputs_json, created_at)
                 SELECT ?1, t.id, ?2, ?3, ?4, 0, 'manual', 'observed', 0, '[]', 0
                   FROM task_templates t WHERE t.task_code = ?5",
                rusqlite::params![format!("test-q-x{}", i), aid, cid, wk, code],
            )
            .unwrap();
        }
        let q3 = quota_status(&c, gid).unwrap();
        assert_eq!(q3[0].used, 11, "2×4 + 2 + 1 = 11");
        assert!(
            q3[0].exhausted,
            "超过 weekly_cap(10) 必须置 exhausted —— 用户要的就是『打满后其余副本不再产出』可见"
        );
    }

    // ══════════════════════════════════════════════════════════════════
    // ★ v4.49.3：账号级任务的守卫
    //
    // 这三条钉的是同一件事的三个面：**账号级任务以前根本不存在**。
    //   ① 它不出现在 account_level 里（循环依赖导致区块恒空）
    //   ② 它却出现在矩阵列头里（同一个动作被按角色记 N 次）
    //   ③ 它的完成状态无法按账号分开念（结构体里压根没有账号字段）
    // 三条都是"不报错、测试全绿、功能从不发生"那一族。
    // ══════════════════════════════════════════════════════════════════

    const ACCT_TPL: &str = "测试-每日签到（账号级）";

    /// 造一条账号级模板，返回其 id。
    fn insert_account_level_template(c: &Connection, gid: i64) -> i64 {
        c.execute(
            "INSERT INTO task_templates
               (uuid, game_id, task_code, name, cycle, reset_confidence, confidence,
                is_official_task, version_locked, completion_scope, created_at, updated_at)
             VALUES ('t-4493-acct', ?1, 'u-4493-acct', ?2, 'daily',
                     'unconfirmed', 'unconfirmed', 0, 0, 'account', 0, 0)",
            rusqlite::params![gid, ACCT_TPL],
        )
        .unwrap();
        c.last_insert_rowid()
    }

    /// ① 零完成记录时也必须列出来。
    ///
    /// 旧实现靠 `EXISTS(... task_completions ... character_id IS NULL)` 反推
    /// "哪些模板是账号级" —— 只有**已经被打过一次卡**的模板才会出现。
    /// 于是"要用这个区块打卡"与"这个区块有内容"互为前提，谁也先发生不了。
    /// 真实库取证（2026-10-05）：task_completions 0 行 ⇒ 区块恒为空、连标题都不渲染。
    ///
    /// 红验证方式：把 `completion_scope = 'account'` 换回那句 EXISTS，本例必红。
    #[test]
    fn 账号级模板在零完成记录时也出现在账号级清单里() {
        let c = Connection::open_in_memory().unwrap();
        crate::data::migrate::run(&c).unwrap();
        let gid: i64 = c
            .query_row("SELECT id FROM games WHERE code='zsx'", [], |r| r.get(0))
            .unwrap();
        let key = cycle_key_for_test("daily");

        let n_accounts: i64 = c
            .query_row(
                "SELECT COUNT(*) FROM accounts WHERE game_id=?1",
                rusqlite::params![gid],
                |r| r.get(0),
            )
            .unwrap();
        assert!(n_accounts > 0, "前置条件：这款游戏得有账号");

        let before = build_checklist(&c, gid, "daily", &key).unwrap();
        assert!(
            before.account_level.iter().all(|x| x.name != ACCT_TPL),
            "前置条件：此时库里还没有这条模板"
        );

        insert_account_level_template(&c, gid);
        let after = build_checklist(&c, gid, "daily", &key).unwrap();
        let mine: Vec<_> = after.account_level.iter().filter(|x| x.name == ACCT_TPL).collect();

        assert_eq!(
            mine.len(),
            n_accounts as usize,
            "账号级模板必须按账号展开（一行一个账号）。若得 0：那是'靠完成记录反推'的\
             循环依赖回来了 —— 区块会永远是空的，而这正是本版要修的东西。\
             若得 1：那说明没按账号展开，'账号A做了'会被冒充成'全账号都做完了'"
        );
        assert!(
            mine.iter().all(|x| !x.done),
            "零完成记录时 done 必须是 false —— 不许把'没打过'画成'打过了'"
        );
        assert!(
            mine.iter().all(|x| x.account_id > 0 && !x.account_label.is_empty()),
            "每条账号级项都要能说清自己属于哪个账号 —— 否则前端拿到的数据不够打卡"
        );
    }

    /// ② 账号级模板**不进矩阵列头**。
    ///
    /// 矩阵的每一行是一个角色。账号级任务记的是"这个账号做了没"，
    /// 留在列头会让同一个动作被按 39 个角色各记一次，收益跟着乘 39。
    ///
    /// 同时断言"角色级模板仍在" —— 否则把过滤写成"什么都不返回"也能骗过这条。
    #[test]
    fn 账号级模板不进打卡矩阵的列头() {
        let c = Connection::open_in_memory().unwrap();
        crate::data::migrate::run(&c).unwrap();
        let gid: i64 = c
            .query_row("SELECT id FROM games WHERE code='zsx'", [], |r| r.get(0))
            .unwrap();
        let key = cycle_key_for_test("daily");

        let before = build_checklist(&c, gid, "daily", &key).unwrap();
        assert!(
            !before.headlines.is_empty(),
            "前置条件：诛仙的每日角色级模板不该是空的"
        );
        let sample = before.headlines[0].clone();

        insert_account_level_template(&c, gid);
        let after = build_checklist(&c, gid, "daily", &key).unwrap();

        assert!(
            !after.headlines.iter().any(|h| h == ACCT_TPL),
            "账号级模板必须从矩阵列头里排除掉，否则同一个动作会被每个角色各记一次"
        );
        assert!(
            after.headlines.iter().any(|h| h == &sample),
            "排除账号级 ≠ 清空列头：角色级模板必须原样还在"
        );
        assert_eq!(
            after.headlines.len(),
            before.headlines.len(),
            "加一条账号级模板不该改变矩阵列数"
        );
    }

    /// ③ 完成状态按账号分开念，且周期键不同不串。
    ///
    /// 旧 SQL 的 done 判定既不筛账号、也不筛周期以外的维度，
    /// 等于把"某个账号做过"冒充成"全账号都做完了"。
    #[test]
    fn 账号级完成状态按账号分开念() {
        let c = Connection::open_in_memory().unwrap();
        crate::data::migrate::run(&c).unwrap();
        let gid: i64 = c
            .query_row("SELECT id FROM games WHERE code='zsx'", [], |r| r.get(0))
            .unwrap();
        let key = cycle_key_for_test("daily");

        let accounts: Vec<(i64, String)> = {
            let mut st = c
                .prepare("SELECT id, label FROM accounts WHERE game_id=?1 ORDER BY label")
                .unwrap();
            let v = st
                .query_map(rusqlite::params![gid], |r| {
                    Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?))
                })
                .unwrap()
                .collect::<Result<Vec<_>, _>>()
                .unwrap();
            v
        };
        assert!(accounts.len() >= 2, "前置条件：需要至少两个账号才能验'分开念'");

        let tpl = insert_account_level_template(&c, gid);

        // 只给**第一个**账号记一次（character_id 必须为 NULL = 账号级）
        c.execute(
            "INSERT INTO task_completions
               (uuid, template_id, account_id, character_id, cycle_key, completed_at,
                fill_source, fill_confidence, is_draft, outputs_json, created_at)
             VALUES ('c-4493-acct', ?1, ?2, NULL, ?3, 0, 'manual', 'observed', 0, '[]', 0)",
            rusqlite::params![tpl, accounts[0].0, key],
        )
        .unwrap();

        let cl = build_checklist(&c, gid, "daily", &key).unwrap();
        let done_of = |aid: i64| {
            cl.account_level
                .iter()
                .find(|x| x.template_id == tpl && x.account_id == aid)
                .map(|x| x.done)
                .unwrap()
        };
        assert!(done_of(accounts[0].0), "记过账的那个账号必须是已完成");
        assert!(
            !done_of(accounts[1].0),
            "没记过账的账号必须是未完成 —— 若这里也是 true，\
             说明完成状态没按账号区分，打卡页会把一个账号的进度冒充成全账号的"
        );

        // 换一个周期键：同一个账号也不该是已完成（状态不许跨周期串）
        let other_key = format!("{}x", key);
        let cl2 = build_checklist(&c, gid, "daily", &other_key).unwrap();
        assert!(
            cl2.account_level
                .iter()
                .filter(|x| x.template_id == tpl)
                .all(|x| !x.done),
            "换周期键后必须全部回到未完成 —— 否则昨天的打卡会显示成今天已打"
        );
    }

    // ══════════════════════════════════════════════════════════════════
    // ★ v4.73.0：烽行险道「每周 10 次」守卫 + runs 透出 + 配额池按 runs 累计
    //
    // 根因（两层，本版修）：
    //   ① zsx.json 从来没有烽行险道模板 → 矩阵里没有这一列
    //      （用户看到的"每周 10 次打卡栏消失"）；
    //   ② 即使有模板，二元完成模型 + 写死 1/N 显示 → 打 3 次也显示
    //      「已领 1/10」，且第 2、3 次被 already_recorded 静默跳过。
    // 下面三条把两层的修复都钉住：模板在库、上限 10、runs 透出、配额池按 runs 累计。
    // ══════════════════════════════════════════════════════════════════

    /// ① 烽行险道必须出现在周常矩阵列头，且角色级周限 = 10 次。
    ///
    /// 这条守"打卡栏消失"的数据层根因：模板不在库里 → 矩阵永远没有这一列，
    /// 前端再对也渲染不出来。红验证方式：把 zsx.json 里的 zsx_w_fengxing 删掉
    /// 再重生成种子，本例必红。
    #[test]
    fn 烽行险道在周常矩阵且周限10次() {
        let c = Connection::open_in_memory().unwrap();
        crate::data::migrate::run(&c).unwrap();
        let gid: i64 = c
            .query_row("SELECT id FROM games WHERE code='zsx'", [], |r| r.get(0))
            .unwrap();
        let wk = build_checklist(&c, gid, "weekly", &cycle_key_for_test("weekly")).unwrap();

        let idx = wk
            .headlines
            .iter()
            .position(|h| h.contains("烽行险道"))
            .expect("周常矩阵必须包含「烽行险道 · 阵营押镖」列 —— 缺它就是用户说的「每周 10 次打卡栏消失」");
        let lim = wk.headline_limits[idx]
            .as_ref()
            .expect("烽行险道应有角色级周限视图（官方口径：每周 10 次）");
        assert_eq!(lim.scope, "character");
        assert_eq!(lim.period, "weekly");
        assert_eq!(lim.max, Some(10), "官方 S4 公告：每周 10 次押镖");
        assert_eq!(lim.unit.as_deref(), Some("次"));
        let note = lim.note.as_deref().unwrap_or("");
        assert!(
            note.contains("前 3 次"),
            "上限说明必须保留「前 3 次有额外奖励」—— 这是激励用户打满 10 次的关键信息"
        );
    }

    /// ② runs 透出：一条 runs=3 的完成记录，矩阵必须显示 3/10 而不是 1/10。
    ///
    /// 这条守显示层根因：二元模型下"打了 3 次"与"打了 1 次"是同一张脸。
    /// 红验证方式：把 build_checklist 的 COALESCE(runs,1) 改回常量 1，本例必红。
    #[test]
    fn CheckCell透出runs次数() {
        let c = Connection::open_in_memory().unwrap();
        crate::data::migrate::run(&c).unwrap();
        let gid: i64 = c
            .query_row("SELECT id FROM games WHERE code='zsx'", [], |r| r.get(0))
            .unwrap();
        let key = cycle_key_for_test("weekly");
        let (cid, aid): (i64, i64) = c
            .query_row(
                "SELECT ch.id, ch.account_id FROM characters ch
                   JOIN accounts a ON a.id = ch.account_id
                  WHERE a.game_id = ?1 ORDER BY ch.id LIMIT 1",
                rusqlite::params![gid],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();

        // 烽行险道记 3 次（用户实际打法：前 3 次有额外奖励，往后价值低于时间成本）
        c.execute(
            "INSERT INTO task_completions
               (uuid, template_id, account_id, character_id, cycle_key, completed_at,
                fill_source, fill_confidence, is_draft, outputs_json, runs, created_at)
             SELECT 'test-runs-3', t.id, ?1, ?2, ?3, 0, 'manual', 'observed', 0, '[]', 3, 0
               FROM task_templates t WHERE t.task_code = 'zsx_w_fengxing'",
            rusqlite::params![aid, cid, key],
        )
        .unwrap();

        let wk = build_checklist(&c, gid, "weekly", &key).unwrap();
        let idx = wk
            .headlines
            .iter()
            .position(|h| h.contains("烽行险道"))
            .expect("前置条件：烽行险道应在列头");
        let row = wk
            .rows
            .iter()
            .find(|r| r.character_id == cid)
            .expect("挂载角色应在矩阵行里");
        let cell = &row.cells[idx];
        assert!(cell.done, "记过就必须是已完成");
        assert_eq!(
            cell.runs, 3,
            "记了 3 次就必须透出 3 —— 显示成 1 就是「界面在说谎」：\
             用户打了 3 回，软件说只打了 1 回"
        );
    }

    /// ★ v4.73.1：星历截图里明确存在的周常，必须在矩阵里**各有各的列**。
    ///
    /// 与烽行险道同一类根因（模板缺失 = 矩阵根本没有这一列），v4.73.0 只补了
    /// 烽行险道一条，本轮把星轨清单里其余缺失的周常一并补齐，并用一条
    /// 表驱动断言钉住 —— 以后谁从 `data/tasks/zsx.json` 删掉任一条，这里立刻红，
    /// 而不是等用户发现「那个任务的打卡栏又没了」。
    ///
    /// ⚠️ 表驱动而不是逐条手写：手写 7 条几乎一样的断言，第 8 条就容易漏写，
    ///    而漏写的那条恰好不会被发现（守卫对它失明）。
    #[test]
    fn 星历周常必须在矩阵里各有各的列() {
        let c = Connection::open_in_memory().unwrap();
        crate::data::migrate::run(&c).unwrap();
        let gid: i64 = c
            .query_row("SELECT id FROM games WHERE code='zsx'", [], |r| r.get(0))
            .unwrap();
        let wk = build_checklist(&c, gid, "weekly", &cycle_key_for_test("weekly")).unwrap();

        // (task_code, 列头关键字, 分类, 角色级周限)
        // ★ v4.73.2：原 7 条 → 19 条（补入「问道试龙」竞技 11 条 + 仙府演武收益 1 条）。
        //   ⚠️ 关键字必须**能唯一定位**：同一玩法的「参与 / 胜利」是两条独立任务，
        //      只用玩法名会 position() 命中第一条、后一条静默漏测，故把限定词写进关键字。
        let cases: [(&str, &str, &str, Option<i64>); 19] = [
            ("zsx_w_fengxing", "烽行险道", "field", Some(10)),
            ("zsx_w_bangpai_league", "帮派联赛", "guild", Some(1)),
            ("zsx_w_tianxu", "天墟秘境", "dungeon_weekly", Some(1)),
            ("zsx_w_boguan_solo", "博观洞天 · 单人", "dungeon_weekly", Some(1)),
            ("zsx_w_boguan_duo", "博观洞天 · 双人", "dungeon_weekly", Some(1)),
            ("zsx_w_xunzhen5", "寻珍", "field", Some(1)),
            ("zsx_w_muyefengyao", "暮野封妖", "field", Some(1)),
            // 问道试龙（竞技）· v4.73.2
            ("zsx_w_luanwu", "乱武纷争", "pvp", Some(1)),
            ("zsx_w_hongjun", "鸿钧之战", "pvp", Some(1)),
            ("zsx_w_huangchui_join", "荒陲争锋 · 参与", "pvp", Some(1)),
            ("zsx_w_huangchui_win", "荒陲争锋 · 胜利", "pvp", Some(1)),
            ("zsx_w_tianxi_bailian", "天玺百炼", "pvp", Some(1)),
            ("zsx_w_zhenying_join", "阵营战场 · 参与", "pvp", Some(1)),
            ("zsx_w_zhenying_win", "阵营战场 · 获胜", "pvp", Some(1)),
            ("zsx_w_longxiang_join", "龙骧竞斗 · 参与", "pvp", Some(1)),
            ("zsx_w_longxiang_win", "龙骧竞斗 · 胜利", "pvp", Some(1)),
            ("zsx_w_qiongge_join", "琼阁百战 · 参与", "pvp", Some(1)),
            ("zsx_w_qiongge_win", "琼阁百战 · 胜利", "pvp", Some(1)),
            // 仙府演武收益（日常养成栏里的周常）· v4.73.2
            ("zsx_w_xianfu_income", "仙府演武", "daily_life", Some(1)),
        ];
        for (code, kw, cat, max) in cases {
            let idx = wk
                .headlines
                .iter()
                .position(|h| h.contains(kw))
                .unwrap_or_else(|| {
                    panic!("周常矩阵必须有「{kw}」这一列（{code}）—— 缺列就是用户说的「打卡栏消失」")
                });
            assert_eq!(
                wk.headline_categories[idx].as_deref(),
                Some(cat),
                "{} 的分类应为 {}（分栏错位会让任务出现在错误的栏目下）",
                kw,
                cat
            );
            let lim = wk.headline_limits[idx]
                .as_ref()
                .unwrap_or_else(|| panic!("{} 应有角色级周限视图", kw));
            assert_eq!(lim.max, max, "{} 的角色级周限", kw);
        }
    }

    /// ★ v4.73.2：星历「浮生闲趣」星轨里的八条**生产日常**，必须在日常矩阵里各有各的列。
    ///
    /// 这八条曾经差点被建成周常：截图上的进度是「0/3」，肉眼很像「每周做 3 次」。
    /// 重读原图才发现行首图标是**绿色菱形（日）**而不是紫圈「周」—— 是日常。
    /// 分类同理：它们不是副本、不是竞技，归 `daily_life`（日常养成）。
    ///
    /// ⚠️ 为什么单独一条测试而不是并进上面那条：上面那条查的是 `weekly` 矩阵，
    ///    周期不同、列头不同，混在一起就只能测到一半。
    #[test]
    fn 星历生产日常必须在矩阵里各有各的列() {
        let c = Connection::open_in_memory().unwrap();
        crate::data::migrate::run(&c).unwrap();
        let gid: i64 = c
            .query_row("SELECT id FROM games WHERE code='zsx'", [], |r| r.get(0))
            .unwrap();
        let dy = build_checklist(&c, gid, "daily", &cycle_key_for_test("daily")).unwrap();

        // (task_code, 生产技能名)
        let cases: [(&str, &str); 8] = [
            ("zsx_d_diaoyu", "钓鱼"),
            ("zsx_d_caizhai", "采摘"),
            ("zsx_d_caikuang", "采矿"),
            ("zsx_d_duanzao", "锻造"),
            ("zsx_d_fengren", "缝纫"),
            ("zsx_d_lianyao", "炼药"),
            ("zsx_d_diaoke", "雕刻"),
            ("zsx_d_pengren", "烹饪"),
        ];
        for (code, kw) in cases {
            let idx = dy
                .headlines
                .iter()
                .position(|h| h.contains(kw))
                .unwrap_or_else(|| {
                    panic!("日常矩阵必须有「{kw}」这一列（{code}）—— 缺列就是用户说的「打卡栏消失」")
                });
            assert_eq!(
                dy.headline_categories[idx].as_deref(),
                Some("daily_life"),
                "{} 应归「日常养成」栏（生产技能不是副本、也不是竞技）",
                kw
            );
            let lim = dy.headline_limits[idx]
                .as_ref()
                .unwrap_or_else(|| panic!("{} 应有角色级日限视图", kw));
            assert_eq!(lim.max, Some(1), "{} 的角色级日限（每天领一次）", kw);
        }
    }

    /// ③ 配额池按 runs 累计：一次记 3 回（runs=3）必须算 3 份，不是 1 份。
    ///
    /// 这条修的是连带少算：旧模型一条记录恒算 1 份，用户一次记 3 回
    /// （或分 3 天记）→ 池的已用量少 2 份 → 「打满后其余副本不再产出」
    /// 的提示会晚一天多。红验证方式：把 sql1/sql2 的 *COALESCE(tc.runs,1)
    /// 删掉，本例必红。
    #[test]
    fn 配额池按runs累计() {
        let c = Connection::open_in_memory().unwrap();
        crate::data::migrate::run(&c).unwrap();
        let gid: i64 = c
            .query_row("SELECT id FROM games WHERE code='zsx'", [], |r| r.get(0))
            .unwrap();
        let (cid, aid): (i64, i64) = c
            .query_row(
                "SELECT ch.id, ch.account_id FROM characters ch
                   JOIN accounts a ON a.id = ch.account_id
                  WHERE a.game_id = ?1 ORDER BY ch.id LIMIT 1",
                rusqlite::params![gid],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        let wk = week_window(&c, gid, now_ms())
            .into_iter()
            .find(|k| !k.contains('@'))
            .expect("周键集合必须含规则感知周键");

        // 幻月归心劫（5人困难）每回 2 个袋；一次记 3 回 = 6 个袋
        c.execute(
            "INSERT INTO task_completions
               (uuid, template_id, account_id, character_id, cycle_key, completed_at,
                fill_source, fill_confidence, is_draft, outputs_json, runs, created_at)
             SELECT 'test-pool-runs-3', t.id, ?1, ?2, ?3, 0, 'manual', 'observed', 0, '[]', 3, 0
               FROM task_templates t WHERE t.task_code = 'zsx_w_5r_huanyue'",
            rusqlite::params![aid, cid, wk],
        )
        .unwrap();

        let q = quota_status(&c, gid).unwrap();
        assert_eq!(q.len(), 1);
        assert_eq!(
            q[0].used, 6,
            "每回 2 袋 × 3 回 = 6；若得 2 说明 runs 没进配额求和，池会少算 4 个袋"
        );
        assert_eq!(q[0].used_total, 6);
        assert_eq!(q[0].characters_hit, 1, "runs 是次数不是角色数：仍算 1 个角色");
    }
}
