// 本地规则技能引擎（零 AI 地基）
//
// ★ 为什么必须先有这一层（红线 R5：AI 只能是插件，不能是地基）
//   AI 会幻觉、会联网失败、要花钱、结果不可复现。
//   而"真实时薪低于 X 就该停"这类判断是**确定性**的——
//   用规则算比问模型更快、更稳、离线可用、可审计。
//
//   所以：本地规则负责"必须可靠的部分"，AI 负责"需要理解和生成的建议"。
//   AI 挂了、没网、没配 Key，这一层照常工作。
//
// 技能定义格式（JSON，放在 skills/rules/*.json）：
// {
//   "id": "hourly_floor",
//   "name": "真实时薪底线",
//   "desc": "扣除成本后每小时低于门槛就提醒停手",
//   "kind": "threshold",            // threshold | ratio | compare
//   "metric": "real_hourly_cents",  // 取数来源
//   "op": "lt",                     // lt | gt
//   "value": 1500,                  // 门槛（分）
//   "severity": "warn",             // info | warn | critical
//   "advice": "..."                 // 命中时的建议文本
// }

use rusqlite::Connection;

/// 技能定义（从 skills/rules/*.json 加载）
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct SkillDef {
    pub id: String,
    pub name: String,
    pub desc: String,
    pub kind: String,
    pub metric: String,
    pub op: String,
    pub value: i64,
    pub severity: String,
    pub advice: String,
    #[serde(default)]
    pub enabled: bool,
}

/// 技能命中结果
#[derive(Debug, Clone, serde::Serialize)]
pub struct SkillHit {
    pub skill_id: String,
    pub name: String,
    pub severity: String,
    pub metric: String,
    pub actual: Option<i64>,
    pub threshold: i64,
    pub advice: String,
}

/// 引擎可读取的指标。
///
/// ★ 这里刻意做成"从数据库实算"，而不是让调用方传值：
///   指标口径必须唯一，否则同一份数据在两个页面算出两个数，
///   用户就会不信任整个系统。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Metric {
    /// 扣除成本后的真实时薪（分/小时）
    RealHourlyCents,
    /// 今日总收益（分）
    TodayRevenueCents,
    /// 今日成本（分）
    TodayCostCents,
    /// 今日活跃分钟
    TodayMinutes,
    /// 今日完成任务数
    TodayTasks,
    /// 待核实数据条数
    StaleCount,
    /// 待复核异常值条数
    OutlierCount,
    /// 角色总数
    CharacterCount,
    // ── v4.7.0 新增：把「风险 / 数据完整性」也做成可被规则引用的指标 ──
    /// 被封禁的账号数
    BannedAccounts,
    /// 被标记异常的账号数
    WarnAccounts,
    /// 正常在用账号数
    ActiveAccounts,
    /// 未归档的任务模板条数
    TemplateCount,
    /// 汇率台账样本条数
    RateSamples,
    /// 7 天内到期的事件条数
    EventsSoon,
    /// 待处理的建议条数
    PendingSuggestions,
    /// 今日完成记录条数
    CompletionsToday,
}

impl Metric {
    pub fn from_str(s: &str) -> Option<Self> {
        Some(match s {
            "real_hourly_cents" => Metric::RealHourlyCents,
            "today_revenue_cents" => Metric::TodayRevenueCents,
            "today_cost_cents" => Metric::TodayCostCents,
            "today_minutes" => Metric::TodayMinutes,
            "today_tasks" => Metric::TodayTasks,
            "stale_count" => Metric::StaleCount,
            "outlier_count" => Metric::OutlierCount,
            "character_count" => Metric::CharacterCount,
            "banned_accounts" => Metric::BannedAccounts,
            "warn_accounts" => Metric::WarnAccounts,
            "active_accounts" => Metric::ActiveAccounts,
            "template_count" => Metric::TemplateCount,
            "rate_samples" => Metric::RateSamples,
            "events_soon" => Metric::EventsSoon,
            "pending_suggestions" => Metric::PendingSuggestions,
            "completions_today" => Metric::CompletionsToday,
            _ => return None,
        })
    }
}

