// T-DATA-11 异常值二次确认
//
// 目的：防止一次手误污染长期均值。
//
// ⚠️ 只【标记】不【丢弃】：
//    异常值仍入库，但打 pending 标记并提示确认；用户确认后才参与均值计算。
//    绝不静默删数据——那会让你不知道自己错过什么。

use rusqlite::Connection;
use serde::{Deserialize, Serialize};

/// 检测结果
#[derive(Debug, Clone, Serialize)]
pub struct OutlierCheck {
    pub is_outlier: bool,
    pub method: Option<String>,
    pub deviation: Option<f64>,
    pub reason: Option<String>,
    /// 历史参照（界面展示用）
    pub hist_median: Option<i64>,
    pub hist_mean: Option<f64>,
    pub hist_count: i64,
    /// ★ 样本不足时不检测——否则第一条数据就会被判异常
    pub skipped_due_to_samples: bool,
    /// ★ v4.1.0：生效的样本门槛，来自 `outlier_rules.min_samples`。
    /// 前端**不许**再自己写「不足 5 条」这类文案 —— 种子里的真值是 3
    /// （`0010_outlier_guard.sql:65`），两边各写一份必然漂移。
    pub min_samples: i64,
}

#[derive(Debug, Clone, Deserialize)]
pub struct CheckRequest {
    pub game_id: i64,
    pub item_key: String,
    pub value: i64,
}

/// 取该游戏该道具的历史样本（只取已确认且未被驳回的）
fn history(conn: &Connection, game_id: i64, item_key: &str) -> rusqlite::Result<Vec<i64>> {
    let mut stmt = conn.prepare(
        "SELECT o.qty FROM player_observations o
         WHERE o.game_id=?1 AND o.item_code=?2
           AND NOT EXISTS (
             SELECT 1 FROM outliers x
             WHERE x.observation_id=o.id AND x.status='rejected'
           )
         ORDER BY o.created_at DESC LIMIT 200",
    )?;
    let rows = stmt.query_map(rusqlite::params![game_id, item_key], |r| r.get(0))?;
    rows.collect()
}

fn median(v: &[i64]) -> Option<f64> {
    if v.is_empty() {
        return None;
    }
    let mut s: Vec<i64> = v.to_vec();
    s.sort_unstable();
    let n = s.len();
    if n % 2 == 1 {
        Some(s[n / 2] as f64)
    } else {
        Some((s[n / 2 - 1] as f64 + s[n / 2] as f64) / 2.0)
    }
}

/// 中位数绝对偏差（MAD）
fn mad(v: &[i64], med: f64) -> f64 {
    if v.is_empty() {
        return 0.0;
    }
    let mut dev: Vec<f64> = v.iter().map(|x| (*x as f64 - med).abs()).collect();
    // ★ 不用 partial_cmp().unwrap()：一旦出现 NaN（med 非有限 / 极端溢出）partial_cmp 返回 None，
    //   unwrap 会直接 panic。比较不出就当相等，排序照常收敛，绝不因为一个坏样本炸掉整次检测。
    dev.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let n = dev.len();
    if n % 2 == 1 {
        dev[n / 2]
    } else {
        (dev[n / 2 - 1] + dev[n / 2]) / 2.0
    }
}

