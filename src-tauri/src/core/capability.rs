//! 功能就绪度：回答「这个软件里每一块功能，现在到底能不能用」。
//!
//! # 为什么要有这个模块（v4.50.0）
//!
//! 用户的原话是「软件的很多功能我都没用」。这句话有两种读法：
//!   ① 他不需要；② 他用不了。
//! 真库只读探针给出的答案是**②**：
//!
//! | 表 | 行数 |
//! |---|---|
//! | `task_completions`（打卡记录） | **0** |
//! | `exchange_rates`（汇率样本） | **0** |
//! | `price_records`（物价记录） | **0** |
//! | `play_sessions`（游戏时长） | **0** |
//! | `gold_snapshot` / `market_quotes` / `game_versions` | **0** |
//! | `backups` / `exports` / `restore_log` | **0** |
//! | …共 61 张表里 **29 张为空** |
//!
//! 而 `accounts 25 / characters 39 / task_templates 99` 说明用户**投入是真的**，
//! 收益、汇率、物价、时长、ROI、趋势这几条链路却一条数据都没有。
//! ⇒ 这些功能不是坏了，是**没有任何地方告诉他「这一块现在是空的、因为缺 X、点这里补」**。
//! 本模块就是把这件事一次说清。
//!
//! # 四条口径纪律
//!
//! 1. **「表不存在」和「表是空的」是两回事，不许混。**
//!    `SELECT COUNT(*) FROM 不存在的表` 会报错。如果在这里静默当成 0 行，
//!    就会把「我写错了表名」说成「你还没录数据」—— 那正是本项目一直在修的「界面在说谎」。
//!    ⇒ 依赖表写错**必须报错**，不许降级。
//!
//! 2. **依赖要写到「能用的粒度」，不是写到「表有数据」的粒度。**
//!    例：成本分摊不能只看 `cost_items` 有没有行，得看 `cost_items WHERE enabled=1` ——
//!    真库 `cost_items` 有 4 行而 `enabled=1` 的是 **0 行**，表不空但功能照样用不了。
//!    （这一条是 v4.43.0 踩过的：数字全对，错的只是「这些字段合起来能支撑一个结论」这个隐含前提。）
//!
//! 3. **只给 bool 不够，必须给「缺什么」和「点哪」。**
//!    与 `core::readiness` 同一条纪律：空页面上用户要的是「下一步点哪」。
//!
//! 4. **空着 ≠ 无害，有些空是风险。**
//!    `backups = 0` 不是「这个功能没用」，是「25 个账号 / 39 个角色 / 99 条模板**从来没有备份过**」。
//!    这类域要单独标 `urgent` 并说清后果，不能和「待办还没用过」排在一起。

use rusqlite::Connection;
use serde::{Deserialize, Serialize};

/// 一个依赖项的现状
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Dep {
    /// 表名（给用户核对用，也是报错时的线索）
    pub table: String,
    /// 中文名
    pub label: String,
    /// 现状行数
    pub rows: i64,
    /// 这一项满足了吗（rows > 0）
    pub ok: bool,
}

/// 一个功能域的就绪度
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Capability {
    /// 功能域编号
    pub code: String,
    /// 中文名
    pub name: String,
    /// 去哪个页签（前端页签 key）
    pub tab: String,
    /// ready | partial | empty
    pub state: String,
    /// 依赖明细
    pub deps: Vec<Dep>,
    /// 已满足的依赖数 / 总依赖数（★ 前端别自己数 deps.length，两处数迟早漂移）
    pub ready_count: usize,
    pub dep_count: usize,
    /// 一句话现状
    pub summary: String,
    /// 缺什么（人话；ready 时为空串）
    pub missing: String,
    /// 下一步点哪（人话；ready 时为空串）
    pub next_step: String,
    /// ★ 空着是否有实际风险（不只是"没用"）
    pub urgent: bool,
    /// 风险说明（urgent 为 false 时为空串）
    pub urgent_reason: String,
}

/// 全部功能域的总览
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CapabilityReport {
    pub generated_at: i64,
    pub items: Vec<Capability>,
    pub total: usize,
    pub ready: usize,
    pub partial: usize,
    pub empty: usize,
    pub urgent: usize,
}

/// 一个功能域的静态定义。
///
/// ★ `deps` 里的 SQL 必须是**单值 COUNT 查询**，且要写到「能用的粒度」（见顶部纪律 2）。
struct Def {
    code: &'static str,
    name: &'static str,
    tab: &'static str,
    deps: &'static [(&'static str, &'static str, &'static str)],
    /// 就绪时的说明
    ready_text: &'static str,
    /// 缺数据时的「下一步点哪」
    next_step: &'static str,
    /// 空着是否是风险 + 风险说明
    urgent: Option<&'static str>,
}

