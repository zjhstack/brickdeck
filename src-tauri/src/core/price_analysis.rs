// v3 Phase1 残余：跨区比价 + 涨跌告警
// 数据全部来自 price_records（手工物价台账：item_code / server_name / price / observed_at）。
// 纯只读聚合，不抓取、不写游戏内存。
use rusqlite::Connection;
use serde::Serialize;
use std::collections::BTreeMap;

/// ★ 单次分析的扫描上限（设计常量，不是随手写的数）。
///
/// 为什么是 500：
///   price_records 是**手工录入**的台账，正常规模在几百行以内；
///   跨区比价与涨跌告警都需要把整段历史读进内存再聚合，属于典型的
///   「一次性全表扫描」。没有上限时，一张只增不减的表会让这两个页面
///   随着使用时间越来越慢。500 是「够覆盖真实使用」与「扫描量可控」
///   之间的取舍；真要调整，改这一个常量即可。
const LIST_LIMIT: i64 = 500;

#[derive(Debug, Clone, Serialize)]
pub struct ServerPrice {
    pub server_name: Option<String>,
    pub price: i64,
    pub observed_at: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct CrossRow {
    pub item_code: String,
    pub item_name: String,
    pub unit: Option<String>,
    pub servers: Vec<ServerPrice>,
    pub min_price: i64,
    pub max_price: i64,
    pub spread_pct: i64,
}

/// 跨区比价：同一物品在 ≥2 个区服有记录时，列出各区服最新价与价差百分比。
pub fn cross_region_prices(conn: &Connection, game_id: i64) -> Result<Vec<CrossRow>, String> {
    // ★ LIMIT 的排序键必须与「截掉谁」的取舍一致：
    //   按 observed_at DESC 取**最近** LIST_LIMIT 条观测，
    //   而不是按 item_code 取「字母序靠前的那几个物品」——
    //   后者会让字母序靠后的物品整类从比价结果里消失，是静默的数据丢失。
    //   下面的聚合结果按 item_code（BTreeMap）输出，故扫描行序不影响返回值。
    //   ⚠️ LIMIT 必须留在语句末尾，后面不能再接 ORDER BY。
    let sql = format!(
        "SELECT item_code, item_name, unit, server_name, price, observed_at
             FROM price_records WHERE game_id=?1 ORDER BY observed_at DESC, id DESC LIMIT {}",
        LIST_LIMIT
    );
    let mut stmt = conn.prepare(&sql).map_err(|e| e.to_string())?;
    let rows: Vec<(String, String, Option<String>, Option<String>, i64, i64)> = stmt
        .query_map(rusqlite::params![game_id], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, Option<String>>(2)?,
                r.get::<_, Option<String>>(3)?,
                r.get::<_, i64>(4)?,
                r.get::<_, i64>(5)?,
            ))
        })
        .map_err(|e| e.to_string())?
        .filter_map(Result::ok)
        .collect();

    #[derive(Default)]
    struct Agg {
        name: String,
        unit: Option<String>,
        recs: Vec<(Option<String>, i64, i64)>,
    }
    let mut map: BTreeMap<String, Agg> = BTreeMap::new();
    for (code, name, unit, srv, price, obs) in rows {
        let a = map.entry(code).or_default();
        a.name = name;
        a.unit = unit;
        a.recs.push((srv, price, obs));
    }

    let mut out: Vec<CrossRow> = Vec::new();
    for (code, a) in map {
        // 每个区服取最新一条
        let mut by_server: BTreeMap<Option<String>, (i64, i64)> = BTreeMap::new();
        for (srv, price, obs) in &a.recs {
            match by_server.get(srv) {
                Some((_, old_obs)) if *old_obs >= *obs => {}
                _ => {
                    by_server.insert(srv.clone(), (*price, *obs));
                }
            }
        }
        if by_server.len() < 2 {
            continue; // 单一区服无"比价"意义
        }
        let prices: Vec<i64> = by_server.values().map(|(p, _)| *p).collect();
        let min = *prices.iter().min().unwrap();
        let max = *prices.iter().max().unwrap();
        let spread = if min > 0 { ((max - min) * 100 / min) as i64 } else { 0 };
        let servers: Vec<ServerPrice> = by_server
            .into_iter()
            .map(|(s, (p, o))| ServerPrice { server_name: s, price: p, observed_at: o })
            .collect();
        out.push(CrossRow {
            item_code: code,
            item_name: a.name,
            unit: a.unit,
            servers,
            min_price: min,
            max_price: max,
            spread_pct: spread,
        });
    }
    Ok(out)
}

#[derive(Debug, Clone, Serialize)]
pub struct PriceAlert {
    pub item_code: String,
    pub item_name: String,
    pub server_name: Option<String>,
    pub old_price: i64,
    pub new_price: i64,
    pub pct: i64,
    pub direction: String,
}

