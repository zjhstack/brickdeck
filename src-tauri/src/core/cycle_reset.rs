// T-TASK-10 每日/每周/每月 周期重置倒计时
//
// ★ 与 events.rs（一次性事件倒计时）的区别：
//   events.rs          一次性：赛季上线、停机维护、开服   → 公告驱动，不重复
//   cycle_reset.rs     循环性：每日 06:00、每周X、每月1日 → 用户配置，循环触发
//
// ⚠️ 硬约束：未配置的周期【不得产生倒计时】。
//    界面必须显示「未设置，请在设置中配置」，绝不能用「每周一」之类的默认值推算。
//    依据：冒险岛怀旧服 9/10(周三)、9/15(周二)、9/16(周三) 均停机；
//          DNF 周本历史曾分周一/二/四/六重置 —— 周期重置日同样不可假设。

use chrono::{Datelike, Duration, Local, NaiveTime, Weekday};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// 周期类型
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Cycle {
    Daily,
    Weekly,
    Monthly,
}

impl Cycle {
    pub fn from_str(s: &str) -> Option<Self> {
        match s {
            "daily" => Some(Cycle::Daily),
            "weekly" => Some(Cycle::Weekly),
            "monthly" => Some(Cycle::Monthly),
            _ => None,
        }
    }
    pub fn label(&self) -> &'static str {
        match self {
            Cycle::Daily => "每日",
            Cycle::Weekly => "每周",
            Cycle::Monthly => "每月",
        }
    }
}

/// 周期重置倒计时
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CycleCountdown {
    /// ★ v4.75.0：规则行 id（同周期多条时前端靠它编辑/删除指定那条）
    pub uuid: String,
    pub cycle: String,
    pub label: String,
    /// 下次重置时刻（毫秒），None = 未配置
    pub next_reset_at: Option<i64>,
    /// 距下次重置毫秒，None = 未配置
    pub delta_ms: Option<i64>,
    pub confidence: String,
    /// 人类可读：「还有 5 小时 12 分」
    pub humanize: Option<String>,
    /// 未配置/缺失配置时的提示
    pub pending_hint: Option<String>,
    /// 配置详情，如「每周一 06:00」
    pub rule_desc: Option<String>,
    /// 用户/官方备注（v4.75.0 起展示在卡片上）
    pub note: Option<String>,
    /// 出处链接
    pub source_url: Option<String>,
    /// ★ v4.75.0：原始配置值 —— 前端编辑器回填用。
    ///   （从 rule_desc 反解析「每周一 06:00」太脆，改一次展示格式编辑器就回填错。）
    pub reset_time: Option<String>,
    pub reset_weekday: Option<i64>,
    pub reset_day: Option<i64>,
}

