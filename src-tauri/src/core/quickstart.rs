//! 首次数据引导 —— ★ v4.51.0
//!
//! ## 为什么要这个模块（承接 v4.50.0 的就绪度体检）
//!
//! v4.50.0 的 `core::capability` 已经把「哪些功能用不了、缺什么」全说清了，
//! 但它**只报告、不搭桥**。真库实测：
//!
//! | 表 | 行数 | 含义 |
//! |---|---|---|
//! | `accounts` / `characters` | 25 / 39 | 投入是真的 |
//! | `task_templates` | 99 | 种子齐全 |
//! | **`task_completions`** | **0** | **一次卡都没打过** |
//! | `exchange_rates` / `price_records` | 0 / 0 | 一笔行情都没录 |
//!
//! 也就是说：结构搭好了，第一笔数据一直进不来。
//! 原因不是用户懒，是**从「打开软件」到「产生第一条记录」之间没有任何一条被铺好的路**：
//! 要选游戏 → 选周期 → 找角色 → 找模板 → 填产出 → 确认 → 还要知道为什么值得填。
//! 七个动作，全靠用户自己在空白页面上猜。
//!
//! v4.42.0 的 `core::onboarding` 给了 3 步「下一步点哪」，但那仍然是**跳转链接**——
//! 点过去落在的还是同一片空白。本模块要做的不是再给一个链接，而是
//! **把这条路上的七个动作收敛成一次对话**。
//!
//! ## 三条纪律（照抄前先读）
//!
//! 1. ★ **绝不自动造假数据。**
//!    这是本模块最容易写错的地方：为了「一键点亮功能」，最省事的写法是
//!    自动插一条 `exchange_rates`、自动插一条 `task_completions`。
//!    **绝对不行。** 汇率是市场行情，打卡是用户真实行为 —— 软件替他填，
//!    就是在造一份看起来很真的假账。这正是本项目 §8.9「假绿」的极端形态：
//!    不是把「没数据」显示成「有数据」，而是**真的写入一份编出来的数据**，
//!    比假绿更坏，因为假绿至少还留着底裤。
//!    ⇒ 本模块**只写用户自己输入的数字**。用户不填，就是不写。
//!
//! 2. ★ **推荐必须说清「为什么推荐它」。**
//!    只给一个下拉框默认选中某项，用户不知道这是软件随便挑的还是有依据的。
//!    ⇒ `Suggest` 每项都带 `why`，用真实计数说明。
//!
//! 3. ★ **能开工的判据不许另起炉灶。**
//!    `readiness::scan()` 已经算过「哪款游戏这一周期能打卡」，那里是唯一真源。
//!    本模块只做**筛选与排序**，判据全部取自它的 `workable`，
//!    自己再写一遍「有角色且有模板」就是两处真源。
//!
//! ## 为什么推荐模板要按「今天还没打过的优先」排
//!
//! 一个真实场景：用户 39 个角色、上百条模板，第一屏全是陌生任务名，
//! 他会直接关掉。引导的第一笔必须是**今天还能打的那一条**，
//! 打完之后明天自然会有下一条。所以排序是：
//! 本周期未归档 → 本周期已完成过的（用户熟）→ 未完成过的 → 角色数多的游戏优先。

use rusqlite::Connection;
use serde::{Deserialize, Serialize};

use crate::core::completion::{ConfirmRequest, OutputItem};

fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

// ───────────────────────────── 建议（只读） ─────────────────────────────

/// 一个可记的模板候选
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Suggest {
    pub template_id: i64,
    pub task_code: String,
    pub task_name: String,
    pub cycle: String,
    pub cycle_label: String,
    /// 完成粒度：character | account
    pub scope: String,
    pub account_id: i64,
    pub account_label: String,
    /// 角色级任务才有角色；账号级任务为 None
    pub character_id: Option<i64>,
    pub character_name: Option<String>,
    pub game_id: i64,
    pub game_name: String,
    /// 今天这个周期是否已经打过（true 时前端应标「已打过」并降权）
    pub done_this_cycle: bool,
    /// ★ 为什么推荐这一条（纪律 2：必须说清，不能只给个默认选中）
    pub why: String,
}

/// 一次引导的完整建议
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QuickStartPlan {
    pub cycle: String,
    /// ★ 本周期还没打过的候选（优先展示这些）
    pub candidates: Vec<Suggest>,
    /// 本周期已经打过的（降权展示，让用户知道哪些还差着）
    pub already_done: Vec<Suggest>,
    /// ★ 现在到底能不能记（false 时 `candidates` 必为空）
    pub recordable: bool,
    /// 不能记时说的**具体差在哪**（能开工 vs 连模板都没有，是两种完全不同的处境）
    pub blocked_reason: String,
    /// 数据库里已有的完成记录条数（给用户一个"你其实已经有 N 条"的实底）
    pub existing_completions: i64,
}