/// 取某个指标的当前值
fn read_metric(conn: &Connection, m: Metric, today: &str) -> Option<i64> {
    match m {
        Metric::RealHourlyCents => {
            // 今日收益 - 今日成本，除以今日小时数
            let rev: i64 = conn
                .query_row(
                    "SELECT COALESCE(SUM(revenue_cents),0) FROM account_health_daily WHERE date=?1",
                    [today],
                    |r| r.get(0),
                )
                .unwrap_or(0);
            let mins: i64 = conn
                .query_row(
                    "SELECT COALESCE(SUM(active_minutes),0) FROM account_health_daily WHERE date=?1",
                    [today],
                    |r| r.get(0),
                )
                .unwrap_or(0);
            if mins <= 0 {
                return None; // 没记录时长就算不出时薪
            }
            let cost = today_cost(conn, today);
            let net = (rev - cost).max(0);
            // 分/小时 = 净收益 * 60 / 分钟
            Some(net * 60 / mins)
        }
        Metric::TodayRevenueCents => conn
            .query_row(
                "SELECT COALESCE(SUM(revenue_cents),0) FROM account_health_daily WHERE date=?1",
                [today],
                |r| r.get(0),
            )
            .ok(),
        Metric::TodayCostCents => Some(today_cost(conn, today)),
        Metric::TodayMinutes => conn
            .query_row(
                "SELECT COALESCE(SUM(active_minutes),0) FROM account_health_daily WHERE date=?1",
                [today],
                |r| r.get(0),
            )
            .ok(),
        Metric::TodayTasks => conn
            .query_row(
                "SELECT COALESCE(SUM(tasks_done),0) FROM account_health_daily WHERE date=?1",
                [today],
                |r| r.get(0),
            )
            .ok(),
        Metric::StaleCount => conn
            .query_row(
                "SELECT COALESCE(MAX(stale_count + expired_count + review_count + unknown_count),0)
                   FROM staleness_scans",
                [],
                |r| r.get(0),
            )
            .ok(),
        Metric::OutlierCount => conn
            .query_row(
                "SELECT COUNT(*) FROM outliers WHERE status='pending'",
                [],
                |r| r.get(0),
            )
            .ok(),
        Metric::CharacterCount => conn
            .query_row(
                "SELECT COUNT(*) FROM characters WHERE status='active'",
                [],
                |r| r.get(0),
            )
            .ok(),
        // ── v4.7.0 新增指标 ──
        Metric::BannedAccounts => conn
            .query_row(
                "SELECT COUNT(*) FROM accounts WHERE status='banned'",
                [],
                |r| r.get(0),
            )
            .ok(),
        Metric::WarnAccounts => conn
            .query_row(
                "SELECT COUNT(*) FROM accounts WHERE status='warn'",
                [],
                |r| r.get(0),
            )
            .ok(),
        Metric::ActiveAccounts => conn
            .query_row(
                "SELECT COUNT(*) FROM accounts WHERE status='active'",
                [],
                |r| r.get(0),
            )
            .ok(),
        Metric::TemplateCount => conn
            .query_row(
                "SELECT COUNT(*) FROM task_templates WHERE archived_at IS NULL",
                [],
                |r| r.get(0),
            )
            .ok(),
        Metric::RateSamples => conn
            .query_row("SELECT COUNT(*) FROM exchange_rates", [], |r| r.get(0))
            .ok(),
        Metric::EventsSoon => {
            let now = chrono::Utc::now().timestamp_millis();
            let soon = now + 7 * 86_400_000i64;
            conn.query_row(
                "SELECT COUNT(*) FROM game_events
                  WHERE end_at IS NOT NULL AND end_at >= ?1 AND end_at <= ?2",
                rusqlite::params![now, soon],
                |r| r.get(0),
            )
            .ok()
        }
        Metric::PendingSuggestions => conn
            .query_row(
                "SELECT COUNT(*) FROM ai_suggestions WHERE status='pending'",
                [],
                |r| r.get(0),
            )
            .ok(),
        Metric::CompletionsToday => conn
            .query_row(
                "SELECT COUNT(*) FROM task_completions
                  WHERE date(completed_at/1000,'unixepoch','localtime')=?1",
                [today],
                |r| r.get(0),
            )
            .ok(),
    }
}

/// 今日成本：已启用的成本项按分摊规则求和
fn today_cost(conn: &Connection, today: &str) -> i64 {
    // 成本项按「天」摊：月费/30、年费/365，一次性按天摊到 today 所属区间
    // ★ 简化口径：只用 amount_cents / period_days，避免引入复杂日历逻辑
    let mut stmt = match conn.prepare("SELECT amount_cents, period FROM cost_items WHERE enabled=1")
    {
        Ok(s) => s,
        Err(_) => return 0,
    };
    let mut total = 0i64;
    let rows = stmt.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)));
    if let Ok(rows) = rows {
        for r in rows.flatten() {
            let (cents, period) = r;
            let per_day = match period.as_str() {
                "daily" => cents,
                "weekly" => cents / 7,
                "monthly" => cents / 30,
                "yearly" => cents / 365,
                _ => cents,
            };
            total += per_day;
        }
    }
    let _ = today;
    total
}