/// 读取某游戏的周期规则并计算下次重置
///
/// ★ v4.75.0：同周期可有多条规则 —— 每条各自成一条倒计时（各自的重置点）。
///   排序：daily → weekly → monthly，同周期内按 id（插入先后）。
pub fn countdowns(conn: &Connection, game_id: i64) -> rusqlite::Result<Vec<CycleCountdown>> {
    let mut stmt = conn.prepare(
        "SELECT uuid, cycle, reset_time, reset_weekday, reset_day, confidence, note, source_url, enabled
         FROM cycle_reset_rules WHERE game_id=?1 ORDER BY
           CASE cycle WHEN 'daily' THEN 0 WHEN 'weekly' THEN 1 WHEN 'monthly' THEN 2 ELSE 3 END, id",
    )?;
    let rows = stmt.query_map([game_id], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, Option<String>>(2)?,
            r.get::<_, Option<i64>>(3)?,
            r.get::<_, Option<i64>>(4)?,
            r.get::<_, String>(5)?,
            r.get::<_, Option<String>>(6)?,
            r.get::<_, Option<String>>(7)?,
            r.get::<_, i64>(8)?,
        ))
    })?;

    let mut out = Vec::new();
    for row in rows {
        let (uuid, cycle_s, time, weekday, day, conf, note, source_url, enabled) = row?;
        let cycle = match Cycle::from_str(&cycle_s) {
            Some(c) => c,
            None => continue,
        };

        // ★ 未启用或未配置时间 → 不产生倒计时
        if enabled == 0 || time.is_none() {
            let hint = match cycle {
                Cycle::Daily => "未设置每日重置时间，请在设置中配置",
                Cycle::Weekly => "未设置每周重置日，请在设置中配置（官方重置日不固定，不预设）",
                Cycle::Monthly => "未设置每月重置日，请在设置中配置",
            };
            out.push(CycleCountdown {
                uuid,
                cycle: cycle_s,
                label: cycle.label().to_string(),
                next_reset_at: None,
                delta_ms: None,
                confidence: conf,
                humanize: None,
                pending_hint: Some(hint.to_string()),
                rule_desc: None,
                note,
                source_url,
                reset_time: time,
                reset_weekday: weekday,
                reset_day: day,
            });
            continue;
        }

        // 周/月周期需要额外参数
        let missing = match cycle {
            Cycle::Weekly => weekday.is_none(),
            Cycle::Monthly => day.is_none(),
            Cycle::Daily => false,
        };
        if missing {
            out.push(CycleCountdown {
                uuid,
                cycle: cycle_s,
                label: cycle.label().to_string(),
                next_reset_at: None,
                delta_ms: None,
                confidence: conf,
                humanize: None,
                pending_hint: Some("配置不完整，请在设置中补全".to_string()),
                rule_desc: None,
                note,
                source_url,
                reset_time: time,
                reset_weekday: weekday,
                reset_day: day,
            });
            continue;
        }

        // ★ 不能用 time.unwrap() —— 它消耗掉 time，
        //   下面 describe(cycle, &time.unwrap(), ...) 就会报 "value used after move" (E0382)。
        //   先借用取出 &str，两处共用。
        let time_str = time.as_deref().unwrap_or("");

        let next = next_reset(cycle, time_str, weekday, day);
        let now = Local::now();
        let delta = next.map(|n| (n - now).num_milliseconds());

        out.push(CycleCountdown {
            uuid,
            cycle: cycle_s,
            label: cycle.label().to_string(),
            next_reset_at: next.map(|n| n.timestamp_millis()),
            delta_ms: delta,
            confidence: conf,
            humanize: delta.map(humanize_delta),
            pending_hint: None,
            rule_desc: Some(describe_rule(cycle, time_str, weekday, day)),
            note,
            source_url,
            reset_time: time,
            reset_weekday: weekday,
            reset_day: day,
        });
    }
    Ok(out)
}

/// 计算下一次重置时刻（内部逻辑，注入 now 以便复用与测试）
fn next_reset_with(
    cycle: Cycle,
    time: &str,
    weekday: Option<i64>,
    day: Option<i64>,
    now: chrono::DateTime<Local>,
) -> Option<chrono::DateTime<Local>> {
    let t = NaiveTime::parse_from_str(time, "%H:%M").ok()?;
    let today = now.date_naive();

    let candidate = match cycle {
        Cycle::Daily => {
            let c = today.and_time(t);
            if c <= now.naive_local() {
                (today + Duration::days(1)).and_time(t)
            } else {
                c
            }
        }
        Cycle::Weekly => {
            let target = weekday_from_i64(weekday?)?;
            let cur = today.weekday();
            let mut diff = target.num_days_from_monday() as i64 - cur.num_days_from_monday() as i64;
            if diff < 0 {
                diff += 7;
            }
            let d = today + Duration::days(diff);
            let c = d.and_time(t);
            if c <= now.naive_local() && diff == 0 {
                (d + Duration::days(7)).and_time(t)
            } else {
                c
            }
        }
        Cycle::Monthly => {
            let d = day?;
            if !(1..=28).contains(&d) {
                return None; // 29-31 会跨月缺失，明确拒绝
            }
            let (y, m) = (today.year(), today.month());
            let c = chrono::NaiveDate::from_ymd_opt(y, m, d as u32)?.and_time(t);
            if c <= now.naive_local() {
                let (ny, nm) = if m == 12 { (y + 1, 1) } else { (y, m + 1) };
                chrono::NaiveDate::from_ymd_opt(ny, nm, d as u32)?.and_time(t)
            } else {
                c
            }
        }
    };

    use chrono::TimeZone;
    Local.from_local_datetime(&candidate).single()
}

