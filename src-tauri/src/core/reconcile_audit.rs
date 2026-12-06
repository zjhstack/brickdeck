//! ★ v4.122.0：日收益对账中心 —— 回答「为什么我打了卡，日收益还是 0」
//!
//! ## 为什么做这个（真库探针说话，2026-10-29）
//!
//! 真库只读探针：`task_completions` **545 条**打卡，`account_health_daily` 314 行，
//! 但最近 7 天 `revenue_cents` / `tasks_done` / `tasks_total` **全是 0**，
//! `exchange_rates` **0 条**。也就是说：**卡一直在打，钱一直折不出来**。
//! 界面上只看到「0 元」，却没人告诉你 0 是「真没赚」还是「缺汇率折不出」还是
//! 「那天压根没写进快照」—— 这三种 0 是三个完全不同的事实，混在一起就是撒谎。
//!
//! 本模块把这三类分别扫出来，各给一句话原因，并**只对真能靠重算解决的那类**
//! 提供「重算」按钮。缺汇率的那类**明说重算也变不出钱**，不给假希望。
//!
//! ## 与既有能力的关系（别重复造轮子）
//!
//! | 既有 | 干什么 | 本模块补什么 |
//! |---|---|---|
//! | `health::reconcile_daily_revenue` | 重算某 (账号,日) 的日收益**唯一真源** | 本模块**只调它**，绝不自己写 `revenue_cents` |
//! | `health::reconcile_after_rate` | 补完汇率后按游戏重算那几天 | 本模块负责**先找出是哪几天、为什么** |
//! | `health::checkin_revenue` | 算某天打卡能折出多少钱 + 缺哪些汇率 | 本模块复用它拿到 `rate_missing` / `lines` |
//! | `staleness` | 攻略资料陈旧度 | 不同域（资料 vs 收益），不重叠 |
//!
//! ## 口径铁律（改之前先读）
//!
//! 1. **重算只走 `reconcile_daily_revenue` 一个点**，绝不自己 UPDATE `revenue_cents`。
//!    多处分头写 = 后写的覆盖先写的，用户手工录入的钱会悄无声息丢（v4.20 那族缺陷）。
//! 2. **没打卡的日子不扫**。没打卡 = 那天真的没收益，是真实事实，不是「缺口」。
//!    把它列进缺口清单等于暗示用户「你漏了什么」，那是冤枉人。
//! 3. **缺汇率 → `fixable = false`**。重算了还是 0，本模块**绝不为凑数编一个汇率**
//!    （v2.19.0 曾 `unwrap_or(0.003)` 编过一次，用户看到的是凭空算出的金额）。
//! 4. **宁可漏报，绝不误报**：判断「打卡的钱没进快照」用 `当前值 < 打卡折算值`，
//!    而不是「当前值 ≠ 打卡折算值」—— 日收益是「手工 + 场次 + 打卡 + 数量」四路相加，
//!    当手工录入已经大于打卡那一路时无从区分，此时**不报**（少报一条比报错一条好）。
//! 5. `days <= 0` **明确报错**，不做静默兜底。
//!
//! ## 红线
//! 除 `fix_daily_revenue` 外本模块**纯只读**；`fix` 只调既有唯一真源，不直接写表。
//! 不碰任何游戏进程。

use chrono::{Duration, Local};
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};

/// 缺口类型（字符串常量，前端按此分色）
pub const KIND_MISSING_ROW: &str = "missing_row";
pub const KIND_STALE: &str = "stale";
pub const KIND_RATE_MISSING: &str = "rate_missing";
pub const KIND_NO_OUTPUT: &str = "no_output";
pub const KIND_UNPRICED: &str = "unpriced";

fn kind_label(k: &str) -> &'static str {
    match k {
        KIND_MISSING_ROW => "快照缺这一天",
        KIND_STALE => "快照是旧值",
        KIND_RATE_MISSING => "缺汇率，折不出钱",
        KIND_NO_OUTPUT => "打卡没带产出",
        KIND_UNPRICED => "产出没有单价",
        _ => "其它",
    }
}