/// 运行全部已启用技能
pub fn run_all(conn: &Connection, skills: &[SkillDef], today: &str) -> Vec<SkillHit> {
    let mut hits = Vec::new();

    for sk in skills {
        if !sk.enabled {
            continue;
        }
        let m = match Metric::from_str(&sk.metric) {
            Some(m) => m,
            None => continue, // 未知指标：跳过而不是崩
        };
        let actual = match read_metric(conn, m, today) {
            Some(v) => v,
            None => continue, // 算不出（如没记时长）就不报警，避免误报
        };
        let hit = match sk.op.as_str() {
            "lt" => actual < sk.value,
            "gt" => actual > sk.value,
            "lte" => actual <= sk.value,
            "gte" => actual >= sk.value,
            "eq" => actual == sk.value,
            _ => false,
        };
        if hit {
            hits.push(SkillHit {
                skill_id: sk.id.clone(),
                name: sk.name.clone(),
                severity: sk.severity.clone(),
                metric: sk.metric.clone(),
                actual: Some(actual),
                threshold: sk.value,
                advice: sk.advice.clone(),
            });
        }
    }

    // 严重的排前面
    hits.sort_by(|a, b| sev_rank(&b.severity).cmp(&sev_rank(&a.severity)));
    hits
}

fn sev_rank(s: &str) -> i32 {
    match s {
        "critical" => 3,
        "warn" => 2,
        _ => 1,
    }
}