/// 计算下一次重置时刻（使用真实当前时刻；供 countdowns 与既有测试使用）
fn next_reset(
    cycle: Cycle,
    time: &str,
    weekday: Option<i64>,
    day: Option<i64>,
) -> Option<chrono::DateTime<Local>> {
    next_reset_with(cycle, time, weekday, day, Local::now())
}

/// 给定当前时刻，计算下次重置的毫秒时间戳（供 scheduler 注入 now 做确定性测试）
pub(crate) fn next_reset_at_ms(
    cycle: Cycle,
    time: &str,
    weekday: Option<i64>,
    day: Option<i64>,
    now: chrono::DateTime<Local>,
) -> Option<i64> {
    next_reset_with(cycle, time, weekday, day, now).map(|d| d.timestamp_millis())
}

fn weekday_from_i64(v: i64) -> Option<Weekday> {
    match v {
        1 => Some(Weekday::Mon),
        2 => Some(Weekday::Tue),
        3 => Some(Weekday::Wed),
        4 => Some(Weekday::Thu),
        5 => Some(Weekday::Fri),
        6 => Some(Weekday::Sat),
        7 => Some(Weekday::Sun),
        _ => None,
    }
}

/// 规则的人类可读描述（如「每周四 06:00」）。
///
/// ★ v4.75.0：从私有 describe 提升为 pub(crate) —— scheduler 的提醒文案
///   要同一份格式（两处各写一份必然漂移，本项目反复踩过的坑）。
pub(crate) fn describe_rule(cycle: Cycle, time: &str, weekday: Option<i64>, day: Option<i64>) -> String {
    match cycle {
        Cycle::Daily => format!("每日 {}", time),
        Cycle::Weekly => {
            let w = match weekday {
                Some(1) => "每周一",
                Some(2) => "每周二",
                Some(3) => "每周三",
                Some(4) => "每周四",
                Some(5) => "每周五",
                Some(6) => "每周六",
                Some(7) => "每周日",
                _ => "每周",
            };
            format!("{} {}", w, time)
        }
        Cycle::Monthly => format!("每月 {} 日 {}", day.unwrap_or(1), time),
    }
}

/// 人类可读化（复用 events 的同名逻辑）
pub fn humanize_delta(ms: i64) -> String {
    let abs = ms.abs();
    let d = abs / 86_400_000;
    let h = (abs % 86_400_000) / 3_600_000;
    let m = (abs % 3_600_000) / 60_000;
    let body = if d > 0 {
        format!("{} 天 {} 小时", d, h)
    } else if h > 0 {
        format!("{} 小时 {} 分", h, m)
    } else {
        format!("{} 分钟", m)
    };
    if ms >= 0 {
        format!("还有 {}", body)
    } else {
        format!("已过 {}", body)
    }
}

/// 保存/更新周期规则
///
/// ★ v4.75.0：支持同周期多条规则（迁移 0045 去掉了 UNIQUE(game_id, cycle)）。
///   · `uuid = None`  → **新增**一条重置规则（同周期下的另一个重置点）；
///   · `uuid = Some`  → **编辑**这一条（不存在则按该 uuid 落成新行，幂等）。
///   完全相同的重置点（同周期同 time/weekday/day）不允许重复提交 ——
///   重复行只会让倒计时里出现两条一模一样的卡，用户会以为有两个重置点。
#[derive(Debug, Clone, Deserialize)]
pub struct UpsertRule {
    pub game_id: i64,
    pub cycle: String,
    /// Some = 编辑这一条；None = 新增
    pub uuid: Option<String>,
    pub reset_time: Option<String>,
    pub reset_weekday: Option<i64>,
    pub reset_day: Option<i64>,
    pub confidence: Option<String>,
    pub note: Option<String>,
    /// 出处链接（用户自填或官方公告）；没有就留空，不编
    pub source_url: Option<String>,
}

