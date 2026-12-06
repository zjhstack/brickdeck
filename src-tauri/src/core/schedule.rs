// T-SCHED-01 多角色日程排程
//
// 场景：用户有 106 个角色（诛仙 4 账号 18 角色 / DNF 6 账号 80 角色 / 冒险岛 2 账号 8 角色）
// 问题：谁今天该干什么？按什么顺序？会不会漏？
//
// 排程依据（全部来自官方规则域，非收益假设）：
//   1. 周期剩余：日任务当天未完成 → 优先
//   2. 次数上限：周任务本周已用次数 / 上限
//   3. 硬性门槛：角色等级、名望是否满足
//   4. 时间窗口：官方公布的活动时段
//
// ⚠️ 本模块只做「排班建议 + 提醒」，不产生任何游戏操作。

use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// 「快过期」判定窗口：距日界不足 6 小时才算紧急。
/// 原实现用 24 小时，导致该加分项几乎恒真（见 build_schedule 内注释）。
const URGENT_WINDOW_MS: i64 = 6 * 3_600_000;

/// 一条排程项
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScheduleItem {
    pub character_id: Option<i64>,
    pub character_label: String,
    pub account_id: i64,
    pub account_label: String,
    pub template_id: i64,
    pub task_name: String,
    pub cycle: String,
    /// 优先级分数，越大越靠前
    pub priority: i64,
    /// 推荐理由（给用户看的）
    pub reason: String,
    /// 今日/本周是否已用次数
    pub used: i64,
    /// 上限（None 表示官方未给，不假设）
    pub max_times: Option<i64>,
    /// 是否因门槛不满足而跳过
    pub blocked_reason: Option<String>,
    pub estimated_minutes: Option<i64>,
}

/// 排程请求
#[derive(Debug, Clone, Deserialize)]
pub struct ScheduleRequest {
    pub game_id: i64,
    pub account_ids: Vec<i64>,
    /// 时间预算（分钟），用于截断列表
    pub budget_minutes: Option<i64>,
}

/// 角色门槛（由用户录入，不自动探测游戏）
#[derive(Debug, Clone, Deserialize)]
pub struct CharacterProfile {
    pub id: Option<i64>,
    pub label: String,
    pub account_id: i64,
    pub account_label: String,
    /// 等级
    pub level: Option<i64>,
    /// 名望 / 战力 / 评分（不同游戏含义不同）
    pub power: Option<i64>,
}

/// 从数据库加载某账号的角色档案（按主角色优先、名称排序）
fn load_profiles(conn: &Connection, account_id: i64) -> rusqlite::Result<Vec<CharacterProfile>> {
    let mut stmt = conn.prepare(
        "SELECT ch.id, ch.name, a.id, a.label, ch.level, ch.power
           FROM characters ch
           JOIN accounts a ON a.id = ch.account_id
          WHERE ch.account_id = ?1 AND ch.status = 'active'
          ORDER BY ch.is_main DESC, ch.name",
    )?;
    let rows = stmt.query_map([account_id], |r| {
        Ok(CharacterProfile {
            id: Some(r.get(0)?),
            label: r.get(1)?,
            account_id: r.get(2)?,
            account_label: r.get(3)?,
            level: r.get(4)?,
            power: r.get(5)?,
        })
    })?;
    rows.collect()
}