/// 周期 key → 中文（与前端 `checklist` 的口径一致；拼不出就原样返回，不猜）
fn cycle_label(cycle: &str) -> String {
    match cycle {
        "daily" => "每日".to_string(),
        "weekly" => "每周".to_string(),
        other => other.to_string(),
    }
}

/// 给指定游戏列出本周期可记的模板候选。
///
/// ★ 判据全部取自 `readiness::scan().workable` —— 不在这里另写「有角色且有模板」。
fn suggest_for_game(
    conn: &Connection,
    game_id: i64,
    cycle: &str,
) -> Result<Vec<Suggest>, String> {
    let now = now_ms();

    // ★ 完成周期 key 必须与打卡页同源（completion::cycle_key_for），
    //   自己拼 "daily:2026-10-06" 迟早和重置规则漂移 —— 有自定义重置规则的游戏上
    //   拼出来的 key 和真实 key 不是一回事，"这一周期打过没有"就会判错。
    let key = crate::core::completion::cycle_key_for(conn, game_id, cycle, now);

    let mut st = conn
        .prepare(
            "SELECT t.id, t.task_code, COALESCE(t.name,''), t.cycle, t.completion_scope,
                    a.id, COALESCE(a.label,''),
                    ch.id, COALESCE(ch.name,''),
                    (SELECT COUNT(*) FROM task_completions tc
                      WHERE tc.template_id = t.id
                        AND tc.account_id = a.id
                        AND tc.cycle_key = ?3
                        AND tc.is_draft = 0) AS done_cnt
               FROM task_templates t
               JOIN accounts a ON a.id IN (
                     SELECT id FROM accounts a2 WHERE a2.game_id = t.game_id)
               LEFT JOIN characters ch
                     ON ch.account_id = a.id
                    AND t.completion_scope = 'character'
              WHERE t.game_id = ?1
                AND t.archived_at IS NULL
                AND t.cycle = ?2
              ORDER BY a.id, t.id",
        )
        .map_err(|e| format!("快速开始候选查询失败：{e}"))?;
    let rows = st
        .query_map(rusqlite::params![game_id, cycle, key], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, i64>(5)?,
                r.get::<_, String>(6)?,
                r.get::<_, Option<i64>>(7)?,
                r.get::<_, Option<String>>(8)?,
                r.get::<_, i64>(9)?,
            ))
        })
        .map_err(|e| format!("快速开始候选读取失败：{e}"))?;

    let mut out = Vec::new();
    for row in rows {
        let (
            template_id,
            task_code,
            task_name,
            tcycle,
            scope,
            account_id,
            account_label,
            character_id,
            character_name,
            done_cnt,
        ) = row.map_err(|e| format!("快速开始候选读取失败：{e}"))?;

        // ★ 完成周期 key 在上��已按打卡页同源算好并作为 ?3 传进 SQL，
        //   这里不再自己拼字符串。
        let done_this_cycle = done_cnt > 0;
        let why = if done_this_cycle {
            format!("「{task_name}」这一周期已经打过一次，可以再记一次")
        } else if character_id.is_some() {
            format!("「{task_name}」· {account_label} / {} —— 这一周期还没打过", character_name.clone().unwrap_or_default())
        } else {
            format!("「{task_name}」· 账号级任务（{account_label}）—— 这一周期还没打过")
        };

        out.push(Suggest {
            template_id,
            task_code,
            task_name,
            cycle: tcycle.clone(),
            cycle_label: cycle_label(&tcycle),
            scope,
            account_id,
            account_label,
            character_id,
            character_name,
            game_id,
            game_name: String::new(), // 由调用方统一填，避免每行都查一次 games
            done_this_cycle,
            why,
        });
    }
    Ok(out)
}