/// ★ v4.45.0：告警**能不能算**的判据。
///
/// 为什么需要：`price_alerts` 对"没有任何可比数据"和"价格平稳"返回**同一个空数组** ——
/// `hist.len() < 2` 时直接 `continue`，0 条价格记录和真的没波动走的是同一条路。
/// 前端拿空数组只能显示「近期价格波动未超阈值」，
/// 而真库 `price_records` 实测 **0 条** —— 界面在说"未超阈值"，
/// 实际是**从来没记录过价格、根本没得比**（§8.7 空真陈述）。
///
/// 现在把"有几组数据真的能比"算出来交给前端自己决定口径。
#[derive(Debug, Clone, Serialize)]
pub struct PriceAlertBasis {
    /// price_records 里该游戏的记录条数
    pub total_records: i64,
    /// 其中"同一物品同一区服至少有 2 条"的可比对组数 —— 告警的**真实分母**
    pub comparable_groups: i64,
    /// total_records == 0 → 一条价都没录过
    pub no_records: bool,
    /// comparable_groups == 0 但有记录 → 录了价但每样只有一条，比不了
    pub not_comparable: bool,
}

pub fn price_alert_basis(conn: &Connection, game_id: i64) -> Result<PriceAlertBasis, String> {
    let total_records: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM price_records WHERE game_id=?1",
            rusqlite::params![game_id],
            |r| r.get(0),
        )
        .unwrap_or(0);

    // ★ 口径必须与 price_alerts 完全一致：同一 (item_code, server_name) 至少 2 条。
    //   两边算法不一样的话，前端会显示"没有可比数据"但列表里其实有告警。
    let comparable_groups: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM (
                 SELECT item_code, server_name FROM price_records
                  WHERE game_id=?1
                  GROUP BY item_code, server_name HAVING COUNT(*) >= 2
             )",
            rusqlite::params![game_id],
            |r| r.get(0),
        )
        .unwrap_or(0);

    Ok(PriceAlertBasis {
        no_records: total_records == 0,
        not_comparable: total_records > 0 && comparable_groups == 0,
        total_records,
        comparable_groups,
    })
}