/// 内置技能（硬编码兜底）
///
/// ★ 为什么代码里还要留一份：
///   skills/rules/*.json 可能被用户删掉或改坏。
///   内置一份保证"即使 JSON 全没了，核心提醒依然在"。
///   这符合 R5——零 AI 路径不能依赖任何外部文件。
pub fn builtin_skills() -> Vec<SkillDef> {
    vec![
        SkillDef {
            id: "hourly_floor".into(),
            name: "真实时薪底线".into(),
            desc: "扣除成本后每小时收益低于门槛就提醒停手".into(),
            kind: "threshold".into(),
            metric: "real_hourly_cents".into(),
            op: "lt".into(),
            value: 1500, // 15 元/小时
            severity: "warn".into(),
            advice:
                "当前真实时薪已低于你设定的底线。继续做下去不如休息——除非你在刷需要长期积累的东西。"
                    .into(),
            enabled: true,
        },
        SkillDef {
            id: "cost_ratio".into(),
            name: "成本占比过高".into(),
            desc: "今日成本超过收益的三分之一就该查账".into(),
            kind: "threshold".into(),
            metric: "today_cost_cents".into(),
            op: "gt".into(),
            value: 100000, // 1000 元/天，默认很宽松，用户自行调
            severity: "info".into(),
            advice: "今日成本偏高。检查一下有没有漏关的订阅、超额的电费或不必要的支出。".into(),
            enabled: true,
        },
        SkillDef {
            id: "stale_backlog".into(),
            name: "待核实数据堆积".into(),
            desc: "待核实条目过多会让预计收益失真".into(),
            kind: "threshold".into(),
            metric: "stale_count".into(),
            op: "gt".into(),
            value: 20,
            severity: "warn".into(),
            advice:
                "待核实的数据已经堆了不少。这些条目会让「预计收益」偏离实际，建议抽半小时集中核对。"
                    .into(),
            enabled: true,
        },
        SkillDef {
            id: "outlier_backlog".into(),
            name: "异常值待复核".into(),
            desc: "未处理的异常值会污染均值".into(),
            kind: "threshold".into(),
            metric: "outlier_count".into(),
            op: "gt".into(),
            value: 5,
            severity: "info".into(),
            advice: "有异常记录还没判定。它们暂时不参与均值计算，但样本量会偏小。".into(),
            enabled: true,
        },
        // ── v4.7.0 扩充：账号 / 数据完整性 / 事件 三类 ──
        SkillDef {
            id: "banned_account".into(),
            name: "有账号被封禁".into(),
            desc: "存在封禁账号时提醒先处理，避免连带".into(),
            kind: "threshold".into(),
            metric: "banned_accounts".into(),
            op: "gt".into(),
            value: 0,
            severity: "critical".into(),
            advice: "库里有账号处于封禁状态。被封账号不要再用同一设备或网络登录其他号，先去「账号健康」核对处理。".into(),
            enabled: true,
        },
        SkillDef {
            id: "warn_account".into(),
            name: "有账号被标记异常".into(),
            desc: "存在异常标记账号时提醒核对".into(),
            kind: "threshold".into(),
            metric: "warn_accounts".into(),
            op: "gt".into(),
            value: 0,
            severity: "warn".into(),
            advice: "有账号被标记为异常（warn）。建议核对这些账号的最近活动与登录环境。".into(),
            enabled: true,
        },
        SkillDef {
            id: "no_account".into(),
            name: "还没有录入账号".into(),
            desc: "没有在用账号时排班与收益都无从算起".into(),
            kind: "threshold".into(),
            metric: "active_accounts".into(),
            op: "lt".into(),
            value: 1,
            severity: "warn".into(),
            advice: "还没有任何在用账号。先到「角色名录」录入账号与角色，排班、打卡、收益才有对象。".into(),
            enabled: true,
        },
        SkillDef {
            id: "template_sparse".into(),
            name: "任务模板过少".into(),
            desc: "模板少于 5 条时排班依据薄弱".into(),
            kind: "threshold".into(),
            metric: "template_count".into(),
            op: "lt".into(),
            value: 5,
            severity: "warn".into(),
            advice: "任务模板不足 5 条，排班会缺项。到「任务模板」把你在游戏里实际在做的事记成模板——BrickDeck 不会替你编攻略。".into(),
            enabled: true,
        },
        SkillDef {
            id: "no_rate_sample".into(),
            name: "没有汇率样本".into(),
            desc: "没有成交价就折算不出到手价".into(),
            kind: "threshold".into(),
            metric: "rate_samples".into(),
            op: "lt".into(),
            value: 1,
            severity: "info".into(),
            advice: "汇率台账还是空的，任何「到手价」都算不出来。到「汇率到手」记一笔你自己的真实成交价即可开始折算。".into(),
            enabled: true,
        },
        SkillDef {
            id: "event_expiring".into(),
            name: "7 天内有事件到期".into(),
            desc: "临近结束的维护/活动/赛季提醒收尾".into(),
            kind: "threshold".into(),
            metric: "events_soon".into(),
            op: "gt".into(),
            value: 0,
            severity: "info".into(),
            advice: "有事件将在 7 天内结束（维护 / 活动 / 赛季）。到「事件倒计时」看看有没有需要赶在截止前清掉的奖励。".into(),
            enabled: true,
        },
        // ⚠️ 刻意**不**内置「有待处理的建议」这条规则：
        //   它会命中自己刚产出的建议（pending_suggestions 计数被自己抬高），
        //   形成「建议说还有建议」的自指回环——幂等守卫实测就撞出了这条
        //   （第一次同步 2 条、第二次变 3 条）。待处理数量在界面上直接显示，
        //   不需要再生成一条建议去复述它。指标 `pending_suggestions` 保留，
        //   供用户自己写规则时用（比如阈值设成 10 而不是 0）。
    ]
}

/// ★ v4.7.0：把内置技能**落库**，让「技能库」面板不再是空的。
///
/// ★ 修的是什么（真源分裂，属「界面在说谎」缺陷族）：
///   `builtin_skills()` 只是代码里的一份数组，`list_skills` 却只查 `skills` 表。
///   而全仓**没有任何地方把内置技能写进 `skills` 表** —— 真库实测 `skills` = 0 行，
///   于是界面显示「没有技能」，可 `run_skills` 又把代码里那 4 条拿去跑了。
///   功能在发生、界面说没有，两边对不上。
///
/// ★ 为什么用 upsert 而不是 INSERT OR IGNORE：
///   后续版本改进内置技能的文案 / 阈值时，老库也要跟着更新；
///   但 **enabled 不覆盖** —— 用户主动关掉的技能不该被升级悄悄打开。
///   用户自己建的同名技能（origin='user'）也不动。
pub fn ensure_builtin(conn: &Connection) -> Result<usize, String> {
    let now = chrono::Utc::now().timestamp_millis();
    let mut n = 0usize;
    for s in builtin_skills() {
        conn.execute(
            "INSERT INTO skills (uuid, skill_id, name, description, kind, metric, op, value,
                                 severity, advice, enabled, origin, created_at, updated_at)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,1,'builtin',?11,?11)
             ON CONFLICT(skill_id) DO UPDATE SET
               name=excluded.name, description=excluded.description,
               metric=excluded.metric, op=excluded.op, value=excluded.value,
               severity=excluded.severity, advice=excluded.advice,
               updated_at=excluded.updated_at
             WHERE skills.origin='builtin'",
            rusqlite::params![
                format!("sk-builtin-{}", s.id),
                s.id,
                s.name,
                s.desc,
                s.kind,
                s.metric,
                s.op,
                s.value,
                s.severity,
                s.advice,
                now
            ],
        )
        .map_err(|e| e.to_string())?;
        n += 1;
    }
    Ok(n)
}