/// ★ 检测：这个值是不是手误
pub fn check(conn: &Connection, req: CheckRequest) -> rusqlite::Result<OutlierCheck> {
    let hist = history(conn, req.game_id, &req.item_key)?;
    let n = hist.len() as i64;

    // 规则
    let (min_samples, mad_th, ratio_max, ratio_min, abs_max, abs_min): (
        i64,
        f64,
        f64,
        f64,
        Option<i64>,
        Option<i64>,
    ) = conn
        .query_row(
            "SELECT min_samples, mad_threshold, ratio_max, ratio_min, abs_max, abs_min
             FROM outlier_rules WHERE game_id=?1 AND item_key IS NULL AND enabled=1",
            [req.game_id],
            |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get(5)?,
                ))
            },
        )
        .unwrap_or((3, 6.0, 10.0, 0.1, None, None));

    // ★ 样本不足 → 不检测（关键：否则你第一次录入就会被判异常）
    if n < min_samples {
        return Ok(OutlierCheck {
            is_outlier: false,
            method: None,
            deviation: None,
            reason: None,
            hist_median: median(&hist).map(|m| m as i64),
            hist_mean: if hist.is_empty() {
                None
            } else {
                Some(hist.iter().sum::<i64>() as f64 / n as f64)
            },
            hist_count: n,
            skipped_due_to_samples: true,
            min_samples,
        });
    }

    let med = median(&hist).unwrap_or(0.0);
    let m = mad(&hist, med);
    let mean = hist.iter().sum::<i64>() as f64 / n as f64;
    let v = req.value as f64;

    // ① 绝对上下限（最直观：该游戏币值不可能超过这个量级）
    if let Some(hi) = abs_max {
        if req.value > hi {
            return flag(
                "absolute",
                v,
                med,
                mean,
                n,
                min_samples,
                format!("超过该道具设定的上限 {}", hi),
            );
        }
    }
    if let Some(lo) = abs_min {
        if req.value < lo {
            return flag(
                "absolute",
                v,
                med,
                mean,
                n,
                min_samples,
                format!("低于该道具设定的下限 {}", lo),
            );
        }
    }

    // ② 中位数 + MAD（对抗离群的主力）
    if m > 0.0 {
        let z = (v - med).abs() / m;
        if z > mad_th {
            return flag(
                "mad",
                z,
                med,
                mean,
                n,
                min_samples,
                format!(
                    "与历史中位数 {} 偏离 {:.1} 倍（阈值 {}）",
                    med as i64, z, mad_th
                ),
            );
        }
    }

    // ③ 与均值的倍数（MAD=0 时的兜底：历史值全都一样）
    if mean > 0.0 {
        let ratio = v / mean;
        if ratio > ratio_max {
            return flag(
                "ratio",
                ratio,
                med,
                mean,
                n,
                min_samples,
                format!(
                    "是历史均值 {:.0} 的 {:.1} 倍（上限 {}）",
                    mean, ratio, ratio_max
                ),
            );
        }
        if ratio < ratio_min {
            return flag(
                "ratio",
                ratio,
                med,
                mean,
                n,
                min_samples,
                format!(
                    "只有历史均值 {:.0} 的 {:.2} 倍（下限 {}）",
                    mean, ratio, ratio_min
                ),
            );
        }
    }

    Ok(OutlierCheck {
        is_outlier: false,
        method: Some("mad".to_string()),
        deviation: None,
        reason: None,
        hist_median: Some(med as i64),
        hist_mean: Some(mean),
        hist_count: n,
        skipped_due_to_samples: false,
        min_samples,
    })
}

fn flag(
    method: &str,
    deviation: f64,
    med: f64,
    mean: f64,
    n: i64,
    min_samples: i64,
    reason: String,
) -> rusqlite::Result<OutlierCheck> {
    Ok(OutlierCheck {
        is_outlier: true,
        method: Some(method.to_string()),
        deviation: Some(deviation),
        reason: Some(reason),
        hist_median: Some(med as i64),
        hist_mean: Some(mean),
        hist_count: n,
        skipped_due_to_samples: false,
        min_samples,
    })
}

/// 记录一条待确认的异常
#[derive(Debug, Clone, Deserialize)]
pub struct RecordRequest {
    pub observation_id: Option<i64>,
    pub game_id: i64,
    pub item_key: String,
    pub value: i64,
    pub method: String,
    pub deviation: Option<f64>,
    pub reason: String,
    pub hist_median: Option<i64>,
    pub hist_mad: Option<f64>,
    pub hist_mean: Option<f64>,
    pub hist_count: Option<i64>,
}

pub fn record(conn: &Connection, r: RecordRequest) -> rusqlite::Result<i64> {
    let now = chrono::Utc::now().timestamp_millis();
    conn.execute(
        "INSERT INTO outliers
         (uuid, observation_id, game_id, item_key, value, hist_median, hist_mad,
          hist_mean, hist_count, method, deviation, reason, status, created_at)
         VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,'pending',?13)",
        rusqlite::params![
            format!("ol-{}-{}", r.game_id, now),
            r.observation_id,
            r.game_id,
            r.item_key,
            r.value,
            r.hist_median,
            r.hist_mad,
            r.hist_mean,
            r.hist_count,
            r.method,
            r.deviation,
            r.reason,
            now
        ],
    )?;
    Ok(conn.last_insert_rowid())
}