/// 构建排程
///
/// 优先级打分：
///   +100  日任务当天未完成
///    +60  周任务本周剩余次数占比高
///    +40  距离周期重置不足 24 小时（快过期）
///    +20  有明确官方时间窗口且当前在窗口内
///   -999  门槛不满足（直接标记 blocked，不参与排序）
pub fn build_schedule(
    conn: &Connection,
    req: ScheduleRequest,
    profiles: Vec<CharacterProfile>,
) -> rusqlite::Result<Vec<ScheduleItem>> {
    let mut items = Vec::new();

    // ★ account_ids 为空 = 「该游戏全部账号」。
    //   用户有 106 个角色，逐个账号切换看排班根本不现实，
    //   所以空列表语义定义为全量，而不是什么都不做。
    let account_ids: Vec<i64> = if req.account_ids.is_empty() {
        let mut stmt = conn.prepare(
            "SELECT id FROM accounts WHERE game_id=?1 AND status='active' ORDER BY label",
        )?;
        let rows = stmt.query_map([req.game_id], |r| r.get::<_, i64>(0))?;
        rows.collect::<Result<Vec<_>, _>>()?
    } else {
        req.account_ids.clone()
    };

    // ★ 不要写 let now_ms = now_ms(); —— 变量会遮蔽同名函数，
    //   之后任何 now_ms() 调用都会变成「调用一个 i64」(E0618)。
    //   auto_fill.rs 的 median 就踩过这个坑。
    let now = now_ms();
    // 距「今日重置点」的剩余毫秒（用于「快过期」加分）
    // ★ v4.3.0：改用规则感知的边界 —— 既然周期边界由 `cycle_reset_rules` 定义，
    //   临期判定就必须用同一条边界，否则「快过期加分」会按 00:00 算而周期按 06:00 换。
    //   无规则时 `next_daily_boundary_ms` 退回「次日 00:00（UTC+8）」，
    //   与原 `next_day_boundary` 完全一致（原实现写死 UTC 午夜会差 8 小时，已修）。
    let day_end = crate::core::completion::next_daily_boundary_ms(conn, req.game_id, now);

    // ★ 模板只加载一次（原实现放在角色循环内，106 个角色 = prepare 106 次同一条 SQL）
    let templates = load_templates(conn, req.game_id)?;
    // ★ 完成次数一次性聚合（原实现对每个「角色 × 模板」查一次，
    //   106 角色 × 10 模板 = 1060 次查询，全量排程会明显卡顿）
    let used_map = load_used_map(conn, req.game_id)?;

    for acct in &account_ids {
        let (acct_label, _) = account_label(conn, *acct)?;

        // ★ 没有外部传入档案时，主动从 characters 表加载该账号的角色。
        //   原先一律退化成「未指定角色」，导致诛仙 18 个角色（含跨区服的 1002）
        //   全被折叠成一条，排班看起来是空的 —— 数据明明在库里，界面却用不上。
        let chars: Vec<CharacterProfile> = if profiles.is_empty() {
            let mut v = load_profiles(conn, *acct)?;
            if v.is_empty() {
                // 该账号尚未录入角色：退化为账号级排程
                v.push(CharacterProfile {
                    id: None,
                    label: "（未录入角色）".to_string(),
                    account_id: *acct,
                    account_label: acct_label.clone(),
                    level: None,
                    power: None,
                });
            }
            v
        } else {
            profiles
                .iter()
                .filter(|p| p.account_id == *acct)
                .cloned()
                .collect()
        };

        for ch in &chars {
            for t in &templates {
                let tid = t.id;
                let cycle = t.cycle.clone();
                let tname = t.name.clone();
                let dur = t.dur;
                // 门槛校验：等级/名望不满足则标记 blocked，不参与排序
                if let Some(block) = check_blocked(&t.prereq, ch) {
                    items.push(ScheduleItem {
                        character_id: ch.id,
                        character_label: ch.label.clone(),
                        account_id: *acct,
                        account_label: acct_label.clone(),
                        template_id: tid,
                        task_name: tname,
                        cycle: cycle.clone(),
                        priority: -999,
                        reason: "门槛不满足".to_string(),
                        used: 0,
                        max_times: None,
                        blocked_reason: Some(block),
                        estimated_minutes: dur,
                    });
                    continue;
                }

                let max_times = parse_max_times(&t.limits, &cycle);
                // ★ 从预加载的聚合表取，不再逐条查库
                // ★ v4.3.0：键必须走规则感知入口，否则"配了 06:00 重置"排班却按 00:00 算
                let used = used_map
                    .get(&(
                        tid,
                        *acct,
                        ch.id,
                        crate::core::completion::cycle_key_for(conn, req.game_id, &cycle, now),
                    ))
                    .copied()
                    .unwrap_or(0);

                // 已达上限 → 跳过
                if let Some(mx) = max_times {
                    if used >= mx {
                        continue;
                    }
                }

                let mut priority = 0i64;
                let mut reasons = Vec::new();

                match cycle.as_str() {
                    "daily" => {
                        if used == 0 {
                            priority += 100;
                            reasons.push("今日未做".to_string());
                        }
                        // ★ 原来是 `day_end - now < 86_400_000`（不足 24 小时），
                        //   但 day_end 就是"下一个日界"，差值必然 < 24h ——
                        //   这个条件【几乎恒真】，+40 分变成常量，加分项形同虚设。
                        //   改为：距重置不足 6 小时 且 还没做 → 才算"快过期"。
                        let remain_ms = day_end - now;
                        if used == 0 && remain_ms < URGENT_WINDOW_MS {
                            priority += 40;
                            let h = remain_ms / 3_600_000;
                            reasons.push(if h <= 0 {
                                "今日即将重置".to_string()
                            } else {
                                format!("距重置不足 {} 小时", h)
                            });
                        }
                    }
                    "weekly" => {
                        priority += 60;
                        if let Some(mx) = max_times {
                            if mx > 0 {
                                let remain = mx - used;
                                priority += (remain * 100 / mx).min(40);
                                reasons.push(format!("本周还剩 {}/{} 次", remain, mx));
                            }
                        } else {
                            reasons.push("周常".to_string());
                        }
                    }
                    "monthly" => {
                        priority += 30;
                        reasons.push("月常".to_string());
                    }
                    "seasonal" => {
                        priority += 10;
                        reasons.push("赛季任务".to_string());
                    }
                    _ => {}
                }

                // 耗时短者优先（快速清理）
                if let Some(d) = dur {
                    if d <= 5 {
                        priority += 15;
                        reasons.push("耗时短".to_string());
                    }
                }

                items.push(ScheduleItem {
                    character_id: ch.id,
                    character_label: ch.label.clone(),
                    account_id: *acct,
                    account_label: acct_label.clone(),
                    template_id: tid,
                    task_name: tname,
                    cycle,
                    priority,
                    reason: reasons.join(" · "),
                    used,
                    max_times,
                    blocked_reason: None,
                    estimated_minutes: dur,
                });
            }
        }
    }

    // 排序：优先级降序 → 耗时升序 → 名称稳定序
    items.sort_by(|a, b| {
        b.priority
            .cmp(&a.priority)
            .then(
                a.estimated_minutes
                    .unwrap_or(999)
                    .cmp(&b.estimated_minutes.unwrap_or(999)),
            )
            .then(a.task_name.cmp(&b.task_name))
    });

    // 按时间预算截断
    if let Some(budget) = req.budget_minutes {
        let mut acc = 0i64;
        let mut kept = Vec::new();
        for it in items {
            let cost = it.estimated_minutes.unwrap_or(15);
            if acc + cost > budget && !kept.is_empty() {
                continue;
            }
            acc += cost;
            kept.push(it);
        }
        return Ok(kept);
    }

    Ok(items)
}