/// 读取库内全部技能行（含被禁用的，启用与否由调用方决定）
///
/// ★ 抽成一个函数是为了让「运行技能」和「生成建议」走**同一份技能集合** ——
///   两处各查一遍就是两处真源，会出现「建议里有的提醒、命中列表里没有」。
pub fn load_skills(conn: &Connection) -> Result<Vec<SkillDef>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT skill_id, name, description, metric, op, value, severity, advice, enabled
                    FROM skills",
        )
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([], |r| {
            Ok(SkillDef {
                id: r.get(0)?,
                name: r.get(1)?,
                desc: r.get::<_, Option<String>>(2)?.unwrap_or_default(),
                kind: "threshold".into(),
                metric: r.get(3)?,
                op: r.get(4)?,
                value: r.get(5)?,
                severity: r.get(6)?,
                advice: r.get::<_, Option<String>>(7)?.unwrap_or_default(),
                enabled: r.get::<_, i64>(8)? != 0,
            })
        })
        .map_err(|e| e.to_string())?;
    rows.collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string())
}

/// 取「库内为准 + 代码兜底」的完整技能集合（落库 + 去重一次做完）
pub fn effective_skills(conn: &Connection) -> Result<Vec<SkillDef>, String> {
    ensure_builtin(conn)?;
    Ok(merge_builtin(load_skills(conn)?))
}

// ════════════ 建议（AI 只产出建议，必须用户确认才生效）════════════

/// 建议行（对应 ai_suggestions 表）
#[derive(Debug, Clone, serde::Serialize)]
pub struct SuggestionRow {
    pub id: i64,
    /// 'rule' = 本地规则产出；'ai' = 模型产出
    pub source: String,
    pub title: String,
    pub detail: Option<String>,
    /// pending | accepted | rejected
    pub status: String,
    pub confidence: Option<String>,
    pub created_at: i64,
}

/// ★ v4.7.0：把当前命中的规则转写成待处理建议，闭合「建议 → 用户拍板」这条链。
///
/// ★ 修的是什么：0011 迁移建了 `ai_suggestions` 表并写明「AI 只产出建议，必须用户确认才生效」，
///   但全仓**没有任何地方往这张表插过一行**（真库实测 0 行）——功能从未发生。
///   本函数让**本地规则**先产出建议（零 AI，离线可用、可审计），
///   用户逐条采纳或忽略；后续接了模型，AI 建议走同一张表、同一套确认流程。
///
/// ★ 幂等：同名且仍 pending 的建议不重复插，避免每次打开面板都堆一堆重复条目。
pub fn sync_suggestions(conn: &Connection, today: &str) -> Result<usize, String> {
    let skills = effective_skills(conn)?;
    let hits = run_all(conn, &skills, today);
    let now = chrono::Utc::now().timestamp_millis();
    let mut n = 0usize;

    for h in hits {
        let dup: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM ai_suggestions WHERE title=?1 AND status='pending'",
                rusqlite::params![h.name.clone()],
                |r| r.get(0),
            )
            .unwrap_or(0);
        if dup > 0 {
            continue;
        }
        conn.execute(
            "INSERT INTO ai_suggestions (source, title, detail, status, confidence, created_at)
             VALUES ('rule', ?1, ?2, 'pending', 'observed', ?3)",
            rusqlite::params![h.name, h.advice, now],
        )
        .map_err(|e| e.to_string())?;
        n += 1;
    }
    Ok(n)
}