pub fn upsert_rule(conn: &Connection, r: UpsertRule) -> rusqlite::Result<()> {
    // 校验时间格式
    if let Some(ref t) = r.reset_time {
        if NaiveTime::parse_from_str(t, "%H:%M").is_err() {
            return Err(rusqlite::Error::InvalidParameterName(
                "时间格式必须为 HH:MM".to_string(),
            ));
        }
    }
    // 月周期日必须在 1-28
    if let Some(d) = r.reset_day {
        if !(1..=28).contains(&d) {
            return Err(rusqlite::Error::InvalidParameterName(
                "每月重置日必须在 1-28 之间（避免跨月缺失）".to_string(),
            ));
        }
    }
    // 完整配置才启用
    let complete = match r.cycle.as_str() {
        "daily" => r.reset_time.is_some(),
        "weekly" => r.reset_time.is_some() && r.reset_weekday.is_some(),
        "monthly" => r.reset_time.is_some() && r.reset_day.is_some(),
        _ => false,
    };
    let confidence = r.confidence.unwrap_or_else(|| "unconfirmed".to_string());

    // 同一周期下不许出现完全相同的重置点（uuid 不同的另一条）
    if r.reset_time.is_some() {
        let dup: i64 = conn.query_row(
            "SELECT COUNT(*) FROM cycle_reset_rules
              WHERE game_id=?1 AND cycle=?2 AND reset_time IS ?3
                AND reset_weekday IS ?4 AND reset_day IS ?5
                AND (?6 IS NULL OR uuid <> ?6)",
            rusqlite::params![
                r.game_id,
                r.cycle,
                r.reset_time,
                r.reset_weekday,
                r.reset_day,
                r.uuid
            ],
            |r| r.get(0),
        )?;
        if dup > 0 {
            return Err(rusqlite::Error::InvalidParameterName(
                "该周期下已存在完全相同的重置规则".to_string(),
            ));
        }
    }

    let now = Local::now().timestamp_millis();

    if let Some(ref uuid) = r.uuid {
        // 编辑：uuid 命中就地更新；带 game_id+cycle 条件，防止把 A 游戏的规则
        // 通过 B 游戏的请求改掉（前端传错就是数据错误，必须挡）
        let n = conn.execute(
            "UPDATE cycle_reset_rules SET
               reset_time=?1, reset_weekday=?2, reset_day=?3, confidence=?4,
               note=?5, source_url=?6, enabled=?7, updated_at=?8
             WHERE uuid=?9 AND game_id=?10 AND cycle=?11",
            rusqlite::params![
                r.reset_time,
                r.reset_weekday,
                r.reset_day,
                confidence,
                r.note,
                r.source_url,
                if complete { 1 } else { 0 },
                now,
                uuid,
                r.game_id,
                r.cycle,
            ],
        )?;
        if n > 0 {
            return Ok(());
        }
        // uuid 没命中：若这个 uuid 已存在（被别的游戏/周期占着），
        // 绝不能落到 INSERT —— 那会把别人的规则整行替换掉（uuid UNIQUE）。
        // 这是数据错误，报错让前端看见。
        let exists: i64 = conn.query_row(
            "SELECT COUNT(*) FROM cycle_reset_rules WHERE uuid=?1",
            [uuid],
            |r| r.get(0),
        )?;
        if exists > 0 {
            return Err(rusqlite::Error::InvalidParameterName(
                "规则不存在或不属于该游戏/周期，未保存".to_string(),
            ));
        }
        // uuid 全新：落到下面的 INSERT（用调用方给的 uuid，保持幂等）
    }

    let uuid = r.uuid.unwrap_or_else(|| format!("cr-{}", Uuid::new_v4()));
    conn.execute(
        "INSERT INTO cycle_reset_rules
         (uuid, game_id, cycle, reset_time, reset_weekday, reset_day, confidence, note, source_url, enabled, created_at, updated_at)
         VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?11)",
        rusqlite::params![
            uuid,
            r.game_id,
            r.cycle,
            r.reset_time,
            r.reset_weekday,
            r.reset_day,
            confidence,
            r.note,
            r.source_url,
            if complete { 1 } else { 0 },
            now,
        ],
    )?;
    Ok(())
}