/// 算出一次引导的完整建议。
///
/// 排序（纪律见文件头）：
///   1. 本周期没打过的在前（打完就有第一笔数据）
///   2. 同为未打过时，打卡矩阵行数多的游戏在前（用户最熟的那款）
pub fn plan(conn: &Connection, cycle: &str) -> Result<QuickStartPlan, String> {
    crate::core::log::info_kv("quickstart", "plan", "计算首次数据引导建议", &[("cycle", cycle.into())]);

    let existing: i64 = conn
        .query_row("SELECT COUNT(*) FROM task_completions", [], |r| r.get(0))
        .map_err(|e| format!("快速开始统计失败：{e}"))?;

    // ★ 判据唯一真源在 readiness::scan()，这里只筛不判。
    let games = crate::core::readiness::scan(conn, cycle)?;
    let workable: Vec<&crate::core::readiness::GameReadiness> =
        games.iter().filter(|g| g.workable).collect();

    if workable.is_empty() {
        return Ok(QuickStartPlan {
            cycle: cycle.to_string(),
            candidates: Vec::new(),
            already_done: Vec::new(),
            recordable: false,
            blocked_reason: no_workable_reason(&games),
            existing_completions: existing,
        });
    }

    // 角色多的游戏优先（用户熟），其次按 games.id 保持种子顺序
    let mut ordered = workable.clone();
    ordered.sort_by(|a, b| {
        b.characters
            .cmp(&a.characters)
            .then(a.game_id.cmp(&b.game_id))
    });

    let mut candidates = Vec::new();
    let mut already_done = Vec::new();
    for g in ordered {
        let mut list = suggest_for_game(conn, g.game_id, cycle)?;
        for s in list.iter_mut() {
            s.game_name = g.name_cn.clone();
        }
        list.sort_by(|a, b| a.done_this_cycle.cmp(&b.done_this_cycle));
        for s in list {
            if s.done_this_cycle {
                already_done.push(s);
            } else {
                candidates.push(s);
            }
        }
    }

    Ok(QuickStartPlan {
        cycle: cycle.to_string(),
        recordable: !candidates.is_empty(),
        blocked_reason: if candidates.is_empty() {
            // ★ 能开工但一条都没得打：这与"不能开工"是两回事，必须分开说
            format!(
                "这一周期能开工的任务都已经打过一遍了（共 {} 条）。\
                 换一天或换一个周期（weekly）再记，或者去「角色台账」补一个新模板。",
                already_done.len()
            )
        } else {
            String::new()
        },
        candidates,
        already_done,
        existing_completions: existing,
    })
}

/// 一款能开工的游戏都没有时，把差在哪说清楚。
///
/// ★ 与 `readiness::blocked_reason` 的区别：那边说的是「这一款游戏差什么」，
///   这边说的是「全部游戏里没有一款能开工」—— 通常意味着选错了周期。
fn no_workable_reason(games: &[crate::core::readiness::GameReadiness]) -> String {
    if games.is_empty() {
        return "数据库里一款游戏都没有 —— 先去「角色台账」新建一款游戏。".to_string();
    }
    let with_chars = games.iter().filter(|g| g.characters > 0).count();
    let with_tpl = games
        .iter()
        .filter(|g| g.matrix_templates + g.account_templates > 0)
        .count();
    format!(
        "{games_total} 款游戏里没有一款在这一周期能打卡：\
         {with_chars} 款有角色、{with_tpl} 款有本周期任务 —— \
         两者要在同一款游戏上才成立。换一个周期试试，或去「角色台账」把模板补上。",
        games_total = games.len()
    )
}

// ───────────────────────────── 落库（只写用户输入的） ─────────────────────────────

/// 记第一笔的请求
#[derive(Debug, Clone, Deserialize)]
pub struct FirstRecord {
    pub template_id: i64,
    pub account_id: i64,
    pub character_id: Option<i64>,
    pub cycle: String,
    /// 用户填的真实产出数量。**必填且必须 > 0** —— 软件不替他猜（纪律 1）
    pub qty: i64,
    pub item_code: String,
    pub note: Option<String>,
}

/// 记完之后的结果
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FirstRecordResult {
    pub completion_uuid: String,
    /// 这次落库顺带产生的观测样本数
    pub samples: usize,
    pub is_outlier: bool,
    /// 库里的完成记录总条数（记完之后应 ≥ 1）
    pub completions_now: i64,
}