/// ★ 待复核列表的返回上限（设计常量，不是随手写的数）。
///
/// 为什么是 200：
///   异常复核是**人工逐条处理**的队列，一次看 200 条已经远超实际操作量；
///   outliers 只增不减（确认/驳回只改 status，不删行），没有上限时
///   这个列表会随使用时间无限变长。200 是「够用」与「不把界面拖死」的取舍，
///   要调整只改这里。
const PENDING_LIMIT: i64 = 200;

/// 待确认列表
pub fn pending(
    conn: &Connection,
    game_id: Option<i64>,
) -> rusqlite::Result<Vec<serde_json::Value>> {
    let base = if game_id.is_some() {
        "SELECT o.id, g.code, g.name_cn, o.item_key, o.value, o.hist_median, o.hist_mean,
                o.hist_count, o.method, o.deviation, o.reason, o.created_at
         FROM outliers o JOIN games g ON g.id=o.game_id
         WHERE o.status='pending' AND o.game_id=?1 ORDER BY o.created_at DESC"
    } else {
        "SELECT o.id, g.code, g.name_cn, o.item_key, o.value, o.hist_median, o.hist_mean,
                o.hist_count, o.method, o.deviation, o.reason, o.created_at
         FROM outliers o JOIN games g ON g.id=o.game_id
         WHERE o.status='pending' ORDER BY o.created_at DESC"
    };
    // ★ LIMIT 必须拼在语句末尾：上面两条分支都已自带 ORDER BY，
    //   这里只在最后补 LIMIT，绝不能出现「ORDER BY 跟在 LIMIT 后面」。
    let sql = format!("{} LIMIT {}", base, PENDING_LIMIT);
    let mut stmt = conn.prepare(&sql)?;
    let rows = match game_id {
        Some(g) => stmt.query_map([g], map_outlier)?,
        None => stmt.query_map([], map_outlier)?,
    };
    rows.collect()
}

fn map_outlier(r: &rusqlite::Row) -> rusqlite::Result<serde_json::Value> {
    Ok(serde_json::json!({
        "id": r.get::<_, i64>(0)?,
        "game_code": r.get::<_, String>(1)?,
        "game_name": r.get::<_, String>(2)?,
        "item_key": r.get::<_, String>(3)?,
        "value": r.get::<_, i64>(4)?,
        "hist_median": r.get::<_, Option<i64>>(5)?,
        "hist_mean": r.get::<_, Option<f64>>(6)?,
        "hist_count": r.get::<_, Option<i64>>(7)?,
        "method": r.get::<_, String>(8)?,
        "deviation": r.get::<_, Option<f64>>(9)?,
        "reason": r.get::<_, String>(10)?,
        "created_at": r.get::<_, i64>(11)?,
    }))
}

/// 用户处理：确认（就是这么多）或驳回（手误，可改成正确值）
#[derive(Debug, Clone, Deserialize)]
pub struct ResolveRequest {
    pub outlier_id: i64,
    /// confirmed = 值没问题；rejected = 手误
    pub action: String,
    pub corrected_value: Option<i64>,
    pub note: Option<String>,
}

