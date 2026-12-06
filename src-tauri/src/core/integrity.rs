// T-INT-01 数据完整性复核 + 模板近空引导（v4.6.0 / M-A 数据完整性 · 候选 6/7 数据诚实）
//
// ⚠️ 本模块**只查询、只报告，绝不改用户数据**（与 data_conflict 同铁律）。
//   它回答两个问题：
//     1) 「库里哪里可能错了 / 不一致？」—— data_integrity 全局体检。
//     2) 「哪些游戏数据还是空的，别拿攻略充数？」—— template_gaps 诚实引导。
//
// ★ 数据诚实（候选 6/7）：
//    - game_events 一张空表，界面就如实说"还没有事件数据"，不编倒计时。
//    - 任务模板近空的游戏，提示"自己把做过的事记成模板"，不编攻略数字。
//
// 架构定位：纯逻辑层，函数签名 `fn data_integrity(conn) -> Result<IntegrityReport, String>`
// 与 `fn template_gaps(conn) -> Result<Vec<TemplateGap>, String>`；依赖注入走 ipc 层；
// 每条关键路径写结构化日志（core::log）。

use rusqlite::Connection;
use serde::{Deserialize, Serialize};

use crate::core::log;

/// 单条一致性体检结果
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IntegrityCheck {
    /// 检查编号
    pub code: String,
    /// 检查项标题
    pub title: String,
    /// 状态：ok | warn | fail | info
    pub status: String,
    /// 给用户看的解释
    pub detail: String,
    /// 相关计数（便于前端展示）
    pub count: i64,
}

/// 完整性报告
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IntegrityReport {
    pub generated_at: i64,
    pub checks: Vec<IntegrityCheck>,
    pub ok: usize,
    pub warn: usize,
    pub fail: usize,
    /// ★ v4.50.0 新增：**「没评出来 / 仅说明」这一档的条数**（status = `info`）。
    ///
    /// 为什么必须给这个数：以前只有 ok/warn/fail 三个计数，而 checks 里存在第四种 `info`。
    /// 真实库实测：**8 项检查，ok=4 / warn=0 / fail=0** —— 三个数加起来是 4，列表却有 8 行。
    /// 前端概览只显示这三个数 ⇒ 用户看到「正常 4 / 留意 0 / 异常 0」，
    /// 而列表下方还躺着 4 行蓝色的「说明」。**概览与列表对不上，且没有任何数字提示还有 4 项没评出来。**
    /// 这与 v4.41.0「数据健康分 100」是同一个病：**没评出来被显示成没问题**。
    pub info: usize,
    /// 检查项总数 —— 让前端能直接核对「四个数加起来等不等于总数」，
    /// 而不是自己再数一遍 `checks.length`（两处各数一遍迟早漂移）。
    pub total: usize,
}

/// 四种状态的字面量**只有这一份**。
///
/// ★ 为什么要集中：`ok/warn/fail/info` 这四个计数曾在三处各 filter 一遍，
///   漏掉 `info` 也没人发现。**新增第五种状态时，这里必须同步，否则它会掉进 `info` 兜底档**
///   —— 那仍是"有地方接住它"，但不会再有人知道它是一种新的状态。
pub const STATUSES: &[&str] = &["ok", "warn", "fail", "info"];

/// 四种状态的计数**集中在这里算**，不许在别处各 filter 一遍。
///
/// ★ 未知状态归入 `info`（「没评出来」这一档）**并打 warn 日志** ——
///   静默归零就等于让第五种状态凭空消失，那正是本次要修的病本身。
pub(crate) fn count_status(checks: &[IntegrityCheck]) -> (usize, usize, usize, usize) {
    let mut ok = 0usize;
    let mut warn = 0usize;
    let mut fail = 0usize;
    let mut info = 0usize;
    for c in checks {
        match c.status.as_str() {
            "ok" => ok += 1,
            "warn" => warn += 1,
            "fail" => fail += 1,
            "info" => info += 1,
            other => {
                log::log(
                    "integrity",
                    log::Level::Warn,
                    "unknown_status",
                    "体检项出现了未登记的状态，已归入 info（未评）档",
                    &[
                        ("code", c.code.clone()),
                        ("status", other.to_string()),
                    ],
                );
                info += 1;
            }
        }
    }
    (ok, warn, fail, info)
}

/// 单游戏的模板覆盖缺口
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TemplateGap {
    pub game_code: String,
    pub game_name: String,
    pub template_count: i64,
    pub official_count: i64,
    /// 是否近空（少于阈值，排班依据薄弱）
    pub near_empty: bool,
    /// 引导文案（不编攻略，引导用户自建）
    pub guidance: String,
}

/// 近空阈值：少于这么多条模板，视为覆盖不足
const NEAR_EMPTY_THRESHOLD: i64 = 5;

fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

/// 合法周期键前缀（完成记录 cycle_key 冒号前的第一段）
const I08_KNOWN: &[&str] = &["daily", "weekly", "monthly", "seasonal", "once", "unlimited"];
/// 参与排程的周期：只有这些模板的完成记录，其周期键才「必须」与模板声明相等
const I08_SCHED: &[&str] = &["daily", "weekly", "monthly"];