/// 涨跌告警：同一物品同一区服最近两条记录的价格变化超过阈值（默认 10%）即告警。
pub fn price_alerts(conn: &Connection, game_id: i64, threshold_pct: i64) -> Result<Vec<PriceAlert>, String> {
    // ★ 同 cross_region_prices：排序键选 observed_at DESC（保留最近的观测），
    //   而不是 item_code / server_name（那只会保留字母序靠前的物品）。
    //   告警只需要每个 (物品, 区服) 的最近两条，取最近的观测覆盖度最高。
    let sql = format!(
        "SELECT item_code, item_name, server_name, price, observed_at
             FROM price_records WHERE game_id=?1 ORDER BY observed_at DESC, id DESC LIMIT {}",
        LIST_LIMIT
    );
    let mut stmt = conn.prepare(&sql).map_err(|e| e.to_string())?;
    let rows: Vec<(String, String, Option<String>, i64, i64)> = stmt
        .query_map(rusqlite::params![game_id], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, Option<String>>(2)?,
                r.get::<_, i64>(3)?,
                r.get::<_, i64>(4)?,
            ))
        })
        .map_err(|e| e.to_string())?
        .filter_map(Result::ok)
        .collect();

    // key=(item_code, server_name) -> 观察记录(price, observed_at)，保持降序
    let mut map: BTreeMap<(String, Option<String>), Vec<(i64, i64)>> = BTreeMap::new();
    let mut names: BTreeMap<String, String> = BTreeMap::new();
    for (code, name, srv, price, obs) in rows {
        names.insert(code.clone(), name);
        map.entry((code, srv)).or_default().push((price, obs));
    }

    let mut out: Vec<PriceAlert> = Vec::new();
    for ((code, srv), mut hist) in map {
        if hist.len() < 2 {
            continue;
        }
        hist.sort_by(|a, b| b.1.cmp(&a.1)); // 确保降序：最新在 [0]
        let new_p = hist[0].0;
        let old_p = hist[1].0;
        if old_p == 0 {
            continue;
        }
        let pct = ((new_p - old_p) * 100 / old_p) as i64;
        if pct.abs() < threshold_pct {
            continue;
        }
        out.push(PriceAlert {
            item_code: code.clone(),
            item_name: names.get(&code).cloned().unwrap_or_default(),
            server_name: srv,
            old_price: old_p,
            new_price: new_p,
            pct,
            direction: if pct >= 0 { "up".into() } else { "down".into() },
        });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::migrate;
    use rusqlite::Connection;

    fn mem() -> Connection {
        let c = Connection::open_in_memory().unwrap();
        migrate::run(&c).unwrap();
        c
    }

    fn game(c: &Connection) -> i64 {
        c.query_row("SELECT id FROM games LIMIT 1", [], |r| r.get(0))
            .unwrap()
    }

    fn add_price(c: &Connection, gid: i64, code: &str, srv: Option<&str>, price: i64, at: i64) {
        c.execute(
            "INSERT INTO price_records (game_id, item_code, item_name, price, server_name, observed_at, created_at)
             VALUES (?1,?2,?3,?4,?5,?6,?6)",
            rusqlite::params![gid, code, code, price, srv, at],
        )
        .unwrap();
    }

    // ────────────────────────────────────────────────────────────
    // ★ v4.45.0：空数组必须能区分「没得比」与「没波动」
    //
    //   真库实测：price_records = **0 条** —— 界面却显示
    //   「近期价格波动未超阈值」，读起来像"检查过了、没波动"，
    //   实际是**一条价都没录过、根本比不了**。
    //
    //   根因：`price_alerts` 对 `hist.len() < 2` 直接 continue，
    //   于是「0 条数据」与「有数据但平稳」返回**同一个空数组**。
    // ────────────────────────────────────────────────────────────

    #[test]
    fn 一条价都没录过时如实说没得比() {
        let c = mem();
        c.execute("DELETE FROM price_records", []).unwrap();
        let gid = game(&c);

        let b = price_alert_basis(&c, gid).unwrap();
        assert_eq!(b.total_records, 0);
        assert!(b.no_records, "0 条记录必须报 no_records");
        assert!(!b.not_comparable, "没记录时不该再说\"不可比\"，那是另一个状态");

        // 关键守卫：告警列表此时也必须是空的 —— 两者一致才说明 basis 有意义
        let alerts = price_alerts(&c, gid, 10).unwrap();
        assert!(alerts.is_empty(), "没数据时不该凭空冒出告警");
    }

    #[test]
    fn 录了价但每样只有一条时如实说不可比() {
        let c = mem();
        c.execute("DELETE FROM price_records", []).unwrap();
        let gid = game(&c);
        // 两个物品各 1 条 —— 有数据，但没有任何物品有"前后两条"可比
        add_price(&c, gid, "silver", None, 100, 1000);
        add_price(&c, gid, "gold", None, 200, 2000);

        let b = price_alert_basis(&c, gid).unwrap();
        assert_eq!(b.total_records, 2, "有记录");
        assert!(!b.no_records, "不能说没记录");
        assert!(b.not_comparable, "每样只有 1 条 → 不可比");
        assert_eq!(b.comparable_groups, 0);
    }

    #[test]
    fn 有可比数据时口径与告警列表一致() {
        let c = mem();
        c.execute("DELETE FROM price_records", []).unwrap();
        let gid = game(&c);
        // 同一物品同区服两条，涨 50% → 在 10% 阈值下必然出告警
        add_price(&c, gid, "silver", Some("一区"), 100, 1000);
        add_price(&c, gid, "silver", Some("一区"), 150, 2000);

        let b = price_alert_basis(&c, gid).unwrap();
        assert_eq!(b.comparable_groups, 1, "1 组可比");
        assert!(!b.not_comparable && !b.no_records);

        let alerts = price_alerts(&c, gid, 10).unwrap();
        assert!(!alerts.is_empty(), "有可比数据且波动 50% → 应有告警");
    }

    /// ★ 这条是整个修复的根据：**basis 的口径必须和 price_alerts 完全一致**。
    /// 两边算法不一样的话，前端会显示"没有可比数据"但列表里其实有告警。
    #[test]
    fn basis口径与告警列表必须一致() {
        // 造 4 组：1 组有 3 条（可比且波动）、1 组 1 条（不可比）、2 组各 2 条（可比但平稳）
        // 计数：3 + 1 + 2 + 2 = 8 条
        let c = mem();
        c.execute("DELETE FROM price_records", []).unwrap();
        let gid = game(&c);
        add_price(&c, gid, "a", Some("1服"), 100, 1000);
        add_price(&c, gid, "a", Some("1服"), 120, 2000);
        add_price(&c, gid, "a", Some("1服"), 200, 3000); // 3 条，波动大
        add_price(&c, gid, "b", Some("1服"), 100, 1000); // 孤条
        add_price(&c, gid, "c", Some("1服"), 100, 1000);
        add_price(&c, gid, "c", Some("1服"), 101, 2000); // 平稳
        add_price(&c, gid, "d", Some("1服"), 100, 1000);
        add_price(&c, gid, "d", Some("1服"), 100, 2000); // 平稳

        let b = price_alert_basis(&c, gid).unwrap();
        assert_eq!(b.total_records, 8, "3+1+2+2");
        assert_eq!(b.comparable_groups, 3, "a / c / d 三组有 ≥2 条");

        // 口径一致性的实质：comparable_groups > 0 时，告警数可以为 0（都平稳）
        // 但"不可比"绝不等于"没告警"
        let alerts = price_alerts(&c, gid, 10).unwrap();
        assert!(!b.not_comparable);
        assert!(
            !alerts.is_empty(),
            "a 组从 100 涨到 200 必然超 10% 阈值，若为空说明两边口径脱节"
        );
    }
}