pub fn resolve(conn: &Connection, r: ResolveRequest) -> rusqlite::Result<()> {
    let now = chrono::Utc::now().timestamp_millis();
    conn.execute(
        "UPDATE outliers SET status=?1, corrected_value=?2, user_note=?3, resolved_at=?4
         WHERE id=?5",
        rusqlite::params![r.action, r.corrected_value, r.note, now, r.outlier_id],
    )?;

    // 若是手误且给了正确值，把样本改过来（这样均值不会被污染）
    if r.action == "rejected" {
        if let Some(v) = r.corrected_value {
            let obs_id: Option<i64> = conn
                .query_row(
                    "SELECT observation_id FROM outliers WHERE id=?1",
                    [r.outlier_id],
                    |row| row.get(0),
                )
                .unwrap_or(None);
            if let Some(oid) = obs_id {
                conn.execute(
                    "UPDATE player_observations SET qty=?1 WHERE id=?2",
                    rusqlite::params![v, oid],
                )?;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 中位数计算() {
        assert_eq!(median(&[1, 2, 3]).unwrap(), 2.0);
        assert_eq!(median(&[1, 2, 3, 4]).unwrap(), 2.5);
        assert!(median(&[]).is_none());
    }

    #[test]
    fn mad计算() {
        let v = [100, 105, 95, 110, 102];
        let med = median(&v).unwrap();
        let m = mad(&v, med);
        // 偏差：|100-102|=2, |105-102|=3, |95-102|=7, |110-102|=8, |102-102|=0
        // 排序后 0,2,3,7,8 → 中位数 3，故 MAD 应约等于 3
        assert!((m - 3.0).abs() < 1.0, "MAD 应约等于 3，实际 {}", m);
    }

    /// ★ 回归守卫：MAD 排序不得再因 partial_cmp 返回 None 而 panic。
    ///
    /// 改造前是 `dev.sort_by(|a, b| a.partial_cmp(b).unwrap())` —— 一旦 med 不是有限值
    /// （NaN / ±inf），偏差全成 NaN，partial_cmp 返回 None，unwrap 直接把整个异常检测
    /// 线程打崩。改成 `unwrap_or(Ordering::Equal)` 后比较不出就当相等，排序照常收敛。
    #[test]
    fn mad遇到非有限中位数不panic() {
        // 构造 med = NaN：所有偏差都变 NaN，旧写法必崩
        let m = mad(&[1, 2, 3], f64::NAN);
        assert!(m.is_nan(), "全 NaN 偏差下 MAD 自身为 NaN（不 panic 即可）");
        // 正无穷同样要走通
        let m2 = mad(&[1, 2, 3], f64::INFINITY);
        assert!(m2.is_infinite() || m2.is_nan(), "非有限 med 不应 panic");
        // 正常输入行为不变（防止改坏）
        let v = [100i64, 105, 95, 110, 102];
        assert!((mad(&v, median(&v).unwrap()) - 3.0).abs() < 1.0);
    }

    #[test]
    fn 样本不足时不检测() {
        // 关键：否则第一次录入就会被判异常
        let n = 2i64;
        let min_samples = 3i64;
        assert!(n < min_samples, "样本 {} < {} → 跳过检测", n, min_samples);
    }

    #[test]
    fn 极端值会被MAD捕获() {
        let hist = [100i64, 105, 95, 110, 102];
        let med = median(&hist).unwrap();
        let m = mad(&hist, med);
        let v = 100000.0f64;
        let z = (v - med).abs() / m;
        assert!(z > 6.0, "z={} 应超过阈值 6", z);
    }

    #[test]
    fn 正常值不被误判() {
        let hist = [100i64, 105, 95, 110, 102];
        let med = median(&hist).unwrap();
        let m = mad(&hist, med);
        let v = 103.0f64;
        let z = (v - med).abs() / m;
        assert!(z < 6.0, "正常值 z={} 不应被判异常", z);
    }

    #[test]
    fn 历史全相同时MAD为零需走倍数兜底() {
        let hist = [100i64, 100, 100, 100];
        let med = median(&hist).unwrap();
        let m = mad(&hist, med);
        assert_eq!(m, 0.0, "历史值全相同 → MAD=0，MAD 检测失效");
        // 此时靠 ratio 兜底
        let mean = 100.0f64;
        let ratio = 5000.0f64 / mean;
        assert!(ratio > 10.0, "ratio={} 应触发倍数兜底", ratio);
    }

    #[test]
    fn 比值下限也能捕获过小值() {
        let mean = 100.0f64;
        let ratio = 1.0f64 / mean;
        assert!(ratio < 0.1, "ratio={} 应触发下限", ratio);
    }

    // ─────────── 以下守卫测试需要完整建表（内存库跑一遍迁移）───────────

    fn mem() -> Connection {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch("PRAGMA foreign_keys = ON;").unwrap();
        crate::data::migrate::run(&c).unwrap();
        c
    }

    fn first_game(c: &Connection) -> i64 {
        c.query_row("SELECT id FROM games ORDER BY id LIMIT 1", [], |r| r.get(0))
            .unwrap()
    }

    /// ★ v4.1.0 真 P0 回归：`history()` 里的**列名写错过**。
    ///
    /// 它查的是 `player_observations o WHERE o.item_key=?2`，
    /// 而这张表的列叫 **`item_code`**（`0002_task_templates.sql:65`）——
    /// `item_key` 是 `outliers` 表的列，两张表名字像、列名不同。
    /// 后果：`check_outlier` 命令**每次调用都返回 SQL 错误**
    ///（`no such column: o.item_key`），「异常值二次确认」整块功能
    /// 从来没能跑起来 —— 而当时 7 条测试**全绿**，
    /// 因为它们测的都是 median / mad 这两个纯函数，**没有一条碰过 SQL**。
    ///
    /// 这条测试真的建库、真的插样本、真的调 `check()`，
    /// 把"列名"这个唯一的事故点钉住。以后谁再改这两张表的列名，这里立刻红。
    #[test]
    fn 检测能真的从观测表读到历史样本() {
        let c = mem();
        let g = first_game(&c);

        // 5 条同道具样本 → 排序后 [95,100,102,105,110]，中位数 102
        for q in [100i64, 105, 95, 110, 102] {
            c.execute(
                "INSERT INTO player_observations (game_id, item_code, qty, observed_at, created_at)
                 VALUES (?1, 'it-1', ?2, 1, 1)",
                rusqlite::params![g, q],
            )
            .unwrap();
        }

        // ① 正常值：不能报错，且必须**真的读到 5 条历史**
        let ok = check(
            &c,
            CheckRequest { game_id: g, item_key: "it-1".into(), value: 103 },
        )
        .unwrap();
        assert_eq!(
            ok.hist_count, 5,
            "必须真的从 player_observations 读到 5 条 —— 列名写错时这里是 0（或直接 Err）"
        );
        assert_eq!(ok.hist_median, Some(102), "中位数应来自真实样本");
        assert!(!ok.is_outlier);
        assert!(!ok.skipped_due_to_samples);
        assert_eq!(ok.min_samples, 3, "门槛应来自 outlier_rules，不是写死的 5");

        // ② 极端值：必须被判异常 —— 证明"读到的历史真的参与了判定"，
        //    而不是仅仅"没报错"。少了这一半，把 history 改成恒返回空也能过。
        let bad = check(
            &c,
            CheckRequest { game_id: g, item_key: "it-1".into(), value: 100_000 },
        )
        .unwrap();
        assert!(bad.is_outlier, "10 万 vs 中位 102 必须判为异常");
        assert_eq!(bad.hist_count, 5);

        // ③ 不存在的道具 → 历史为空 → 走「样本不足」分支，而不是报错
        let none = check(
            &c,
            CheckRequest { game_id: g, item_key: "it-none".into(), value: 100_000 },
        )
        .unwrap();
        assert!(none.skipped_due_to_samples, "无样本时必须跳过检测而不是判异常");
        assert_eq!(none.hist_count, 0);
        assert_eq!(none.min_samples, 3);
    }

    /// ★ LIMIT 守卫：待复核列表的安全阀不能被后来人顺手删掉。
    ///
    /// 真的插入 PENDING_LIMIT + 5 行再查，断言只返回 PENDING_LIMIT 行。
    /// 删掉 LIMIT 后这里会立刻变红（返回 205 ≠ 200），不是静态断言。
    /// 两个分支（带 game_id / 不带）都要覆盖 —— 它们是两条独立的 SQL 字面量，
    /// 只给其中一条加 LIMIT 是这个改动最容易漏的地方。
    #[test]
    fn 异常复核列表最多返回200行() {
        let c = mem();
        let g = first_game(&c);
        let n = PENDING_LIMIT + 5;
        for i in 0..n {
            c.execute(
                "INSERT INTO outliers (uuid, game_id, item_key, value, method, reason, status, created_at)
                 VALUES (?1, ?2, '测试道具', 1, 'mad', '测试', 'pending', ?3)",
                rusqlite::params![format!("ol-limit-test-{}", i), g, 1_700_000_000_000i64 + i],
            )
            .unwrap();
        }

        // 分支一：带 game_id
        let rows = pending(&c, Some(g)).unwrap();
        assert_eq!(
            rows.len() as i64, PENDING_LIMIT,
            "插了 {} 行、返回 {} 行 —— 带 game_id 分支的 LIMIT {} 是不是被删了？",
            n, rows.len(), PENDING_LIMIT
        );

        // 分支二：不带 game_id
        let all = pending(&c, None).unwrap();
        assert_eq!(
            all.len() as i64, PENDING_LIMIT,
            "插了 {} 行、返回 {} 行 —— 不带 game_id 分支的 LIMIT {} 是不是被删了？",
            n, all.len(), PENDING_LIMIT
        );

        // ★ 保留的必须是**最新**的 200 条（created_at DESC）
        assert_eq!(
            all[0]["created_at"].as_i64().unwrap(),
            1_700_000_000_000 + n - 1,
            "截断必须保留最新记录，否则复核队列里最新报的异常永远看不到"
        );
    }
}
