// T-TASK-04 完成确认与观测回流（自校准核心）
// 依据：docs/11_任务模板数据库与数据溯源机制.md §2.3
//
// 闭环：
//   勾选完成 → 自动填草稿 → 用户改成真实值 → 写回 player_observations
//   → 样本数 +1 → 下次完成同一任务时填入值已变为新的滚动均值
//
// ★ 这个闭环是整个「数据越用越准」的地基。每一次修正都在让系统变准。

use rusqlite::{Connection, Result as SqlResult};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::core::auto_fill::{is_outlier, FillResult, Observation};

/// 周期键（**纯日历边界**）：日=YYYY-MM-DD / 周=YYYY-Www / 月=YYYY-MM
///
/// ★ 必须用【本地时区 UTC+8】计算，不能用 UTC。
///   用 UTC 的话，北京时间 00:00–08:00 完成的任务会被归到【前一天】——
///   用户早上起来刷完打个卡，界面显示"昨天已完成、今天还没做"，
///   他会以为软件坏了。而晚上 20:00 打卡又正常，这种时好时坏最难排查。
///
///   与 `announcement.rs` 的 `TZ` 常量保持一致（公告时间也按北京时间解析）。
///
/// ⚠️ v4.3.0 起这是**底层函数**：业务代码请用 `cycle_key_for(conn, game_id, cycle, at)`
///    —— 它会先把用户在「周期重置」里配的重置时间算进边界。
///    只有"未配置任何规则"时，两者结果才相同。
pub fn cycle_key_calendar(cycle: &str, at_ms: i64) -> String {
    use chrono::{DateTime, Datelike, FixedOffset, Utc};
    const TZ_SECS: i32 = 8 * 3600; // 中国标准时间 UTC+8
    let tz = FixedOffset::east_opt(TZ_SECS).expect("UTC+8 是合法偏移");
    let dt = DateTime::<Utc>::from_timestamp_millis(at_ms)
        .unwrap_or_else(Utc::now)
        .with_timezone(&tz);
    match cycle {
        "daily" => dt.format("%Y-%m-%d").to_string(),
        "weekly" => format!("{}-W{:02}", dt.iso_week().year(), dt.iso_week().week()),
        "monthly" => dt.format("%Y-%m").to_string(),
        "seasonal" => dt.format("%Y").to_string(),
        _ => dt.format("%Y-%m-%d").to_string(),
    }
}

/// 用户配置的周期重置规则（来自 `cycle_reset_rules`，按 **UTC+8** 解释）。
#[derive(Debug, Clone, Default)]
pub struct ResetRule {
    /// "HH:MM"，如 "06:00"；None = 未配置
    pub reset_time: Option<String>,
    /// 1=周一 .. 7=周日（仅 weekly 用）
    pub reset_weekday: Option<i64>,
    /// 1..=28（仅 monthly 用）
    pub reset_day: Option<i64>,
}

impl ResetRule {
    /// 这条规则是否足以定义边界（不完整就退回日历，不猜）
    fn is_usable_for(&self, cycle: &str) -> bool {
        if self.reset_time.is_none() {
            return false;
        }
        match cycle {
            "daily" => true,
            "weekly" => self.reset_weekday.is_some(),
            "monthly" => matches!(self.reset_day, Some(d) if (1..=28).contains(&d)),
            _ => false,
        }
    }
}

fn weekday_from_i64(v: i64) -> Option<chrono::Weekday> {
    use chrono::Weekday::*;
    match v {
        1 => Some(Mon),
        2 => Some(Tue),
        3 => Some(Wed),
        4 => Some(Thu),
        5 => Some(Fri),
        6 => Some(Sat),
        7 => Some(Sun),
        _ => None,
    }
}

/// 周期键（**把配置的重置时间算进边界**）。
///
/// ★ v4.75.0：`rules` 是**同一周期的全部启用规则**（迁移 0045 起同周期可有多条，
///   如 DNF 周本 周一/二/四/六）。语义：
///   · 每条规则各自给出「它的上一个重置点 ≤ at」，取**最近**的那个作为
///     当前周期的起点 —— 一天里有两个重置点，就归最近那个重置点开启的周期；
///   · 只有一条可用规则时，键格式与 v4.3.0 以来**完全一致**
///     （daily=YYYY-MM-DD / weekly=YYYY-Www / monthly=YYYY-MM），老数据零迁移；
///   · 多条可用规则时，旧格式会撞键（周一+周四两条周规则同在同一个 ISO 周），
///     键退化为**周期起点时刻** `YYYY-MM-DD@HH:MM` —— 永不撞键。
///     改规则后由 migrate::rekey_completions_to_rules 统一重算历史记录。
///
/// ★ 规则缺失/不完整 → 退回 `cycle_key_calendar`（**不改变未配置时的行为**，
///   这也是本机真实库的现状：`cycle_reset_rules` 为空，全部走日历边界）。
pub fn cycle_key_at(cycle: &str, at_ms: i64, rules: &[ResetRule]) -> String {
    // 本函数体只用这两个（NaiveDateTime 作最优解类型；Datelike 给 iso_week 用）。
    // ★ 曾把 period_start 的整份 import 抄到这里，四个 unused 警告挂了半个季度。
    use chrono::{Datelike, NaiveDateTime};
    let usable: Vec<&ResetRule> = rules.iter().filter(|r| r.is_usable_for(cycle)).collect();
    if usable.is_empty() {
        return cycle_key_calendar(cycle, at_ms);
    }
    // 每条规则算自己的「上一个重置点」，取最近者为当前周期起点
    let mut best: Option<NaiveDateTime> = None;
    for r in &usable {
        if let Some(s) = period_start(cycle, r, at_ms) {
            best = Some(match best {
                Some(b) if b >= s => b,
                _ => s,
            });
        }
    }
    let start = match best {
        Some(s) => s,
        None => return cycle_key_calendar(cycle, at_ms),
    };
    if usable.len() == 1 {
        // 单规则：旧键格式（与 v4.3.0~v4.74.x 逐字节一致，老数据不用重算）
        match cycle {
            "daily" => start.format("%Y-%m-%d").to_string(),
            "weekly" => {
                let iso = start.date().iso_week();
                format!("{}-W{:02}", iso.year(), iso.week())
            }
            "monthly" => start.format("%Y-%m").to_string(),
            _ => cycle_key_calendar(cycle, at_ms),
        }
    } else {
        // 多规则：起点时刻作键，永不撞键
        start.format("%Y-%m-%d@%H:%M").to_string()
    }
}