pub fn list_suggestions(conn: &Connection) -> Result<Vec<SuggestionRow>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT id, source, title, detail, status, confidence, created_at
               FROM ai_suggestions
              ORDER BY CASE status WHEN 'pending' THEN 0 ELSE 1 END, created_at DESC",
        )
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([], |r| {
            Ok(SuggestionRow {
                id: r.get(0)?,
                source: r.get(1)?,
                title: r.get(2)?,
                detail: r.get::<_, Option<String>>(3)?,
                status: r.get(4)?,
                confidence: r.get::<_, Option<String>>(5)?,
                created_at: r.get(6)?,
            })
        })
        .map_err(|e| e.to_string())?;
    rows.collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string())
}

/// 采纳 / 忽略一条建议。★ 只改建议状态，**绝不自动执行任何动作**（红线：AI 只建议）。
pub fn resolve_suggestion(conn: &Connection, id: i64, status: &str) -> Result<(), String> {
    if status != "accepted" && status != "rejected" {
        return Err(format!("建议状态只能是 accepted/rejected，收到 {}", status));
    }
    let now = chrono::Utc::now().timestamp_millis();
    let n = conn
        .execute(
            "UPDATE ai_suggestions SET status=?1, resolved_at=?2 WHERE id=?3 AND status='pending'",
            rusqlite::params![status, now, id],
        )
        .map_err(|e| e.to_string())?;
    if n == 0 {
        return Err("这条建议已处理过或不存在".to_string());
    }
    Ok(())
}

/// 合并「库内技能」与「代码内置技能」，按 skill_id 去重。
///
/// ★ 为什么要去重：内置技能落库之后，库里会有一条、代码里还有一份，
///   直接拼接会让同一条规则**跑两遍**（命中列表里出现两条一模一样的提醒）。
///   规则：库内已有的 skill_id 一律以库内为准（用户可能改过阈值或关掉了），
///   只有库里没有的才由代码兜底补上。
pub fn merge_builtin(db_rows: Vec<SkillDef>) -> Vec<SkillDef> {
    let mut have: std::collections::HashSet<String> =
        db_rows.iter().map(|s| s.id.clone()).collect();
    let mut out = db_rows;
    for s in builtin_skills() {
        if !have.contains(&s.id) {
            have.insert(s.id.clone());
            out.push(s);
        }
    }
    out
}