/// I08「周期键分布」的摘要（候选 7 兑现：把分布本身打出来，一眼看出键算错没有）
///
/// ★ 为什么要有这一档：键算错时用户只看到「打过卡却显示没打」，根因埋在完成记录的 cycle_key 里。
///   只报「没发现问题」等于空口无凭——**零完成记录也报 ok，就是界面在说谎**（拿空数据冒充「已核对一致」），
///   与 I01「game_events 空表就如实写还没有事件数据」是同一条铁律。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct CycleKeyDist {
    /// 全部完成记录条数（不管模板有没有在核对范围里）
    pub total: i64,
    /// 参与核对的记录条数（未归档模板 + cycle_key 非空）
    pub checked: i64,
    /// 实际写入的周期键前缀 → 条数（降序）
    pub actual: Vec<(String, i64)>,
    /// 未归档模板声明的周期 → 条数（降序）
    pub declared: Vec<(String, i64)>,
    /// 周期键与模板声明对不上 / 含未知前缀的模板 task_code
    pub bad: Vec<String>,
}

/// 统计周期键分布（只查询、只聚合，不判状态——状态由 `i08_check` 统一拼装）
pub fn cycle_key_dist(conn: &Connection) -> Result<CycleKeyDist, String> {
    use std::collections::{HashMap, HashSet};

    let total: i64 = conn
        .query_row("SELECT COUNT(*) FROM task_completions", [], |r| r.get(0))
        .map_err(|e| e.to_string())?;

    let mut checked: i64 = 0;
    let mut actual: HashMap<String, i64> = HashMap::new();
    let mut per_tpl: HashMap<i64, (String, String, HashSet<String>)> = HashMap::new();
    {
        let mut st = conn
            .prepare(
                "SELECT tc.id, t.task_code, t.cycle,
                        CASE WHEN INSTR(tc.cycle_key, ':') > 0
                             THEN SUBSTR(tc.cycle_key, 1, INSTR(tc.cycle_key, ':') - 1)
                             ELSE tc.cycle_key END AS pfx
                   FROM task_completions tc
                   JOIN task_templates t ON t.id = tc.template_id
                  WHERE t.archived_at IS NULL
                    AND tc.cycle_key IS NOT NULL
                    AND TRIM(tc.cycle_key) <> ''",
            )
            .map_err(|e| e.to_string())?;
        let mut rows = st
            .query_map([], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                ))
            })
            .map_err(|e| e.to_string())?;
        while let Some(row) = rows.next() {
            let (id, code, cycle, pfx) = row.map_err(|e| e.to_string())?;
            checked += 1;
            *actual.entry(pfx.clone()).or_insert(0) += 1;
            let e = per_tpl
                .entry(id)
                .or_insert_with(|| (code, cycle, HashSet::new()));
            e.2.insert(pfx);
        }
    }

    // 两类异常：① 前缀不在合法六值集合（疑似键计算错误）
    //           ② 模板声明 daily/weekly/monthly，完成记录却是另一种 scheduled 前缀（周期算错）
    // once/unlimited/seasonal 模板的完成记录可带任意 scheduled 键（一次性任务），不报 mismatch，避免误报。
    let mut bad: Vec<String> = Vec::new();
    for (_, (code, declared, prefixes)) in &per_tpl {
        for pfx in prefixes {
            let unknown_prefix = !I08_KNOWN.contains(&pfx.as_str());
            let mismatched = I08_SCHED.contains(&declared.as_str())
                && I08_SCHED.contains(&pfx.as_str())
                && pfx != declared;
            if unknown_prefix || mismatched {
                bad.push(code.clone());
                break;
            }
        }
    }

    let mut actual: Vec<(String, i64)> = actual.into_iter().collect();
    actual.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));

    let mut declared_map: HashMap<String, i64> = HashMap::new();
    {
        let mut st = conn
            .prepare(
                "SELECT cycle, COUNT(*) FROM task_templates
                  WHERE archived_at IS NULL
                    AND cycle IS NOT NULL
                    AND TRIM(cycle) <> ''
                  GROUP BY cycle",
            )
            .map_err(|e| e.to_string())?;
        let mut rows = st
            .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))
            .map_err(|e| e.to_string())?;
        while let Some(row) = rows.next() {
            let (k, v) = row.map_err(|e| e.to_string())?;
            *declared_map.entry(k).or_insert(0) += v;
        }
    }
    let mut declared: Vec<(String, i64)> = declared_map.into_iter().collect();
    declared.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));

    Ok(CycleKeyDist {
        total,
        checked,
        actual,
        declared,
        bad,
    })
}

/// 「周期键分布」这一条体检怎么显示（唯一决定 status/detail 的地方，便于单测钉死）
fn i08_check(d: CycleKeyDist) -> IntegrityCheck {
    if d.total == 0 {
        // ★ 一条记录都没有，就不能说「各模板的键一致」——那是拿空数据冒充已核对
        return IntegrityCheck {
            code: "I08".into(),
            title: "周期键分布".into(),
            status: "info".into(),
            detail: "还没有任何完成记录——无从核对周期键分布。\
                     打过第一次卡后，这里会列出各模板实际写入的周期键（如 daily / weekly），\
                     与模板声明的周期对照，一眼看出键算错没有。".into(),
            count: 0,
        };
    }
    if d.checked == 0 {
        // 有记录但全在核对范围外：同样是「无从核对」，必须说清楚卡在哪
        return IntegrityCheck {
            code: "I08".into(),
            title: "周期键分布".into(),
            status: "warn".into(),
            detail: format!(
                "共 {} 条完成记录，但没有一条落在参与核对的范围里（模板已归档或 cycle_key 为空），\
                 因此无从核对——请到「任务模板」核对这些模板的归档状态与 cycle 值。",
                d.total
            ),
            count: d.total,
        };
    }

    let head = format!(
        "共 {} 条完成记录（核对 {} 条）。实际写入的周期键：{}；未归档模板声明的周期：{}。",
        d.total,
        d.checked,
        pair_list(&d.actual),
        pair_list(&d.declared)
    );

    if d.bad.is_empty() {
        IntegrityCheck {
            code: "I08".into(),
            title: "周期键分布".into(),
            status: "ok".into(),
            detail: format!("{}各模板的完成记录周期键与模板周期一致，未检出键计算错配。", head),
            count: 0,
        }
    } else {
        let shown: Vec<_> = d.bad.iter().take(5).cloned().collect();
        let more = if d.bad.len() > shown.len() {
            format!("（另 {} 个）", d.bad.len() - shown.len())
        } else {
            String::new()
        };
        IntegrityCheck {
            code: "I08".into(),
            title: "周期键分布".into(),
            status: "warn".into(),
            detail: format!(
                "{} {} 个模板的完成记录周期键与模板周期不一致或含未知前缀（疑似键计算错误，会导致「打过卡却显示没打」）。\
                 涉及：{} {}。请到「任务模板」核对这些模板的 cycle 值，或检查打卡写入的 cycle_key。",
                head,
                d.bad.len(),
                shown.join("、"),
                more
            ),
            count: d.bad.len() as i64,
        }
    }
}