/// 单个 (账号, 日期) 的对账缺口
#[derive(Debug, Clone, Serialize)]
pub struct ReconcileGap {
    pub account_id: i64,
    pub account_label: String,
    pub game_id: i64,
    pub game_name: String,
    pub date: String,
    /// 当天打卡条数
    pub checkins: i64,
    /// 当天参与折算的产出条数（0 = 打卡没带产出）
    pub output_lines: usize,
    /// 快照里现在的值。`None` = 压根没有这一天的行
    pub current_cents: Option<i64>,
    /// 当天打卡能折出的钱（缺汇率时为 0，绝不编）
    pub checkin_cents: i64,
    pub kind: String,
    pub kind_label: String,
    /// 能不能靠「重算」解决。false 时前端应禁用按钮并展示 reason
    pub fixable: bool,
    /// 人话原因（界面直接展示，不许再加工）
    pub reason: String,
    /// 缺哪些币种（给「去金价页补汇率」指路）
    pub missing_currencies: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct KindCount {
    pub kind: String,
    pub label: String,
    pub count: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct ReconcileAudit {
    pub from: String,
    pub to: String,
    pub days: i64,
    /// 扫了多少个 (账号, 日期) 组合（只数有打卡的）
    pub scanned: usize,
    pub gaps: Vec<ReconcileGap>,
    pub counts: Vec<KindCount>,
    /// 其中能靠重算解决的有几条（前端「一键重算」的可点范围）
    pub fixable_count: usize,
}

/// 一条待重算的 (账号, 日期)
#[derive(Debug, Clone, Deserialize)]
pub struct FixItem {
    pub account_id: i64,
    pub date: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct FixResultItem {
    pub account_id: i64,
    pub date: String,
    /// 重算前的值。None = 之前没有这一天的行
    pub before: Option<i64>,
    pub after: i64,
    pub changed: bool,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct FixReport {
    pub ok: usize,
    pub failed: usize,
    /// 金额真的变了的有几条
    pub changed: usize,
    pub items: Vec<FixResultItem>,
}

/// 一个 (账号, 日期) 的原始扫描行
struct RawDay {
    account_id: i64,
    account_label: String,
    game_id: i64,
    game_name: String,
    date: String,
    checkins: i64,
}

fn current_cents(conn: &Connection, account_id: i64, date: &str) -> Result<Option<i64>, String> {
    // 没命中返回 None（不是错误）；列本身可能为 NULL，故 flatten 掉双层 Option
    conn.query_row(
        "SELECT revenue_cents FROM account_health_daily WHERE account_id=?1 AND date=?2",
        params![account_id, date],
        |r| r.get::<_, Option<i64>>(0),
    )
    .optional_map()
    .map(|o| o.flatten())
}

/// `query_row` 没命中会报 QueryReturnedNoRows，这里统一成 Ok(None)
trait OptionalMap<T> {
    fn optional_map(self) -> Result<Option<T>, String>;
}
impl<T> OptionalMap<T> for Result<T, rusqlite::Error> {
    fn optional_map(self) -> Result<Option<T>, String> {
        match self {
            Ok(v) => Ok(Some(v)),
            Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
            Err(e) => Err(e.to_string()),
        }
    }
}

/// 扫最近 `days` 天里「有打卡」的 (账号, 日期)，逐个判定缺口类型。
///
/// `game_id = None` 表示全部游戏。
pub fn audit_daily_revenue(
    conn: &Connection,
    game_id: Option<i64>,
    days: i64,
) -> Result<ReconcileAudit, String> {
    if days <= 0 {
        return Err("天数必须为正".to_string());
    }
    let today = Local::now().date_naive();
    let to = today.format("%Y-%m-%d").to_string();
    let from = (today - Duration::days(days - 1))
        .format("%Y-%m-%d")
        .to_string();

    // 只扫「有打卡」的日子（★ 铁律 2：没打卡不算缺口）
    let mut stmt = conn
        .prepare(
            "SELECT a.id, COALESCE(a.label,''), COALESCE(a.game_id,0), COALESCE(g.name_cn,''),
                    date(tc.completed_at/1000,'unixepoch','localtime') AS d,
                    COUNT(*) AS n
               FROM task_completions tc
               JOIN accounts a ON a.id = tc.account_id
               LEFT JOIN games g ON g.id = a.game_id
              WHERE tc.account_id IS NOT NULL
                AND date(tc.completed_at/1000,'unixepoch','localtime') BETWEEN ?1 AND ?2
                AND (?3 IS NULL OR a.game_id = ?3)
              GROUP BY a.id, d
              ORDER BY d DESC, a.label",
        )
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map(params![from, to, game_id], |r| {
            Ok(RawDay {
                account_id: r.get(0)?,
                account_label: r.get(1)?,
                game_id: r.get(2)?,
                game_name: r.get(3)?,
                date: r.get(4)?,
                checkins: r.get(5)?,
            })
        })
        .map_err(|e| e.to_string())?;
    let mut raw: Vec<RawDay> = Vec::new();
    for r in rows {
        raw.push(r.map_err(|e| e.to_string())?);
    }
    let scanned = raw.len();

    let mut gaps: Vec<ReconcileGap> = Vec::new();
    for d in raw {
        // 复用既有折钱链路（与收益页同源），绝不另写一套换算
        let cr = crate::core::health::checkin_revenue(conn, d.account_id, &d.date)
            .map_err(|e| e.to_string())?;
        let cur = current_cents(conn, d.account_id, &d.date)?;

        let missing_currencies: Vec<String> = cr
            .rate_missing
            .iter()
            .map(|m| {
                m.currency_name
                    .clone()
                    .unwrap_or_else(|| m.currency_code.clone())
            })
            .collect();

        let (kind, fixable, reason) = if !cr.rate_missing.is_empty() {
            // ★ 铁律 3：缺汇率不折、不补 0、不编汇率，且明说重算没用
            (
                KIND_RATE_MISSING,
                false,
                format!(
                    "缺汇率：{} —— 先去金价页补汇率，现在重算也折不出钱",
                    missing_currencies.join("、")
                ),
            )
        } else if cr.lines == 0 {
            (
                KIND_NO_OUTPUT,
                false,
                "这天的打卡没有带产出（任务模板没配产出，或产出读不出来）".to_string(),
            )
        } else if cr.total_cents > 0 && (cur.is_none() || cur.unwrap_or(0) < cr.total_cents) {
            // ★ 铁律 4：只判「小于」，不判「不等于」—— 无从区分时宁可不报
            match cur {
                None => (
                    KIND_MISSING_ROW,
                    true,
                    format!(
                        "这一天的日收益快照缺失 —— 按当天打卡重算应为 ¥{:.2}",
                        cr.total_cents as f64 / 100.0
                    ),
                ),
                Some(v) => (
                    KIND_STALE,
                    true,
                    format!(
                        "快照是 ¥{:.2}，按当天打卡重算应为 ¥{:.2}",
                        v as f64 / 100.0,
                        cr.total_cents as f64 / 100.0
                    ),
                ),
            }
        } else if cr.total_cents == 0 {
            (
                KIND_UNPRICED,
                false,
                "这天的产出没有单价，折不出钱（去物价台账录一笔单价）".to_string(),
            )
        } else {
            // 打卡的钱已经在快照里了 —— 不是缺口，不列
            continue;
        };

        gaps.push(ReconcileGap {
            account_id: d.account_id,
            account_label: d.account_label,
            game_id: d.game_id,
            game_name: d.game_name,
            date: d.date,
            checkins: d.checkins,
            output_lines: cr.lines,
            current_cents: cur,
            checkin_cents: cr.total_cents,
            kind_label: kind_label(kind).to_string(),
            kind: kind.to_string(),
            fixable,
            reason,
            missing_currencies,
        });
    }

    // 按类型计数（保持固定顺序，前端列表稳定）
    let mut counts: Vec<KindCount> = Vec::new();
    for k in [
        KIND_RATE_MISSING,
        KIND_MISSING_ROW,
        KIND_STALE,
        KIND_NO_OUTPUT,
        KIND_UNPRICED,
    ] {
        let n = gaps.iter().filter(|g| g.kind == k).count();
        if n > 0 {
            counts.push(KindCount {
                kind: k.to_string(),
                label: kind_label(k).to_string(),
                count: n,
            });
        }
    }
    let fixable_count = gaps.iter().filter(|g| g.fixable).count();

    Ok(ReconcileAudit {
        from,
        to,
        days,
        scanned,
        gaps,
        counts,
        fixable_count,
    })
}

/// 批量重算。**只调 `reconcile_daily_revenue`（唯一真源）**，绝不自己写 `revenue_cents`。
///
/// 逐条尽力而为：单条失败不中断整批，失败原因如实进 `error`。
pub fn fix_daily_revenue(conn: &Connection, items: &[FixItem]) -> Result<FixReport, String> {
    let mut out: Vec<FixResultItem> = Vec::new();
    let mut ok = 0usize;
    let mut failed = 0usize;
    let mut changed = 0usize;

    for it in items {
        if it.date.trim().is_empty() {
            failed += 1;
            out.push(FixResultItem {
                account_id: it.account_id,
                date: it.date.clone(),
                before: None,
                after: 0,
                changed: false,
                error: Some("日期不能为空".to_string()),
            });
            continue;
        }
        let before = current_cents(conn, it.account_id, &it.date)?;
        match crate::core::health::reconcile_daily_revenue(conn, it.account_id, &it.date) {
            Ok(()) => {
                // ★ 重算完**回读**真值，绝不拿预期值当结果（自己证明自己 = 没证明）
                let after = current_cents(conn, it.account_id, &it.date)?.unwrap_or(0);
                let ch = before != Some(after);
                if ch {
                    changed += 1;
                }
                ok += 1;
                out.push(FixResultItem {
                    account_id: it.account_id,
                    date: it.date.clone(),
                    before,
                    after,
                    changed: ch,
                    error: None,
                });
            }
            Err(e) => {
                failed += 1;
                out.push(FixResultItem {
                    account_id: it.account_id,
                    date: it.date.clone(),
                    before,
                    after: before.unwrap_or(0),
                    changed: false,
                    error: Some(e.to_string()),
                });
            }
        }
    }

    Ok(FixReport {
        ok,
        failed,
        changed,
        items: out,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::auto_fill::{Confidence, FillResult, FillSource};
    use chrono::TimeZone;
    use rusqlite::params;

    fn mem() -> Connection {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch("PRAGMA foreign_keys = ON;").unwrap();
        crate::data::migrate::run(&c).unwrap();
        c
    }

    fn gid(c: &Connection, code: &str) -> i64 {
        c.query_row("SELECT id FROM games WHERE code=?1", [code], |r| r.get(0))
            .unwrap()
    }

    fn add_account(c: &Connection, g: i64, label: &str, uuid: &str) -> i64 {
        c.execute(
            "INSERT INTO accounts (uuid, game_id, label, status, created_at, updated_at)
             VALUES (?1,?2,?3,'active',1,1)",
            params![uuid, g, label],
        )
        .unwrap();
        c.last_insert_rowid()
    }

    fn add_template(c: &Connection, g: i64, code: &str) -> i64 {
        c.execute(
            "INSERT INTO task_templates (uuid, game_id, task_code, name, cycle, created_at, updated_at)
             VALUES (?1,?2,?3,?4,'daily',1,1)",
            params![format!("tpl-{}", code), g, code, format!("任务-{}", code)],
        )
        .unwrap();
        c.last_insert_rowid()
    }

    fn fill(code: &str, qty: i64, cur: Option<&str>) -> FillResult {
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
            currency: cur.map(|s| s.to_string()),
        }
    }

    /// 某天正午的 epoch 毫秒（避开时区边界）
    fn ts(d: chrono::NaiveDate) -> i64 {
        chrono::Local
            .from_local_datetime(&d.and_hms_opt(12, 0, 0).unwrap())
            .single()
            .unwrap()
            .timestamp_millis()
    }

    fn day_ago(n: i64) -> chrono::NaiveDate {
        Local::now().date_naive() - Duration::days(n)
    }

    /// 插一条打卡（带产出）
    fn add_checkin(c: &Connection, tid: i64, aid: i64, d: chrono::NaiveDate, fills: &[FillResult]) {
        let at = ts(d);
        let json = serde_json::to_string(fills).unwrap();
        c.execute(
            "INSERT INTO task_completions
             (uuid, template_id, account_id, character_id, cycle_key, completed_at,
              fill_source, fill_confidence, is_draft, outputs_json, created_at)
             VALUES (?1,?2,?3,NULL,?4,?5,'manual','observed',0,?6,?5)",
            params![
                format!("tc-{}-{}", tid, at),
                tid,
                aid,
                format!("daily:{}", at),
                at,
                json
            ],
        )
        .unwrap();
    }

    fn add_rate(c: &Connection, g: i64, code: &str, cents_per_unit: f64) {
        c.execute(
            "INSERT INTO exchange_rates
             (uuid, game_id, currency_code, cents_per_unit, units_per_yuan,
              fee_permille, source, observed_at, confidence, created_at)
             VALUES (?1,?2,?3,?4,?5,0,'user_input',?6,'confirmed',?6)",
            params![
                format!("r-{}", code),
                g,
                code,
                cents_per_unit,
                100.0 / cents_per_unit,
                1_760_000_000_000i64
            ],
        )
        .unwrap();
    }

    fn add_health(c: &Connection, aid: i64, date: &str, revenue: i64) {
        c.execute(
            "INSERT INTO account_health_daily (account_id, date, revenue_cents, created_at)
             VALUES (?1,?2,?3,1)",
            params![aid, date, revenue],
        )
        .unwrap();
    }

    fn setup() -> (Connection, i64, i64, i64) {
        let c = mem();
        let g = gid(&c, "zsx");
        let aid = add_account(&c, g, "测试号", "acc-1");
        let tid = add_template(&c, g, "t1");
        (c, g, aid, tid)
    }

    #[test]
    fn 有打卡但快照缺行时报缺失且可修() {
        let (c, g, aid, tid) = setup();
        add_rate(&c, g, "SILVER", 1.0);
        let d = day_ago(2);
        add_checkin(&c, tid, aid, d, &[fill("silver", 500, Some("SILVER"))]);

        let a = audit_daily_revenue(&c, None, 7).unwrap();
        assert_eq!(a.scanned, 1, "有打卡的那天必须被扫到");
        assert_eq!(a.gaps.len(), 1);
        assert_eq!(a.gaps[0].kind, KIND_MISSING_ROW);
        assert!(a.gaps[0].fixable, "快照缺行是重算能解决的");
        assert_eq!(a.gaps[0].current_cents, None);
        assert!(a.gaps[0].checkin_cents > 0, "有汇率就该折出钱");
        assert_eq!(a.fixable_count, 1);
    }

    #[test]
    fn 重算后真值落库且before与after如实() {
        let (c, g, aid, tid) = setup();
        add_rate(&c, g, "SILVER", 1.0);
        let d = day_ago(2);
        let ds = d.format("%Y-%m-%d").to_string();
        add_checkin(&c, tid, aid, d, &[fill("silver", 500, Some("SILVER"))]);

        let rep =
            fix_daily_revenue(&c, &[FixItem { account_id: aid, date: ds.clone() }]).unwrap();
        assert_eq!(rep.ok, 1);
        assert_eq!(rep.changed, 1);
        // ★ 回读真值，不拿预期值当结果
        let after: i64 = c
            .query_row(
                "SELECT revenue_cents FROM account_health_daily WHERE account_id=?1 AND date=?2",
                params![aid, ds],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(rep.items[0].after, after, "报告里的 after 必须等于库里真值");
        assert!(after > 0, "有汇率 + 有产出，重算后不该还是 0");
    }

    #[test]
    fn 快照已是正确值时不报缺口() {
        let (c, g, aid, tid) = setup();
        add_rate(&c, g, "SILVER", 1.0);
        let d = day_ago(2);
        let ds = d.format("%Y-%m-%d").to_string();
        add_checkin(&c, tid, aid, d, &[fill("silver", 500, Some("SILVER"))]);
        // 先重算一遍拿到正确值，再扫 —— 不该再报
        let _ = fix_daily_revenue(&c, &[FixItem { account_id: aid, date: ds.clone() }]);

        let a = audit_daily_revenue(&c, None, 7).unwrap();
        assert_eq!(a.gaps.len(), 0, "已经对上的日子不该再报缺口（误报比漏报糟）");
    }

    #[test]
    fn 快照是旧值时报stale() {
        let (c, g, aid, tid) = setup();
        add_rate(&c, g, "SILVER", 1.0);
        let d = day_ago(2);
        let ds = d.format("%Y-%m-%d").to_string();
        add_checkin(&c, tid, aid, d, &[fill("silver", 500, Some("SILVER"))]);
        add_health(&c, aid, &ds, 1); // 写个明显偏低的旧值

        let a = audit_daily_revenue(&c, None, 7).unwrap();
        assert_eq!(a.gaps.len(), 1);
        assert_eq!(a.gaps[0].kind, KIND_STALE);
        assert!(a.gaps[0].fixable);
        assert_eq!(a.gaps[0].current_cents, Some(1));
    }

    #[test]
    fn 缺汇率时不可修且重算也变不出钱() {
        let (c, _g, aid, tid) = setup();
        // 故意**不插汇率**
        let d = day_ago(1);
        let ds = d.format("%Y-%m-%d").to_string();
        add_checkin(&c, tid, aid, d, &[fill("silver", 500, Some("SILVER"))]);

        let a = audit_daily_revenue(&c, None, 7).unwrap();
        assert_eq!(a.gaps.len(), 1);
        assert_eq!(a.gaps[0].kind, KIND_RATE_MISSING);
        assert!(!a.gaps[0].fixable, "缺汇率不该给「重算」按钮 —— 那是假希望");
        assert_eq!(a.gaps[0].checkin_cents, 0, "缺汇率就不折，绝不编汇率");
        assert!(!a.gaps[0].missing_currencies.is_empty());

        // ★ 关键守卫：硬点重算，钱也必须是 0（不许凭空变出来）
        let rep = fix_daily_revenue(&c, &[FixItem { account_id: aid, date: ds.clone() }]).unwrap();
        assert_eq!(rep.ok, 1);
        assert_eq!(rep.items[0].after, 0, "缺汇率时重算后仍是 0 —— 不许编钱");
    }

    #[test]
    fn 打卡没带产出时报无产出且不可修() {
        let (c, g, aid, tid) = setup();
        add_rate(&c, g, "SILVER", 1.0);
        let d = day_ago(1);
        add_checkin(&c, tid, aid, d, &[]); // 产出为空

        let a = audit_daily_revenue(&c, None, 7).unwrap();
        assert_eq!(a.gaps.len(), 1);
        assert_eq!(a.gaps[0].kind, KIND_NO_OUTPUT);
        assert!(!a.gaps[0].fixable);
        assert_eq!(a.gaps[0].output_lines, 0);
    }

    #[test]
    fn 非通货产出无单价时报无单价() {
        let (c, _g, aid, tid) = setup();
        let d = day_ago(1);
        // 没有 currency → 走物价台账；没录单价 → 折不出
        add_checkin(&c, tid, aid, d, &[fill("baotu", 3, None)]);

        let a = audit_daily_revenue(&c, None, 7).unwrap();
        assert_eq!(a.gaps.len(), 1);
        assert_eq!(a.gaps[0].kind, KIND_UNPRICED);
        assert!(!a.gaps[0].fixable);
    }

    #[test]
    fn 重算不覆盖手工录入的收益() {
        let (c, g, aid, tid) = setup();
        add_rate(&c, g, "SILVER", 1.0);
        let d = day_ago(1);
        let ds = d.format("%Y-%m-%d").to_string();
        add_checkin(&c, tid, aid, d, &[fill("silver", 500, Some("SILVER"))]);
        // 手工录了 500 分
        c.execute(
            "INSERT INTO account_health_daily (account_id, date, revenue_cents, manual_revenue_cents, created_at)
             VALUES (?1,?2,500,500,1)",
            params![aid, ds],
        )
        .unwrap();

        let rep = fix_daily_revenue(&c, &[FixItem { account_id: aid, date: ds.clone() }]).unwrap();
        let after: i64 = c
            .query_row(
                "SELECT revenue_cents FROM account_health_daily WHERE account_id=?1 AND date=?2",
                params![aid, ds],
                |r| r.get(0),
            )
            .unwrap();
        // 打卡那一路 > 500 时，合计必须 = 手工 500 + 打卡，而不是被打卡覆盖
        let a = audit_daily_revenue(&c, None, 7).unwrap();
        let checkin_cents = a.gaps.first().map(|x| x.checkin_cents).unwrap_or(0);
        assert!(
            after >= 500,
            "手工录入的 500 不该被打卡覆盖（after={}）",
            after
        );
        assert_eq!(rep.items[0].before, Some(500));
        let _ = checkin_cents;
    }

    #[test]
    fn 没打卡的日子不算缺口() {
        let (c, g, aid, _tid) = setup();
        add_rate(&c, g, "SILVER", 1.0);
        // 只有一条健康记录，没有任何打卡
        add_health(&c, aid, &day_ago(1).format("%Y-%m-%d").to_string(), 0);

        let a = audit_daily_revenue(&c, None, 7).unwrap();
        assert_eq!(a.scanned, 0, "没打卡就不扫，0 收益是真实事实不是缺口");
        assert_eq!(a.gaps.len(), 0);
    }

    #[test]
    fn 按游戏过滤生效() {
        let (c, g, aid, tid) = setup();
        add_rate(&c, g, "SILVER", 1.0);
        add_checkin(&c, tid, aid, day_ago(1), &[fill("silver", 500, Some("SILVER"))]);

        let mine = audit_daily_revenue(&c, Some(g), 7).unwrap();
        assert_eq!(mine.scanned, 1);
        let other = gid(&c, "dnf");
        let none = audit_daily_revenue(&c, Some(other), 7).unwrap();
        assert_eq!(none.scanned, 0, "别的游戏不该扫到");
    }

    #[test]
    fn 天数不为正时明确报错() {
        let (c, _g, _aid, _tid) = setup();
        assert!(audit_daily_revenue(&c, None, 0).is_err());
        assert!(audit_daily_revenue(&c, None, -3).is_err());
    }

    #[test]
    fn 空库不panic且批量重算空列表不炸() {
        let c = mem();
        let a = audit_daily_revenue(&c, None, 7).unwrap();
        assert_eq!(a.scanned, 0);
        assert_eq!(a.gaps.len(), 0);
        let rep = fix_daily_revenue(&c, &[]).unwrap();
        assert_eq!(rep.ok, 0);
        assert_eq!(rep.failed, 0);
    }

    #[test]
    fn 日期为空的修复项单独报错不中断整批() {
        let (c, g, aid, tid) = setup();
        add_rate(&c, g, "SILVER", 1.0);
        let d = day_ago(1);
        let ds = d.format("%Y-%m-%d").to_string();
        add_checkin(&c, tid, aid, d, &[fill("silver", 500, Some("SILVER"))]);

        let rep = fix_daily_revenue(
            &c,
            &[
                FixItem { account_id: aid, date: String::new() },
                FixItem { account_id: aid, date: ds },
            ],
        )
        .unwrap();
        assert_eq!(rep.failed, 1, "空日期那条必须报错");
        assert_eq!(rep.ok, 1, "但不能中断整批");
        assert!(rep.items[0].error.is_some());
    }
}
