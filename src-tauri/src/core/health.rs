// T-HEALTH-01 账号健康度看板
//
// 回答三个问题：
//   1. 哪个号今天没动？
//   2. 哪个号收益异常（突然暴涨/暴跌）？
//   3. 哪个号接近额度红线？（DNF 非等价交易额度）
//
// ⚠️ 所有指标基于【本地已记录的数据】，不做任何游戏探测。
//    额度使用率只做提醒，不提供规避方案。

use rusqlite::Connection;
use serde::{Deserialize, Serialize};

/// 告警等级
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AlertLevel {
    Info,
    Warn,
    High,
    Critical,
}

impl AlertLevel {
    pub fn label(&self) -> &'static str {
        match self {
            AlertLevel::Info => "提示",
            AlertLevel::Warn => "注意",
            AlertLevel::High => "警告",
            AlertLevel::Critical => "严重",
        }
    }
    pub fn css(&self) -> &'static str {
        match self {
            AlertLevel::Info => "bd-gray",
            AlertLevel::Warn => "bd-warn",
            AlertLevel::High => "bd-warn",
            AlertLevel::Critical => "bd-red",
        }
    }
}

/// 告警项
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Alert {
    pub level: String,
    pub label: String,
    pub css: String,
    pub title: String,
    pub detail: String,
}

/// 账号健康状态
#[derive(Debug, Clone, Serialize)]
pub struct AccountHealth {
    pub account_id: i64,
    pub account_label: String,
    pub game_code: String,
    pub game_name: String,
    /// 今日活跃分钟
    pub today_minutes: i64,
    /// 今日完成任务数 / 总数
    pub today_done: i64,
    pub today_total: i64,
    /// 今日收益（分）
    pub today_revenue_cents: i64,
    /// 近 7 日日均收益（分）
    pub avg7_cents: i64,
    /// 收益偏离度（今日 vs 7日均）
    pub deviation: f64,
    /// DNF 额度（金币），非 DNF 为 None
    pub quota_used: Option<i64>,
    pub quota_limit: Option<i64>,
    pub quota_rate: Option<f64>,
    pub alerts: Vec<Alert>,
    /// 综合状态
    pub status: String,
}

/// 扫描全部账号健康度
/// 按日期汇总收益（一次查询，供趋势图/热力图使用）
///
/// ★ 不要对每一天循环调用 `scan_health`：
///   30 天 × 25 账号 = 30 次全量扫描（内部数千次 SQL），界面会明显卡顿。
///   这里用一条 GROUP BY 直接拿到整段区间的日收益。
///
/// game_id 为 None 时统计全部游戏。
pub fn revenue_by_date(
    conn: &Connection,
    from_date: &str,
    to_date: &str,
    game_id: Option<i64>,
) -> rusqlite::Result<Vec<(String, i64, i64)>> {
    let mut stmt = conn.prepare(
        "SELECT h.date,
                COALESCE(SUM(h.revenue_cents), 0),
                COALESCE(SUM(h.active_minutes), 0)
           FROM account_health_daily h
           JOIN accounts a ON a.id = h.account_id
          WHERE h.date >= ?1 AND h.date <= ?2
            AND (?3 IS NULL OR a.game_id = ?3)
          GROUP BY h.date
          ORDER BY h.date",
    )?;
    let rows = stmt.query_map(rusqlite::params![from_date, to_date, game_id], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, i64>(1)?,
            r.get::<_, i64>(2)?,
        ))
    })?;
    rows.collect()
}

/// ★ 打卡完成日历 + 连击统计（v4.120.0）
///
/// 数据来源：本地 `task_completions`（用户每次打卡的完成记录）。
/// 只读、**不碰任何游戏数据**、不依赖收益 / 汇率台账。
///
/// 返回：
///   · `days`            —— 展示窗口内每日打卡次数（仅含窗口；前端补空白日）
///   · `total_checkins`  —— 窗口内打卡总次数
///   · `active_days`     —— 窗口内有打卡的天数
///   · `best`            —— 窗口内打卡最多的一天 `(date, count)`
///   · `current_streak`  —— 当前连击（累计、跨窗口）：
///                          从今天往前数连续有打卡的天数；
///                          今天还没打但昨天打了，连击仍算活着（习惯类 App 惯例）。
///   · `longest_streak`  —— 历史最长连击（累计、跨窗口）
///
/// ★ 诚实口径：
///   没有打卡的那天就是没有 —— 前端留灰格，绝不画 0 值线、绝不补 0。
///   连击遇断点即重置，不会为了好看把空档"连"起来。
#[derive(Debug, Clone, Serialize)]
pub struct CheckinDay {
    pub date: String,
    pub count: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct CheckinCalendar {
    pub days: Vec<CheckinDay>,
    pub total_checkins: i64,
    pub active_days: i64,
    pub current_streak: i64,
    pub longest_streak: i64,
    pub best: Option<(String, i64)>,
}

pub fn checkin_calendar(
    conn: &Connection,
    from_date: &str,
    to_date: &str,
    game_id: Option<i64>,
) -> rusqlite::Result<CheckinCalendar> {
    // 1) 展示窗口内的每日打卡次数
    let mut stmt = conn.prepare(
        "SELECT date(tc.completed_at / 1000, 'unixepoch', 'localtime'),
                COUNT(*)
           FROM task_completions tc
           LEFT JOIN task_templates t ON t.id = tc.template_id
          WHERE date(tc.completed_at / 1000, 'unixepoch', 'localtime') >= ?1
            AND date(tc.completed_at / 1000, 'unixepoch', 'localtime') <= ?2
            AND (?3 IS NULL OR t.game_id = ?3)
          GROUP BY date(tc.completed_at / 1000, 'unixepoch', 'localtime')
          ORDER BY 1",
    )?;
    let window_rows = stmt.query_map(rusqlite::params![from_date, to_date, game_id], |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))
    })?;
    let mut window: std::collections::HashMap<String, i64> =
        window_rows.collect::<rusqlite::Result<_>>()?;

    // 2) 全部时间的「有打卡日期」集合 —— 连击统计用全量，跨窗口也准确
    let mut all_stmt = conn.prepare(
        "SELECT DISTINCT date(tc.completed_at / 1000, 'unixepoch', 'localtime')
           FROM task_completions tc
           LEFT JOIN task_templates t ON t.id = tc.template_id
          WHERE (?1 IS NULL OR t.game_id = ?1)",
    )?;
    let all_dates: Vec<String> = all_stmt
        .query_map(rusqlite::params![game_id], |r| r.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;

    let set: std::collections::HashSet<String> = all_dates.iter().cloned().collect();

    // —— 当前连击 —— 今天或昨天有打卡则连击活着，往回数连续天数
    let today = chrono::Local::now().date_naive();
    let today_s = today.format("%Y-%m-%d").to_string();
    let mut cur_start: Option<chrono::NaiveDate> = None;
    if set.contains(&today_s) {
        cur_start = Some(today);
    } else if let Some(y) = today.pred_opt() {
        if set.contains(&y.format("%Y-%m-%d").to_string()) {
            cur_start = Some(y);
        }
    }
    let mut current_streak = 0i64;
    if let Some(mut d) = cur_start {
        loop {
            if set.contains(&d.format("%Y-%m-%d").to_string()) {
                current_streak += 1;
                match d.pred_opt() {
                    Some(p) => d = p,
                    None => break,
                }
            } else {
                break;
            }
        }
    }

    // —— 最长连击 —— 对全量日期排序后扫连续段
    let mut dates: Vec<chrono::NaiveDate> = all_dates
        .iter()
        .filter_map(|s| chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d").ok())
        .collect();
    dates.sort();
    dates.dedup();
    let mut longest_streak = 0i64;
    let mut run = 0i64;
    let mut prev: Option<chrono::NaiveDate> = None;
    for d in &dates {
        run = match prev {
            Some(p) => match p.succ_opt() {
                Some(s) if s == *d => run + 1,
                _ => 1,
            },
            None => 1,
        };
        if run > longest_streak {
            longest_streak = run;
        }
        prev = Some(*d);
    }

    let total_checkins: i64 = window.values().sum();
    let active_days = window.len() as i64;
    let best = window
        .iter()
        .max_by_key(|(_, c)| **c)
        .map(|(d, c)| (d.clone(), *c));

    let mut days: Vec<CheckinDay> = window
        .drain()
        .map(|(date, count)| CheckinDay { date, count })
        .collect();
    days.sort_by(|a, b| a.date.cmp(&b.date));

    Ok(CheckinCalendar {
        days,
        total_checkins,
        active_days,
        current_streak,
        longest_streak,
        best,
    })
}

pub fn scan_all(conn: &Connection, today: &str) -> rusqlite::Result<Vec<AccountHealth>> {
    let mut stmt = conn.prepare(
        "SELECT a.id, a.label, g.code, g.name_cn
         FROM accounts a JOIN games g ON g.id = a.game_id
         WHERE a.status = 'active' ORDER BY g.code, a.id",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok((
            r.get::<_, i64>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, String>(3)?,
        ))
    })?;

    let mut out = Vec::new();
    for row in rows {
        let (aid, label, gcode, gname) = row?;
        out.push(scan_one(conn, aid, label, gcode, gname, today)?);
    }
    Ok(out)
}