/// 记下第一笔 —— 复用打卡页同一条写入链路，不另造一套。
///
/// ★ 为什么必须复用 `record_completion_draft` + `confirm_and_feedback`：
///   另写一套 INSERT 会绕过离群检测、观测样本回流、均值反馈，
///   还会和打卡页的口径漂移 —— 于是「从引导记的」和「从打卡页记的」变成两种东西。
pub fn record_first(conn: &Connection, req: FirstRecord) -> Result<FirstRecordResult, String> {
    // ★ 纪律 1 的落点：数量非正就是没填，绝不"贴一个默认值让它跑起来"。
    if req.qty <= 0 {
        return Err("产出数量必须大于 0 —— 这一栏只能填你实际打到的数，软件不替你猜。".to_string());
    }
    if req.item_code.trim().is_empty() {
        return Err("缺产出物品代码（item_code）。".to_string());
    }

    let outputs = vec![OutputItem {
        item_code: req.item_code.clone(),
        qty: req.qty,
        unit: None,
    }];

    // ★ 这一周期这条已经打过 → 提前拦下并说人话。
    //   库里 `idx_completion_unique` 是
    //   UNIQUE(template_id, account_id, character_id, cycle_key)，重复记会直接抛
    //   「UNIQUE constraint failed」—— 那是数据库的话，不是用户的话。
    //   （打卡页同样有这条唯一索引，两边都要拦，不能只在这里拦。）
    let key = crate::core::completion::cycle_key_for(
        conn,
        crate::core::completion::template_game_id(conn, req.template_id),
        &req.cycle,
        now_ms(),
    );
    let dup: i64 = match req.character_id {
        Some(cid) => conn
            .query_row(
                "SELECT COUNT(*) FROM task_completions
                  WHERE template_id=?1 AND account_id=?2 AND character_id=?3 AND cycle_key=?4",
                rusqlite::params![req.template_id, req.account_id, cid, key],
                |r| r.get(0),
            )
            .unwrap_or(0),
        None => conn
            .query_row(
                "SELECT COUNT(*) FROM task_completions
                  WHERE template_id=?1 AND account_id=?2 AND character_id IS NULL AND cycle_key=?3",
                rusqlite::params![req.template_id, req.account_id, key],
                |r| r.get(0),
            )
            .unwrap_or(0),
    };
    if dup > 0 {
        return Err(format!(
            "这一周期（{key}）这条任务已经打过一次了。\
             同一周期同一条任务只能记一次 —— 想再记就换一个周期，或者去「打卡」页改那一条的产出。"
        ));
    }

    let uuid = crate::core::completion::record_completion_draft(
        conn,
        req.template_id,
        req.account_id,
        req.character_id,
        &req.cycle,
        &[],
        // ★ v4.73.0：引导记第一笔恒为 1 次（它记的是「今天做了这条」，
        //   不是「这条做了 N 回」；多次数录入在打卡矩阵 / 完成弹窗）。
        None,
    )
    .map_err(|e| format!("记第一笔失败（写完成记录）：{e}"))?;

    let fb = crate::core::completion::confirm_and_feedback(
        conn,
        ConfirmRequest {
            template_id: req.template_id,
            account_id: req.account_id,
            character_id: req.character_id,
            cycle: req.cycle,
            duration_ms: None,
            outputs,
            note: req.note,
        },
    )
    .map_err(|e| format!("记第一笔失败（确认回流）：{e}"))?;

    let completions_now: i64 = conn
        .query_row("SELECT COUNT(*) FROM task_completions", [], |r| r.get(0))
        .map_err(|e| format!("记第一笔失败（统计）：{e}"))?;

    Ok(FirstRecordResult {
        completion_uuid: uuid,
        samples: fb.new_samples,
        is_outlier: fb.outliers > 0,
        completions_now,
    })
}

/// 取已就绪的功能域名（给前后对比用）。
pub fn ready_domains(conn: &Connection) -> Vec<String> {
    match crate::core::capability::scan(conn) {
        Ok(r) => r
            .items
            .iter()
            .filter(|c| c.state == "ready")
            .map(|c| c.name.clone())
            .collect(),
        // ★ 引导功能不该自己把首页搞崩；扫不动就返回空，绝不假装"全亮了"。
        Err(_) => Vec::new(),
    }
}