/// 任务模板（一次加载，避免在角色循环里反复 prepare 同一条 SQL）
struct TemplateInfo {
    id: i64,
    name: String,
    cycle: String,
    limits: Option<String>,
    prereq: Option<String>,
    dur: Option<i64>,
}

fn load_templates(conn: &Connection, game_id: i64) -> rusqlite::Result<Vec<TemplateInfo>> {
    let mut stmt = conn.prepare(
        "SELECT id, name, cycle, limits_json, prerequisites_json, duration_estimate_min
           FROM task_templates
          WHERE game_id=?1 AND archived_at IS NULL
          ORDER BY id",
    )?;
    let rows = stmt.query_map([game_id], |r| {
        Ok(TemplateInfo {
            id: r.get(0)?,
            name: r.get(1)?,
            cycle: r.get(2)?,
            limits: r.get(3)?,
            prereq: r.get(4)?,
            dur: r.get(5)?,
        })
    })?;
    rows.collect()
}

/// 完成次数聚合表：key = (模板, 账号, 角色, 周期键)
///
/// ★ 一次 GROUP BY 替代「角色 × 模板」逐条 COUNT(*)。
///   106 角色 × 10 模板 = 1060 次查询 → 1 次。
///   character_id 为 NULL 的账号级记录也一并纳入（用 Option 作 key）。
fn load_used_map(
    conn: &Connection,
    game_id: i64,
) -> rusqlite::Result<HashMap<(i64, i64, Option<i64>, String), i64>> {
    let mut stmt = conn.prepare(
        "SELECT tc.template_id, tc.account_id, tc.character_id, tc.cycle_key, COUNT(*)
           FROM task_completions tc
           JOIN task_templates t ON t.id = tc.template_id
          WHERE t.game_id = ?1
          GROUP BY tc.template_id, tc.account_id, tc.character_id, tc.cycle_key",
    )?;
    let rows = stmt.query_map([game_id], |r| {
        Ok((
            r.get::<_, i64>(0)?,
            r.get::<_, i64>(1)?,
            r.get::<_, Option<i64>>(2)?,
            r.get::<_, String>(3)?,
            r.get::<_, i64>(4)?,
        ))
    })?;
    let mut m = HashMap::new();
    for r in rows {
        let (t, a, c, k, n) = r?;
        m.insert((t, a, c, k), n);
    }
    Ok(m)
}