/// 单账号体检
pub fn scan_one(
    conn: &Connection,
    account_id: i64,
    account_label: String,
    game_code: String,
    game_name: String,
    today: &str,
) -> rusqlite::Result<AccountHealth> {
    // 今日快照
    let (minutes, done, total, revenue, quota_used, quota_limit) = conn
        .query_row(
            "SELECT active_minutes, tasks_done, tasks_total, revenue_cents, quota_used, quota_limit
             FROM account_health_daily WHERE account_id=?1 AND date=?2",
            rusqlite::params![account_id, today],
            |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, i64>(2)?,
                    r.get::<_, i64>(3)?,
                    r.get::<_, Option<i64>>(4)?,
                    r.get::<_, Option<i64>>(5)?,
                ))
            },
        )
        .unwrap_or((0, 0, 0, 0, None, None));

    // 近 7 日日均（不含今日）
    let avg7: i64 = conn
        .query_row(
            "SELECT COALESCE(CAST(AVG(revenue_cents) AS INTEGER), 0)
             FROM (SELECT revenue_cents FROM account_health_daily
                   WHERE account_id=?1 AND date < ?2
                   ORDER BY date DESC LIMIT 7)",
            rusqlite::params![account_id, today],
            |r| r.get(0),
        )
        .unwrap_or(0);

    let deviation = if avg7 > 0 {
        (revenue as f64 - avg7 as f64) / avg7 as f64
    } else {
        0.0
    };

    let quota_rate = match (quota_used, quota_limit) {
        (Some(u), Some(l)) if l > 0 => Some(u as f64 / l as f64),
        _ => None,
    };

    let mut alerts = Vec::new();

    // ① 今日未动
    if minutes == 0 && done == 0 {
        alerts.push(Alert {
            level: "warn".into(),
            label: AlertLevel::Warn.label().into(),
            css: AlertLevel::Warn.css().into(),
            title: "今日无活动".into(),
            detail: "该账号今天没有记录到任何游戏时长或任务完成".into(),
        });
    }

    // ② 收益异常
    if avg7 > 0 {
        if deviation >= 2.0 {
            alerts.push(Alert {
                level: "high".into(),
                label: AlertLevel::High.label().into(),
                css: AlertLevel::High.css().into(),
                title: format!("收益异常暴涨 {:.0}%", deviation * 100.0),
                detail: format!(
                    "今日 {} 元，近7日均 {} 元。请核对是否录入错误",
                    revenue as f64 / 100.0,
                    avg7 as f64 / 100.0
                ),
            });
        } else if deviation <= -0.8 {
            alerts.push(Alert {
                level: "warn".into(),
                label: AlertLevel::Warn.label().into(),
                css: AlertLevel::Warn.css().into(),
                title: format!("收益异常暴跌 {:.0}%", deviation.abs() * 100.0),
                detail: format!(
                    "今日 {} 元，近7日均 {} 元。可能是没做完或被限制",
                    revenue as f64 / 100.0,
                    avg7 as f64 / 100.0
                ),
            });
        }
    }

    // ③ 额度红线（仅 DNF）
    if let Some(rate) = quota_rate {
        let pct = rate * 100.0;
        if rate >= 0.95 {
            alerts.push(Alert {
                level: "critical".into(),
                label: AlertLevel::Critical.label().into(),
                css: AlertLevel::Critical.css().into(),
                title: format!("额度已用 {:.0}%", pct),
                detail: "接近非等价交易额度上限，继续交易可能被判定超额".into(),
            });
        } else if rate >= 0.80 {
            alerts.push(Alert {
                level: "warn".into(),
                label: AlertLevel::Warn.label().into(),
                css: AlertLevel::Warn.css().into(),
                title: format!("额度已用 {:.0}%", pct),
                detail: "距额度上限不足 20%，建议放缓交易节奏".into(),
            });
        }
    }

    // ④ 任务完成率低
    if total > 0 && done < total {
        let rate = done as f64 / total as f64;
        if rate < 0.5 {
            alerts.push(Alert {
                level: "info".into(),
                label: AlertLevel::Info.label().into(),
                css: AlertLevel::Info.css().into(),
                title: format!("任务完成 {}/{}", done, total),
                detail: "今日可排任务完成不足一半".into(),
            });
        }
    }

    let status = if alerts.iter().any(|a| a.level == "critical") {
        "critical"
    } else if alerts.iter().any(|a| a.level == "high") {
        "high"
    } else if alerts.iter().any(|a| a.level == "warn") {
        "warn"
    } else if alerts.is_empty() {
        "ok"
    } else {
        "info"
    }
    .to_string();

    Ok(AccountHealth {
        account_id,
        account_label,
        game_code,
        game_name,
        today_minutes: minutes,
        today_done: done,
        today_total: total,
        today_revenue_cents: revenue,
        avg7_cents: avg7,
        deviation,
        quota_used,
        quota_limit,
        quota_rate,
        alerts,
        status,
    })
}

/// 写入/更新今日健康快照
#[derive(Debug, Clone, Deserialize)]
pub struct UpsertHealth {
    pub account_id: i64,
    pub date: String,
    pub active_minutes: Option<i64>,
    pub tasks_done: Option<i64>,
    pub tasks_total: Option<i64>,
    pub revenue_cents: Option<i64>,
    pub quota_used: Option<i64>,
    pub quota_limit: Option<i64>,
}

pub fn upsert_health(conn: &Connection, h: UpsertHealth) -> rusqlite::Result<()> {
    let now = now_ms();
    // ★ v4.1.0 修复：参数一律传【原样的 Option】，由 SQL 决定"空 = 不改动"还是"空 = 0"。
    //
    // 此前是先把 4 列 `unwrap_or(0)` 再交给 `excluded.*`：
    //   这 4 列是 NOT NULL DEFAULT 0，于是 `excluded.active_minutes` 拿到的是 0 而不是 NULL，
    //   `COALESCE(0, 旧值)` 恒等于 0 —— **每次保存都会把已记录的值抹成 0**；
    //   而额度那两列可为 NULL，COALESCE 就真的生效了。
    //   同一个函数里并存两套语义，而界面上写着「留空表示不改动已记录的值」——
    //   这句话只对额度成立。只想补录额度的人，会把自己记的今日时长/收益静默清零。
    //
    // 现在：INSERT 分支 `COALESCE(?n, 0)` 满足 NOT NULL 约束（新行留空即 0），
    //       UPDATE 分支 `COALESCE(?n, 老值)` —— 留空一律表示"不改动"。
    //
    // ★ v4.20.0 收益录入闭环：这里传入的 `revenue_cents` 是「手工录入」部分，存进
    //   `manual_revenue_cents`；真正的 `revenue_cents` 由 `reconcile_daily_revenue`
    //   派生（手工 + 当天场次收益之和），在写入后立即重算。这样无论用哪种方式录收益，
    //   ROI / 账本 / 净收益 / 趋势 四个面板只看 `revenue_cents` 一个地方，天然一致。
    conn.execute(
        "INSERT INTO account_health_daily
         (account_id, date, active_minutes, tasks_done, tasks_total, manual_revenue_cents, quota_used, quota_limit, created_at)
         VALUES (?1, ?2, COALESCE(?3,0), COALESCE(?4,0), COALESCE(?5,0), COALESCE(?6,0), ?7, ?8, ?9)
         ON CONFLICT(account_id, date) DO UPDATE SET
           active_minutes = COALESCE(?3, account_health_daily.active_minutes),
           tasks_done     = COALESCE(?4, account_health_daily.tasks_done),
           tasks_total    = COALESCE(?5, account_health_daily.tasks_total),
           manual_revenue_cents = COALESCE(?6, account_health_daily.manual_revenue_cents),
           quota_used     = COALESCE(?7, account_health_daily.quota_used),
           quota_limit    = COALESCE(?8, account_health_daily.quota_limit)",
        rusqlite::params![
            h.account_id, h.date,
            h.active_minutes, h.tasks_done,
            h.tasks_total, h.revenue_cents,
            h.quota_used, h.quota_limit, now
        ],
    )?;
    // ★ #56 B1：并行维护「单角色完成率」每日快照（共享清单假设）。
    //   失败只记日志、不影响本次健康保存（尽力而为，绝不阻塞打卡/保存）。
    if let Err(e) = reconcile_character_health(conn, h.account_id, &h.date) {
        eprintln!("[B1] 角色级完成率快照刷新失败（已忽略）: {e}");
    }
    // ★ 重算唯一真源：手工录入 + 当天场次收益之和（幂等、增量、不丢数据）
    reconcile_daily_revenue(conn, h.account_id, &h.date)?;
    Ok(())
}

/// ★ v4.53.0：某账号某天「打卡产出」能折出多少钱。
///
/// 结构刻意带四个字段而不是只给一个 `cents` ——
/// **「折了多少」和「有多少没折成」是两个不同的事实**。
/// 只给前者，用户会以为今天的收益就是这么多，而实际上有一半产出因为缺汇率
/// 压根没参与折算。那是把「没算」说成「算了、结果是这么多」。
#[derive(Debug, Clone, Serialize, Default)]
pub struct CheckinRevenue {
    /// 真正折成钱的部分（分）。汇率 / 物价缺失的项**不计入**，绝不填 0 顶替。
    pub total_cents: i64,
    /// 有通货编号、但汇率台账里还没有该币种 —— 折不了，要去「汇率台账」录一笔。
    ///
    /// ★ 这个字段**当前被谁消费**（写下来免得后人当它是死数据）：
    ///   ① `打卡有产出...` / `缺汇率时打卡收益不填0...` 两条单测靠它区分
    ///      「这天没打卡」与「打了卡但折不出钱」—— 只看 total_cents 两者都是 0；
    ///   ② 用户侧看到的同一份缺口走**既有通道** `earnings_summary.rate_missing`
    ///      （打卡页已渲染「不显示 0 元 —— 没录汇率和值 0 元是两回事」），
    ///      与这里同源（同一个 `monetize_lines`），所以**不再新增一条 IPC 命令** ——
    ///      宁可少一条命令，也不要一条永远没人点的按钮。
    pub rate_missing: Vec<crate::core::earnings::RateMissing>,
    /// 没有通货编号的产出 —— 有物价就折出金额，没有就在 reason 里明说原因
    pub unpriced: Vec<crate::core::earnings::Unpriced>,
    /// 当天参与折算的收益行数（0 = 这一天根本没有带产出的打卡）
    pub lines: usize,
}