/// 某条规则的「上一个重置点」（≤ at 的最近一个重置时刻）。
///
/// daily  : 今天到点了吗？没到就从昨天算；
/// weekly : 先按时刻回退一天，再退回最近一个 reset_weekday；
/// monthly: 今天过点了吗（日 > reset_day，或同日且时刻已到）？没过就退一个月。
fn period_start(cycle: &str, rule: &ResetRule, at_ms: i64) -> Option<chrono::NaiveDateTime> {
    use chrono::{DateTime, Datelike, Duration, FixedOffset, NaiveDate, NaiveTime, Utc};
    let t = NaiveTime::parse_from_str(rule.reset_time.as_deref()?, "%H:%M").ok()?;
    let tz = FixedOffset::east_opt(8 * 3600).expect("UTC+8 是合法偏移");
    let dt = DateTime::<Utc>::from_timestamp_millis(at_ms)
        .unwrap_or_else(Utc::now)
        .with_timezone(&tz);
    let today = dt.date_naive();
    // 还没到今天的重置点 → 本周期从前一天开始
    let d = if dt.time() < t {
        today - Duration::days(1)
    } else {
        today
    };
    match cycle {
        "daily" => Some(d.and_time(t)),
        "weekly" => {
            let wd = rule.reset_weekday.and_then(weekday_from_i64)?;
            let mut back =
                d.weekday().num_days_from_monday() as i64 - wd.num_days_from_monday() as i64;
            if back < 0 {
                back += 7;
            }
            Some((d - Duration::days(back)).and_time(t))
        }
        "monthly" => {
            let day = rule.reset_day.filter(|x| (1..=28).contains(x))?;
            let (mut y, mut m) = (d.year(), d.month());
            if (d.day() as i64) < day {
                if m == 1 {
                    y -= 1;
                    m = 12;
                } else {
                    m -= 1;
                }
            }
            NaiveDate::from_ymd_opt(y, m, day as u32).map(|dd| dd.and_time(t))
        }
        _ => None,
    }
}

/// 读某游戏某周期的**全部启用规则**（v4.75.0 起同周期可有多条，按插入序）。
/// 读不到 → 空（= 日历边界）。
pub fn load_reset_rules(conn: &Connection, game_id: i64, cycle: &str) -> Vec<ResetRule> {
    if game_id <= 0 {
        return Vec::new();
    }
    let mut stmt = match conn.prepare(
        "SELECT reset_time, reset_weekday, reset_day FROM cycle_reset_rules
          WHERE game_id=?1 AND cycle=?2 AND enabled=1 ORDER BY id",
    ) {
        Ok(s) => s,
        Err(_) => return Vec::new(),
    };
    let rows = stmt.query_map(rusqlite::params![game_id, cycle], |r| {
        Ok(ResetRule {
            reset_time: r.get(0)?,
            reset_weekday: r.get(1)?,
            reset_day: r.get(2)?,
        })
    });
    match rows {
        Ok(r) => r.filter_map(|x| x.ok()).collect(),
        Err(_) => Vec::new(),
    }
}

/// ★ **周期键的唯一业务入口**：先查该游戏该周期的重置规则，再算键。
///
/// 全部写/读路径（记账、撤销、看板、打卡矩阵、排班、收益）都必须走这里，
/// 否则就会出现「写进去的键和读出来的键不是同一个」——现象是任务永远显示"没做"。
pub fn cycle_key_for(conn: &Connection, game_id: i64, cycle: &str, at_ms: i64) -> String {
    if game_id <= 0 {
        return cycle_key_calendar(cycle, at_ms);
    }
    let rules = load_reset_rules(conn, game_id, cycle);
    cycle_key_at(cycle, at_ms, &rules)
}

/// 模板所属游戏。写/读周期键都要用它，避免各处各查一遍。
pub(crate) fn template_game_id(conn: &Connection, template_id: i64) -> i64 {
    conn.query_row(
        "SELECT game_id FROM task_templates WHERE id=?1",
        [template_id],
        |r| r.get(0),
    )
    .unwrap_or(0)
}