/// `daily 38 / weekly 43` 这种一行摘要；空则写「无」
fn pair_list(v: &[(String, i64)]) -> String {
    if v.is_empty() {
        return "无".into();
    }
    v.iter()
        .map(|(k, c)| format!("{}×{}", k, c))
        .collect::<Vec<_>>()
        .join(" / ")
}

/// 全局数据完整性体检（只查询，不改数据）。
pub fn data_integrity(conn: &Connection) -> Result<IntegrityReport, String> {
    log::info_kv("integrity", "scan", "执行数据完整性体检", &[]);

    let mut checks: Vec<IntegrityCheck> = Vec::new();

    // ── I01 事件表诚实：game_events 是否为空 ──
    let ev_count: i64 = conn
        .query_row("SELECT COUNT(*) FROM game_events", [], |r| r.get(0))
        .map_err(|e| e.to_string())?;
    checks.push(if ev_count == 0 {
        IntegrityCheck {
            code: "I01".into(),
            title: "游戏事件数据".into(),
            status: "info".into(),
            detail: "game_events 目前为空——本工具如实显示「还没有事件数据」，不会编造倒计时或活动。\
                     有官方公告时到「公告流」录入即可。".into(),
            count: 0,
        }
    } else {
        IntegrityCheck {
            code: "I01".into(),
            title: "游戏事件数据".into(),
            status: "ok".into(),
            detail: format!("已录入 {} 条游戏事件（维护/赛季/活动）。", ev_count),
            count: ev_count,
        }
    });

    // ── I02 完成记录 cycle_key 合法性（空值即异常）──
    let (total_done, null_key): (i64, i64) = conn
        .query_row(
            "SELECT COUNT(*),
                    COALESCE(SUM(CASE WHEN cycle_key IS NULL OR TRIM(cycle_key)='' THEN 1 ELSE 0 END),0)
               FROM task_completions",
            [],
            |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)),
        )
        .map_err(|e| e.to_string())?;
    // ★ 空态纪律（见 AGENTS.md §8.7）：total_done=0 时旧实现会写「0 条完成记录均有周期键」——
    //   0 条哪来的"均有"，这是空真陈述、等于拿空数据冒充已核对。范本就在本文件 I04/I07。
    checks.push(if total_done == 0 {
        IntegrityCheck {
            code: "I02".into(),
            title: "完成记录周期键".into(),
            status: "info".into(),
            detail: "还没有任何完成记录——无从核对周期键。打过第一次卡后这里会核对每条记录是否都带上了周期键。".into(),
            count: 0,
        }
    } else if null_key > 0 {
        IntegrityCheck {
            code: "I02".into(),
            title: "完成记录周期键".into(),
            status: "fail".into(),
            detail: format!(
                "共 {} 条完成记录，其中 {} 条的 cycle_key 为空——周期键缺失会导致排班/配额统计错乱，建议核对数据源。",
                total_done, null_key
            ),
            count: null_key,
        }
    } else {
        IntegrityCheck {
            code: "I02".into(),
            title: "完成记录周期键".into(),
            status: "ok".into(),
            detail: format!(
                "{} 条完成记录均有周期键（日/周/月键），无空值。",
                total_done
            ),
            count: total_done,
        }
    });

    // ── I03 任务模板 cycle 合法性（非法 cycle 永排不进排程）──
    let tpl_total: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM task_templates WHERE archived_at IS NULL",
            [],
            |r| r.get(0),
        )
        .map_err(|e| e.to_string())?;
    let bad_cycle: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM task_templates
              WHERE archived_at IS NULL
                AND cycle NOT IN ('daily','weekly','monthly','seasonal','once','unlimited')",
            [],
            |r| r.get(0),
        )
        .map_err(|e| e.to_string())?;
    checks.push(if tpl_total == 0 {
        // ★ 空态纪律：0 条模板时不能写「所有模板的 cycle 均为合法值」（空真）
        IntegrityCheck {
            code: "I03".into(),
            title: "任务模板周期值".into(),
            status: "info".into(),
            detail: "还没有任何未归档任务模板——无从核对周期值。\
                     到「任务模板」把你在游戏里实际做的事记成模板后，这里会核对每条模板的周期值。".into(),
            count: 0,
        }
    } else if bad_cycle > 0 {
        IntegrityCheck {
            code: "I03".into(),
            title: "任务模板周期值".into(),
            status: "fail".into(),
            detail: format!(
                "共 {} 条未归档模板，其中 {} 条的 cycle 不在合法集合（daily/weekly/monthly/seasonal/once/unlimited），\
                 这些任务永远排不进日程。请修正周期值。",
                tpl_total, bad_cycle
            ),
            count: bad_cycle,
        }
    } else {
        IntegrityCheck {
            code: "I03".into(),
            title: "任务模板周期值".into(),
            status: "ok".into(),
            detail: format!(
                "{} 条未归档模板的 cycle 均为合法值。",
                tpl_total
            ),
            count: tpl_total,
        }
    });

    // ── I04 汇率记录陈旧（> 90 天）──
    let day = 86_400_000i64;
    let cutoff = now_ms() - 90 * day;
    let old_rate: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM exchange_rates WHERE observed_at < ?1",
            rusqlite::params![cutoff],
            |r| r.get(0),
        )
        .map_err(|e| e.to_string())?;
    let rate_total: i64 = conn
        .query_row("SELECT COUNT(*) FROM exchange_rates", [], |r| r.get(0))
        .map_err(|e| e.to_string())?;
    checks.push(if rate_total > 0 && old_rate > 0 {
        IntegrityCheck {
            code: "I04".into(),
            title: "汇率记录陈旧".into(),
            status: "warn".into(),
            detail: format!(
                "{} 条汇率记录已超过 90 天未更新（共 {} 条）。旧汇率折算到手价会失真，建议记一笔最新成交价。",
                old_rate, rate_total
            ),
            count: old_rate,
        }
    } else if rate_total == 0 {
        IntegrityCheck {
            code: "I04".into(),
            title: "汇率记录陈旧".into(),
            status: "info".into(),
            detail: "还没有任何汇率记录，无可评估项。".into(),
            count: 0,
        }
    } else {
        IntegrityCheck {
            code: "I04".into(),
            title: "汇率记录陈旧".into(),
            status: "ok".into(),
            detail: format!("{} 条汇率记录均在 90 天内，较新鲜。", rate_total),
            count: 0,
        }
    });

    // ── I05 孤儿外键：task_completions.template_id 指向不存在的模板 ──
    let orphan_done: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM task_completions tc
              WHERE tc.template_id IS NOT NULL
                AND NOT EXISTS (SELECT 1 FROM task_templates t WHERE t.id=tc.template_id)",
            [],
            |r| r.get(0),
        )
        .map_err(|e| e.to_string())?;
    // ★ 空态纪律：0 条完成记录时不能写「外键引用均有效」（空真，等于假装核对过）
    checks.push(if total_done == 0 {
        IntegrityCheck {
            code: "I05".into(),
            title: "完成记录孤儿引用".into(),
            status: "info".into(),
            detail: "还没有任何完成记录——无从核对引用。打过卡后这里会核对每条记录引用的任务模板是否存在。".into(),
            count: 0,
        }
    } else if orphan_done > 0 {
        IntegrityCheck {
            code: "I05".into(),
            title: "完成记录孤儿引用".into(),
            status: "fail".into(),
            detail: format!(
                "共 {} 条完成记录，其中 {} 条引用了不存在的任务模板（template_id 悬空）。历史数据归属缺失，建议核查。",
                total_done, orphan_done
            ),
            count: orphan_done,
        }
    } else {
        IntegrityCheck {
            code: "I05".into(),
            title: "完成记录孤儿引用".into(),
            status: "ok".into(),
            detail: format!(
                "{} 条完成记录的外键引用均有效。",
                total_done
            ),
            count: total_done,
        }
    });

    // ── I06 孤儿外键：characters.account_id 指向不存在的账号 ──
    let char_total: i64 = conn
        .query_row("SELECT COUNT(*) FROM characters", [], |r| r.get(0))
        .map_err(|e| e.to_string())?;
    let orphan_char: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM characters c
              WHERE NOT EXISTS (SELECT 1 FROM accounts a WHERE a.id=c.account_id)",
            [],
            |r| r.get(0),
        )
        .map_err(|e| e.to_string())?;
    checks.push(if char_total == 0 {
        // ★ 空态纪律：还没有角色时不能写「角色的外键引用均有效」（空真）
        IntegrityCheck {
            code: "I06".into(),
            title: "角色孤儿引用".into(),
            status: "info".into(),
            detail: "还没有录入任何角色——无从核对引用。到「角色名录」录入角色后，\
                     这里会核对每个角色挂的账号是否存在。".into(),
            count: 0,
        }
    } else if orphan_char > 0 {
        IntegrityCheck {
            code: "I06".into(),
            title: "角色孤儿引用".into(),
            status: "fail".into(),
            detail: format!(
                "共 {} 个角色，其中 {} 个指向不存在的账号（account_id 悬空）。角色名录可能显示异常。",
                char_total, orphan_char
            ),
            count: orphan_char,
        }
    } else {
        IntegrityCheck {
            code: "I06".into(),
            title: "角色孤儿引用".into(),
            status: "ok".into(),
            detail: format!(
                "{} 个角色的外键引用均有效。",
                char_total
            ),
            count: char_total,
        }
    });

    // ── I07 死配额池：quota_pools 未被任何未归档模板引用 ──
    let dead_pool: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM quota_pools p
              WHERE NOT EXISTS (
                SELECT 1 FROM task_templates t
                 WHERE t.quota_pool_code = p.code AND t.archived_at IS NULL)",
            [],
            |r| r.get(0),
        )
        .map_err(|e| e.to_string())?;
    let pool_total: i64 = conn
        .query_row("SELECT COUNT(*) FROM quota_pools", [], |r| r.get(0))
        .map_err(|e| e.to_string())?;
    checks.push(if pool_total > 0 && dead_pool > 0 {
        IntegrityCheck {
            code: "I07".into(),
            title: "未引用的配额池".into(),
            status: "warn".into(),
            detail: format!(
                "{} 个配额池没有任何未归档模板引用（共 {} 个），不会产出任何消耗统计，可能是冗余配置。",
                dead_pool, pool_total
            ),
            count: dead_pool,
        }
    } else if pool_total == 0 {
        IntegrityCheck {
            code: "I07".into(),
            title: "未引用的配额池".into(),
            status: "info".into(),
            detail: "还没有配置配额池。".into(),
            count: 0,
        }
    } else {
        IntegrityCheck {
            code: "I07".into(),
            title: "未引用的配额池".into(),
            status: "ok".into(),
            detail: format!("{} 个配额池均被模板引用。", pool_total),
            count: 0,
        }
    });

    // ── I08 周期键分布（候选 7 兑现：把「分布」真正打出来，一眼看出键算错没有）──
    checks.push(i08_check(cycle_key_dist(conn)?));

    let (ok, warn, fail, info) = count_status(&checks);
    let total = checks.len();

    Ok(IntegrityReport {
        generated_at: now_ms(),
        checks,
        ok,
        warn,
        fail,
        info,
        total,
    })
}