/// ★ v4.53.0 打通「打卡 → 日收益」这一环。
///
/// 背景（v4.52.0 留下的洞的另一半）：
///   打卡只写 `task_completions` / `player_observations`，**完全不经过**
///   `account_health_daily`。而趋势 / 账本快照 / ROI 三块只读后者 ——
///   ⇒ v4.52.0 之前它们谎报「就绪」；v4.52.0 把判据改对后改报「缺日收益」，
///   但**用户按引导去打卡仍然补不上**，因为打卡压根不写那张表。
///
/// ★ 折钱一律走 `earnings::monetize_lines`（与收益页同一个算法），
///   这里只做「取当天的打卡产出 → 交给它 → 汇总」。
///   另写一套换算 = 两处真源 = 打卡页看到的钱和趋势页看到的钱迟早不一样。
///
/// ★ 汇率缺失时的处理策略（本版最关键的取舍）：
///   **不折、不填 0、不编汇率**，把缺的币种原样列进 `rate_missing`。
///   理由：v2.19.0 曾用 `unwrap_or(0.003)` 编过一次汇率，用户看到的是凭空算出的金额；
///   而 §8.27 的第一条就是「绝不自动造假数据」。缺汇率是**数据状态**，
///   不是程序错误 —— 它该被看见（界面要能说"这几项没折进去、因为缺汇率"），
///   而不是被一个假数字盖住。
pub fn checkin_revenue(
    conn: &Connection,
    account_id: i64,
    date: &str,
) -> rusqlite::Result<CheckinRevenue> {
    let lines = crate::core::earnings::account_day_lines(conn, account_id, date)?;
    let (currency_totals, rate_missing, unpriced) =
        crate::core::earnings::monetize_lines(conn, &lines)?;
    // 通货部分走汇率（有手续费档，取 net_cents）
    let from_currency: i64 = currency_totals
        .iter()
        .map(|t| t.net_cents)
        .fold(0i64, |a, b| a.saturating_add(b));
    // 非通货部分走物价台账（口径不同，分开算后相加 —— 绝不混在同一个循环里）
    let from_price: i64 = unpriced
        .iter()
        .filter_map(|u| u.priced_cents)
        .fold(0i64, |a, b| a.saturating_add(b));
    Ok(CheckinRevenue {
        total_cents: from_currency.saturating_add(from_price),
        rate_missing,
        unpriced,
        lines: lines.len(),
    })
}

/// 从一条完成记录反查它归属的 (账号, 本地日期)，重算那天的收益唯一真源。
///
/// 供打卡写入 / 撤销成功后调用，让「打卡」也闭环进
/// 趋势 / 账本快照 / ROI 三个面板。
///
/// ★ 找不到该记录（已被撤销）时**不做任何事**也不报错：
///   reconcile 是尽力而为的辅助动作，不该有能力让打卡失败。
pub fn reconcile_checkin_revenue(conn: &Connection, completion_id: i64) -> rusqlite::Result<()> {
    let row = conn.query_row(
        "SELECT account_id,
                date(completed_at / 1000, 'unixepoch', 'localtime')
           FROM task_completions WHERE id=?1",
        [completion_id],
        |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)),
    );
    if let Ok((account_id, date)) = row {
        reconcile_daily_revenue(conn, account_id, &date)?;
    }
    Ok(())
}

/// ★ v4.20.0 收益录入闭环
///
/// 重算某账号某天的 `revenue_cents` = `manual_revenue_cents`
///   + 该账号当天所有场次收益之和
///   + 该账号当天打卡产出折成的钱（★ v4.53.0 新增，见 `checkin_revenue`）。
///
/// 为什么这样设计（而不是让两处各自写 `revenue_cents`）：
///   手工录入（MiniBar 等）和场次收益（SessionPanel）是两种正交的录入方式，
///   若都直接写 `revenue_cents`，后写的会覆盖先写的，用户录入的钱悄无声息丢。
///   拆成 `manual` + `session_sum`，各自记各的，这里只负责相加写回唯一真源。
///
/// `manual` 取 `COALESCE(manual_revenue_cents, revenue_cents, 0)`：
///   对迁移后仍正确的行两者相等；对测试里"只插了 revenue_cents 没插 manual"的行，
///   退化为以 `revenue_cents` 为准，避免把历史手工收益 wipe 成 0。
pub fn reconcile_daily_revenue(conn: &Connection, account_id: i64, date: &str) -> rusqlite::Result<()> {
    let session_sum: i64 = conn
        .query_row(
            "SELECT COALESCE(SUM(revenue_cents),0) FROM play_sessions
             WHERE account_id=?1 AND revenue_cents IS NOT NULL
               AND date(CASE WHEN ended_at IS NULL THEN started_at ELSE ended_at END / 1000,
                        'unixepoch','localtime') = ?2",
            rusqlite::params![account_id, date],
            |r| r.get(0),
        )?;
    let manual: i64 = conn
        .query_row(
            "SELECT COALESCE(manual_revenue_cents, revenue_cents, 0)
               FROM account_health_daily WHERE account_id=?1 AND date=?2",
            rusqlite::params![account_id, date],
            |r| r.get(0),
        )
        .unwrap_or(0);
    // ★ v4.67.0：第四路 —— 「按数量 × 单价」录入的折算金额。
    //   单独一列、只在**这里**相加进唯一真源。
    //   ⚠️ 不复用 `manual_revenue_cents`：那是「手工填的人民币金额」的存放位，
    //      MiniBar / RevenueEntry 的写入是**整行 upsert（覆盖）**，
    //      混用会让它静默吞掉这一路的钱（v4.20.0 之前那族缺陷的同款根因）。
    let qty: i64 = conn
        .query_row(
            "SELECT COALESCE(qty_revenue_cents, 0)
               FROM account_health_daily WHERE account_id=?1 AND date=?2",
            rusqlite::params![account_id, date],
            |r| r.get(0),
        )
        .unwrap_or(0);
    // ★ v4.53.0：打卡折钱也纳入唯一真源。
    //   此前公式只有「手工 + 场次」，打卡写得再多这三块也纹丝不动 ——
    //   那正是 v4.52.0 修完判据后「用户按引导打卡仍补不上日收益」的根因。
    //   ⚠️ 与手工 / 场次一样，打卡这一路**只由这里派生**，绝不自己写 revenue_cents
    //   （三处都直接写 = 后写的覆盖先写的，用户录的钱会悄无声息丢）。
    let checkin = checkin_revenue(conn, account_id, date)?;
    let total = manual
        .saturating_add(session_sum)
        .saturating_add(checkin.total_cents)
        .saturating_add(qty);
    conn.execute(
        "INSERT INTO account_health_daily (account_id, date, revenue_cents, created_at)
         VALUES (?1,?2,?3,?4)
         ON CONFLICT(account_id,date) DO UPDATE SET revenue_cents=?3",
        rusqlite::params![account_id, date, total, now_ms()],
    )?;
    Ok(())
}

/// ★ #56 B1：重算并落库某账号某天的「单角色完成率」每日快照（共享清单假设）。
///
/// 对每个属于该账号的角色，写一行 `character_health_daily`：
///   · `tasks_done`  = 该角色当天在 `task_completions` 里完成的【不同任务模板】数
///   · `tasks_total` = 当天账号级任务清单数（`account_health_daily.tasks_total`，共享清单）
///
/// ★ 诚实口径：分母直接借账号级 `tasks_total`，**不**编造 per-character 分母；
///   账号当天没录清单（`tasks_total = 0`）时，该行分母记为 0 —— 报表据此判定
///   「分母未知」，绝不把缺失的分母当 1 或当 0 去算一个假完成率。
///
/// ★ 幂等、尽力而为：本函数失败只返回 `Err`，调用方不应因此让打卡/保存失败。
///   即使某天没打卡的角色，也落一行 `tasks_done = 0`，便于报表呈现真实的 0%
///   （这与 `completion_trend` 的"缺数据不补 0"不冲突——这里是**角色级**快照，
///    0 是该角色当天确实 0 完成，是真实事实，不是"那天没记录"）。
pub fn reconcile_character_health(conn: &Connection, account_id: i64, date: &str) -> rusqlite::Result<()> {
    let now = now_ms();
    // 当天账号级分母（共享清单假设）
    let account_total: i64 = conn
        .query_row(
            "SELECT COALESCE(tasks_total, 0) FROM account_health_daily WHERE account_id=?1 AND date=?2",
            rusqlite::params![account_id, date],
            |r| r.get(0),
        )
        .unwrap_or(0);

    // 当天各角色完成的去重模板数
    let mut done_st = conn.prepare(
        "SELECT character_id, COUNT(DISTINCT template_id)
           FROM task_completions
          WHERE account_id = ?1
            AND date(completed_at/1000, 'unixepoch', 'localtime') = ?2
            AND character_id IS NOT NULL
          GROUP BY character_id",
    )?;
    let done_rows = done_st.query_map(rusqlite::params![account_id, date], |r| {
        Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?))
    })?;
    let mut done_by_char: std::collections::HashMap<i64, i64> = std::collections::HashMap::new();
    for r in done_rows {
        let (cid, d) = r?;
        done_by_char.insert(cid, d);
    }

    // 该账号全部角色（含当天没打卡的 → done=0，但仍落一行以便报表呈现真实 0%）
    let mut ch_st = conn.prepare("SELECT id FROM characters WHERE account_id = ?1")?;
    let char_ids = ch_st.query_map([account_id], |r| r.get::<_, i64>(0))?;
    for cid_r in char_ids {
        let cid = cid_r?;
        let done = done_by_char.get(&cid).copied().unwrap_or(0);
        conn.execute(
            "INSERT INTO character_health_daily (character_id, date, tasks_done, tasks_total, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(character_id, date) DO UPDATE SET
               tasks_done  = excluded.tasks_done,
               tasks_total = excluded.tasks_total,
               created_at  = excluded.created_at",
            rusqlite::params![cid, date, done, account_total, now],
        )?;
    }
    Ok(())
}