/// 门槛校验
fn check_blocked(prereq: &Option<String>, ch: &CharacterProfile) -> Option<String> {
    let s = prereq.as_deref()?;
    let v: Vec<serde_json::Value> = serde_json::from_str(s).ok()?;
    for p in v {
        let ptype = p.get("type").and_then(|x| x.as_str()).unwrap_or("");
        let need = p.get("value").and_then(|x| x.as_i64());
        let conf = p
            .get("confidence")
            .and_then(|x| x.as_str())
            .unwrap_or("unconfirmed");
        // 只校验官方确定的门槛，估算门槛不作为阻塞条件
        if conf != "confirmed" {
            continue;
        }
        match ptype {
            "level" => {
                if let (Some(need), Some(have)) = (need, ch.level) {
                    if have < need {
                        return Some(format!("等级不足（需 {} 级，当前 {} 级）", need, have));
                    }
                }
            }
            "fame" | "power" | "gear_score" => {
                if let (Some(need), Some(have)) = (need, ch.power) {
                    if have < need {
                        return Some(format!("战力/名望不足（需 {}，当前 {}）", need, have));
                    }
                }
            }
            _ => {}
        }
    }
    None
}

/// 解析周期上限（次数）
///
/// ★ 只认「次数」型上限。若 limit 带 `unit`（如活跃度点、疲劳值），
///   那 max 是**数值**而不是次数，绝不能拿它和「已完成次数」比较。
///   例：星历活跃度 2000 点的 max=2000 unit=活跃度点，
///   若当成次数，used 永远 < 2000，这条周常会天天排进来且永远清不掉。
fn parse_max_times(limits: &Option<String>, cycle: &str) -> Option<i64> {
    let s = limits.as_deref()?;
    let v: Vec<serde_json::Value> = serde_json::from_str(s).ok()?;
    for l in v {
        let period = l.get("period").and_then(|x| x.as_str()).unwrap_or("");
        if period != cycle {
            continue;
        }
        // 带单位的不是次数上限，跳过
        if l.get("unit")
            .and_then(|x| x.as_str())
            .map(|u| !u.is_empty())
            .unwrap_or(false)
        {
            continue;
        }
        if let Some(mx) = l.get("max").and_then(|x| x.as_i64()) {
            return Some(mx);
        }
    }
    None
}