/// 下一个「每日重置时刻」的时间戳（毫秒）。无规则 → 次日 00:00（UTC+8）。
///
/// 供排班的「快过期加分」用：既然周期边界由规则定义，临期判定就必须用同一条边界。
///
/// ★ v4.75.0：同周期可有多条每日规则（如 06:00 和 18:00 都重置）——
///   下一个边界取所有规则里**最早**的那个。
pub fn next_daily_boundary_ms(conn: &Connection, game_id: i64, at_ms: i64) -> i64 {
    use chrono::{DateTime, Duration, FixedOffset, NaiveTime, TimeZone, Utc};
    const DAY: i64 = 86_400_000;
    let rules = load_reset_rules(conn, game_id, "daily");
    let tz = FixedOffset::east_opt(8 * 3600).expect("UTC+8 是合法偏移");
    let mut best: Option<i64> = None;
    for rule in &rules {
        let Some(t) = rule
            .reset_time
            .as_deref()
            .and_then(|s| NaiveTime::parse_from_str(s, "%H:%M").ok())
        else {
            continue;
        };
        let local = DateTime::<Utc>::from_timestamp_millis(at_ms)
            .unwrap_or_else(Utc::now)
            .with_timezone(&tz);
        let mut cand = local.date_naive().and_time(t);
        if cand <= local.naive_local() {
            cand += Duration::days(1);
        }
        if let Some(dt) = tz.from_local_datetime(&cand).single() {
            let ms = dt.timestamp_millis();
            best = Some(match best {
                Some(b) if b <= ms => b,
                _ => ms,
            });
        }
    }
    if let Some(ms) = best {
        return ms;
    }
    // 无规则：与既有的「先加 UTC+8 偏移再取日界」完全一致
    let local = at_ms + 8 * 3_600_000;
    ((local / DAY) + 1) * DAY - 8 * 3_600_000
}

/// 单项产出（用户确认后的真实值）
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OutputItem {
    pub item_code: String,
    pub qty: i64,
    pub unit: Option<String>,
}

/// 完成确认请求
#[derive(Debug, Clone, Deserialize)]
pub struct ConfirmRequest {
    pub template_id: i64,
    pub account_id: i64,
    pub character_id: Option<i64>,
    pub cycle: String,
    pub duration_ms: Option<i64>,
    /// 用户确认/修正后的真实产出
    pub outputs: Vec<OutputItem>,
    pub note: Option<String>,
}

/// 记录一次「已完成」（草稿态），返回填入值供前端展示
///
/// ★ v4.73.0：`runs` = 本次记录代表本周期做了 N 次（缺省 1）。
///   归一化走 `earnings::normalize_runs`（唯一真源）：越界返回 Err，
///   由 IPC 层翻成中文错误 —— 不静默钳制成 1。
pub fn record_completion_draft(
    conn: &Connection,
    template_id: i64,
    account_id: i64,
    character_id: Option<i64>,
    cycle: &str,
    prefilled: &[FillResult],
    runs: Option<i64>,
) -> SqlResult<String> {
    let runs = crate::core::earnings::normalize_runs(runs)
        .ok_or_else(|| rusqlite::Error::InvalidParameterName(crate::core::earnings::runs_err()))?;
    let now = utc_now_ms();
    let key = cycle_key_for(conn, template_game_id(conn, template_id), cycle, now);
    let uuid = Uuid::new_v4().to_string();

    let outputs_json = serde_json::to_string(prefilled).unwrap_or_else(|_| "[]".to_string());
    let first = prefilled.first();
    let fill_source = fill_source_str(first.map(|f| f.source));
    let fill_confidence = confidence_str(first.map(|f| f.confidence));

    conn.execute(
        "INSERT INTO task_completions
         (uuid, template_id, account_id, character_id, cycle_key, completed_at,
          fill_source, fill_confidence, is_draft, outputs_json, runs, created_at)
         VALUES (?1,?2,?3,?4,?5,?6,?7,?8,1,?9,?10,?6)",
        rusqlite::params![
            uuid,
            template_id,
            account_id,
            character_id,
            key,
            now,
            fill_source,
            fill_confidence,
            outputs_json,
            runs,
        ],
    )?;
    Ok(uuid)
}

/// ★ 确认并回流：把用户修正后的真实值写入观测样本
///
/// 返回本次是否触发了「均值更新」（即样本数已达阈值，下次将用均值填入）
pub fn confirm_and_feedback(conn: &Connection, req: ConfirmRequest) -> SqlResult<FeedbackResult> {
    let now = utc_now_ms();
    let key = cycle_key_for(
        conn,
        template_game_id(conn, req.template_id),
        &req.cycle,
        now,
    );
    let mut new_samples = 0usize;
    let mut outliers = 0usize;

    for out in &req.outputs {
        // 校验：数量必须为正，负数或 0 视为录入错误，跳过不入库
        if out.qty <= 0 {
            continue;
        }

        // 离群检测：与历史样本对比，偏离过大则标记（仍入库，但提示核对）
        let history = load_history(conn, req.template_id, &out.item_code, req.character_id)?;
        let outlier = is_outlier(out.qty, &history);

        conn.execute(
            "INSERT INTO player_observations
             (game_id, template_id, item_code, qty, observed_at, server_id, character_id,
              context_json, source_type, is_outlier, created_at)
             SELECT ?1, ?2, ?3, ?4, ?5,
                    (SELECT server_id FROM accounts WHERE id = ?6),
                    ?7, ?8, 'runtime_sample', ?9, ?5
             WHERE EXISTS (SELECT 1 FROM accounts WHERE id = ?6)",
            rusqlite::params![
                // game_id 从模板取
                conn.query_row::<i64, _, _>(
                    "SELECT game_id FROM task_templates WHERE id=?1",
                    [req.template_id],
                    |r| r.get(0)
                )
                .unwrap_or(0),
                req.template_id,
                out.item_code,
                out.qty,
                now,
                req.account_id,
                req.character_id,
                serde_json::to_string(&serde_json::json!({"cycle_key": key})).unwrap_or_default(),
                if outlier { 1 } else { 0 },
            ],
        )?;

        new_samples += 1;
        if outlier {
            outliers += 1;
        }
    }

    // 更新完成记录为已确认
    let outputs_json = serde_json::to_string(&req.outputs).unwrap_or_else(|_| "[]".to_string());
    conn.execute(
        "UPDATE task_completions SET is_draft=0, confirmed_at=?1, outputs_json=?2, duration_ms=?3, note=?4
         WHERE template_id=?5 AND account_id=?6 AND cycle_key=?7 AND is_draft=1",
        rusqlite::params![
            now, outputs_json, req.duration_ms, req.note,
            req.template_id, req.account_id, key,
        ],
    )?;

    // 判断是否已达均值阈值（下次将用滚动均值填入）
    let first_code = req
        .outputs
        .first()
        .map(|o| o.item_code.clone())
        .unwrap_or_default();
    let history = load_history(conn, req.template_id, &first_code, req.character_id)?;
    let now_uses_avg = crate::core::auto_fill::rolling_average(&history).is_some();

    Ok(FeedbackResult {
        new_samples,
        outliers,
        now_uses_rolling_avg: now_uses_avg,
        sample_total: history.len(),
    })
}