/// ★ v4.56.0：补完汇率后，把「先前因为缺汇率而折不出钱」的那几天重算一遍。
///
/// 为什么必须补这一环：v4.53.0 打通了「打卡 → 日收益」，但重算只挂在
/// `record_batch` / `undo_batch` 上。用户几乎总是在**打卡之后**才发现缺汇率
/// （v4.54.0 的结果卡就是这么指路的），于是那几天的 `revenue_cents` 会一直停在
/// 补价之前的旧值 —— 通常是 0。界面上就是「打卡 → 0 元 → 去补汇率 → 回来还是 0 元」，
/// 用户会以为补了没用，而真相只是**没人再去算一遍**。路修通了，却只修了半程。
///
/// ★ 派生仍然只有 `reconcile_daily_revenue` 一个点，这里只负责**挑出要重算哪几天**，
///   绝不自己写 `revenue_cents`（多处分头写 = 后写的覆盖先写的，用户录的钱会悄无声息丢）。
///
/// 为什么按「游戏」而不是按「币种」挑范围：`reconcile_daily_revenue` 是从源表
/// 全量重算的（手工 + 场次 + 当天打卡），**幂等** —— 不含这个币种的那几天重算完
/// 还是原值。挑窄反而要解析 `outputs_json` 去猜，多一处可能猜错的地方。
///
/// 返回值 = 真正重算了多少个 (账号, 日期) 组合。界面说「重算了 N 天」必须拿这个数，
/// 不许拿常量糊弄 —— ★ 把没做过的功算在自己头上，和报错一样是撒谎。
pub fn reconcile_after_rate(conn: &Connection, game_id: i64) -> rusqlite::Result<usize> {
    let mut stmt = conn.prepare(
        "SELECT DISTINCT tc.account_id,
                date(tc.completed_at / 1000, 'unixepoch', 'localtime')
           FROM task_completions tc
           JOIN task_templates t ON t.id = tc.template_id
          WHERE t.game_id = ?1",
    )?;
    let pairs: Vec<(i64, String)> = stmt
        .query_map([game_id], |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for (aid, d) in &pairs {
        reconcile_daily_revenue(conn, *aid, d)?;
    }
    Ok(pairs.len())
}

/// 按 session_id 找到它归属的账号与本地日期，重算那天的收益唯一真源。
/// 供 `update_session` / `stop_session` 调用，让「计时 + 填收益」也闭环进
/// ROI / 账本 / 净收益 / 趋势 四个面板。
pub fn reconcile_session_revenue(conn: &Connection, session_id: i64) -> rusqlite::Result<()> {
    let row = conn.query_row(
        "SELECT account_id,
                date(CASE WHEN ended_at IS NULL THEN started_at ELSE ended_at END / 1000,
                     'unixepoch','localtime')
           FROM play_sessions WHERE id=?1",
        [session_id],
        |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)),
    );
    // 该 session 不存在（QueryReturnedNoRows）或其它错误都按"无需重算"处理：
    // reconcile 本身是尽力而为，调用方也已忽略返回值，不阻断主流程。
    if let Ok((account_id, date)) = row {
        reconcile_daily_revenue(conn, account_id, &date)?;
    }
    Ok(())
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::auto_fill::{Confidence, FillResult, FillSource};
    use chrono::{NaiveDate, TimeZone};

    fn alert(level: &str) -> Alert {
        Alert {
            level: level.into(),
            label: AlertLevel::Warn.label().into(),
            css: AlertLevel::Warn.css().into(),
            title: "t".into(),
            detail: "d".into(),
        }
    }

    #[test]
    fn 状态取最高告警等级() {
        let mut alerts = vec![alert("info"), alert("warn")];
        let s = if alerts.iter().any(|a| a.level == "critical") {
            "critical"
        } else if alerts.iter().any(|a| a.level == "high") {
            "high"
        } else if alerts.iter().any(|a| a.level == "warn") {
            "warn"
        } else if alerts.is_empty() {
            "ok"
        } else {
            "info"
        };
        assert_eq!(s, "warn");

        alerts.push(alert("critical"));
        let s2 = if alerts.iter().any(|a| a.level == "critical") {
            "critical"
        } else {
            "x"
        };
        assert_eq!(s2, "critical");
    }

    #[test]
    fn 额度使用率计算正确() {
        let rate = match (Some(16_000_000_000i64), Some(20_000_000_000i64)) {
            (Some(u), Some(l)) if l > 0 => Some(u as f64 / l as f64),
            _ => None,
        };
        assert_eq!(rate, Some(0.8));
    }

    #[test]
    fn 除零保护_7日均值为0时偏离度为0() {
        let avg7 = 0i64;
        let revenue = 5000i64;
        let dev = if avg7 > 0 {
            (revenue as f64 - avg7 as f64) / avg7 as f64
        } else {
            0.0
        };
        assert_eq!(dev, 0.0);
    }

    #[test]
    fn 偏离度阈值正确() {
        // 今日 300，7日均 100 → +200% 应触发暴涨告警
        let dev = (300.0 - 100.0) / 100.0;
        assert!(dev >= 2.0);
        // 今日 10，7日均 100 → -90% 应触发暴跌告警
        let dev2 = (10.0 - 100.0) / 100.0;
        assert!(dev2 <= -0.8);
    }

    #[test]
    fn 告警等级样式映射() {
        assert_eq!(AlertLevel::Critical.css(), "bd-red");
        assert_eq!(AlertLevel::Warn.css(), "bd-warn");
        assert_eq!(AlertLevel::Info.css(), "bd-gray");
    }

    // ══════════════════════════════════════════════════════════════
    // ★ v4.1.0 新增：额度红线端到端（不是把逻辑抄一遍，而是真的建库、真的写、真的扫）
    //
    // 为什么必须端到端：本文件原来的 5 条测试都是"把公式在测试里重写一遍"，
    // 它们只能证明"这个公式我背对了"，证明不了 `upsert_health` 存进去的值
    // 会不会被 `scan_one` 读出来。而本轮修的那族缺陷恰恰全在**接线层**：
    // 后端算法是对的，就是没人调 / 传的是 null。
    // ══════════════════════════════════════════════════════════════

    fn mem() -> Connection {
        let c = Connection::open_in_memory().unwrap();
        crate::data::migrate::run(&c).unwrap();
        c
    }

    // ══════════════════════════════════════════════════════════════
    // ★ v4.53.0：打通「打卡 → 日收益」这一环
    //
    // 背景：打卡只写 `task_completions`，而趋势 / 账本快照 / ROI 三个面板
    //   只读 `account_health_daily.revenue_cents`。v4.52.0 把判据改对之后
    //   （不再谎报就绪），用户按引导去打卡**仍然补不上** ——
    //   因为打卡压根不写那张表。下面这组钉的就是这条新接起来的线。
    // ══════════════════════════════════════════════════════════════

    /// 某本地日期 12:00 的时间戳。
    /// ★ 取中午是为了避开时区边界 —— 取 00:00 时 `localtime` 可能落回前一天，
    ///   于是「今天打的卡」被算进昨天，测试会一次红一次绿。
    fn ts_of(date: &str) -> i64 {
        let d = NaiveDate::parse_from_str(date, "%Y-%m-%d").unwrap();
        chrono::Local
            .from_local_datetime(&d.and_hms_opt(12, 0, 0).unwrap())
            .single()
            .unwrap()
            .timestamp_millis()
    }

    /// 某个 NaiveDate 当天正午的 epoch 毫秒（避开时区边界，稳定可复现）。
    fn ts_of_date(d: chrono::NaiveDate) -> i64 {
        chrono::Local
            .from_local_datetime(&d.and_hms_opt(12, 0, 0).unwrap())
            .single()
            .unwrap()
            .timestamp_millis()
    }

    fn account_game(c: &Connection, aid: i64) -> i64 {
        c.query_row("SELECT game_id FROM accounts WHERE id=?1", [aid], |r| r.get(0))
            .unwrap()
    }

    fn add_template(c: &Connection, gid: i64, code: &str) -> i64 {
        c.execute(
            "INSERT INTO task_templates
             (uuid, game_id, task_code, name, cycle, created_at, updated_at)
             VALUES (?1,?2,?3,?4,'daily',1,1)",
            rusqlite::params![format!("tpl-{}", code), gid, code, format!("测试任务-{}", code)],
        )
        .unwrap();
        c.last_insert_rowid()
    }

    /// 插一条完成记录（模拟用户打了一次卡）
    fn add_completion(c: &Connection, tid: i64, aid: i64, at_ms: i64, fills: &[FillResult]) -> i64 {
        let json = serde_json::to_string(fills).unwrap();
        c.execute(
            "INSERT INTO task_completions
             (uuid, template_id, account_id, character_id, cycle_key, completed_at,
              fill_source, fill_confidence, is_draft, outputs_json, created_at)
             VALUES (?1,?2,?3,NULL,?4,?5,'manual','observed',0,?6,?5)",
            rusqlite::params![
                format!("tc-{}-{}", tid, at_ms),
                tid,
                aid,
                format!("daily:test-{}", at_ms),
                at_ms,
                json
            ],
        )
        .unwrap();
        c.last_insert_rowid()
    }

    fn fill_of(code: &str, qty: i64, currency: Option<&str>) -> FillResult {
        FillResult {
            qty: Some(qty),
            min_qty: None,
            max_qty: None,
            item_code: code.to_string(),
            source: FillSource::Manual,
            confidence: Confidence::Observed,
            sample_size: None,
            badge: None,
            unit: Some("gold".to_string()),
            currency: currency.map(|s| s.to_string()),
        }
    }

    /// 塞一条汇率。cents_per_unit = 1 单位值多少**分**
    fn add_rate(c: &Connection, gid: i64, code: &str, cents_per_unit: f64, fee: i64) {
        c.execute(
            "INSERT INTO exchange_rates
             (uuid, game_id, currency_code, cents_per_unit, units_per_yuan,
              fee_permille, source, observed_at, confidence, created_at)
             VALUES (?1,?2,?3,?4,?5,?6,'user_input',7,'confirmed',7)",
            rusqlite::params![
                format!("rate-{}", code),
                gid,
                code,
                cents_per_unit,
                1.0 / cents_per_unit,
                fee
            ],
        )
        .unwrap();
    }

    fn revenue_of(c: &Connection, aid: i64, date: &str) -> i64 {
        c.query_row(
            "SELECT COALESCE(revenue_cents,0) FROM account_health_daily
              WHERE account_id=?1 AND date=?2",
            rusqlite::params![aid, date],
            |r| r.get(0),
        )
        .unwrap_or(0)
    }

    /// ★ 核心正向：打卡记下产出 + 台账里有汇率 ⇒ 日收益必须真的增加。
    ///
    /// 这条测试在 v4.53.0 之前**必然失败**（那时打卡与日收益之间没有任何连接），
    /// 它红不红就是「这条路通没通」的唯一凭据。
    #[test]
    fn 打卡有产出且汇率齐全时日收益真的增加() {
        let c = mem();
        let aid = dnf_account(&c);
        let gid = account_game(&c, aid);
        let today = "2026-09-23";
        let tid = add_template(&c, gid, "t-rev1");
        // 100 万单位 × 0.003 分 = 3000 分；手续费 50‰ = 150 分 ⇒ 净 2850 分
        add_rate(&c, gid, "gold", 0.003, 50);
        add_completion(&c, tid, aid, ts_of(today), &[fill_of("金币", 1_000_000, Some("gold"))]);

        reconcile_daily_revenue(&c, aid, today).unwrap();

        assert_eq!(
            revenue_of(&c, aid, today),
            2850,
            "打卡产出必须真的折进日收益（100万 × 0.003分 − 5‰手续费 = 2850）"
        );
    }

    /// ★ 诚实性核心：缺汇率时**不填 0 顶替、也不编一个汇率**，
    ///   而是把缺的币种原样列进 `rate_missing`。
    ///
    /// ⚠️ 只断言 `total_cents == 0` 是不够的 —— 它和「这天根本没打卡」完全重合。
    ///   必须同时断言「产出确实被取到了（`lines == 1`）」+「缺口被列出来了」，
    ///   三个数合起来才能区分「没算」与「算了、结果是 0」。
    #[test]
    fn 缺汇率时打卡收益不填0且缺口被如实列出() {
        let c = mem();
        let aid = dnf_account(&c);
        let gid = account_game(&c, aid);
        let today = "2026-09-23";
        let tid = add_template(&c, gid, "t-rev2");
        // ★ 故意不插汇率 —— 这正是真库今天的样子（exchange_rates 0 行）
        add_completion(&c, tid, aid, ts_of(today), &[fill_of("金币", 1_000_000, Some("gold"))]);

        reconcile_daily_revenue(&c, aid, today).unwrap();

        assert_eq!(revenue_of(&c, aid, today), 0, "折不出钱就是 0 分，绝不编汇率");

        let cr = checkin_revenue(&c, aid, today).unwrap();
        assert_eq!(cr.lines, 1, "这一天的打卡产出必须被取到（否则 0 是假绿）");
        assert_eq!(cr.total_cents, 0);
        assert_eq!(
            cr.rate_missing.len(),
            1,
            "缺的币种必须被列出来，而不是静默消失 —— 用户要靠它知道该去汇率台账录一笔"
        );
        assert_eq!(cr.rate_missing[0].qty, 1_000_000, "缺口要带上还没折进去的数量");
    }

    /// ★ 唯一真源守卫：手工录入与打卡折算**互不覆盖**。
    ///
    /// v4.20.0 定过这条规矩（当时是手工 vs 场次）；本版新增第三条来源，
    /// 必须证明它不是"后写的覆盖先写的" —— 否则用户录的钱会悄无声息丢。
    #[test]
    fn 手工与打卡两条来源不互相覆盖() {
        let c = mem();
        let aid = dnf_account(&c);
        let gid = account_game(&c, aid);
        let today = "2026-09-23";
        add_rate(&c, gid, "gold", 0.003, 50);

        // ① 先手工录 5000 分
        upsert_health(
            &c,
            UpsertHealth {
                account_id: aid,
                date: today.into(),
                active_minutes: Some(60),
                tasks_done: Some(1),
                tasks_total: Some(2),
                revenue_cents: Some(5_000),
                quota_used: None,
                quota_limit: None,
            },
        )
        .unwrap();
        assert_eq!(revenue_of(&c, aid, today), 5_000, "手工那一份必须在");

        // ② 再打一次卡（净 2850 分）
        let tid = add_template(&c, gid, "t-rev3");
        add_completion(&c, tid, aid, ts_of(today), &[fill_of("金币", 1_000_000, Some("gold"))]);
        reconcile_daily_revenue(&c, aid, today).unwrap();
        assert_eq!(revenue_of(&c, aid, today), 7_850, "手工 5000 + 打卡 2850");

        // ③ 再手工改一次 —— 打卡那一份**不许被抹掉**
        upsert_health(
            &c,
            UpsertHealth {
                account_id: aid,
                date: today.into(),
                active_minutes: None,
                tasks_done: None,
                tasks_total: None,
                revenue_cents: Some(6_000),
                quota_used: None,
                quota_limit: None,
            },
        )
        .unwrap();
        assert_eq!(revenue_of(&c, aid, today), 8_850, "手工改成 6000 后，打卡的 2850 必须还在");
    }

    /// 空态：这天没打过卡，就不该有任何收益行、也不该报任何缺口。
    #[test]
    fn 当天没有打卡时不产生收益行也不报缺口() {
        let c = mem();
        let aid = dnf_account(&c);
        let today = "2026-09-23";
        let cr = checkin_revenue(&c, aid, today).unwrap();
        assert_eq!(cr.lines, 0, "没打卡就没有收益行");
        assert_eq!(cr.total_cents, 0);
        assert!(cr.rate_missing.is_empty(), "没产出就不该报缺汇率");
        assert!(cr.unpriced.is_empty());
    }

    /// ★ 双向对称：撤销打卡后日收益必须跟着掉回去。
    ///   只做"打卡涨"不做"撤销掉"就是 v4.3.0 修过的「只能补不能撤」。
    #[test]
    fn 撤销打卡后日收益相应减少() {
        let c = mem();
        let aid = dnf_account(&c);
        let gid = account_game(&c, aid);
        let today = "2026-09-23";
        let tid = add_template(&c, gid, "t-rev4");
        add_rate(&c, gid, "gold", 0.003, 50);

        upsert_health(
            &c,
            UpsertHealth {
                account_id: aid,
                date: today.into(),
                active_minutes: Some(30),
                tasks_done: Some(1),
                tasks_total: Some(1),
                revenue_cents: Some(1_000),
                quota_used: None,
                quota_limit: None,
            },
        )
        .unwrap();

        let cid = add_completion(&c, tid, aid, ts_of(today), &[fill_of("金币", 1_000_000, Some("gold"))]);
        reconcile_checkin_revenue(&c, cid).unwrap();
        assert_eq!(revenue_of(&c, aid, today), 3_850, "手工 1000 + 打卡 2850");

        c.execute("DELETE FROM task_completions WHERE id=?1", [cid]).unwrap();
        reconcile_daily_revenue(&c, aid, today).unwrap();
        assert_eq!(revenue_of(&c, aid, today), 1_000, "撤销后必须掉回只剩手工那一份");
    }

    // ══════════════════════════════════════════════════════════════
    // ★ v4.56.0：补完汇率 → 先前折不出钱的那几天自己补上金额
    //
    // 断在哪：v4.53.0 的重算只挂在 `record_batch` / `undo_batch` 上，
    //   而用户几乎总是在**打卡之后**才发现缺汇率（v4.54.0 的结果卡就是这么指路的）。
    //   于是「补了汇率」和「没补」在界面上长得一模一样 —— 金额都还是 0。
    //   下面这组钉的是最后这半程。
    // ══════════════════════════════════════════════════════════════

    /// 除 DNF 之外的另一款游戏（用来证明「补价只影响这一款」）
    fn other_gid(c: &Connection) -> i64 {
        c.query_row(
            "SELECT id FROM games WHERE code <> 'dnf' ORDER BY id LIMIT 1",
            [],
            |r| r.get(0),
        )
        .unwrap()
    }

    /// 同币种再录一笔（行情变了）。`add_rate` 的 uuid 是固定的 `rate-{code}`，
    /// 第二次调用会撞 `uuid UNIQUE` —— 用 `n` 区分。
    fn add_rate_n(c: &Connection, gid: i64, code: &str, cents_per_unit: f64, fee: i64, n: u32) {
        c.execute(
            "INSERT INTO exchange_rates
             (uuid, game_id, currency_code, cents_per_unit, units_per_yuan,
              fee_permille, source, observed_at, confidence, created_at)
             VALUES (?1,?2,?3,?4,?5,?6,'user_input',?7,'confirmed',?7)",
            rusqlite::params![
                format!("rate-{}-{}", code, n),
                gid,
                code,
                cents_per_unit,
                1.0 / cents_per_unit,
                fee,
                7 + n as i64, // observed_at 更晚 ⇒ 它就是"最新价"
            ],
        )
        .unwrap();
    }

    fn account_in(c: &Connection, gid: i64, tag: &str) -> i64 {
        c.execute(
            "INSERT INTO accounts (uuid, game_id, label, status, created_at, updated_at)
             VALUES (?1, ?2, '补价测试号', 'active', 1, 1)",
            rusqlite::params![format!("acct-{}", tag), gid],
        )
        .unwrap();
        c.last_insert_rowid()
    }

    /// ★ 本版主断言：先在缺汇率的状态下打一次卡（折出来 0 分，
    ///   这是**正确**行为），然后补一笔汇率 ⇒ 金额必须自己补上，
    ///   而不是等用户再打一次卡才变。
    #[test]
    fn 补上汇率后先前折不出钱的打卡自动补上金额() {
        let c = mem();
        let aid = dnf_account(&c);
        let gid = account_game(&c, aid);
        let today = "2026-09-23";
        let tid = add_template(&c, gid, "t-fix1");
        // ★ 故意先不插汇率 —— 这正是真库今天的样子（exchange_rates 0 行）
        add_completion(&c, tid, aid, ts_of(today), &[fill_of("金币", 1_000_000, Some("gold"))]);
        reconcile_daily_revenue(&c, aid, today).unwrap();
        assert_eq!(revenue_of(&c, aid, today), 0, "缺汇率时是 0 分，这是对的");

        // 用户按「去补汇率」的指引录了一笔真实成交价
        add_rate(&c, gid, "gold", 0.003, 50);
        let n = reconcile_after_rate(&c, gid).unwrap();
        assert_eq!(n, 1, "这一天必须被挑出来重算");
        assert_eq!(
            revenue_of(&c, aid, today),
            2850,
            "补完汇率金额必须自己补上（100万 × 0.003分 − 5‰手续费 = 2850）"
        );
    }

    /// ★ 不凭空造行：这款游戏还没打过卡，就不该出现任何日收益行。
    ///   造一行 0 收益会让趋势 / ROI 误以为"有数据、只是今天没赚"，那是假绿。
    #[test]
    fn 没打过卡就不凭空造日收益行() {
        let c = mem();
        let aid = dnf_account(&c);
        let gid = account_game(&c, aid);
        add_rate(&c, gid, "gold", 0.003, 50);

        let n = reconcile_after_rate(&c, gid).unwrap();
        assert_eq!(n, 0, "没有打卡就没有可重算的天");
        let rows: i64 = c
            .query_row("SELECT COUNT(*) FROM account_health_daily", [], |r| r.get(0))
            .unwrap();
        assert_eq!(rows, 0, "绝不为没打过卡的账号凭空造一行 0 收益");
    }

    /// ★ 币种是挂在游戏上的：给这款游戏补的价，不许把另一款游戏缺的汇率也"补上"。
    #[test]
    fn 补的汇率只影响这一款游戏() {
        let c = mem();
        let aid = dnf_account(&c);
        let gid = account_game(&c, aid);
        let ogid = other_gid(&c);
        let oaid = account_in(&c, ogid, "other1");
        let today = "2026-09-23";
        let tid = add_template(&c, gid, "t-fix3a");
        let otid = add_template(&c, ogid, "t-fix3b");
        add_completion(&c, tid, aid, ts_of(today), &[fill_of("金币", 1_000_000, Some("gold"))]);
        add_completion(&c, otid, oaid, ts_of(today), &[fill_of("金币", 1_000_000, Some("gold"))]);
        reconcile_daily_revenue(&c, aid, today).unwrap();
        reconcile_daily_revenue(&c, oaid, today).unwrap();

        add_rate(&c, gid, "gold", 0.003, 50);
        let n = reconcile_after_rate(&c, gid).unwrap();
        assert_eq!(n, 1, "只该挑出这一款游戏那一天");
        assert_eq!(revenue_of(&c, aid, today), 2850);
        assert_eq!(
            revenue_of(&c, oaid, today),
            0,
            "另一款游戏缺的是它自己的汇率，不许被这款的价静默补上"
        );
    }

    /// ★ 幂等：重算是从源表全量推的，再算一遍不许把金额翻倍。
    #[test]
    fn 重复补汇率金额不翻倍() {
        let c = mem();
        let aid = dnf_account(&c);
        let gid = account_game(&c, aid);
        let today = "2026-09-23";
        let tid = add_template(&c, gid, "t-fix4");
        add_completion(&c, tid, aid, ts_of(today), &[fill_of("金币", 1_000_000, Some("gold"))]);
        add_rate(&c, gid, "gold", 0.003, 50);

        reconcile_after_rate(&c, gid).unwrap();
        let first = revenue_of(&c, aid, today);
        assert_eq!(first, 2850);
        // 再算两遍（什么都没变）
        reconcile_after_rate(&c, gid).unwrap();
        reconcile_after_rate(&c, gid).unwrap();
        assert_eq!(
            revenue_of(&c, aid, today),
            2850,
            "重算必须幂等 —— 多算一遍不许把金额翻倍，也不许把手工录入那一份吃掉"
        );
        // 同一币种再录一笔更晚的价（行情变了）：金额按新价走，同样不许翻倍
        add_rate_n(&c, gid, "gold", 0.003, 50, 2);
        reconcile_after_rate(&c, gid).unwrap();
        assert_eq!(
            revenue_of(&c, aid, today),
            2850,
            "同价再录一笔，金额不变（不是 2850×2）"
        );
    }

    /// ★ 批量导入：同款游戏写两行也只该重算一次（不是写几行算几遍）。
    #[test]
    fn 批量补价按游戏去重只重算一次() {
        let c = mem();
        let aid = dnf_account(&c);
        let gid = account_game(&c, aid);
        let today = "2026-09-23";
        let tid = add_template(&c, gid, "t-fix5");
        add_completion(&c, tid, aid, ts_of(today), &[fill_of("金币", 1_000_000, Some("gold"))]);

        let r = crate::core::exchange::record_rates_bulk(
            &c,
            vec![
                crate::core::exchange::BulkRateRow {
                    game_id: gid,
                    currency_code: "gold".into(),
                    qty: 1_000_000,
                    cents: 3_000,
                    platform: None,
                    note: None,
                },
                crate::core::exchange::BulkRateRow {
                    game_id: gid,
                    currency_code: "gold".into(),
                    qty: 2_000_000,
                    cents: 6_000,
                    platform: None,
                    note: None,
                },
            ],
        );
        assert_eq!(r.ok, 2, "两行都要写进去");
        assert_eq!(r.failed, 0);
        assert_eq!(r.recomputed_days, 1, "同款游戏写两行，这一天也只该被重算一次");
        assert_eq!(revenue_of(&c, aid, today), 3_000, "批量补价后金额同样要补上");
    }

    /// 建一个 DNF 账号并返回 id
    fn dnf_account(c: &Connection) -> i64 {
        let gid: i64 = c
            .query_row("SELECT id FROM games WHERE code='dnf'", [], |r| r.get(0))
            .unwrap();
        c.execute(
            "INSERT INTO accounts (uuid, game_id, label, status, created_at, updated_at)
             VALUES ('t-dnf-1', ?1, '额度测试号', 'active', 1, 1)",
            rusqlite::params![gid],
        )
        .unwrap();
        c.last_insert_rowid()
    }

    /// ★ #56 B1：reconcile_character_health 的诚实口径锁定。
    ///   ① 分母缺失（当天没录清单）→ 快照 total=0，绝不编造；
    ///   ② 当天没打卡的角色也落一行（done=0），便于报表呈现真实 0%；
    ///   ③ 分子 = 该角色当天完成的【不同模板】数（共享清单假设下分母借账号级）。
    #[test]
    fn 角色级完成率快照共享清单假设且分母不编造() {
        let c = mem();
        let aid = dnf_account(&c);
        let gid = account_game(&c, aid);
        // 两个角色
        c.execute(
            "INSERT INTO characters(uuid, account_id, name, created_at, updated_at)
             VALUES ('ch-a',?1,'甲',1,1)",
            rusqlite::params![aid],
        )
        .unwrap();
        let ch_a = c.last_insert_rowid();
        c.execute(
            "INSERT INTO characters(uuid, account_id, name, created_at, updated_at)
             VALUES ('ch-b',?1,'乙',1,1)",
            rusqlite::params![aid],
        )
        .unwrap();
        let ch_b = c.last_insert_rowid();

        let today = chrono::Local::now().date_naive().format("%Y-%m-%d").to_string();
        let t1 = add_template(&c, gid, "b1");
        let t2 = add_template(&c, gid, "b2");
        let ts = ts_of(&today);
        // 甲完成 t1、t2；乙当天没打卡
        c.execute(
            "INSERT INTO task_completions
             (uuid, template_id, account_id, character_id, cycle_key, completed_at,
              fill_source, fill_confidence, is_draft, outputs_json, created_at)
             VALUES (?1,?2,?3,?4,?5,?6,'manual','observed',0,'[]',?6)",
            rusqlite::params![
                format!("tc-a-{}-{}", t1, ts), t1, aid, ch_a, format!("daily:{}", ts), ts
            ],
        )
        .unwrap();
        c.execute(
            "INSERT INTO task_completions
             (uuid, template_id, account_id, character_id, cycle_key, completed_at,
              fill_source, fill_confidence, is_draft, outputs_json, created_at)
             VALUES (?1,?2,?3,?4,?5,?6,'manual','observed',0,'[]',?6)",
            rusqlite::params![
                format!("tc-a-{}-{}", t2, ts), t2, aid, ch_a, format!("daily:{}", ts), ts
            ],
        )
        .unwrap();

        // 先在没有账号级清单（tasks_total=0）的情况下重算：分母必须记 0
        reconcile_character_health(&c, aid, &today).unwrap();
        let no_list: Vec<(i64, i64, i64)> = {
            let mut st = c
                .prepare("SELECT character_id, tasks_done, tasks_total FROM character_health_daily ORDER BY character_id")
                .unwrap();
            let rows = st
                .query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?, r.get::<_, i64>(2)?)))
                .unwrap();
            rows.collect::<Result<Vec<_>, _>>().unwrap()
        };
        assert_eq!(no_list.len(), 2, "两个角色都应有快照行（乙虽 0 完成也落行）");
        let a0 = no_list.iter().find(|r| r.0 == ch_a).unwrap();
        let b0 = no_list.iter().find(|r| r.0 == ch_b).unwrap();
        assert_eq!(a0.1, 2, "甲完成 2 个不同模板");
        assert_eq!(a0.2, 0, "分母缺失时 total 必须为 0，绝不编造");
        assert_eq!(b0.1, 0, "乙当天没打卡 done=0");
        assert_eq!(b0.2, 0);

        // 现在录入账号级清单（tasks_total=4，共享清单）
        c.execute(
            "INSERT INTO account_health_daily(account_id, date, tasks_done, tasks_total, created_at)
             VALUES (?1,?2,?3,?4,0)",
            rusqlite::params![aid, today, 2i64, 4i64],
        )
        .unwrap();
        reconcile_character_health(&c, aid, &today).unwrap();
        let with_list: Vec<(i64, i64, i64)> = {
            let mut st = c
                .prepare("SELECT character_id, tasks_done, tasks_total FROM character_health_daily ORDER BY character_id")
                .unwrap();
            let rows = st
                .query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?, r.get::<_, i64>(2)?)))
                .unwrap();
            rows.collect::<Result<Vec<_>, _>>().unwrap()
        };
        let a1 = with_list.iter().find(|r| r.0 == ch_a).unwrap();
        let b1 = with_list.iter().find(|r| r.0 == ch_b).unwrap();
        assert_eq!(a1.2, 4, "重算后分母借账号级清单 4");
        assert_eq!(b1.2, 4, "乙也借同一份共享清单 4");
        assert_eq!(a1.1, 2, "甲分子仍为 2");
        assert_eq!(b1.1, 0, "乙分子仍为 0");
    }

    /// ★ P0 核心断言：9.6 亿 / 10 亿 = 96% → 必须出 critical 额度告警，且综合状态是 critical。
    ///
    /// 这条测试真正的价值在于：它是**唯一**一条走过的路径
    /// 「前端填写额度 → update_health → upsert_health → account_health_daily
    ///   → scan_one → quota_rate → ③ 额度红线 → alerts」的测试。
    /// 在 v4.0.0 之前，这条路径的最后一公里是断的（前端硬传 null），
    /// 而当时**没有任何测试会发现**，因为测的全是中间那个纯函数。
    #[test]
    fn 额度用到九成六必须报严重告警() {
        let c = mem();
        let aid = dnf_account(&c);
        let today = "2026-09-23";

        upsert_health(
            &c,
            UpsertHealth {
                account_id: aid,
                date: today.into(),
                active_minutes: Some(120), // 有活动，避免叠加"今日无活动"告警干扰判断
                tasks_done: Some(3),
                tasks_total: Some(4),
                revenue_cents: Some(5_000),
                quota_used: Some(960_000_000),   // 9.6 亿
                quota_limit: Some(1_000_000_000), // 10 亿
            },
        )
        .unwrap();

        let h = scan_one(&c, aid, "额度测试号".into(), "dnf".into(), "地下城与勇士".into(), today)
            .unwrap();

        assert_eq!(h.quota_used, Some(960_000_000), "已用额度必须原样读回");
        assert_eq!(h.quota_limit, Some(1_000_000_000), "上限必须原样读回");
        let rate = h.quota_rate.expect("两个额度都写了就必须算出使用率");
        assert!((rate - 0.96).abs() < 1e-9, "使用率应为 0.96，实际 {}", rate);

        let q = h
            .alerts
            .iter()
            .find(|a| a.title.contains("额度已用"))
            .expect("96% 必须产生额度告警（这条就是 v4.0.0 前端没接线时永远拿不到的那一条）");
        assert_eq!(q.level, "critical", "≥95% 必须是 critical，不是 warn");
        assert_eq!(h.status, "critical", "综合状态要看齐最高告警等级");

        // 变异守卫：阈值边界。94% 只该是 warn —— 若有人把 0.95 改成 0.9，
        // 这条会失败，提醒他"接近红线"和"已越红线"是两档。
        upsert_health(
            &c,
            UpsertHealth {
                account_id: aid,
                date: today.into(),
                active_minutes: Some(120),
                tasks_done: Some(3),
                tasks_total: Some(4),
                revenue_cents: Some(5_000),
                quota_used: Some(940_000_000),
                quota_limit: Some(1_000_000_000),
            },
        )
        .unwrap();
        let h2 = scan_one(&c, aid, "额度测试号".into(), "dnf".into(), "地下城与勇士".into(), today)
            .unwrap();
        let q2 = h2.alerts.iter().find(|a| a.title.contains("额度已用")).unwrap();
        assert_eq!(q2.level, "warn", "94% 只该是 warn");
        assert_eq!(h2.status, "warn");
    }

    /// ★ P0 核心断言（COALESCE 语义）：留空 = 不改动，不是清零。
    ///
    /// 这是界面文案「留空表示不改动已记录的值」在数据库层的唯一凭据。
    /// 一旦有人把 upsert 改回 `excluded.*` 或 `unwrap_or(0)`，这条立刻红。
    #[test]
    fn 留空的字段不改动已记录的值() {
        let c = mem();
        let aid = dnf_account(&c);
        let today = "2026-09-23";

        // 第一次：把 6 个字段全填上
        upsert_health(
            &c,
            UpsertHealth {
                account_id: aid,
                date: today.into(),
                active_minutes: Some(180),
                tasks_done: Some(5),
                tasks_total: Some(6),
                revenue_cents: Some(1_234_567),
                quota_used: Some(500_000_000),
                quota_limit: Some(1_000_000_000),
            },
        )
        .unwrap();

        // 第二次：只更新「已用额度」，其余全部留空（= 前端只填了一格就点保存）
        upsert_health(
            &c,
            UpsertHealth {
                account_id: aid,
                date: today.into(),
                active_minutes: None,
                tasks_done: None,
                tasks_total: None,
                revenue_cents: None,
                quota_used: Some(600_000_000),
                quota_limit: None,
            },
        )
        .unwrap();

        let h = scan_one(&c, aid, "额度测试号".into(), "dnf".into(), "地下城与勇士".into(), today)
            .unwrap();

        assert_eq!(h.quota_used, Some(600_000_000), "填了的这一格必须被更新");
        assert_eq!(
            h.quota_limit,
            Some(1_000_000_000),
            "留空的上限【不得被清空】—— 这是 COALESCE 语义，不是覆盖写"
        );
        assert_eq!(
            h.today_minutes, 180,
            "留空的今日时长不得被抹成 0（v4.1.0 之前这里会变成 0）"
        );
        assert_eq!(h.today_done, 5, "留空的完成数不得被抹成 0");
        assert_eq!(h.today_total, 6, "留空的任务总数不得被抹成 0");
        assert_eq!(
            h.today_revenue_cents, 1_234_567,
            "留空的收益不得被抹成 0（收益被清零会直接让趋势图和 ROI 一起错）"
        );

        // 反向守卫：显式传 0 ≠ 留空 —— 0 是"确实为 0"，必须真的写进去。
        // 少了这条，后人可能会把 0 也当成"没填"来"顺手统一"，那用户就再也改不回 0 了。
        upsert_health(
            &c,
            UpsertHealth {
                account_id: aid,
                date: today.into(),
                active_minutes: Some(0),
                tasks_done: None,
                tasks_total: None,
                revenue_cents: None,
                quota_used: None,
                quota_limit: None,
            },
        )
        .unwrap();
        let h3 = scan_one(&c, aid, "额度测试号".into(), "dnf".into(), "地下城与勇士".into(), today)
            .unwrap();
        assert_eq!(h3.today_minutes, 0, "显式传 0 必须写成 0（0 与「没填」是两件事）");
        assert_eq!(h3.today_done, 5, "同一次调用里其它留空的列仍不该动");
    }

    /// 新建行时留空的数值列落 0，且额度列落 NULL（不是被写成 0）。
    ///
    /// 「不产出」和「取不到」是两件事：额度没记录 → 使用率算不出来 → 不该报 0% 这种假安心。
    #[test]
    fn 新建行时留空落零而额度落空() {
        let c = mem();
        let aid = dnf_account(&c);
        let today = "2026-09-23";

        upsert_health(
            &c,
            UpsertHealth {
                account_id: aid,
                date: today.into(),
                active_minutes: None,
                tasks_done: None,
                tasks_total: None,
                revenue_cents: None,
                quota_used: None,
                quota_limit: None,
            },
        )
        .unwrap();

        let h = scan_one(&c, aid, "额度测试号".into(), "dnf".into(), "地下城与勇士".into(), today)
            .unwrap();
        assert_eq!(h.today_minutes, 0);
        assert_eq!(h.today_done, 0);
        assert_eq!(h.today_revenue_cents, 0);
        assert_eq!(h.quota_used, None, "没记过额度就必须是 None，不能假造成 0");
        assert_eq!(h.quota_limit, None);
        assert_eq!(
            h.quota_rate, None,
            "上限缺失时不得算出使用率 —— 否则界面会显示 0%，让人误以为很安全"
        );
        assert!(
            !h.alerts.iter().any(|a| a.title.contains("额度已用")),
            "没有额度数据时不该出现任何额度告警"
        );
    }

    // ─────────────────────────────────────────────────────────────
    // ★ v4.20.0 收益录入闭环守卫：手工收益与场次收益在唯一真源上相加，
    //   既不能互相覆盖，也不能漏算任何一边。
    // ─────────────────────────────────────────────────────────────

    /// 把本地日期串转成"该时区当天正午"的 epoch 毫秒，保证 SQLite 用
    /// `date(.../1000,'unixepoch','localtime')` 取回的就是这个本地日期
    /// （不依赖机器时区，测试稳定）。
    fn ms_for_local_date(date: &str) -> i64 {
        let d = chrono::NaiveDate::parse_from_str(date, "%Y-%m-%d").unwrap();
        let dt = chrono::Local
            .from_local_datetime(&d.and_hms_opt(12, 0, 0).unwrap())
            .unwrap();
        dt.timestamp_millis()
    }

    /// 造一场已结束的场次，带收益，返回 session id。
    fn seeded_session(c: &Connection, account_id: i64, date: &str, revenue_cents: i64) -> i64 {
        let ms = ms_for_local_date(date);
        c.execute(
            "INSERT INTO play_sessions
             (uuid, account_id, started_at, ended_at, duration_min, revenue_cents, source, created_at)
             VALUES (?1,?2,?3,?3,60,?4,'manual',?3)",
            rusqlite::params![format!("ps-{}", ms), account_id, ms, revenue_cents],
        )
        .unwrap();
        c.last_insert_rowid()
    }

    fn day_revenue(c: &Connection, account_id: i64, date: &str) -> i64 {
        c.query_row(
            "SELECT revenue_cents FROM account_health_daily WHERE account_id=?1 AND date=?2",
            rusqlite::params![account_id, date],
            |r| r.get(0),
        )
        .unwrap_or(0)
    }

    /// 手工录入 + 场次收益 必须相加进 revenue_cents，且 manual 列单独可读。
    #[test]
    fn 手工收益与场次收益相加不互相覆盖() {
        let c = mem();
        let aid = dnf_account(&c);
        let today = "2026-09-23";

        // 手工录入 ¥50（=5000 分）
        upsert_health(
            &c,
            UpsertHealth {
                account_id: aid,
                date: today.into(),
                active_minutes: None,
                tasks_done: None,
                tasks_total: None,
                revenue_cents: Some(5_000),
                quota_used: None,
                quota_limit: None,
            },
        )
        .unwrap();

        // 计一场 ¥10 的场次（=1000 分）
        let sid = seeded_session(&c, aid, today, 1_000);
        reconcile_session_revenue(&c, sid).unwrap();

        assert_eq!(
            day_revenue(&c, aid, today),
            6_000,
            "手工 5000 + 场次 1000 必须相加，不能让任一边被覆盖成 0"
        );
        let manual: i64 = c
            .query_row(
                "SELECT manual_revenue_cents FROM account_health_daily WHERE account_id=?1 AND date=?2",
                rusqlite::params![aid, today],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(manual, 5_000, "手工部分必须单独留存在 manual_revenue_cents");
    }

    /// 只有场次收益、没有手工录入时，revenue_cents 仍要反映场次收益（闭环）。
    #[test]
    fn 仅场次收益也能闭环进净收益真源() {
        let c = mem();
        let aid = dnf_account(&c);
        let today = "2026-09-23";

        let sid = seeded_session(&c, aid, today, 3_300);
        reconcile_session_revenue(&c, sid).unwrap();

        assert_eq!(
            day_revenue(&c, aid, today),
            3_300,
            "只记场次不记手工，收益也必须进 ROI/账本/净收益真源"
        );
    }

    /// 已经录了手工收益后，再 reconcile 必须保持幂等，不重复累加、不丢手工。
    #[test]
    fn reconcile幂等不重复累加不丢手工() {
        let c = mem();
        let aid = dnf_account(&c);
        let today = "2026-09-23";

        upsert_health(
            &c,
            UpsertHealth {
                account_id: aid,
                date: today.into(),
                active_minutes: None,
                tasks_done: None,
                tasks_total: None,
                revenue_cents: Some(2_000),
                quota_used: None,
                quota_limit: None,
            },
        )
        .unwrap();
        let sid = seeded_session(&c, aid, today, 800);
        // 连跑两次 reconcile，模拟 update_session 多次触发
        reconcile_session_revenue(&c, sid).unwrap();
        reconcile_session_revenue(&c, sid).unwrap();

        assert_eq!(
            day_revenue(&c, aid, today),
            2_800,
            "revenue_cents 必须是 manual+session，不能因为跑两次变成 manual+2×session"
        );
    }

    /// 手工留空（None）不得把已存在的场次收益抹成 0。
    #[test]
    fn 手工留空不抹掉场次收益() {
        let c = mem();
        let aid = dnf_account(&c);
        let today = "2026-09-23";

        let sid = seeded_session(&c, aid, today, 1_500);
        reconcile_session_revenue(&c, sid).unwrap();
        assert_eq!(day_revenue(&c, aid, today), 1_500);

        // 之后用户在健康看板只改了时长、收益留空
        upsert_health(
            &c,
            UpsertHealth {
                account_id: aid,
                date: today.into(),
                active_minutes: Some(90),
                tasks_done: None,
                tasks_total: None,
                revenue_cents: None,
                quota_used: None,
                quota_limit: None,
            },
        )
        .unwrap();

        assert_eq!(
            day_revenue(&c, aid, today),
            1_500,
            "手工留空（None）只能表示不改，绝不能把场次收益 wipe 成 0"
        );
    }

    // ─────────────────────────────────────────────────────────────
    // ★ v4.120.0：打卡完成日历 + 连击统计
    // ─────────────────────────────────────────────────────────────

    /// 核心断言：最近 5 天连续打卡 ⇒ 当前连击 5、最长连击 ≥5、窗口计数 5。
    /// 用「相对于今天」的日期，避免依赖机器真实日期。
    #[test]
    fn 打卡日历连击与计数正确() {
        let c = mem();
        let aid = dnf_account(&c);
        let gid = account_game(&c, aid);
        let t1 = add_template(&c, gid, "ck1");

        let today = chrono::Local::now().date_naive();
        for i in 0..5 {
            let d = today - chrono::Duration::days(i as i64); // i=0 今天 … i=4 四天前
            add_completion(&c, t1, aid, ts_of_date(d), &[]);
        }

        let cal = checkin_calendar(&c, "2000-01-01", "2999-12-31", None).unwrap();
        assert_eq!(cal.total_checkins, 5, "窗口内共 5 次打卡");
        assert_eq!(cal.active_days, 5, "窗口内 5 天有打卡");
        assert_eq!(cal.current_streak, 5, "连续 5 天 ⇒ 当前连击 5");
        assert!(cal.longest_streak >= 5, "最长连击至少 5");
        assert!(cal.best.is_some(), "最忙一天必须有值");
    }

    /// 变异守卫：断点必须让连击从断点处重置。
    /// 只打「今天」和「3 天前」⇒ 当前连击只有 1（昨天没打断了），
    /// 最长连击也是 1（两段都不连续）。
    #[test]
    fn 断点后连击从断点处重置() {
        let c = mem();
        let aid = dnf_account(&c);
        let gid = account_game(&c, aid);
        let t1 = add_template(&c, gid, "ck2");

        let today = chrono::Local::now().date_naive();
        add_completion(&c, t1, aid, ts_of_date(today), &[]);
        let d3 = today - chrono::Duration::days(3);
        add_completion(&c, t1, aid, ts_of_date(d3), &[]);

        let cal = checkin_calendar(&c, "2000-01-01", "2999-12-31", None).unwrap();
        assert_eq!(cal.current_streak, 1, "昨天没打卡 ⇒ 当前连击只有今天这 1 天");
        assert_eq!(cal.longest_streak, 1, "两段孤立打卡，最长连击都是 1");
    }
}