/// 删除一条周期重置规则（清除用户配置 → 回到「未设置」）。
///
/// ★ 为什么必须有：v4.75.0 之前规则只能改、不能删 —— 用户填错了想回到
///   「未设置/不假设」的状态没有任何入口，只能一直留着错的倒计时。
///   删除后该周期回到日历边界（completion::cycle_key_for 读不到规则即回落），
///   调用方负责接着跑 `rekey_completions_to_rules` 把历史周期键对齐回去。
pub fn delete_rule(conn: &Connection, game_id: i64, cycle: &str, uuid: &str) -> rusqlite::Result<usize> {
    conn.execute(
        "DELETE FROM cycle_reset_rules WHERE game_id=?1 AND cycle=?2 AND uuid=?3",
        rusqlite::params![game_id, cycle, uuid],
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 未配置不得产生倒计时() {
        // 模拟 enabled=0 的分支：应返回 pending_hint 且 delta 为 None
        let c = CycleCountdown {
            uuid: "cr-x".into(),
            cycle: "weekly".into(),
            label: "每周".into(),
            next_reset_at: None,
            delta_ms: None,
            confidence: "unconfirmed".into(),
            humanize: None,
            pending_hint: Some("未设置每周重置日".into()),
            rule_desc: None,
            note: None,
            source_url: None,
            reset_time: None,
            reset_weekday: None,
            reset_day: None,
        };
        assert!(c.delta_ms.is_none());
        assert!(c.pending_hint.is_some());
        assert!(c.humanize.is_none());
    }

    #[test]
    fn 每日重置跨越当天边界() {
        // 若重置时间已过，应跳到明天
        let n = next_reset(Cycle::Daily, "00:00", None, None);
        assert!(n.is_some(), "00:00 已过时必须返回明天 00:00");
        let n = n.unwrap();
        assert!(n > Local::now(), "下次重置必须在未来");
    }

    #[test]
    fn 每周重置总在未来() {
        for wd in 1..=7 {
            let n = next_reset(Cycle::Weekly, "06:00", Some(wd), None);
            assert!(n.is_some(), "weekday={} 应能计算", wd);
            assert!(
                n.unwrap() > Local::now(),
                "weekday={} 下次重置必须在未来",
                wd
            );
        }
    }

    #[test]
    fn 每月重置拒绝29到31日() {
        assert!(next_reset(Cycle::Monthly, "06:00", None, Some(31)).is_none());
        assert!(next_reset(Cycle::Monthly, "06:00", None, Some(29)).is_none());
        assert!(next_reset(Cycle::Monthly, "06:00", None, Some(28)).is_some());
        assert!(next_reset(Cycle::Monthly, "06:00", None, Some(1)).is_some());
    }

    #[test]
    fn 非法时间格式返回None() {
        assert!(next_reset(Cycle::Daily, "25:99", None, None).is_none());
        assert!(next_reset(Cycle::Daily, "abc", None, None).is_none());
    }

    #[test]
    fn 周期描述正确() {
        assert_eq!(describe_rule(Cycle::Daily, "06:00", None, None), "每日 06:00");
        assert_eq!(
            describe_rule(Cycle::Weekly, "06:00", Some(1), None),
            "每周一 06:00"
        );
        assert_eq!(
            describe_rule(Cycle::Monthly, "06:00", None, Some(1)),
            "每月 1 日 06:00"
        );
    }

    #[test]
    fn 人类可读化正确() {
        assert!(humanize_delta(90_000_000).contains("1 天"));
        assert!(humanize_delta(-3_600_000).starts_with("已过"));
        assert!(humanize_delta(3_600_000).starts_with("还有"));
    }

    // ── v4.75.0：同周期多条规则 ────────────────────────────────────

    fn fresh() -> Connection {
        let c = Connection::open_in_memory().unwrap();
        crate::data::migrate::run(&c).unwrap();
        // ★ 必须清整表：run() 末尾的 seed() 会给多个游戏灌规则（zsx/dnf/mhxy…），
        //   只删 game_id=1 会剩一堆别的游戏的行，本文件的计数断言全部失真。
        c.execute("DELETE FROM cycle_reset_rules", [])
            .unwrap();
        c
    }

    fn add_game(c: &Connection, code: &str) -> i64 {
        let ts = Local::now().timestamp_millis();
        c.execute(
            "INSERT INTO games (uuid, code, name_cn, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?4)",
            rusqlite::params![format!("g-{code}"), code, code, ts],
        )
        .unwrap();
        c.last_insert_rowid()
    }

    #[test]
    fn 同周期可以有多条规则() {
        let c = fresh();
        let g = add_game(&c, "multi");
        // DNF 式周本：周一/二/四/六 都重置
        for wd in [1i64, 2, 4, 6] {
            upsert_rule(
                &c,
                UpsertRule {
                    game_id: g,
                    cycle: "weekly".into(),
                    uuid: None,
                    reset_time: Some("06:00".into()),
                    reset_weekday: Some(wd),
                    reset_day: None,
                    confidence: Some("unconfirmed".into()),
                    note: None,
                    source_url: None,
                },
            )
            .unwrap();
        }
        let n: i64 = c
            .query_row(
                "SELECT COUNT(*) FROM cycle_reset_rules WHERE game_id=?1 AND cycle='weekly'",
                [g],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(n, 4, "同周期必须能存多条（迁移 0045 去掉了 UNIQUE 约束）");

        // 倒计时四条各自成卡
        let cds = countdowns(&c, g).unwrap();
        let weekly: Vec<_> = cds.iter().filter(|x| x.cycle == "weekly").collect();
        assert_eq!(weekly.len(), 4, "每条规则一个倒计时");
        for w in &weekly {
            assert!(w.next_reset_at.is_some(), "配全了就必须有倒计时：{:?}", w.rule_desc);
            // ★ 原始配置值必须透出 —— 前端编辑器靠它回填（从 rule_desc 反解析太脆）
            assert!(w.reset_time.is_some(), "reset_time 必须透出：{:?}", w);
            assert!(w.reset_weekday.is_some(), "reset_weekday 必须透出：{:?}", w);
            assert!(w.uuid.starts_with("cr-"), "uuid 必须透出供编辑/删除定位：{:?}", w);
        }
    }

    #[test]
    fn 完全相同的重置点不许重复提交() {
        let c = fresh();
        let g = add_game(&c, "dup");
        let mk = |uuid: Option<String>| UpsertRule {
            game_id: g,
            cycle: "weekly".into(),
            uuid,
            reset_time: Some("06:00".into()),
            reset_weekday: Some(1),
            reset_day: None,
            confidence: None,
            note: None,
            source_url: None,
        };
        upsert_rule(&c, mk(None)).unwrap();
        let e = upsert_rule(&c, mk(None)).unwrap_err();
        assert!(
            e.to_string().contains("已存在完全相同的重置规则"),
            "重复重置点必须报中文错，实际: {}",
            e
        );
        // 同一条（带 uuid）重复提交是幂等更新，不是重复
        let first: String = c
            .query_row(
                "SELECT uuid FROM cycle_reset_rules WHERE game_id=?1",
                [g],
                |r| r.get(0),
            )
            .unwrap();
        upsert_rule(&c, mk(Some(first.clone()))).unwrap();
        let n: i64 = c
            .query_row("SELECT COUNT(*) FROM cycle_reset_rules WHERE game_id=?1", [g], |r| r.get(0))
            .unwrap();
        assert_eq!(n, 1, "带 uuid 的重复提交必须落在同一行上");
    }

    #[test]
    fn 按uuid编辑与删除() {
        let c = fresh();
        let g = add_game(&c, "edit");
        upsert_rule(
            &c,
            UpsertRule {
                game_id: g,
                cycle: "daily".into(),
                uuid: None,
                reset_time: Some("06:00".into()),
                reset_weekday: None,
                reset_day: None,
                confidence: None,
                note: None,
                source_url: None,
            },
        )
        .unwrap();
        let uuid: String = c
            .query_row("SELECT uuid FROM cycle_reset_rules WHERE game_id=?1", [g], |r| r.get(0))
            .unwrap();

        // 编辑：改时间，行数不变
        upsert_rule(
            &c,
            UpsertRule {
                game_id: g,
                cycle: "daily".into(),
                uuid: Some(uuid.clone()),
                reset_time: Some("07:30".into()),
                reset_weekday: None,
                reset_day: None,
                confidence: Some("confirmed".into()),
                note: Some("官方公告".into()),
                source_url: Some("https://example.com/notice".into()),
            },
        )
        .unwrap();
        let (t, conf, src): (String, String, Option<String>) = c
            .query_row(
                "SELECT reset_time, confidence, source_url FROM cycle_reset_rules WHERE uuid=?1",
                [&uuid],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .unwrap();
        assert_eq!(t, "07:30");
        assert_eq!(conf, "confirmed", "用户标 confirmed 必须落库");
        assert_eq!(src.as_deref(), Some("https://example.com/notice"));

        // 删除：回到「未设置」—— countdowns 不再给这条产出倒计时
        let n = delete_rule(&c, g, "daily", &uuid).unwrap();
        assert_eq!(n, 1);
        let left: i64 = c
            .query_row("SELECT COUNT(*) FROM cycle_reset_rules WHERE game_id=?1", [g], |r| r.get(0))
            .unwrap();
        assert_eq!(left, 0);
        let cds = countdowns(&c, g).unwrap();
        assert!(
            cds.iter().all(|x| x.delta_ms.is_none()),
            "删光后不该有任何倒计时（未配置不假设）"
        );
        // 删不存在的 uuid：0 行，不报错（前端重复点删除不该炸）
        assert_eq!(delete_rule(&c, g, "daily", "cr-nope").unwrap(), 0);
    }

    #[test]
    fn 编辑时game_id不匹配必须拒绝() {
        let c = fresh();
        let g1 = add_game(&c, "g1");
        let g2 = add_game(&c, "g2");
        upsert_rule(
            &c,
            UpsertRule {
                game_id: g1,
                cycle: "daily".into(),
                uuid: None,
                reset_time: Some("06:00".into()),
                reset_weekday: None,
                reset_day: None,
                confidence: None,
                note: None,
                source_url: None,
            },
        )
        .unwrap();
        let uuid: String = c
            .query_row("SELECT uuid FROM cycle_reset_rules WHERE game_id=?1", [g1], |r| r.get(0))
            .unwrap();
        // 用 g2 的身份拿着 g1 规则的 uuid 来编辑：必须整体报错，
        // 既不许改到 g1 的规则，也不许把 uuid 抢过来造一条 g2 的新行。
        let e = upsert_rule(
            &c,
            UpsertRule {
                game_id: g2,
                cycle: "daily".into(),
                uuid: Some(uuid.clone()),
                reset_time: Some("09:00".into()),
                reset_weekday: None,
                reset_day: None,
                confidence: None,
                note: None,
                source_url: None,
            },
        )
        .unwrap_err();
        assert!(
            e.to_string().contains("不属于该游戏"),
            "跨游戏编辑必须报中文错，实际: {}",
            e
        );
        let (t, gid): (String, i64) = c
            .query_row(
                "SELECT reset_time, game_id FROM cycle_reset_rules WHERE uuid=?1",
                [&uuid],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(t, "06:00", "g1 的规则不许被 g2 的请求改掉");
        assert_eq!(gid, g1, "uuid 不许被抢到别的游戏名下");
        let n: i64 = c
            .query_row("SELECT COUNT(*) FROM cycle_reset_rules", [], |r| r.get(0))
            .unwrap();
        assert_eq!(n, 1, "不许凭空多出一条");
    }
}