#[derive(Debug, Clone, Serialize)]
pub struct FeedbackResult {
    pub new_samples: usize,
    pub outliers: usize,
    /// 下次完成该任务时，是否会用滚动均值填入
    pub now_uses_rolling_avg: bool,
    pub sample_total: usize,
}

fn load_history(
    conn: &Connection,
    template_id: i64,
    item_code: &str,
    character_id: Option<i64>,
) -> SqlResult<Vec<Observation>> {
    let mut sql = String::from(
        "SELECT qty, observed_at FROM player_observations
         WHERE template_id=?1 AND item_code=?2 AND is_outlier=0",
    );
    if character_id.is_some() {
        sql.push_str(" AND (character_id=?3 OR character_id IS NULL)");
    }
    sql.push_str(" ORDER BY observed_at DESC LIMIT 50");

    let mut stmt = conn.prepare(&sql)?;

    // ★ 同 auto_fill.rs：两个 arm 各写闭包会导致 E0308（闭包类型唯一）。
    //   统一用函数指针。
    fn row_to_obs(r: &rusqlite::Row) -> rusqlite::Result<Observation> {
        Ok(Observation {
            qty: r.get(0)?,
            observed_at: r.get(1)?,
        })
    }

    let rows = match character_id {
        Some(cid) => stmt.query_map(rusqlite::params![template_id, item_code, cid], row_to_obs)?,
        None => stmt.query_map(rusqlite::params![template_id, item_code], row_to_obs)?,
    };
    rows.collect()
}

/// 查询某账号在指定周期是否已完成（用于看板置灰）
pub fn is_completed(
    conn: &Connection,
    template_id: i64,
    account_id: i64,
    character_id: Option<i64>,
    cycle: &str,
) -> SqlResult<bool> {
    let key = cycle_key_for(
        conn,
        template_game_id(conn, template_id),
        cycle,
        utc_now_ms(),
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
    Ok(n > 0)
}

/// ★ v4.147.0：批量版「是否已完成」——一次 SQL 取代 list_tasks 的 N+1。
///
/// 与 `is_completed` 完全同口径：同一个 `cycle_key_for` 真源、同一个账号过滤、
/// 同一套 `character_id IS NULL`（账号级任务）与 `=cid`（角色级任务）分支。
/// 返回 `template_id -> 完成状态`；调用方按每个模板自己声明的 scope 决定 probe。
///
/// 为什么必须批量：真库 game_id=1 有 59 个未归档模板，每个调 `is_completed`
/// 内部 3 次查询（模板游戏 / 规则 / COUNT）= 177 次查询全在全局锁内，
/// 切一次任务看板就全部重跑。这里预加载规则 + 一次 IN 查询把 177 降到 1~2。
pub fn completed_for_templates(
    conn: &Connection,
    game_id: i64,
    account_id: i64,
    template_ids: &[i64],
    cycles: &[String],
    probe_by_index: &[Option<i64>],
) -> SqlResult<Vec<bool>> {
    use std::collections::{HashMap, HashSet};
    let n = template_ids.len();
    if n == 0 || cycles.len() != n || probe_by_index.len() != n {
        return Ok(vec![false; n]);
    }
    // 预加载该游戏的启用规则（按周期分组），每个不同周期算一次键
    let mut rules: HashMap<String, Vec<ResetRule>> = HashMap::new();
    {
        let mut st = conn.prepare(
            "SELECT cycle, reset_time, reset_weekday, reset_day
               FROM cycle_reset_rules WHERE game_id=?1 AND enabled=1 ORDER BY id",
        )?;
        let rows = st.query_map([game_id], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, Option<String>>(1)?,
                r.get::<_, Option<i64>>(2)?,
                r.get::<_, Option<i64>>(3)?,
            ))
        })?;
        for row in rows {
            let (cyc, time, wd, day) = row?;
            rules.entry(cyc).or_default().push(ResetRule {
                reset_time: time,
                reset_weekday: wd,
                reset_day: day,
            });
        }
    }
    let now = utc_now_ms();
    let keys: Vec<String> = cycles
        .iter()
        .map(|cyc| match rules.get(cyc) {
            Some(r) => cycle_key_at(cyc, now, r),
            None => cycle_key_calendar(cyc, now),
        })
        .collect();

    // 一次查询取回该账号在本批模板 + 本批周期键上的全部完成记录
    let mut done_set: HashSet<(i64, Option<i64>, String)> = HashSet::new();
    {
        let ph_tpl: Vec<String> = (0..n).map(|i| format!("?{}", i + 1)).collect();
        let ph_key: Vec<String> = (0..keys.len())
            .map(|i| format!("?{}", i + 1 + n))
            .collect();
        let sql = format!(
            "SELECT template_id, character_id, cycle_key FROM task_completions
              WHERE account_id=?{} AND template_id IN ({}) AND cycle_key IN ({})",
            n + keys.len() + 1,
            ph_tpl.join(","),
            ph_key.join(",")
        );
        let mut prms: Vec<rusqlite::types::Value> = template_ids
            .iter()
            .map(|v| rusqlite::types::Value::Integer(*v))
            .collect();
        prms.extend(keys.iter().map(|k| rusqlite::types::Value::Text(k.clone())));
        prms.push(rusqlite::types::Value::Integer(account_id));
        let mut st = conn.prepare(&sql)?;
        let rows = st.query_map(rusqlite::params_from_iter(prms), |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, Option<i64>>(1)?, r.get::<_, String>(2)?))
        })?;
        for row in rows {
            let row = row?;
            done_set.insert(row);
        }
    }
    Ok((0..n)
        .map(|i| done_set.contains(&(template_ids[i], probe_by_index[i], keys[i].clone())))
        .collect())
}