/// ★ 功能域清单**只有这一份**。
///
/// 加新功能域时改这里；删表时如果忘了改这里，`scan()` 会**报错**而不是静默说"没数据"。
const DEFS: &[Def] = &[
    Def {
        code: "ledger",
        name: "台账（账号 / 角色 / 任务模板）",
        tab: "chars",
        deps: &[
            ("accounts", "账号", "SELECT COUNT(*) FROM accounts"),
            ("characters", "角色", "SELECT COUNT(*) FROM characters"),
            (
                "task_templates",
                "任务模板",
                "SELECT COUNT(*) FROM task_templates WHERE archived_at IS NULL",
            ),
        ],
        ready_text: "台账齐全，其它功能都建立在它之上。",
        next_step: "去「角色台账」页签：先建账号，再给账号加角色，任务模板通常已随游戏预置。",
        urgent: None,
    },
    Def {
        code: "checkin",
        name: "打卡",
        tab: "check",
        deps: &[(
            "task_completions",
            "打卡记录",
            "SELECT COUNT(*) FROM task_completions",
        )],
        ready_text: "已经打过卡。",
        next_step: "去「打卡」页签：选一款能开工的游戏，点格子记一笔。",
        urgent: None,
    },
    Def {
        code: "earning",
        name: "收益与逐项溯源",
        tab: "evidence",
        deps: &[(
            "task_completions",
            "打卡记录",
            "SELECT COUNT(*) FROM task_completions",
        )],
        ready_text: "有打卡记录可溯源。",
        next_step: "先去「打卡」页签产生记录，收益与溯源才有东西可查。",
        urgent: None,
    },
    Def {
        code: "rate",
        name: "汇率（游戏币 → 人民币）",
        tab: "rate",
        deps: &[(
            "exchange_rates",
            "汇率样本",
            "SELECT COUNT(*) FROM exchange_rates",
        )],
        ready_text: "有汇率样本，收益能折成人民币。",
        next_step: "去「汇率台账」页签录一笔（支持直接粘贴「100万金币=52元」这种文本，也能导入 CSV）。",
        urgent: None,
    },
    Def {
        code: "price",
        name: "物价与涨跌告警",
        tab: "price",
        deps: &[(
            "price_records",
            "物价记录",
            "SELECT COUNT(*) FROM price_records",
        )],
        ready_text: "有物价记录可比对。",
        next_step: "去「物价」页签录一笔道具价格，攒够两条才会出现涨跌告警。",
        urgent: None,
    },
    Def {
        code: "session",
        name: "游戏时长",
        tab: "session",
        deps: &[(
            "play_sessions",
            "时长记录",
            "SELECT COUNT(*) FROM play_sessions",
        )],
        ready_text: "有游戏时长记录。",
        next_step: "去「时长」页签开一次计时（或补录一段已打完的时间）。",
        urgent: None,
    },
    Def {
        // ★ 依赖写到「能用的粒度」：表有 4 行但 enabled=1 的是 0 行 —— 表不空，功能照样用不了。
        code: "cost",
        name: "成本分摊",
        tab: "cost",
        deps: &[
            (
                "cost_items",
                "已启用的成本项",
                "SELECT COUNT(*) FROM cost_items WHERE enabled = 1",
            ),
            (
                "exchange_rates",
                "汇率样本",
                "SELECT COUNT(*) FROM exchange_rates",
            ),
        ],
        ready_text: "有已启用的成本项与汇率，能算出真实时薪。",
        next_step: "去「成本」页签：把示例成本项改成启用状态；再到「汇率台账」录一笔汇率。",
        urgent: None,
    },
    Def {
        // ★ v4.52.0 修正：原判据是 play_sessions + task_completions，**两张表 roi_report 一行都不读**。
        //   逐行核对 `core/roi.rs::roi_report`：
        //     · :113  `FROM accounts a LEFT JOIN account_health_daily h`← 收益/时长/任务数全靠它
        //     · :66`roi::daily_cost`   → `cost_items WHERE enabled=1`  ← 成本
        //     · :141                   → `roi_baseline`                ← 回本基线
        //   于是「时长记了 + 打卡也打了」会把这一域报成 ready，点进去却是一片零。
        //   打卡数据（task_completions）确实会经 `confirm_and_feedback` 落到 player_observations，
        //   但那是「收益溯源」域的事，与本页无关。
        code: "roi",
        name: "ROI 与回本进度",
        tab: "roi",
        deps: &[
            (
                "account_health_daily",
                "有收益的日记录",
                // ★ v4.53.0：必须是 `revenue_cents > 0`，不能只数行数。
                //   打卡现在会自动往这张表建行，但缺汇率时折出来的钱是 0 ——
                //   那种行「有了等于没有」，只数行数会把它判成「日收益齐了」，
                //   用户打开趋势页看到的是一条 0 的线。
                //   ⇒ 把「有行」偷换成「有数据」，正是 v4.52.0 刚修完那族缺陷的新形状。
                //   ⚠️ 三处（trend / ledger_snap / roi）必须逐字相同 ——
                //      有守卫 `三处日收益判据必须逐字一致` 盯着，别手改其中一处。
                "SELECT COUNT(*) FROM account_health_daily WHERE revenue_cents > 0",
            ),
            (
                "cost_items",
                "已启用的成本项",
                "SELECT COUNT(*) FROM cost_items WHERE enabled = 1",
            ),
            (
                "roi_baseline",
                "回本基线",
                "SELECT COUNT(*) FROM roi_baseline",
            ),
        ],
        ready_text: "日收益、启用成本项与回本基线齐了，能算回本进度。",
        // ★ 不许再指向「打卡」：打卡写的是 task_completions / player_observations，
        //   **不经过 account_health_daily**，照旧文案会让用户做完打卡发现这里还是空的。
        next_step: "先补日收益：去「打卡」页记一笔（★ v4.53.0 起会按汇率自动折成钱回填，需先在「汇率台账」录一款游戏的汇率），或去「时长」页打完一次场次，或到「自动日报」页手工填一次；再回本页设一条回本基线、并在「成本」页启用成本项。",
        urgent: None,
    },
    Def {
        // ★ v4.52.0 修正：原判据 task_completions，真实数据源是 account_health_daily。
        //   核对 `core/trend.rs::net_trend`：
        //     · :106 `health::revenue_by_date` → FROM account_health_daily← 曲线本体
        //     · :110 `roi::daily_cost`        → cost_items WHERE enabled=1 ← 成本线
        //   打卡不经过 account_health_daily，所以打卡后这一页仍然是空的。
        code: "trend",
        name: "趋势（收益 / 成本 / 净额）",
        tab: "trend",
        deps: &[
            (
                "account_health_daily",
                "有收益的日记录",
                // ★ v4.53.0：必须是 `revenue_cents > 0`，不能只数行数。
                //   打卡现在会自动往这张表建行，但缺汇率时折出来的钱是 0 ——
                //   那种行「有了等于没有」，只数行数会把它判成「日收益齐了」，
                //   用户打开趋势页看到的是一条 0 的线。
                //   ⇒ 把「有行」偷换成「有数据」，正是 v4.52.0 刚修完那族缺陷的新形状。
                //   ⚠️ 三处（trend / ledger_snap / roi）必须逐字相同 ——
                //      有守卫 `三处日收益判据必须逐字一致` 盯着，别手改其中一处。
                "SELECT COUNT(*) FROM account_health_daily WHERE revenue_cents > 0",
            ),
            (
                "cost_items",
                "已启用的成本项",
                "SELECT COUNT(*) FROM cost_items WHERE enabled = 1",
            ),
        ],
        ready_text: "日收益与成本都有，能画出净额曲线。",
        next_step: "三条路都能补日收益：① 去「打卡」页记一笔（★ v4.53.0 起打卡产出会按汇率折成钱自动回填，但前提是「汇率台账」里有这款游戏的汇率）；② 去「时长」页打完一次场次；③ 到「自动日报」页手工填一次。之后再到「成本」页把成本项改成启用 —— 两样齐了才有「收益 − 成本 = 净额」这条线。",
        urgent: None,
    },
    Def {
        // ★ v4.52.0 修正：原判据 task_completions，真实数据源是 account_health_daily。
        //   核对 `core/ledger.rs::ledger_snapshot`：:59/:67/:76/:114/:193 五处全部account_health_daily。
        code: "ledger_snap",
        name: "账本快照与对比",
        tab: "ledger",
        deps: &[(
            "account_health_daily",
            "有收益的日记录",
            // ★ 同 trend / roi：只数行数会把「打了卡但缺汇率 → 折出 0」判成有数据
            "SELECT COUNT(*) FROM account_health_daily WHERE revenue_cents > 0",
        )],
        ready_text: "有日收益可做快照。",
        next_step: "去「打卡」页记一笔（★ v4.53.0 起会按汇率自动折成钱回填，需先在「汇率台账」录一款游戏的汇率），或去「时长」页打完一次场次，或到「自动日报」页手工填一次 —— 快照是按账号逐日汇总的，没有日记录就汇总不出东西。",
        urgent: None,
    },
    Def {
        code: "gold",
        name: "金价行情（自动采集公开页）",
        tab: "gold",
        deps: &[(
            "gold_snapshot",
            "金价快照",
            "SELECT COUNT(*) FROM gold_snapshot",
        )],
        ready_text: "有金价快照。",
        next_step: "去「金价行情」页签点一次刷新（只读采集公开游戏币页面）。",
        urgent: None,
    },
    Def {
        code: "market",
        name: "行情源采集",
        tab: "market",
        deps: &[(
            "market_quotes",
            "行情抓取记录",
            "SELECT COUNT(*) FROM market_quotes",
        )],
        ready_text: "抓到过行情。",
        next_step: "去「行情采集」页签挑一个源点抓取。",
        urgent: None,
    },
    Def {
        code: "ann",
        name: "公告与更新订阅",
        tab: "ann",
        deps: &[(
            "announcement_candidates",
            "公告候选",
            "SELECT COUNT(*) FROM announcement_candidates",
        )],
        ready_text: "抓到过公告。",
        next_step: "去「公告」页签对已配置的源点「立即抓取」。",
        urgent: None,
    },
    Def {
        code: "ver",
        name: "版本追踪与陈旧扫描",
        tab: "ver",
        deps: &[
            ("game_versions", "版本记录", "SELECT COUNT(*) FROM game_versions"),
            (
                "staleness_scans",
                "陈旧扫描",
                "SELECT COUNT(*) FROM staleness_scans",
            ),
        ],
        ready_text: "跑过版本扫描。",
        next_step: "去「版本追踪」页签跑一次扫描，之后才有陈旧度可看。",
        urgent: None,
    },
    Def {
        code: "cool",
        name: "角色冷却",
        tab: "cool",
        deps: &[(
            "character_cooldowns",
            "冷却记录",
            "SELECT COUNT(*) FROM character_cooldowns",
        )],
        ready_text: "登记过冷却。",
        next_step: "去「冷却」页签给需要卡时间的角色登记一条。",
        urgent: None,
    },
    Def {
        code: "calib",
        name: "产出自校准",
        tab: "calib",
        deps: &[(
            "user_calibrations",
            "校准参数",
            "SELECT COUNT(*) FROM user_calibrations",
        )],
        ready_text: "校准过产出量。",
        next_step: "去「自校准」页签按实际产出校准一次，收益估算才准。",
        urgent: None,
    },
    Def {
        code: "outlier",
        name: "产出异常检测",
        tab: "outlier",
        deps: &[("outliers", "异常记录", "SELECT COUNT(*) FROM outliers")],
        ready_text: "跑过异常检测。",
        next_step: "去「异常」页签跑一次检测（需要先有打卡记录）。",
        urgent: None,
    },
    Def {
        code: "detect",
        name: "画面区域自动检测",
        tab: "detect",
        deps: &[(
            "task_regions",
            "检测区域",
            "SELECT COUNT(*) FROM task_regions",
        )],
        ready_text: "配置过检测区域。",
        next_step: "去「自动检测」页签框选一个区域。",
        urgent: None,
    },
    Def {
        code: "todo",
        name: "个人待办",
        tab: "todo",
        deps: &[("personal_todo", "待办", "SELECT COUNT(*) FROM personal_todo")],
        ready_text: "有待办在用。",
        next_step: "去「待办」页签加一条（管的是你自己的事，不是游戏周期任务）。",
        urgent: None,
    },
    Def {
        code: "guide",
        name: "攻略库",
        tab: "glib",
        deps: &[(
            "guide_entries",
            "攻略条目",
            "SELECT COUNT(*) FROM guide_entries",
        )],
        ready_text: "有攻略条目。",
        next_step: "去「攻略库」页签浏览，或自己补一条。",
        urgent: None,
    },
    Def {
        code: "route",
        name: "搬砖路线规划",
        tab: "route",
        deps: &[("route_nodes", "路线节点", "SELECT COUNT(*) FROM route_nodes")],
        ready_text: "有路线节点。",
        // ★ v4.85.0：不再有「预置的路线」——此前 seed_route.sql 给每款游戏静默灌示例节点，
        //   那是编造的地图名（违反可溯源红线），已移除。现在节点一律由用户录入。
        next_step: "去「路线」页签录入你自己的地点（本程序不预置地图数据，也不代填地图名）。",
        urgent: None,
    },
    Def {
        code: "ai",
        name: "AI 建议",
        tab: "ai",
        deps: &[(
            "ai_suggestions",
            "AI 建议",
            "SELECT COUNT(*) FROM ai_suggestions",
        )],
        ready_text: "生成过 AI 建议。",
        next_step: "去「AI」页签生成一次（零配置也能用本地兜底建议）。",
        urgent: None,
    },
    Def {
        code: "skill",
        name: "技能库",
        tab: "skills",
        deps: &[("skills", "技能", "SELECT COUNT(*) FROM skills")],
        ready_text: "有技能在用。",
        next_step: "去「技能」页签看内置技能（首次打开会自动落库）。",
        urgent: None,
    },
    Def {
        code: "backup",
        name: "备份与恢复",
        tab: "backup",
        deps: &[("backups", "备份记录", "SELECT COUNT(*) FROM backups")],
        ready_text: "已经备份过。",
        next_step: "现在就去「备份」页签存一版 —— 这是唯一一条建议**别往后拖**的。",
        // ★ 空着不是"没用"，是风险：投入是真的，一旦库坏了全没。
        urgent: Some("一次都没备份过。账号 / 角色 / 任务模板都是手工攒出来的真实投入，数据库一旦损坏或误删无法恢复。"),
    },
];

fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

/// 数一张表。
///
/// ★ 表不存在**必须报错**：把它当成 0 行，就会把「我写错了表名」说成「你还没录数据」。
fn count(conn: &Connection, table: &str, sql: &str) -> Result<i64, String> {
    conn.query_row(sql, [], |r| r.get::<_, i64>(0))
        .map_err(|e| format!("功能就绪度查询失败（{}）：{e}", table))
}

/// 扫全部功能域。
pub fn scan(conn: &Connection) -> Result<CapabilityReport, String> {
    crate::core::log::info_kv(
        "capability",
        "scan",
        "扫描全部功能域的就绪度",
        &[("domains", DEFS.len().to_string())],
    );

    let mut items = Vec::with_capacity(DEFS.len());
    for d in DEFS {
        let mut deps = Vec::with_capacity(d.deps.len());
        for (table, label, sql) in d.deps {
            let rows = count(conn, table, sql)?;
            deps.push(Dep {
                table: (*table).to_string(),
                label: (*label).to_string(),
                rows,
                ok: rows > 0,
            });
        }
        let ready_count = deps.iter().filter(|x| x.ok).count();
        let dep_count = deps.len();
        let state = if ready_count == dep_count {
            "ready"
        } else if ready_count == 0 {
            "empty"
        } else {
            "partial"
        };

        let missing = if state == "ready" {
            String::new()
        } else {
            let names: Vec<String> = deps
                .iter()
                .filter(|x| !x.ok)
                .map(|x| format!("{}（{} 现在 0 条）", x.label, x.table))
                .collect();
            format!("缺 {}", names.join("、"))
        };
        let next_step = if state == "ready" {
            String::new()
        } else {
            (*d.next_step).to_string()
        };
        let summary = if state == "ready" {
            (*d.ready_text).to_string()
        } else {
            format!(
                "{} 项依赖里只有 {} 项有数据，这一块现在用不了。",
                dep_count, ready_count
            )
        };

        items.push(Capability {
            code: d.code.to_string(),
            name: d.name.to_string(),
            tab: d.tab.to_string(),
            state: state.to_string(),
            deps,
            ready_count,
            dep_count,
            summary,
            missing,
            next_step,
            urgent: d.urgent.is_some() && state != "ready",
            urgent_reason: match d.urgent {
                Some(r) if state != "ready" => r.to_string(),
                _ => String::new(),
            },
        });
    }

    let total = items.len();
    let ready = items.iter().filter(|c| c.state == "ready").count();
    let partial = items.iter().filter(|c| c.state == "partial").count();
    let empty = items.iter().filter(|c| c.state == "empty").count();
    let urgent = items.iter().filter(|c| c.urgent).count();

    Ok(CapabilityReport {
        generated_at: now_ms(),
        items,
        total,
        ready,
        partial,
        empty,
        urgent,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mem() -> Connection {
        let c = Connection::open_in_memory().unwrap();
        crate::data::migrate::run(&c).expect("迁移失败");
        c
    }

    /// 真库副本（只打印，不断言）
    fn real() -> Option<Connection> {
        let p = std::env::var("BRICKDECK_REAL_DB").ok()?;
        let path = std::path::Path::new(&p);
        if !path.exists() {
            eprintln!("[实机] 真实库副本不存在: {}", p);
            return None;
        }
        Connection::open(path).ok()
    }

    #[test]
    fn 功能域清单不为空且编号唯一() {
        assert!(!DEFS.is_empty());
        let mut seen = std::collections::HashSet::new();
        for d in DEFS {
            assert!(seen.insert(d.code), "功能域编号重复: {}", d.code);
            assert!(!d.deps.is_empty(), "{} 必须有依赖", d.code);
            assert!(!d.next_step.is_empty(), "{} 必须给下一步", d.code);
        }
    }

    /// ★ 查询失败**必须报错**，不许静默当成 0 行。
    ///   把它当成 0 行，就会把「我写错了 SQL」说成「你还没录数据」—— 那正是界面在说谎。
    ///
    /// ⚠️ 这里刻意**不写不存在的表名**：`data::migrate` 有一道守卫
    ///   「全仓 SQL 引用的表在 run 之后都真实存在」（它扫的是 SQL 文本），
    ///   写假表名会把它带红。用「真表 + 不存在的列」触发同一条失败路径，两边就能共存。
    #[test]
    fn 查询失败必须报错而不是当成零行() {
        let c = mem();
        let e = count(
            &c,
            "cost_items",
            "SELECT COUNT(*) FROM cost_items WHERE definitely_not_a_column = 1",
        )
        .expect_err("查询失败必须报错");
        assert!(e.contains("cost_items"), "错误信息要带表名: {e}");
        assert!(e.contains("功能就绪度查询失败"));
    }

    #[test]
    fn 空库上绝大多数功能域是空的且给出下一步() {
        let c = mem();
        let r = scan(&c).unwrap();
        assert_eq!(r.total, DEFS.len());
        assert_eq!(r.ready + r.partial + r.empty, r.total, "三种状态之和必须等于总数");
        for it in &r.items {
            if it.state != "ready" {
                assert!(!it.next_step.is_empty(), "{} 空着却没给下一步", it.code);
                assert!(!it.missing.is_empty(), "{} 空着却没说缺什么", it.code);
                assert_eq!(it.ready_count + it.deps.iter().filter(|d| !d.ok).count(), it.dep_count);
            }
        }
        // 备份在空库上必须被标为风险（这是本模块存在的理由之一）
        let b = r.items.iter().find(|x| x.code == "backup").unwrap();
        assert!(b.urgent, "空库上「备份」必须标为风险");
        assert!(!b.urgent_reason.is_empty());
    }

    /// ★ 依赖要写到「能用的粒度」：cost_items 有行但 enabled=1 为 0 时，成本分摊仍不可用。
    /// 真库就是这个样子（4 行成本项，0 行启用）。
    #[test]
    fn 成本项未启用时成本分摊仍不可用() {
        let c = mem();
        c.execute(
            "INSERT INTO cost_items (uuid,name,kind,amount_cents,period,scope,enabled,created_at,updated_at)
             VALUES ('ci-1','月卡','subscription',3000,'monthly','global',0,0,0)",
            [],
        )
        .unwrap();
        let r = scan(&c).unwrap();
        let cost = r.items.iter().find(|x| x.code == "cost").unwrap();
        assert_eq!(cost.state, "empty", "有成本项但没启用 ⇒ 仍不可用");
        assert!(cost.missing.contains("已启用的成本项"));
        assert!(cost.deps.iter().any(|d| d.table == "cost_items" && d.rows == 0));
    }

    #[test]
    fn 有数据时状态变为ready且不再给下一步() {
        let c = mem();
        c.execute(
            "INSERT INTO backups (uuid,file_path,kind,created_at) VALUES ('b-1','x.db','manual',0)",
            [],
        )
        .unwrap();
        let r = scan(&c).unwrap();
        let b = r.items.iter().find(|x| x.code == "backup").unwrap();
        assert_eq!(b.state, "ready");
        assert!(b.next_step.is_empty(), "就绪了就不该再给下一步");
        assert!(!b.urgent, "就绪了就不该再标风险");
        assert!(b.urgent_reason.is_empty());
    }

    /// ★ v4.52.0：打卡有记录、但日收益为空时，趋势 / 账本快照 / ROI 三个域**必须仍报不可用**。
    ///
    /// 这条测试是为了钉死 v4.51.0 的一个真实缺陷：这三个域的判据当时写的是
    /// `task_completions`，而它们的真实读取源是 `account_health_daily` ——
    /// 打卡写进 `task_completions`（确认后回流`player_observations`），
    /// **完全不经过 `account_health_daily`**。于是用户按引导去打卡，
    /// 引导页却告诉他「已解锁趋势 / 账本快照」，点进去两页都是空的。
    ///
    /// 这比「缺数据」更坏：它把用户引向一个做完也不会有结果的动作。
    ///
    /// ★ v4.53.0 补充：本版把「打卡 → 日收益」接通了，所以这个场景现在有了**新的一层**——
    ///   打卡会自动在 `account_health_daily` 建行，但缺汇率时折出来的 `revenue_cents` 是 0。
    ///   那种行「有了等于没有」。若判据只数行数（`COUNT(*)`），这里就会误报 ready，
    ///   用户打开趋势页看到的是一条 0 的线 —— **把「有行」偷换成「有数据」**。
    ///   ⇒ 判据改成 `WHERE revenue_cents > 0`，本条测试同时钉住这一点。
    #[test]
    fn 打卡有记录但日收益为空时趋势快照与roi仍不可用() {
        let c = mem();

        // 造一条打卡记录（走真实链路：先建账号 → 角色 → 模板）
        let gid: i64 = c
            .query_row("SELECT id FROM games WHERE code='zsx'", [], |r| r.get(0))
            .expect("应有预置游戏");
        c.execute(
            "INSERT INTO accounts (uuid, game_id, label, created_at, updated_at)
             VALUES ('t-a',?1,'测试号',1,1)",
            [gid],
        )
        .unwrap();
        let aid: i64 = c.last_insert_rowid();
        c.execute(
            "INSERT INTO characters (uuid, account_id, name, created_at, updated_at)
             VALUES ('t-c',?1,'测试角',1,1)",
            [aid],
        )
        .unwrap();
        let cid: i64 = c.last_insert_rowid();
        let tid: i64 = c
            .query_row(
                "SELECT id FROM task_templates WHERE game_id=?1 AND archived_at IS NULL LIMIT 1",
                [gid],
                |r| r.get(0),
            )
            .expect("应有预置任务模板");
        c.execute(
            "INSERT INTO task_completions
             (uuid, template_id, account_id, character_id, cycle_key,
              completed_at, fill_source, fill_confidence, is_draft, outputs_json, created_at)
             VALUES ('t-k',?1,?2,?3,'2026-10-06',0,'manual','observed',0,'[]',0)",
            rusqlite::params![tid, aid, cid],
        )
        .unwrap();

        // 打卡这一域确实就绪了 —— 这正是「照抄 task_completions」会骗到人的地方
        let r = scan(&c).unwrap();
        let checkin = r.items.iter().find(|x| x.code == "checkin").unwrap();
        assert_eq!(
            checkin.state, "ready",
            "打卡域读的就是 task_completions，有记录就该 ready"
        );

        // 但这三个域读的是 account_health_daily，它现在 0 行
        for code in ["trend", "ledger_snap", "roi"] {
            let it = r.items.iter().find(|x| x.code == code).unwrap();
            assert_ne!(
                it.state, "ready",
                "{code} 域真实读取 account_health_daily，打卡不写它 ⇒ 不能报就绪"
            );
            assert!(
                it.deps.iter().any(|d| d.table == "account_health_daily" && !d.ok),
                "{code} 域必须把account_health_daily 列为未满足的依赖"
            );
            // ★ v4.53.0：这条断言的**前提变了**，断言必须跟着事实走。
            //   v4.52.0 时打卡确实补不上 account_health_daily，所以禁止文案提打卡；
            //   本版把这条线接通了（打卡产出按汇率折成钱回填日收益），提打卡是**对的**。
            //   ⇒ 新事实是：打卡能补，但**前提是汇率台账里有这款游戏的汇率**。
            //     只说"去打卡"不说汇率，用户照样补不上 —— 那正是这条守卫原本
            //     要防的那个东西（把用户引向一个做完也不会有结果的动作），
            //     只是它现在换了个藏身的地方。
            assert!(
                !it.next_step.contains("打卡") || it.next_step.contains("汇率"),
                "{code} 域的下一步提到了打卡，就必须同时说明需要汇率\
                 （没汇率时打卡折出来的钱是 0，等于没补）：{}",
                it.next_step
            );
        }
    }

    /// ★ v4.52.0：日收益 + 成本 + 基线齐了，这三个域才真的能出数。
    /// 反向证明上面的判据不是「一律报不可用」—— 那等于把功能焊死。
    #[test]
    fn 日收益与成本基线齐了三个域才变就绪() {
        let c = mem();
        let gid: i64 = c
            .query_row("SELECT id FROM games WHERE code='zsx'", [], |r| r.get(0))
            .unwrap();
        c.execute(
            "INSERT INTO accounts (uuid, game_id, label, created_at, updated_at)
             VALUES ('t-a2',?1,'号2',1,1)",
            [gid],
        )
        .unwrap();
        let aid: i64 = c.last_insert_rowid();
        c.execute(
            "INSERT INTO account_health_daily
             (account_id, date, active_minutes, tasks_done, revenue_cents, created_at)
             VALUES (?1,'2026-10-06',60,3,1200,1)",
            [aid],
        )
        .unwrap();
        c.execute(
            "INSERT INTO cost_items (uuid,name,kind,amount_cents,period,scope,enabled,created_at,updated_at)
             VALUES ('ci-2','月卡','subscription',3000,'monthly','global',1,0,0)",
            [],
        )
        .unwrap();
        c.execute(
            "INSERT INTO roi_baseline (account_id, base_cents, updated_at)
             VALUES (?1,50000,0)",
            [aid],
        )
        .unwrap();

        let r = scan(&c).unwrap();
        for code in ["trend", "ledger_snap", "roi"] {
            let it = r.items.iter().find(|x| x.code == code).unwrap();
            assert_eq!(it.state, "ready", "{code} 域数据齐了却仍报不可用：{}", it.missing);
            assert!(it.next_step.is_empty());
        }
    }

    /// ══════════════════════════════════════════════════════════════════
    /// ★ v4.52.0 依赖漂移守卫
    ///
    /// 这条守卫存在的理由是一个**已经真实发生过**的缺陷，不是假想风险：
    /// v4.51.0 的引导页告诉用户「记一笔解锁 4 块功能」，其中 2 块是假的。
    /// 根因不是代码写错，而是**判据被照抄了** ——
    /// `trend` / `ledger_snap` / `roi` 三个域的判据都写着 `task_completions`，
    /// 而它们真正读的是 `account_health_daily`。三个域长得像，就一起抄了同一个表名。
    ///
    /// 照抄的错误**不会被任何编译器、类型系统或运行时报错抓出来**：
    /// SQL 语法完全合法，查询成功返回 0，界面照常显示「已就绪」。
    /// 所以只能靠一条显式白名单把它钉住 ——
    /// 以后谁再往某个域的判据里加一张「它其实不读」的表，`cargo test` 当场变红。
    ///
    /// ★ 白名单的维护方式（重要）：
    ///   **先照真实读取链核对，再改这张表**，不许为了让测试变绿而往白名单里加名字。
    ///   加一个域 = 你确认过「这个域确实读这张表」，这是一次要写下来的判断。
    ///   若某域真的改读了别的表，正确做法是**换掉它判据里的旧表名**，而不是改白名单。
    const ALLOWED_TABLE_PER_DOMAIN: &[(&str, &[&str])] = &[
        // 打卡矩阵：checklist.rs:196 `FROM task_completions WHERE ...`
        ("checkin", &["task_completions"]),
        // 收益溯源：earnings.rs:388 `FROM task_completions tc JOIN task_templates`
        ("earning", &["task_completions"]),
        // 成本分摊：读的是启用成本项与汇率
        ("cost", &["cost_items", "exchange_rates"]),
        // ROI：roi.rs:113 `account_health_daily` + :66 `cost_items` + :141 `roi_baseline`
        ("roi", &["account_health_daily", "cost_items", "roi_baseline"]),
        // 趋势：trend.rs:106 `revenue_by_date`→`account_health_daily` + :110 `daily_cost`→`cost_items`
        ("trend", &["account_health_daily", "cost_items"]),
        // 账本快照：ledger.rs 五处全部 account_health_daily
        ("ledger_snap", &["account_health_daily"]),
        // 台账：基础结构
        (
            "ledger",
            &["accounts", "characters", "task_templates"],
        ),
        ("rate", &["exchange_rates"]),
        ("price", &["price_records"]),
        ("session", &["play_sessions"]),
        ("gold", &["gold_snapshot"]),
        ("market", &["market_quotes"]),
        ("ann", &["announcement_candidates"]),
        ("ver", &["game_versions", "staleness_scans"]),
        ("cool", &["character_cooldowns"]),
        // ★ calib / outlier 读的是**自己跑出来的**表（不是打卡表）：
        //   calibration.rs:122 `FROM player_observations`、outlier.rs:41 同源
        //   （player_observations 由打卡确认回流产生，所以它们的 next_step 说「需要先有打卡记录」是对的）
        ("calib", &["user_calibrations"]),
        ("outlier", &["outliers"]),
        ("detect", &["task_regions"]),
        ("todo", &["personal_todo"]),
        ("guide", &["guide_entries"]),
        ("route", &["route_nodes"]),
        ("ai", &["ai_suggestions"]),
        ("skill", &["skills"]),
        ("backup", &["backups"]),
    ];

    /// ★ 依赖表不许与真实读取表漂移。
    ///
    /// 这条不是「检查我今天改的三行」，而是**全量**对表：DEFS 里每一个域的每一张表
    /// 都必须在白名单里，且白名单里每一项都必须有对应功能域（双向）。
    /// 漏了它一个方向，加域就绕过了守卫。
    #[test]
    fn 依赖表不许与真实读取表漂移() {
        // 方向一：DEFS 用到的表必须在白名单里
        for d in DEFS {
            let allowed = ALLOWED_TABLE_PER_DOMAIN
                .iter()
                .find(|(c, _)| *c == d.code)
                .unwrap_or_else(|| {
                    panic!(
                        "功能域 `{}` 不在依赖白名单里。加新域必须先照它的真实读取链核对，再往 \
                         ALLOWED_TABLE_PER_DOMAIN 加一条 —— 不许为了让测试变绿而加。",
                        d.code
                    )
                })
                .1;
            for (table, label, _sql) in d.deps {
                assert!(
                    allowed.contains(table),
                    "功能域 `{}` 的判据用了表 `{table}`（{label}），但它的真实读取链里没有这张表。\n\
                     往白名单加它等于把一个骗人的判据合法化 —— 先核对该域的读取函数，\
                     多数情况应该改 DEFS 里的表名，而不是改白名单。",
                    d.code
                );
            }
        }
        // 方向二：白名单里的表必须真有对应域（防止加域时忘了把旧域留下）
        for (code, tables) in ALLOWED_TABLE_PER_DOMAIN {
            let d = DEFS
                .iter()
                .find(|x| x.code == *code)
                .unwrap_or_else(|| panic!("白名单里的功能域 `{code}` 在 DEFS 中不存在"));
            for t in *tables {
                assert!(
                    d.deps.iter().any(|(table, _, _)| table == t),
                    "白名单说功能域 `{code}` 依赖 `{t}`，但 DEFS 的 deps 里没有它 —— \
                     两份清单已漂移，删掉白名单里这条或把它加回 DEFS"
                );
            }
        }
    }

    /// ★ task_completions 只能出现在真正读它的域的判据里。
    ///
    /// 这条比上面的全量表更针对性：`task_completions` 是打卡表，
    /// 全仓 21 个 .rs 文件提到它，其中绝大多数是写入、测试夹具、备份与体检 ——
    /// 但它在 `capability::DEFS` 里**只该出现在**读它的那两个域的判据上。
    /// 照抄这个表名正是 v4.51.0 那个缺陷的直接动作，所以单独钉一条。
    /// ★ v4.53.0：trend / ledger_snap / roi 三处的「日收益」判据必须**逐字相同**。
    ///
    /// 它们查的是同一张表的同一个条件，却写在三个地方 ——
    /// 手改其中一处（比如只给 roi 加 `revenue_cents > 0`）会让
    /// 「趋势说没数据、ROI 说就绪」这种自相矛盾出现在同一个界面上。
    /// 抽成常量会让「依赖表不许与真实读取表漂移」那条守卫读不到表名
    /// （它解析的是 DEFS 里的 SQL 字面量），所以这里保持字面量 + 加一致性守卫。
    #[test]
    fn 三处日收益判据必须逐字一致() {
    let want = "SELECT COUNT(*) FROM account_health_daily WHERE revenue_cents > 0";
    let mut found = 0;
    for d in DEFS {
        if d.code != "trend" && d.code != "ledger_snap" && d.code != "roi" {
            continue;
        }
        let hit = d
            .deps
            .iter()
            .find(|(tbl, _, _)| *tbl == "account_health_daily")
            .unwrap_or_else(|| panic!("域 {} 必须有 account_health_daily 这条依赖", d.code));
        assert_eq!(
            hit.2, want,
            "域 {} 的日收益判据与另两处不一致 —— 三处必须逐字相同",
            d.code
        );
        found += 1;
    }
    assert_eq!(found, 3, "trend / ledger_snap / roi 三个域都必须有这条依赖");
}

fn 打卡表只允许出现在打卡与溯源两个域的判据里() {
        for d in DEFS {
            for (table, _, _) in d.deps {
                if *table == "task_completions" {
                    assert!(
                        matches!(d.code, "checkin" | "earning"),
                        "功能域 `{}` 把打卡表当成了判据，但它的真实读取链里没有 task_completions。\n\
                         打卡写的是 task_completions 与 player_observations，\
                         **不经过** account_health_daily —— 照抄这张表会让引导把用户\
                         引向一个做完也不会有结果的动作。",
                        d.code
                    );
                }
            }
        }
    }

    /// 真机：在真实库副本上打印每一块功能的就绪度。
    #[test]
    fn 实机_真库每个功能域的就绪度() {
        let Some(c) = real() else { return };
        let r = scan(&c).expect("真库上扫描不应失败");
        eprintln!(
            "[实机] 功能域 {} 个：就绪 {} / 部分 {} / 空 {} / 风险 {}",
            r.total, r.ready, r.partial, r.empty, r.urgent
        );
        for it in &r.items {
            eprintln!(
                "[实机] {:<12} {:<6} {}/{}  {}",
                it.code, it.state, it.ready_count, it.dep_count, it.name
            );
        }
        assert_eq!(r.ready + r.partial + r.empty, r.total);
    }
}