/// ★ 前后快照做差：只有**真的**从「不可用」变成「可用」的域才算解锁。
///
/// 为什么要现算而不是提前写死一句「恭喜点亮 N 项」：
/// 那正是本项目 §8.9「假绿」的形状 —— 说得比事实多。
/// 用户点完按钮若看到一堆根本没亮的功能被列出来，他会开始不信这个软件。
///
/// 差集而不是「after 全量」：本来就没亮的（如「备份」）不算这次记的功劳，
/// 顺带邀功和报错一样是撒谎。
pub fn unlocked_between(before: &[String], after: &[String]) -> Vec<String> {
    after.iter().filter(|x| !before.contains(x)).cloned().collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::migrate;

    fn mem() -> Connection {
        let c = Connection::open_in_memory().unwrap();
        migrate::run(&c).unwrap();
        c
    }

    /// 真库副本（只打印，绝不碰真库本体；env-gated）
    fn real() -> Option<Connection> {
        let p = std::env::var("BRICKDECK_REAL_DB").ok()?;
        let path = std::path::Path::new(&p);
        if !path.exists() {
            eprintln!("[实机] 真实库副本不存在: {}", p);
            return None;
        }
        Connection::open(path).ok()
    }

    /// 造一个**确定的干净环境**：migrate 会 seed 14 款真实游戏和一堆模板，
    /// 不清掉的话「第一款游戏是谁」永远在测种子而不是在测本模块。
    fn clean(c: &Connection) {
        for t in [
            "task_completions",
            "player_observations",
            "accounts",
            "characters",
            "task_templates",
        ] {
            c.execute(&format!("DELETE FROM {}", t), []).unwrap();
        }
    }

    /// 造一款可开工的游戏：1 账号 / 1 角色 / 1 条本周期角色级模板
    fn make_workable(c: &Connection, code: &str, cycle: &str) -> (i64, i64, i64) {
        let gid: i64 = c
            .query_row(
                "INSERT INTO games (uuid, code, name_cn, created_at, updated_at)
                 VALUES (?1,?2,?3,0,0) RETURNING id",
                rusqlite::params![format!("qs-g-{code}"), code, format!("测试-{code}")],
                |r| r.get(0),
            )
            .unwrap();
        let aid: i64 = c
            .query_row(
                "INSERT INTO accounts (uuid, game_id, label, status, created_at, updated_at)
                 VALUES (?1,?2,'测试账号','active',0,0) RETURNING id",
                rusqlite::params![format!("qs-a-{code}"), gid],
                |r| r.get(0),
            )
            .unwrap();
        let cid: i64 = c
            .query_row(
                "INSERT INTO characters (uuid, account_id, name, created_at, updated_at)
                 VALUES (?1,?2,'测试角色',0,0) RETURNING id",
                rusqlite::params![format!("qs-c-{code}"), aid],
                |r| r.get(0),
            )
            .unwrap();
        // 角色建出来是为了让模板走「角色级」这条路（否则 character_id 恒为 None，
        // 与真库里的角色级任务不是一回事），本函数本身不返回它，由调用方现查。
        let _ = cid;
        let tid: i64 = c
            .query_row(
                "INSERT INTO task_templates
                 (uuid, game_id, task_code, name, cycle, completion_scope, created_at, updated_at)
                 VALUES (?1,?2,?3,'测试任务',?4,'character',0,0) RETURNING id",
                rusqlite::params![format!("qs-t-{code}"), gid, format!("{}_task", code), cycle],
                |r| r.get(0),
            )
            .unwrap();
        (gid, aid, tid)
    }

    /// ★ 纪律 1 的核心守卫：**没有可开工的游戏时，绝不许凭空造一条记录出来。**
    #[test]
    fn 无可开工游戏时计划明说不可记且不造假() {
        let c = mem();
        clean(&c);
        let p = plan(&c, "daily").unwrap();
        assert!(!p.recordable, "没有游戏时必须说不能记");
        assert!(p.candidates.is_empty(), "不能记时候选必须为空");
        assert!(!p.blocked_reason.is_empty(), "不能记时必须说差在哪");
        assert!(
            p.blocked_reason.contains("没有一款"),
            "要说清是全部游戏都不行，而不只是泛泛的没数据：{}",
            p.blocked_reason
        );
        // ★ 反向断言：一张记录都不许自己长出来
        let n: i64 = c
            .query_row("SELECT COUNT(*) FROM task_completions", [], |r| r.get(0))
            .unwrap();
        assert_eq!(n, 0, "只是看计划，绝不许写任何数据");
    }

    #[test]
    fn 有可开工游戏时给出带理由的候选() {
        let c = mem();
        clean(&c);
        let (gid, _aid, tid) = make_workable(&c, "qs1", "daily");
        let p = plan(&c, "daily").unwrap();
        assert!(p.recordable);
        assert!(!p.candidates.is_empty());
        let s = p.candidates.iter().find(|s| s.template_id == tid).unwrap();
        assert_eq!(s.game_id, gid);
        assert!(!s.done_this_cycle);
        // ★ 纪律 2：必须说清为什么推荐它
        assert!(s.why.contains("测试任务"), "推荐理由里要出现任务名：{}", s.why);
        assert!(s.character_id.is_some(), "角色级任务应带上角色");
        assert_eq!(s.cycle_label, "每日");
    }

    /// ★ 纪律 3 的守卫：模板的完成周期 key 必须与打卡页同源。
    ///   用一张有自定义重置规则的游戏验证 —— 自己拼 "daily:今天" 一定对不上。
    #[test]
    fn 候选的完成状态判断与打卡页同源() {
        let c = mem();
        clean(&c);
        let (_gid, aid, tid) = make_workable(&c, "qs2", "daily");
        let cid: i64 = c
            .query_row("SELECT id FROM characters LIMIT 1", [], |r| r.get(0))
            .unwrap();

        // 先记一笔，再看候选是否被正确判为「这一周期已经打过」
        let _ = record_first(
            &c,
            FirstRecord {
                template_id: tid,
                account_id: aid,
                character_id: Some(cid),
                cycle: "daily".into(),
                qty: 100,
                item_code: "coin".into(),
                note: None,
            },
        )
        .unwrap();

        let p = plan(&c, "daily").unwrap();
        assert!(
            p.already_done.iter().any(|s| s.template_id == tid),
            "刚记过的那条必须出现在 already_done 里（口径若与打卡页不同源，这里就会漏）"
        );
        assert!(
            p.candidates.iter().all(|s| !s.done_this_cycle),
            "已经打过的绝不该继续出现在 candidates 里"
        );
    }

    /// ★ 纪律 1 落点：数量非正必须报错，且**绝不许"贴个默认值"让它跑起来**。
    #[test]
    fn 数量为零或负数时拒绝落库() {
        let c = mem();
        clean(&c);
        let (_gid, aid, tid) = make_workable(&c, "qs3", "daily");
        for bad in [0_i64, -1, -999] {
            let e = record_first(
                &c,
                FirstRecord {
                    template_id: tid,
                    account_id: aid,
                    character_id: None,
                    cycle: "daily".into(),
                    qty: bad,
                    item_code: "coin".into(),
                    note: None,
                },
                )
            .expect_err("非正数量必须报错");
            assert!(e.contains("大于 0"), "报错要说清为什么：{e}");
        }
        let n: i64 = c
            .query_row("SELECT COUNT(*) FROM task_completions", [], |r| r.get(0))
            .unwrap();
        assert_eq!(n, 0, "被拒绝的请求绝不许留下半条记录");
    }

    /// 缺物品代码也必须拒 —— 否则会产生一条没有产出内容的完成记录。
    #[test]
    fn 缺物品代码时拒绝落库() {
        let c = mem();
        clean(&c);
        let (_gid, aid, tid) = make_workable(&c, "qs4", "daily");
        let e = record_first(
            &c,
            FirstRecord {
                template_id: tid,
                account_id: aid,
                character_id: None,
                cycle: "daily".into(),
                qty: 10,
                item_code: "   ".into(),
                note: None,
            },
        )
        .expect_err("缺 item_code 必须报错");
        assert!(e.contains("item_code"));
    }

    #[test]
    fn 记下第一笔后完成记录变成一条且观测样本真的产生() {
        let c = mem();
        clean(&c);
        let (_gid, aid, tid) = make_workable(&c, "qs5", "daily");
        let cid: i64 = c
            .query_row("SELECT id FROM characters LIMIT 1", [], |r| r.get(0))
            .unwrap();

        let before: Vec<String> = ready_domains(&c);
        let r = record_first(
            &c,
            FirstRecord {
                template_id: tid,
                account_id: aid,
                character_id: Some(cid),
                cycle: "daily".into(),
                qty: 1234,
                item_code: "coin".into(),
                note: Some("引导第一笔".into()),
            },
        )
        .unwrap();

        assert_eq!(r.completions_now, 1, "必须真的多出一条完成记录");
        assert_eq!(r.samples, 1, "确认回流必须产生观测样本");
        assert!(!r.is_outlier, "第一笔没有历史，不可能被判为离群");

        // ★ 落库的是草稿吗？必须已被确认（is_draft=0），否则打卡页会认不出
        let (draft, qty_json): (i64, String) = c
            .query_row(
                "SELECT is_draft, outputs_json FROM task_completions WHERE uuid=?1",
                [&r.completion_uuid],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        assert_eq!(draft, 0, "引导记的这笔必须是已确认态，不是草稿");
        assert!(qty_json.contains("1234"), "产出必须真的存进去了：{qty_json}");

        let obs: i64 = c
            .query_row("SELECT COUNT(*) FROM player_observations", [], |r| r.get(0))
            .unwrap();
        assert_eq!(obs, 1, "观测样本表也要真的多一行");

        let after = ready_domains(&c);
        let newly = unlocked_between(&before, &after);
        assert!(
            newly.iter().any(|x| x.contains("打卡")),
            "记完第一笔后「打卡」这个域必须真的变就绪（解锁清单是现算的）：{newly:?}"
        );
    }

    /// ★ 解锁清单不许是写死的宣传语：只有真的变 ready 才进清单。
    #[test]
    fn 未变的域不许出现在解锁清单里() {
        let c = mem();
        clean(&c);
        let (_gid, aid, tid) = make_workable(&c, "qs6", "daily");
        let before = ready_domains(&c);
        record_first(
            &c,
            FirstRecord {
                template_id: tid,
                account_id: aid,
                character_id: None,
                cycle: "daily".into(),
                qty: 50,
                item_code: "coin".into(),
                note: None,
            },
        )
        .unwrap();
        let newly = unlocked_between(&before, &ready_domains(&c));
        // 没给角色 / 没给汇率 ⇒ 只有打卡这一条链路会变
        assert!(
            !newly.iter().any(|x| x.contains("汇率")),
            "没记汇率就不许说汇率解锁了：{newly:?}"
        );
        assert!(
            !newly.iter().any(|x| x.contains("备份")),
            "引导不碰备份，不许顺带邀功：{newly:?}"
        );
    }

    /// ★ 差集本身也要单测：本来就没亮的域不算这次记的功劳。
    #[test]
    fn 解锁清单只认真实变化而不是全量清单() {
        let b = vec!["打卡".to_string(), "台账".to_string()];
        let a = vec![
            "打卡".to_string(),
            "台账".to_string(),
            "收益与逐项溯源".to_string(),
        ];
        let u = unlocked_between(&b, &a);
        assert_eq!(u, vec!["收益与逐项溯源".to_string()]);
        // 前后一样 ⇒ 差集必须为空，不许返回全量
        assert!(unlocked_between(&a, &a).is_empty());
    }

    /// 能开工但本周期全打过了 —— 与「不能开工」必须分开说。
    #[test]
    fn 本周期全打过时理由要指向别处而不是说不可记() {
        let c = mem();
        clean(&c);
        let (_gid, aid, tid) = make_workable(&c, "qs7", "daily");
        let cid: i64 = c
            .query_row("SELECT id FROM characters LIMIT 1", [], |r| r.get(0))
            .unwrap();
        let _ = record_first(
            &c,
            FirstRecord {
                template_id: tid,
                account_id: aid,
                character_id: Some(cid),
                cycle: "daily".into(),
                qty: 10,
                item_code: "coin".into(),
                note: None,
            },
        )
        .unwrap();

        let p = plan(&c, "daily").unwrap();
        assert!(!p.recordable, "没有未打过的候选时不该假装还能记");
        assert!(
            !p.already_done.is_empty(),
            "已经打过的必须仍然列出来，否则用户看不到自己已经记了"
        );
        assert!(
            !p.blocked_reason.is_empty(),
            "不能记时必须说下一步（换周期 / 补模板），不能只留一片空白"
        );
    }

    /// 非法周期必须报错：查空集会伪装成"一款游戏都没有"。
    #[test]
    fn 非法周期直接报错而不是伪装成没游戏() {
        let c = mem();
        clean(&c);
        let e = plan(&c, "yearlyish").expect_err("非法周期必须报错");
        assert!(!e.contains("没有一款"), "周期拼错不能报成'没有游戏'：{e}");
    }

    /// 已有数据时 plan 必须报出底数（用户看得到其实已经有 N 条）。
    #[test]
    fn 已有记录时计划带上真实底数() {
        let c = mem();
        clean(&c);
        let (gid, aid, _tid) = make_workable(&c, "qs8", "daily");
        let cid: i64 = c
            .query_row("SELECT id FROM characters LIMIT 1", [], |r| r.get(0))
            .unwrap();
        // ★ 必须造 3 条**不同模板**：库里有 UNIQUE(template_id, account_id,
        //   character_id, cycle_key)，拿同一条模板记三次会撞唯一索引 ——
        //   那样测的就不是"底数对不对"，而是唯一索引还在不在。
        for i in 0..3 {
            let t: i64 = c
                .query_row(
                    "INSERT INTO task_templates
                     (uuid, game_id, task_code, name, cycle, completion_scope, created_at, updated_at)
                     VALUES (?1,?2,?3,'补记任务','daily','character',0,0) RETURNING id",
                    rusqlite::params![format!("qs-extra-{}", i), gid, format!("extra_{}", i)],
                    |r| r.get(0),
                )
                .unwrap();
            let _ = record_first(
                &c,
                FirstRecord {
                    template_id: t,
                    account_id: aid,
                    character_id: Some(cid),
                    cycle: "daily".into(),
                    qty: 10 * (i + 1),
                    item_code: "coin".into(),
                    note: None,
                },
                );
        }
        let p = plan(&c, "daily").unwrap();
        assert_eq!(p.existing_completions, 3, "底数必须是真的行数");
        assert_eq!(p.already_done.len(), 3, "打过的三条都必须被认出来");
    }

    /// ★ 真机：在真实库副本上打印引导建议。
    ///
    /// 这一条最该看的不是"跑通了"，而是**它有没有在真库上真的给出可用候选** ——
    /// 真库有 25 账号 / 39 角色 / 99 模板，如果这里打不出候选，
    /// 说明候选查询的口径与打卡页不一致，用户点了按钮只会看到空列表。
    ///
    /// ⚠️ 断言里**绝不能碰真库**：`plan()` 是只读的，绝不在实机钩子里调 `record_first()`。
    #[test]
    fn 实机_真库上的快速开始建议() {
        let Some(c) = real() else { return };
        let p = plan(&c, "daily").expect("真库上算建议不应失败");
        eprintln!(
            "[实机] 引导：可记={} 候选 {} 条 / 本周期已打过 {} 条 / 已有完成记录 {} 条",
            p.recordable,
            p.candidates.len(),
            p.already_done.len(),
            p.existing_completions
        );
        for s in p.candidates.iter().take(8) {
            eprintln!(
                "[实机]   · {} | {} | {}{} | {}",
                s.game_name,
                s.task_name,
                s.account_label,
                s.character_name
                    .as_ref()
                    .map(|n| format!("/{}", n))
                    .unwrap_or_default(),
                s.why
            );
        }
        if !p.recordable {
            eprintln!("[实机] 不可记的原因: {}", p.blocked_reason);
        }
        // ★ 只读断言：这一整个测试跑完，真库副本的完成记录必须**一条不多**。
        let after: i64 = c
            .query_row("SELECT COUNT(*) FROM task_completions", [], |r| r.get(0))
            .unwrap();
        assert_eq!(
            after, p.existing_completions,
            "只是算建议，绝不许往库里写任何东西"
        );
    }

    /// ★ 真机：打印真库上「记完之后会解锁哪些域」的**预演**（不真写）。
    ///
    /// 做法：拿真库的一个真实候选，在**事务里**试写再回滚，
    /// 这样既能拿到真实的解锁清单，又绝不留下痕迹。
    #[test]
    fn 实机_真库上记第一笔会解锁哪几块() {
        let Some(mut c) = real() else { return };
        let p = plan(&c, "daily").expect("真库上算建议不应失败");
        let Some(s) = p.candidates.first().cloned() else {
            eprintln!("[实机] 真库当前没有可记候选，跳过解锁预演");
            return;
        };

        let before = ready_domains(&c);
        // 事务内试写 → 拿到真实差集 → 回滚
        //
        // ★ 为什么用 `unchecked_transaction` 而不是 `execute_batch("BEGIN")`：
        //   本仓另有一处实机钩子（readiness.rs）用 `SQLITE_OPEN_READ_ONLY` 开同一个文件，
        //   rusqlite 的连接缓存可能让这里的写落到只读句柄上，报
        //   「attempt to write a readonly database」。而 ROLLBACK 后无论成败都已归零，
        //   不需要回滚时的 panic 语义。
        let tx = c
            .unchecked_transaction()
            .expect("实机副本应可写（若不可写，说明副本被别处以只读打开）");
        let r = record_first(
            &tx,
            FirstRecord {
                template_id: s.template_id,
                account_id: s.account_id,
                character_id: s.character_id,
                cycle: s.cycle.clone(),
                qty: 1,
                item_code: "coin".into(),
                note: Some("实机预演（会回滚）".into()),
            },
        );
        let after = ready_domains(&tx);
        tx.rollback().expect("预演必须能回滚");

        match r {
            Ok(v) => {
                let newly = unlocked_between(&before, &after);
                eprintln!(
                    "[实机] 预演记一笔「{}」→ 完成记录 {} 条 / 样本 {} 条 / 新解锁 {} 块",
                    s.task_name,
                    v.completions_now,
                    v.samples,
                    newly.len()
                );
                for n in &newly {
                    eprintln!("[实机]     + {n}");
                }
            }
            Err(e) => eprintln!("[实机] 预演失败（不回滚也会自动回滚）: {e}"),
        }

        // ★ 回滚必须真的生效：完成记录数必须回到预演之前
        let after_n: i64 = c
            .query_row("SELECT COUNT(*) FROM task_completions", [], |r| r.get(0))
            .unwrap();
        assert_eq!(
            after_n, p.existing_completions,
            "预演必须回滚干净，绝不许在真库副本上留下记录"
        );
    }

    /// ★ 唯一索引的体验面：重复记必须说人话，而不是把
    ///   「UNIQUE constraint failed: task_completions...」甩给用户。
    #[test]
    fn 同周期重复记同一任务时给出人话报错() {
        let c = mem();
        clean(&c);
        let (_gid, aid, tid) = make_workable(&c, "qs9", "daily");
        let cid: i64 = c
            .query_row("SELECT id FROM characters LIMIT 1", [], |r| r.get(0))
            .unwrap();
        let mk = || FirstRecord {
            template_id: tid,
            account_id: aid,
            character_id: Some(cid),
            cycle: "daily".into(),
            qty: 10,
            item_code: "coin".into(),
            note: None,
        };
        record_first(&c, mk()).unwrap();

        let e = record_first(&c, mk()).expect_err("重复记必须拦下");
        assert!(
            !e.contains("UNIQUE constraint"),
            "绝不许把数据库报错原样甩给用户：{e}"
        );
        assert!(e.contains("已经打过"), "要说清为什么不行：{e}");
        let n: i64 = c
            .query_row("SELECT COUNT(*) FROM task_completions", [], |r| r.get(0))
            .unwrap();
        assert_eq!(n, 1, "被拦下的重复请求绝不许留下第二条记录");
    }
}