fn fill_source_str(s: Option<crate::core::auto_fill::FillSource>) -> &'static str {
    use crate::core::auto_fill::FillSource::*;
    // ★ 2026-10-19：补上 TemplateConfirmed。原先它落进 `_ => "manual"` 兜底，
    //   于是「模板里已核实的固定产出」被写成 manual —— 数据溯源字段说谎：
    //   界面上这条记录看着像"人手填的"，实际是官方/用户实测写死的。
    //   earnings.rs 的 source_str 一直是全量匹配的，两处必须一致。
    match s {
        Some(UserRollingAvg) => "user_rolling_avg",
        Some(UserCustom) => "user_custom",
        Some(TemplateConfirmed) => "template_confirmed",
        Some(TemplateEstimate) => "template_estimate",
        Some(Manual) | None => "manual",
    }
}

fn confidence_str(c: Option<crate::core::auto_fill::Confidence>) -> &'static str {
    use crate::core::auto_fill::Confidence::*;
    match c {
        Some(Observed) => "observed",
        Some(Custom) => "custom",
        Some(Estimate) => "estimate",
        Some(Stale) => "stale",
        _ => "unknown",
    }
}

fn utc_now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 日周期键格式正确() {
        // 2026-09-17 12:00 UTC
        let ms: i64 = 1_784_000_000_000;
        let k = cycle_key_calendar("daily", ms);
        assert!(k.len() == 10 && k.contains('-'), "实际: {}", k);
    }

    #[test]
    fn 月周期键格式正确() {
        let ms: i64 = 1_784_000_000_000;
        let k = cycle_key_calendar("monthly", ms);
        assert!(k.len() == 7, "实际: {}", k);
    }

    #[test]
    fn 周周期键含W标记() {
        let ms: i64 = 1_784_000_000_000;
        let k = cycle_key_calendar("weekly", ms);
        assert!(k.contains("-W"), "实际: {}", k);
    }

    // ── v4.3.0：重置规则必须真的改变周期边界 ──

    /// 构造「某本地日期某时刻」的毫秒时间戳（UTC+8）
    fn local_ms(y: i32, m: u32, d: u32, hh: u32, mm: u32) -> i64 {
        use chrono::{FixedOffset, TimeZone};
        let tz = FixedOffset::east_opt(8 * 3600).unwrap();
        tz.with_ymd_and_hms(y, m, d, hh, mm, 0).single().unwrap().timestamp_millis()
    }

    fn daily_at(t: &str) -> ResetRule {
        ResetRule { reset_time: Some(t.into()), ..Default::default() }
    }

    #[test]
    fn 未配置规则时与日历边界完全一致() {
        let ms = local_ms(2026, 9, 24, 3, 0);
        let none = ResetRule::default();
        assert_eq!(cycle_key_at("daily", ms, std::slice::from_ref(&none)), cycle_key_calendar("daily", ms));
        assert_eq!(cycle_key_at("weekly", ms, std::slice::from_ref(&none)), cycle_key_calendar("weekly", ms));
        assert_eq!(cycle_key_at("monthly", ms, std::slice::from_ref(&none)), cycle_key_calendar("monthly", ms));
        // 规则不完整（周缺 weekday / 月缺日）也要退回日历，不猜
        let half = ResetRule { reset_time: Some("06:00".into()), ..Default::default() };
        assert_eq!(cycle_key_at("weekly", ms, std::slice::from_ref(&half)), cycle_key_calendar("weekly", ms));
        assert_eq!(cycle_key_at("monthly", ms, std::slice::from_ref(&half)), cycle_key_calendar("monthly", ms));
    }

    #[test]
    fn 每日重置点之前归属前一天() {
        let r = daily_at("06:00");
        // 09-24 05:00 还没到 06:00 重置 → 仍属于 09-23 这个周期
        assert_eq!(cycle_key_at("daily", local_ms(2026, 9, 24, 5, 0), std::slice::from_ref(&r)), "2026-09-23");
        // 09-24 06:00 整点已重置 → 属于 09-24
        assert_eq!(cycle_key_at("daily", local_ms(2026, 9, 24, 6, 0), std::slice::from_ref(&r)), "2026-09-24");
        // 09-24 23:59 属于 09-24
        assert_eq!(cycle_key_at("daily", local_ms(2026, 9, 24, 23, 59), std::slice::from_ref(&r)), "2026-09-24");
        // 跨月也不出错：10-01 03:00 → 09-30
        assert_eq!(cycle_key_at("daily", local_ms(2026, 10, 1, 3, 0), std::slice::from_ref(&r)), "2026-09-30");
    }

    #[test]
    fn 每周重置沿用配置的重置日() {
        // 每周四 06:00 重置
        let r = ResetRule {
            reset_time: Some("06:00".into()),
            reset_weekday: Some(4),
            reset_day: None,
        };
        // 2026-09-24 是周四
        let thu_after = cycle_key_at("weekly", local_ms(2026, 9, 24, 7, 0), std::slice::from_ref(&r));
        // 周四 05:00 还没重置 → 仍属上一个周期（起点为 09-17 周四）
        let thu_before = cycle_key_at("weekly", local_ms(2026, 9, 24, 5, 0), std::slice::from_ref(&r));
        assert_ne!(thu_before, thu_after, "重置点前后必须换周期");
        // 周六、下周三都属于「09-24 周四 06:00」开启的周期
        let sat = cycle_key_at("weekly", local_ms(2026, 9, 26, 12, 0), std::slice::from_ref(&r));
        let next_wed = cycle_key_at("weekly", local_ms(2026, 9, 30, 22, 0), std::slice::from_ref(&r));
        assert_eq!(thu_after, sat);
        assert_eq!(thu_after, next_wed);
        // 下周四 06:00 之后换新周期
        let next_thu = cycle_key_at("weekly", local_ms(2026, 10, 1, 8, 0), std::slice::from_ref(&r));
        assert_ne!(next_thu, thu_after);
    }

    #[test]
    fn 每月重置日之前归属上个月() {
        let r = ResetRule {
            reset_time: Some("06:00".into()),
            reset_weekday: None,
            reset_day: Some(15),
        };
        // 03-15 05:00 未到重置点 → 仍是「02-15 起」的那个周期
        assert_eq!(cycle_key_at("monthly", local_ms(2026, 3, 15, 5, 0), std::slice::from_ref(&r)), "2026-02");
        // 03-15 07:00 已重置 → 2026-03
        assert_eq!(cycle_key_at("monthly", local_ms(2026, 3, 15, 7, 0), std::slice::from_ref(&r)), "2026-03");
        // 03-01 属于 2026-02 周期
        assert_eq!(cycle_key_at("monthly", local_ms(2026, 3, 1, 10, 0), std::slice::from_ref(&r)), "2026-02");
        // 跨年：01-03 属于 2025-12
        assert_eq!(cycle_key_at("monthly", local_ms(2026, 1, 3, 10, 0), std::slice::from_ref(&r)), "2025-12");
        // 非法重置日（29-31）→ 退回日历，不猜
        let bad = ResetRule {
            reset_time: Some("06:00".into()),
            reset_weekday: None,
            reset_day: Some(31),
        };
        let ms = local_ms(2026, 3, 20, 10, 0);
        assert_eq!(cycle_key_at("monthly", ms, std::slice::from_ref(&bad)), cycle_key_calendar("monthly", ms));
    }

    #[test]
    fn 配置了规则时读库入口要用规则() {
        // 用内存库建表 + 建一个游戏 + 一条 06:00 规则，验证 cycle_key_for 生效
        let c = rusqlite::Connection::open_in_memory().unwrap();
        crate::data::migrate::run(&c).unwrap();
        // seed 阶段已经给 1 号游戏播了 daily/weekly 规则（真源在 scripts/seed_cycle_reset.sql）。
        // 本用例要的是「只有一条 daily 06:00 规则」的干净环境，先清掉再插，
        // 否则下面「weekly 无规则→走日历」这条断言会被 seed 的规则带偏。
        c.execute("DELETE FROM cycle_reset_rules WHERE game_id = 1", [])
            .unwrap();
        c.execute(
            "INSERT INTO cycle_reset_rules
               (uuid, game_id, cycle, reset_time, confidence, enabled, created_at, updated_at)
             VALUES ('cr-test', 1, 'daily', '06:00', 'confirmed', 1, 0, 0)",
            [],
        )
        .unwrap();
        let ms = local_ms(2026, 9, 24, 3, 0);
        assert_eq!(cycle_key_for(&c, 1, "daily", ms), "2026-09-23");
        assert_eq!(cycle_key_for(&c, 1, "daily", ms), cycle_key_at("daily", ms, std::slice::from_ref(&daily_at("06:00"))));
        // 没有规则的周期 → 日历
        assert_eq!(cycle_key_for(&c, 1, "weekly", ms), cycle_key_calendar("weekly", ms));
        // game_id<=0（跨游戏总览）→ 日历
        assert_eq!(cycle_key_for(&c, 0, "daily", ms), cycle_key_calendar("daily", ms));
    }

    /// ★ v4.4.0：用户改了重置规则后，必须重算历史打卡记录的周期键，
    ///   否则落在「重置点 → 日历边界」之间的老记录会突然匹配不上 ——
    ///   用户明明打过卡、界面却显示没打（本项目最忌讳的一类静默丢失）。
    #[test]
    fn 改规则并重算后老记录周期键对齐() {
        let c = rusqlite::Connection::open_in_memory().unwrap();
        crate::data::migrate::run(&c).unwrap();
        // 清掉 game 1 的默认规则，构造「尚未配置规则」的干净环境
        c.execute("DELETE FROM cycle_reset_rules WHERE game_id = 1", []).unwrap();
        // 取 game 1 的一个 daily 模板 + 其下角色/账号
        let (tpl, ch, acct): (i64, i64, i64) = c
            .query_row(
                "SELECT t.id, ch.id, a.id FROM task_templates t
                 JOIN accounts a ON a.game_id=t.game_id
                 JOIN characters ch ON ch.account_id=a.id
                 WHERE t.game_id=1 AND t.cycle='daily' LIMIT 1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .unwrap();

        // 一条「老记录」：completed_at 在 09-24 03:00（重置点 06:00 之前），
        // 当时没规则，cycle_key 按日历记成了「2026-09-24」（错的 —— 应为 09-23）
        let ms = local_ms(2026, 9, 24, 3, 0);
        c.execute(
            "INSERT INTO task_completions
             (uuid, template_id, account_id, character_id, cycle_key, completed_at,
              fill_source, fill_confidence, is_draft, outputs_json, created_at)
             VALUES ('tc-old', ?1, ?2, ?3, '2026-09-24', ?4, 'manual', 'unknown', 0, '[]', ?4)",
            rusqlite::params![tpl, acct, ch, ms],
        )
        .unwrap();

        // 现在用户配置了「每日 06:00」规则（save_cycle_rule 会触发重算）
        c.execute(
            "INSERT INTO cycle_reset_rules
             (uuid, game_id, cycle, reset_time, confidence, enabled, created_at, updated_at)
             VALUES ('cr-test', 1, 'daily', '06:00', 'confirmed', 1, 0, 0)",
            [],
        )
        .unwrap();
        crate::data::migrate::rekey_completions_to_rules(&c).unwrap();

        let key: String = c
            .query_row(
                "SELECT cycle_key FROM task_completions WHERE uuid='tc-old'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(
            key, "2026-09-23",
            "改规则后老记录必须对齐到规则感知键，否则昨天打的今天显示没打"
        );
    }

    // ── v4.75.0：同周期多条规则 ────────────────────────────────────

    /// 一天两个重置点（06:00 / 18:00）：同一天里必须分出两个周期，
    /// 且键不许撞（否则 07:00 打的卡和 20:00 打的卡会被判成同一周期）。
    #[test]
    fn 多条每日规则按最近重置点分周期且不撞键() {
        let rules = vec![
            ResetRule { reset_time: Some("06:00".into()), ..Default::default() },
            ResetRule { reset_time: Some("18:00".into()), ..Default::default() },
        ];
        let k_am = cycle_key_at("daily", local_ms(2026, 9, 24, 7, 0), &rules);
        let k_pm = cycle_key_at("daily", local_ms(2026, 9, 24, 20, 0), &rules);
        assert_eq!(k_am, "2026-09-24@06:00");
        assert_eq!(k_pm, "2026-09-24@18:00");
        assert_ne!(k_am, k_pm, "同一天两个重置点必须是两个周期");
        // 次日 03:00 还没到 06:00 → 仍属于前一天 18:00 开启的周期
        assert_eq!(cycle_key_at("daily", local_ms(2026, 9, 25, 3, 0), &rules), "2026-09-24@18:00");
        // 单规则时必须保持旧格式（老数据零迁移）
        let one = vec![ResetRule { reset_time: Some("06:00".into()), ..Default::default() }];
        assert_eq!(cycle_key_at("daily", local_ms(2026, 9, 24, 7, 0), &one), "2026-09-24");
    }

    /// 周规则 周一+周四：一周里有两个周期，键必须能区分
    /// （旧格式 YYYY-Www 会把它们判成同一个 —— 周一打的卡周四显示"已完成"）。
    #[test]
    fn 多条周规则周一和周四互不撞键() {
        let rules = vec![
            ResetRule { reset_time: Some("06:00".into()), reset_weekday: Some(1), reset_day: None },
            ResetRule { reset_time: Some("06:00".into()), reset_weekday: Some(4), reset_day: None },
        ];
        // 2026-09-28 是周一，10-01 是周四
        let mon = cycle_key_at("weekly", local_ms(2026, 9, 28, 7, 0), &rules);
        let wed = cycle_key_at("weekly", local_ms(2026, 9, 30, 12, 0), &rules);
        let thu = cycle_key_at("weekly", local_ms(2026, 10, 1, 7, 0), &rules);
        let sat = cycle_key_at("weekly", local_ms(2026, 10, 3, 12, 0), &rules);
        assert_eq!(mon, "2026-09-28@06:00", "周一重置后归周一周期");
        assert_eq!(wed, mon, "周三还在周一开启的周期里");
        assert_eq!(thu, "2026-10-01@06:00", "周四重置后换周期");
        assert_eq!(sat, thu, "周六还在周四开启的周期里");
        assert_ne!(mon, thu, "同周一周期与周四周期不许撞键");
    }

    /// 月规则 1 日 + 15 日：半个月一个周期。
    #[test]
    fn 多条月规则按半月分周期() {
        let rules = vec![
            ResetRule { reset_time: Some("06:00".into()), reset_weekday: None, reset_day: Some(1) },
            ResetRule { reset_time: Some("06:00".into()), reset_weekday: None, reset_day: Some(15) },
        ];
        assert_eq!(cycle_key_at("monthly", local_ms(2026, 3, 20, 10, 0), &rules), "2026-03-15@06:00");
        assert_eq!(cycle_key_at("monthly", local_ms(2026, 4, 2, 10, 0), &rules), "2026-04-01@06:00");
    }

    /// 多条里混一条不完整的（缺 weekday）→ 不完整的不参与，可用的那条说话；
    /// 只剩一条可用时键回到旧格式（不能因为旁边躺着一条废规则就换格式）。
    #[test]
    fn 多条中混不完整规则时按可用条数定格式() {
        let rules = vec![
            ResetRule { reset_time: Some("06:00".into()), reset_weekday: Some(4), reset_day: None },
            ResetRule { reset_time: Some("06:00".into()), reset_weekday: None, reset_day: None },
        ];
        let k = cycle_key_at("weekly", local_ms(2026, 9, 26, 12, 0), &rules);
        assert!(k.contains("-W"), "只剩一条可用 → 旧格式，实际: {}", k);
        // 两条都不可用 → 日历
        let all_bad = vec![ResetRule { reset_time: Some("06:00".into()), ..Default::default() }];
        let ms = local_ms(2026, 9, 26, 12, 0);
        assert_eq!(cycle_key_at("weekly", ms, &all_bad), cycle_key_calendar("weekly", ms));
    }

    /// 读库入口必须把同周期多条全读进来（cycle_key_for）。
    #[test]
    fn cycle_key_for读取同周期多条规则() {
        let c = rusqlite::Connection::open_in_memory().unwrap();
        crate::data::migrate::run(&c).unwrap();
        c.execute("DELETE FROM cycle_reset_rules WHERE game_id = 1", []).unwrap();
        for t in ["06:00", "18:00"] {
            c.execute(
                "INSERT INTO cycle_reset_rules
                   (uuid, game_id, cycle, reset_time, confidence, enabled, created_at, updated_at)
                 VALUES (?1, 1, 'daily', ?2, 'confirmed', 1, 0, 0)",
                rusqlite::params![format!("cr-d-{t}"), t],
            )
            .unwrap();
        }
        let ms = local_ms(2026, 9, 24, 20, 0);
        assert_eq!(cycle_key_for(&c, 1, "daily", ms), "2026-09-24@18:00");
        // 没有规则的周期照旧走日历
        assert_eq!(cycle_key_for(&c, 1, "weekly", ms), cycle_key_calendar("weekly", ms));
    }

    /// ★ v4.73.0：`record_completion_draft` 的 runs 三态。
    ///
    /// 烽行险道每周 10 次、用户打 3 回 —— 单条录入路径必须能记 3 次；
    /// 越界（0 / 1000）必须报中文错，**不许静默钳成 1**（钳了就是界面在说谎：
    /// 用户打了 3 回，软件说 1 回）。
    /// 红验证方式：把 normalize_runs 调用删掉、或把越界分支改成 Some(1)，本例必红。
    #[test]
    fn record_completion_draft的runs三态() {
        let c = rusqlite::Connection::open_in_memory().unwrap();
        crate::data::migrate::run(&c).unwrap();
        let (tpl, ch, acct): (i64, i64, i64) = c
            .query_row(
                "SELECT t.id, ch.id, a.id FROM task_templates t
                 JOIN accounts a ON a.game_id=t.game_id
                 JOIN characters ch ON ch.account_id=a.id
                 WHERE t.game_id=1 AND t.cycle='weekly' LIMIT 1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .unwrap();

        // ① 合法 runs=3：必须写入且 runs 列 = 3
        let uuid = record_completion_draft(&c, tpl, acct, Some(ch), "weekly", &[], Some(3))
            .expect("runs=3 是合法录入，必须成功");
        let runs: i64 = c
            .query_row(
                "SELECT runs FROM task_completions WHERE uuid=?1",
                rusqlite::params![uuid],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(runs, 3, "打了 3 回就必须记 3");

        // ② 越界 runs=0 与 1000：必须 Err，且不落库
        for bad in [0i64, 1000] {
            let e = record_completion_draft(&c, tpl, acct, Some(ch), "weekly", &[], Some(bad))
                .unwrap_err();
            let msg = e.to_string();
            assert!(
                msg.contains("完成次数"),
                "越界错误必须是给用户看的中文文案，实际: {}",
                msg
            );
        }
        let n: i64 = c
            .query_row(
                "SELECT COUNT(*) FROM task_completions WHERE template_id=?1",
                rusqlite::params![tpl],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(n, 1, "两次越界录入都不许留下任何行");

        // ③ 缺省 None：按 1 次记
        let uuid2 = record_completion_draft(&c, tpl, acct, Some(ch), "monthly", &[], None)
            .expect("不填 runs 必须成功（旧调用方零改动）");
        let runs2: i64 = c
            .query_row(
                "SELECT runs FROM task_completions WHERE uuid=?1",
                rusqlite::params![uuid2],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(runs2, 1, "不填按 1 次记");
    }

    /// ★ 2026-10-19：fill_source_str 必须**五个变体全覆盖**。
    ///
    /// 守的是一条真实发生过的数据溯源谎话：TemplateConfirmed（模板里已核实的
    /// 固定产出）原先落进 `_ => "manual"` 兜底，被写成 manual —— 界面上这条记录
    /// 看着像"人手填的"，实际是官方公告/用户实测写死的。而 earnings.rs 的
    /// source_str 一直是全量匹配的，两处口径分裂本身就是缺陷源。
    #[test]
    fn fill_source_str五个变体全覆盖且与earnings口径一致() {
        use crate::core::auto_fill::FillSource;
        assert_eq!(fill_source_str(Some(FillSource::UserRollingAvg)), "user_rolling_avg");
        assert_eq!(fill_source_str(Some(FillSource::UserCustom)), "user_custom");
        assert_eq!(
            fill_source_str(Some(FillSource::TemplateConfirmed)),
            "template_confirmed",
            "已核实的模板产出不许被误标成 manual"
        );
        assert_eq!(fill_source_str(Some(FillSource::TemplateEstimate)), "template_estimate");
        assert_eq!(fill_source_str(Some(FillSource::Manual)), "manual");
        assert_eq!(fill_source_str(None), "manual");
    }
}