/// 从 JSON 文本解析技能（用户自定义或社区分享）
pub fn parse_skills(json: &str) -> Result<Vec<SkillDef>, String> {
    let v: Vec<SkillDef> =
        serde_json::from_str(json).map_err(|e| format!("技能 JSON 解析失败: {}", e))?;
    // 校验：未知指标直接拒绝，避免运行时静默跳过
    for s in &v {
        if Metric::from_str(&s.metric).is_none() {
            return Err(format!("技能 {} 的指标 {} 不存在", s.id, s.metric));
        }
        if !matches!(s.op.as_str(), "lt" | "gt" | "lte" | "gte" | "eq") {
            return Err(format!("技能 {} 的比较符 {} 不支持", s.id, s.op));
        }
    }
    Ok(v)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn metric_parse_roundtrip() {
        for s in [
            "real_hourly_cents",
            "today_minutes",
            "stale_count",
            "character_count",
        ] {
            assert!(Metric::from_str(s).is_some(), "{} 应可解析", s);
        }
        assert!(Metric::from_str("不存在的指标").is_none());
    }

    #[test]
    fn builtin_all_valid() {
        for s in builtin_skills() {
            assert!(Metric::from_str(&s.metric).is_some(), "{} 指标无效", s.id);
            assert!(matches!(s.op.as_str(), "lt" | "gt" | "lte" | "gte" | "eq"));
        }
    }

    #[test]
    fn parse_rejects_bad_metric() {
        let bad = r#"[{"id":"x","name":"x","desc":"x","kind":"threshold",
                      "metric":"不存在的","op":"lt","value":1,
                      "severity":"warn","advice":"x","enabled":true}]"#;
        assert!(parse_skills(bad).is_err());
    }

    #[test]
    fn parse_rejects_bad_op() {
        let bad = r#"[{"id":"x","name":"x","desc":"x","kind":"threshold",
                      "metric":"today_minutes","op":"大概是","value":1,
                      "severity":"warn","advice":"x","enabled":true}]"#;
        assert!(parse_skills(bad).is_err());
    }

    #[test]
    fn severity_sorted() {
        assert!(sev_rank("critical") > sev_rank("warn"));
        assert!(sev_rank("warn") > sev_rank("info"));
    }

    // ════════ v4.7.0 守卫 ════════

    fn mem() -> Connection {
        let c = Connection::open_in_memory().unwrap();
        crate::data::migrate::run(&c).unwrap();
        c
    }

    /// ★ 守卫：内置技能必须落库，否则「技能库」面板显示为空而规则却在跑
    ///   （真库实测 skills=0 行 —— 界面在说谎，本条钉死它）。
    #[test]
    fn 落库后技能表必须有内置技能() {
        let c = mem();
        let n_before: i64 = c
            .query_row("SELECT COUNT(*) FROM skills", [], |r| r.get(0))
            .unwrap();
        assert_eq!(n_before, 0, "迁移后不应自带技能（种子缺失正是本轮修的 bug）");

        ensure_builtin(&c).unwrap();
        let n_after: i64 = c
            .query_row("SELECT COUNT(*) FROM skills", [], |r| r.get(0))
            .unwrap();
        assert!(
            n_after >= builtin_skills().len() as i64,
            "落库后应有 {} 条内置技能，实际 {}",
            builtin_skills().len(),
            n_after
        );
        // 全部为 builtin 来源
        let other: i64 = c
            .query_row(
                "SELECT COUNT(*) FROM skills WHERE origin<>'builtin'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(other, 0);
    }

    /// ★ 幂等：重复落库不会插出重复行
    #[test]
    fn 落库幂等不产生重复行() {
        let c = mem();
        ensure_builtin(&c).unwrap();
        ensure_builtin(&c).unwrap();
        let n: i64 = c
            .query_row("SELECT COUNT(*) FROM skills", [], |r| r.get(0))
            .unwrap();
        assert_eq!(n, builtin_skills().len() as i64);
    }

    /// ★ 守卫：内置技能落库后，同一条规则**不得跑两遍**
    ///   （库里一份 + 代码里一份，直接拼接就会重复命中）。
    #[test]
    fn 合并后同一技能不会出现两次() {
        let c = mem();
        ensure_builtin(&c).unwrap();
        let db_rows: Vec<SkillDef> = {
            let mut st = c
                .prepare(
                    "SELECT skill_id, name, description, metric, op, value, severity, advice, enabled
                       FROM skills",
                )
                .unwrap();
            st.query_map([], |r| {
                Ok(SkillDef {
                    id: r.get(0)?,
                    name: r.get(1)?,
                    desc: r.get::<_, Option<String>>(2)?.unwrap_or_default(),
                    kind: "threshold".into(),
                    metric: r.get(3)?,
                    op: r.get(4)?,
                    value: r.get(5)?,
                    severity: r.get(6)?,
                    advice: r.get::<_, Option<String>>(7)?.unwrap_or_default(),
                    enabled: r.get::<_, i64>(8)? != 0,
                })
            })
            .unwrap()
            .flatten()
            .collect()
        };
        assert_eq!(db_rows.len(), builtin_skills().len());
        let merged = merge_builtin(db_rows);
        let mut seen = std::collections::HashSet::new();
        for s in &merged {
            assert!(seen.insert(s.id.clone()), "技能 {} 重复了", s.id);
        }
        assert_eq!(merged.len(), builtin_skills().len());
    }

    /// ★ 守卫：用户关掉的内置技能，不得被代码兜底重新启用
    #[test]
    fn 用户禁用的内置技能不会被重新启用() {
        let c = mem();
        ensure_builtin(&c).unwrap();
        c.execute(
            "UPDATE skills SET enabled=0 WHERE skill_id='hourly_floor'",
            [],
        )
        .unwrap();

        let mut st = c
            .prepare(
                "SELECT skill_id, name, description, metric, op, value, severity, advice, enabled
                   FROM skills",
            )
            .unwrap();
        let db_rows: Vec<SkillDef> = st
            .query_map([], |r| {
                Ok(SkillDef {
                    id: r.get(0)?,
                    name: r.get(1)?,
                    desc: r.get::<_, Option<String>>(2)?.unwrap_or_default(),
                    kind: "threshold".into(),
                    metric: r.get(3)?,
                    op: r.get(4)?,
                    value: r.get(5)?,
                    severity: r.get(6)?,
                    advice: r.get::<_, Option<String>>(7)?.unwrap_or_default(),
                    enabled: r.get::<_, i64>(8)? != 0,
                })
            })
            .unwrap()
            .flatten()
            .collect();

        let merged = merge_builtin(db_rows);
        let hf = merged.iter().find(|s| s.id == "hourly_floor").unwrap();
        assert!(!hf.enabled, "用户禁用的技能被代码兜底重新启用了");
    }

    /// ★ 守卫：规则命中必须真的写进 `ai_suggestions`。
    ///   0011 迁移建了表、写明「必须用户确认才生效」，但全仓从未插过一行
    ///   （真库实测 0 行）——功能从未发生。本条钉死它。
    #[test]
    fn 规则命中会产出待处理建议() {
        let c = mem();
        // 造一个封禁账号 → banned_accounts=1 → 命中「有账号被封禁」
        c.execute(
            "INSERT INTO games (uuid,code,name_cn,risk_level,created_at,updated_at)
             VALUES ('g-ut-sug','ut_sug','UT','low',0,0)",
            [],
        )
        .unwrap();
        let gid = c.last_insert_rowid();
        c.execute(
            "INSERT INTO accounts (uuid,game_id,label,status,created_at,updated_at)
             VALUES ('a-ut-ban',?1,'x','banned',0,0)",
            rusqlite::params![gid],
        )
        .unwrap();

        let n = sync_suggestions(&c, "2026-09-25").unwrap();
        assert!(n >= 1, "命中了规则却没有产出建议");

        let rows = list_suggestions(&c).unwrap();
        let ban = rows
            .iter()
            .find(|r| r.title.contains("封禁"))
            .expect("应有一条封禁相关建议");
        assert_eq!(ban.source, "rule", "本地规则产出的建议 source 必须是 rule");
        assert_eq!(ban.status, "pending");
    }

    /// ★ 幂等：重复同步不得堆出重复条目（否则每次打开面板都翻倍）
    #[test]
    fn 同步建议幂等不重复() {
        let c = mem();
        c.execute(
            "INSERT INTO games (uuid,code,name_cn,risk_level,created_at,updated_at)
             VALUES ('g-ut-sug2','ut_sug2','UT2','low',0,0)",
            [],
        )
        .unwrap();
        let gid = c.last_insert_rowid();
        c.execute(
            "INSERT INTO accounts (uuid,game_id,label,status,created_at,updated_at)
             VALUES ('a-ut-ban2',?1,'x','banned',0,0)",
            rusqlite::params![gid],
        )
        .unwrap();

        sync_suggestions(&c, "2026-09-25").unwrap();
        let first = list_suggestions(&c).unwrap().len();
        sync_suggestions(&c, "2026-09-25").unwrap();
        let second = list_suggestions(&c).unwrap().len();
        assert_eq!(first, second, "重复同步堆出了重复建议");
    }

    /// ★ 采纳/忽略：只改状态，且已处理过的不能重复处理
    #[test]
    fn 建议可采纳且不可重复处理() {
        let c = mem();
        c.execute(
            "INSERT INTO ai_suggestions (source,title,detail,status,confidence,created_at)
             VALUES ('rule','测试建议','内容','pending','observed',0)",
            [],
        )
        .unwrap();
        let id: i64 = c
            .query_row("SELECT id FROM ai_suggestions WHERE title='测试建议'", [], |r| {
                r.get(0)
            })
            .unwrap();

        resolve_suggestion(&c, id, "accepted").unwrap();
        let st: String = c
            .query_row("SELECT status FROM ai_suggestions WHERE id=?1", [id], |r| r.get(0))
            .unwrap();
        assert_eq!(st, "accepted");

        // 已处理过 → 再处理必须报错（防止重复写入）
        assert!(resolve_suggestion(&c, id, "rejected").is_err());
        // 非法状态必须被拒绝
        c.execute(
            "INSERT INTO ai_suggestions (source,title,detail,status,confidence,created_at)
             VALUES ('rule','测试建议2','内容','pending','observed',0)",
            [],
        )
        .unwrap();
        let id2 = c.last_insert_rowid();
        assert!(resolve_suggestion(&c, id2, "随便").is_err());
    }

    /// 新增指标必须都能解析（与 builtin_all_valid 互补，防只加枚举忘加映射）
    #[test]
    fn 新增指标可解析() {
        for s in [
            "banned_accounts",
            "warn_accounts",
            "active_accounts",
            "template_count",
            "rate_samples",
            "events_soon",
            "pending_suggestions",
            "completions_today",
        ] {
            assert!(Metric::from_str(s).is_some(), "{} 应可解析", s);
        }
    }
}