/// 每款游戏的「任务模板近空」引导（候选 6/7 数据诚实：不编攻略，引导自建）。
pub fn template_gaps(conn: &Connection) -> Result<Vec<TemplateGap>, String> {
    log::info_kv("integrity", "template_gaps", "扫描模板近空引导", &[]);

    let mut st = conn
        .prepare(
            "SELECT g.code, g.name_cn,
                    COALESCE(SUM(CASE WHEN t.id IS NOT NULL THEN 1 ELSE 0 END),0) AS total,
                    COALESCE(SUM(CASE WHEN t.is_official_task=1 THEN 1 ELSE 0 END),0) AS official
               FROM games g
               LEFT JOIN task_templates t ON t.game_id=g.id AND t.archived_at IS NULL
              GROUP BY g.id, g.code, g.name_cn
              ORDER BY total ASC, g.code",
        )
        .map_err(|e| e.to_string())?;

    let rows = st
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, i64>(3)?,
            ))
        })
        .map_err(|e| e.to_string())?;

    let mut out = Vec::new();
    for row in rows {
        let (code, name, total, official) = row.map_err(|e| e.to_string())?;
        let near_empty = total < NEAR_EMPTY_THRESHOLD;
        let guidance = if total == 0 {
            format!(
                "「{}」还没有任何任务模板。BrickDeck 不编攻略——把你在游戏里实际在做的事，\
                 到「任务模板」页逐条记成模板（自建，confidence 默认 unconfirmed），\
                 排班和打卡会自动带上它们。",
                name
            )
        } else if near_empty {
            format!(
                "「{}」仅有 {} 条模板，覆盖可能不全。发现新的日常/周常值得刷，就去「任务模板」补一条，排班会更准。",
                name, total
            )
        } else {
            format!("「{}」已有 {} 条模板，覆盖较完整。", name, total)
        };
        out.push(TemplateGap {
            game_code: code,
            game_name: name,
            template_count: total,
            official_count: official,
            near_empty,
            guidance,
        });
    }
    Ok(out)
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

    fn seed_game(c: &Connection, code: &str) -> i64 {
        c.execute(
            "INSERT INTO games (uuid,code,name_cn,risk_level,created_at,updated_at)
             VALUES (?1,?2,?3,'low',0,0)",
            rusqlite::params![format!("g-{}", code), code, code],
        )
        .unwrap();
        c.last_insert_rowid()
    }

    #[test]
    fn 体检覆盖七项且无空表误报() {
        let c = mem();
        let r = data_integrity(&c).unwrap();
        assert!(r.checks.len() >= 8, "体检项不足 8：{}", r.checks.len());
        for code in ["I01", "I02", "I03", "I04", "I05", "I06", "I07", "I08"] {
            assert!(r.checks.iter().any(|x| x.code == code), "缺少体检 {}", code);
        }
        // 空表（无完成记录 / 无孤儿）不应被判 fail
        let i02 = r.checks.iter().find(|x| x.code == "I02").unwrap();
        assert_ne!(i02.status, "fail");
        let i05 = r.checks.iter().find(|x| x.code == "I05").unwrap();
        assert_ne!(i05.status, "fail");
        let i06 = r.checks.iter().find(|x| x.code == "I06").unwrap();
        assert_ne!(i06.status, "fail");
        // I01 在空表与有表时都只能是 info/ok，绝不 fail（诚实显示）
        let i01 = r.checks.iter().find(|x| x.code == "I01").unwrap();
        assert!(["info", "ok"].contains(&i01.status.as_str()));
    }

    /// ★ v4.50.0：这是「一个数区分不了两种状态」这条纪律在体检计数上的第四代实例。
    ///
    /// 修之前：报告只有 ok/warn/fail 三个数，而真实库上是
    /// **8 项检查 / ok=4 / warn=0 / fail=0** ⇒ 三个数加起来是 4，列表却有 8 行。
    /// 前端概览只念这三个数 ⇒ 用户看到「正常 4 / 留意 0 / 异常 0」，
    /// 而下面还躺着 4 行蓝色的「说明」—— **没评出来被显示成没问题**。
    #[test]
    fn 四种状态计数之和必须等于检查项总数() {
        let c = mem();
        let r = data_integrity(&c).unwrap();
        assert_eq!(r.total, r.checks.len(), "total 必须等于列表长度");
        assert_eq!(
            r.ok + r.warn + r.fail + r.info,
            r.total,
            "四个状态计数之和必须等于总数：ok={} warn={} fail={} info={} total={}",
            r.ok, r.warn, r.fail, r.info, r.total
        );
        // ★ 反向断言：空库上必定存在 info 档（没评出来），
        //   如果这条变红说明 info 又被吞掉了 —— 那正是本次要修的病。
        assert!(
            r.info > 0,
            "空库上应当至少有 1 项处于 info（未评）档，实测 info=0 —— info 又被漏统计了"
        );
        // ★ 不许把 info 算进 ok：两者在前端是两种完全不同的含义
        assert!(r.ok < r.total, "ok 不应等于总数，否则等于把未评项说成正常");
    }

    /// 未登记的状态不许凭空消失 —— 必须落进 info 档，且总数仍然对得上。
    #[test]
    fn 未登记的状态归入info而不是消失() {
        let one = IntegrityCheck {
            code: "UT".into(),
            title: "未登记状态".into(),
            status: "brand_new_status".into(),
            detail: "".into(),
            count: 0,
        };
        let ok = IntegrityCheck {
            code: "OK".into(),
            title: "正常".into(),
            status: "ok".into(),
            detail: "".into(),
            count: 0,
        };
        let (o, w, f, i) = count_status(&[one, ok]);
        assert_eq!((o, w, f, i), (1, 0, 0, 1), "未知状态必须落进 info 档而不是归零");
    }

    #[test]
    fn 空周期键触发失败() {
        let c = mem();
        let gid = seed_game(&c, "ut_x");
        c.execute(
            "INSERT INTO accounts (uuid,game_id,label,status,created_at,updated_at)
             VALUES ('a-x',?1,'a','active',0,0)",
            rusqlite::params![gid],
        )
        .unwrap();
        let aid = c.last_insert_rowid();
        c.execute(
            "INSERT INTO task_completions (uuid,account_id,cycle_key,completed_at,fill_source,fill_confidence,outputs_json,created_at)
             VALUES ('tc-x',?1,'',0,'manual','observed','[]',0)",
            rusqlite::params![aid],
        )
        .unwrap();
        let r = data_integrity(&c).unwrap();
        let i02 = r.checks.iter().find(|x| x.code == "I02").unwrap();
        assert_eq!(i02.status, "fail");
        assert!(r.fail >= 1);
    }

    #[test]
    fn 模板近空引导覆盖每款游戏() {
        let c = mem();
        let ga = seed_game(&c, "ut_aaa");
        let gb = seed_game(&c, "ut_bbb");
        // 只给 bbb 建 1 条模板（近空），aaa 0 条
        c.execute(
            "INSERT INTO task_templates (uuid,game_id,task_code,name,cycle,confidence,version_locked,created_at,updated_at)
             VALUES ('t-b',?1,'u-b','日常','daily','unconfirmed',0,0,0)",
            rusqlite::params![gb],
        )
        .unwrap();
        let gaps = template_gaps(&c).unwrap();
        // seed 还内置了七款游戏，故总数 >= 2，只断言我们关心的两条
        let aaa = gaps.iter().find(|g| g.game_code == "ut_aaa").unwrap();
        assert!(aaa.near_empty && aaa.template_count == 0);
        let bbb = gaps.iter().find(|g| g.game_code == "ut_bbb").unwrap();
        assert!(bbb.near_empty && bbb.template_count == 1);
        // 引导文案不得出现「攻略」之类的编造承诺
        assert!(aaa.guidance.contains("不编攻略") || aaa.guidance.contains("任务模板"));
        let _ = ga;
    }

    #[test]
    fn 周期键分布检出错配() {
        let c = mem();
        let gid = seed_game(&c, "ut_i08");
        c.execute(
            "INSERT INTO accounts (uuid,game_id,label,status,created_at,updated_at) VALUES ('a-i08',?1,'a','active',0,0)",
            rusqlite::params![gid],
        )
        .unwrap();
        let aid = c.last_insert_rowid();
        // 一个 daily 模板配 daily 键（正确）；一个 daily 模板故意配 weekly 键（周期算错，应被检出）
        c.execute(
            "INSERT INTO task_templates (uuid,game_id,task_code,name,cycle,confidence,version_locked,created_at,updated_at) VALUES ('t-i08-good',?1,'u-i08-good','日常','daily','unconfirmed',0,0,0)",
            rusqlite::params![gid],
        )
        .unwrap();
        let tid_good = c.last_insert_rowid();
        c.execute(
            "INSERT INTO task_templates (uuid,game_id,task_code,name,cycle,confidence,version_locked,created_at,updated_at) VALUES ('t-i08-bad',?1,'u-i08-bad','日常','daily','unconfirmed',0,0,0)",
            rusqlite::params![gid],
        )
        .unwrap();
        let tid_bad = c.last_insert_rowid();
        c.execute(
            "INSERT INTO task_completions (uuid,account_id,template_id,cycle_key,completed_at,fill_source,fill_confidence,outputs_json,created_at) VALUES ('tc-i08-g',?1,?2,'daily:2026-09-25',0,'manual','observed','[]',0)",
            rusqlite::params![aid, tid_good],
        )
        .unwrap();
        c.execute(
            "INSERT INTO task_completions (uuid,account_id,template_id,cycle_key,completed_at,fill_source,fill_confidence,outputs_json,created_at) VALUES ('tc-i08-b',?1,?2,'weekly:2026-W39',0,'manual','observed','[]',0)",
            rusqlite::params![aid, tid_bad],
        )
        .unwrap();
        let r = data_integrity(&c).unwrap();
        let i08 = r.checks.iter().find(|x| x.code == "I08").unwrap();
        assert_eq!(i08.status, "warn", "daily 模板配 weekly 键应被检出");
        assert!(i08.detail.contains("u-i08-bad"), "应列出异常模板：{}", i08.detail);

        // 全 daily 键时应为 ok（无 once/unlimited 误报）
        let c2 = mem();
        let gid2 = seed_game(&c2, "ut_i08b");
        c2.execute(
            "INSERT INTO accounts (uuid,game_id,label,status,created_at,updated_at) VALUES ('a-i08b',?1,'a','active',0,0)",
            rusqlite::params![gid2],
        )
        .unwrap();
        let aid2 = c2.last_insert_rowid();
        c2.execute(
            "INSERT INTO task_templates (uuid,game_id,task_code,name,cycle,confidence,version_locked,created_at,updated_at) VALUES ('t-i08b',?1,'u-i08b','日常','daily','unconfirmed',0,0,0)",
            rusqlite::params![gid2],
        )
        .unwrap();
        let tid2 = c2.last_insert_rowid();
        c2.execute(
            "INSERT INTO task_completions (uuid,account_id,template_id,cycle_key,completed_at,fill_source,fill_confidence,outputs_json,created_at) VALUES ('tc-i08b',?1,?2,'daily:2026-09-25',0,'manual','observed','[]',0)",
            rusqlite::params![aid2, tid2],
        )
        .unwrap();
        let r2 = data_integrity(&c2).unwrap();
        let i08b = r2.checks.iter().find(|x| x.code == "I08").unwrap();
        assert_eq!(i08b.status, "ok", "daily 模板配 daily 键应为正常");
    }

    /// 建一个「游戏 + 账号」，返回 (game_id, account_id)
    fn seed_game_acct(c: &Connection, code: &str) -> (i64, i64) {
        let gid = seed_game(c, code);
        c.execute(
            "INSERT INTO accounts (uuid,game_id,label,status,created_at,updated_at)
             VALUES (?1,?2,'a','active',0,0)",
            rusqlite::params![format!("a-{}", code), gid],
        )
        .unwrap();
        (gid, c.last_insert_rowid())
    }

    fn add_tpl(c: &Connection, gid: i64, tid: &str, tcode: &str, cycle: &str) -> i64 {
        c.execute(
            "INSERT INTO task_templates (uuid,game_id,task_code,name,cycle,confidence,version_locked,created_at,updated_at)
             VALUES (?1,?2,?3,'x',?4,'unconfirmed',0,0,0)",
            rusqlite::params![tid, gid, tcode, cycle],
        )
        .unwrap();
        c.last_insert_rowid()
    }

    fn add_done(c: &Connection, aid: i64, tid: i64, key: &str, did: &str) {
        c.execute(
            "INSERT INTO task_completions (uuid,account_id,template_id,cycle_key,completed_at,fill_source,fill_confidence,outputs_json,created_at)
             VALUES (?1,?2,?3,?4,0,'manual','observed','[]',0)",
            rusqlite::params![did, aid, tid, key],
        )
        .unwrap();
    }

    /// ★ v4.38.0：同一份体检里 I01/I04/I07 的空态做对了，I02/I03/I05/I06 没做对。
    ///   这四条把「空态必须是 info、不许写空真陈述」钉死，避免再照抄漏分支。
    fn i_code(rep: &IntegrityReport, code: &str) -> IntegrityCheck {
        rep.checks.iter().find(|x| x.code == code).unwrap().clone()
    }

    #[test]
    fn 空态时i02与i05如实说还没有完成记录() {
        let c = mem();
        // 显式清空，避免 migrate seed 的数据让空态测不出来
        c.execute("DELETE FROM task_completions", []).unwrap();
        let rep = data_integrity(&c).unwrap();

        let i02 = i_code(&rep, "I02");
        assert_eq!(i02.status, "info", "I02 空态不许报 ok：{}", i02.detail);
        assert!(i02.detail.contains("还没有任何完成记录"), "{}", i02.detail);
        assert!(
            !i02.detail.contains("均有周期键"),
            "0 条记录时写「均有周期键」是空真陈述：{}",
            i02.detail
        );

        let i05 = i_code(&rep, "I05");
        assert_eq!(i05.status, "info", "I05 空态不许报 ok：{}", i05.detail);
        assert!(
            !i05.detail.contains("外键引用均有效"),
            "0 条记录时写「引用均有效」是空真陈述：{}",
            i05.detail
        );
    }

    #[test]
    fn 空态时i03与i06如实说还没有模板角色() {
        let c = mem();
        c.execute("DELETE FROM task_completions", []).unwrap();
        c.execute("DELETE FROM task_templates", []).unwrap();
        c.execute("DELETE FROM characters", []).unwrap();
        let rep = data_integrity(&c).unwrap();

        let i03 = i_code(&rep, "I03");
        assert_eq!(i03.status, "info", "I03 空态不许报 ok：{}", i03.detail);
        assert!(
            !i03.detail.contains("均为合法值"),
            "0 条模板时写「均为合法值」是空真陈述：{}",
            i03.detail
        );

        let i06 = i_code(&rep, "I06");
        assert_eq!(i06.status, "info", "I06 空态不许报 ok：{}", i06.detail);
        assert!(
            !i06.detail.contains("外键引用均有效"),
            "0 个角色时写「引用均有效」是空真陈述：{}",
            i06.detail
        );
    }

    #[test]
    fn 有数据时i02与i05照常判异常且带上总量() {
        let c = mem();
        let (gid, aid) = seed_game_acct(&c, "ut_i0502");
        let t = add_tpl(&c, gid, "t-i0502", "u-i0502", "daily");
        // 一条正常（带周期键、模板存在）
        add_done(&c, aid, t, "daily:2026-10-02", "tc-i0502-ok");
        // 一条周期键为空（I02 应判 fail）
        c.execute(
            "INSERT INTO task_completions (uuid,account_id,template_id,cycle_key,completed_at,fill_source,fill_confidence,outputs_json,created_at)
             VALUES ('tc-i0502-null',?1,?2,'',0,'manual','observed','[]',0)",
            rusqlite::params![aid, t],
        )
        .unwrap();
        let rep = data_integrity(&c).unwrap();
        let i02 = i_code(&rep, "I02");
        assert_eq!(i02.status, "fail");
        assert!(i02.detail.contains("共 2 条完成记录"), "异常文案要带总量：{}", i02.detail);
        // 模板都存在，I05 应为 ok 且带总量（不是 info）
        let i05 = i_code(&rep, "I05");
        assert_eq!(i05.status, "ok", "有数据且无孤儿应为 ok：{}", i05.detail);
        assert!(i05.detail.contains("2 条完成记录"), "{}", i05.detail);
    }

    #[test]
    fn 零完成记录时如实说无从核对而不是报ok() {
        // ★ 真库实测 task_completions = 0 行时，旧实现会输出 ok + 「各模板的完成记录周期键与模板周期一致」——
        //   那是拿空数据冒充「已核对」，正是「界面在说谎」。这一条把正确行为钉死。
        let c = mem();
        let r = data_integrity(&c).unwrap();
        let i08 = r.checks.iter().find(|x| x.code == "I08").unwrap();
        assert_eq!(i08.status, "info", "一条完成记录都没有，绝不能报 ok");
        assert!(
            i08.detail.contains("还没有任何完成记录"),
            "详情要如实说明：{}",
            i08.detail
        );
        assert!(
            !i08.detail.contains("各模板的完成记录周期键与模板周期一致"),
            "不得拿空数据伪装成已核对：{}",
            i08.detail
        );
        let d = cycle_key_dist(&c).unwrap();
        assert_eq!(d.total, 0);
        assert_eq!(d.checked, 0);
    }

    #[test]
    fn 有完成记录时把周期键分布写进详情() {
        let c = mem();
        let (gid, aid) = seed_game_acct(&c, "ut_i08d");
        let d_tpl = add_tpl(&c, gid, "t-i08dd", "u-i08dd", "daily");
        let w_tpl = add_tpl(&c, gid, "t-i08ww", "u-i08ww", "weekly");
        add_done(&c, aid, d_tpl, "daily:2026-10-02", "tc-i08dd1");
        add_done(&c, aid, d_tpl, "daily:2026-10-03", "tc-i08dd2");
        add_done(&c, aid, w_tpl, "weekly:2026-W40", "tc-i08ww1");
        add_done(&c, aid, w_tpl, "weekly:2026-W40", "tc-i08ww2");
        add_done(&c, aid, w_tpl, "weekly:2026-W41", "tc-i08ww3");

        let d = cycle_key_dist(&c).unwrap();
        assert_eq!(d.total, 5);
        assert_eq!(d.checked, 5);
        assert_eq!(d.bad.len(), 0, "daily↔daily / weekly↔weekly 不该告警");
        // 分布按条数降序
        assert_eq!(
            d.actual,
            vec![
                ("weekly".to_string(), 3),
                ("daily".to_string(), 2)
            ]
        );
        // migrate::run 会 seed 七款游戏（自带模板），故声明周期只能断言「至少含我插的那条」，
        // 不能钉死具体条数——本项目单测的老坑：不许假定表为空。
        assert!(d.declared.iter().any(|(k, v)| k == "daily" && *v >= 1));
        assert!(d.declared.iter().any(|(k, v)| k == "weekly" && *v >= 1));

        let r = data_integrity(&c).unwrap();
        let i08 = r.checks.iter().find(|x| x.code == "I08").unwrap();
        assert_eq!(i08.status, "ok");
        assert!(i08.detail.contains("核对 5 条"), "详情：{}", i08.detail);
        assert!(i08.detail.contains("daily×2"), "详情应带出实际分布：{}", i08.detail);
        assert!(i08.detail.contains("weekly×3"));
    }

    #[test]
    fn 未知周期键前缀判为异常并点名模板() {
        let c = mem();
        let (gid, aid) = seed_game_acct(&c, "ut_i08w");
        let t = add_tpl(&c, gid, "t-i08w", "u-weird", "daily");
        add_done(&c, aid, t, "weird:1", "tc-i08w1");

        let d = cycle_key_dist(&c).unwrap();
        assert_eq!(d.bad, vec!["u-weird".to_string()]);
        let rep = data_integrity(&c).unwrap();
        let i08 = rep.checks.iter().find(|x| x.code == "I08").unwrap();
        assert_eq!(i08.status, "warn");
        assert!(i08.detail.contains("weird"), "未知前缀要写进详情：{}", i08.detail);
    }

    #[test]
    fn 完成记录全挂在归档模板上时如实说无从核对() {
        let c = mem();
        let (gid, aid) = seed_game_acct(&c, "ut_i08a");
        let t = add_tpl(&c, gid, "t-i08a", "u-arch", "daily");
        c.execute(
            "UPDATE task_templates SET archived_at=1 WHERE id=?1",
            rusqlite::params![t],
        )
        .unwrap();
        add_done(&c, aid, t, "daily:2026-10-02", "tc-i08a1");

        let d = cycle_key_dist(&c).unwrap();
        assert_eq!(d.total, 1, "总数仍应算得到");
        assert_eq!(d.checked, 0, "归档模板不该参与核对");
        let rep = data_integrity(&c).unwrap();
        let i08 = rep.checks.iter().find(|x| x.code == "I08").unwrap();
        assert_eq!(i08.status, "warn");
        assert!(i08.detail.contains("无从核对"), "详情：{}", i08.detail);
    }
}