/// 单条查询版本（保留备用；主流程已改用 load_used_map 批量聚合）
#[allow(dead_code)]
fn used_count(
    conn: &Connection,
    template_id: i64,
    account_id: i64,
    character_id: Option<i64>,
    cycle: &str,
) -> rusqlite::Result<i64> {
    let key = crate::core::completion::cycle_key_for(
        conn,
        crate::core::completion::template_game_id(conn, template_id),
        cycle,
        now_ms(),
    );
    let n: i64 = match character_id {
        Some(cid) => conn
            .query_row(
                "SELECT COUNT(*) FROM task_completions
                 WHERE template_id=?1 AND account_id=?2 AND character_id=?3 AND cycle_key=?4",
                rusqlite::params![template_id, account_id, cid, key],
                |r| r.get(0),
            )
            .unwrap_or(0),
        None => conn
            .query_row(
                "SELECT COUNT(*) FROM task_completions
                 WHERE template_id=?1 AND account_id=?2 AND character_id IS NULL AND cycle_key=?3",
                rusqlite::params![template_id, account_id, key],
                |r| r.get(0),
            )
            .unwrap_or(0),
    };
    Ok(n)
}

fn account_label(conn: &Connection, id: i64) -> rusqlite::Result<(String, Option<i64>)> {
    conn.query_row(
        "SELECT label, server_id FROM accounts WHERE id=?1",
        [id],
        |r| Ok((r.get::<_, String>(0)?, r.get::<_, Option<i64>>(1)?)),
    )
}

/// 本地时区的「下一个重置点」时间戳（毫秒）
///
/// ★ v4.3.0：已改由 `completion::next_daily_boundary_ms` 提供（规则感知）。
///   这里不再保留实现，避免"两处各算一遍日界"。
///   历史教训（保留在文档里）：不能写成 `((now / day) + 1) * day` —— 那是 **UTC 午夜**，
///   对北京时间用户等于【次日 08:00】，用户在 20:00 看软件会被告知"还有 12 小时"而实际只剩 4 小时。
fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 门槛不足被标记blocked() {
        let prereq = Some(r#"[{"type":"level","value":115,"confidence":"confirmed"}]"#.to_string());
        let ch = CharacterProfile {
            id: Some(1),
            label: "小号".into(),
            account_id: 1,
            account_label: "A".into(),
            level: Some(80),
            power: None,
        };
        assert!(check_blocked(&prereq, &ch).is_some());
    }

    #[test]
    fn 门槛满足不阻塞() {
        let prereq = Some(r#"[{"type":"level","value":115,"confidence":"confirmed"}]"#.to_string());
        let ch = CharacterProfile {
            id: Some(1),
            label: "大号".into(),
            account_id: 1,
            account_label: "A".into(),
            level: Some(120),
            power: None,
        };
        assert!(check_blocked(&prereq, &ch).is_none());
    }

    #[test]
    fn 估算门槛不作为阻塞条件() {
        // confidence=estimate 的门槛不得阻塞排程（避免用不可靠数据挡住用户）
        let prereq =
            Some(r#"[{"type":"fame","value":999999,"confidence":"estimate"}]"#.to_string());
        let ch = CharacterProfile {
            id: Some(1),
            label: "X".into(),
            account_id: 1,
            account_label: "A".into(),
            level: None,
            power: Some(100),
        };
        assert!(check_blocked(&prereq, &ch).is_none());
    }

    #[test]
    fn 次数上限解析正确() {
        let l = Some(r#"[{"scope":"character","period":"weekly","max":7}]"#.to_string());
        assert_eq!(parse_max_times(&l, "weekly"), Some(7));
        assert_eq!(parse_max_times(&l, "daily"), None);
    }
}
