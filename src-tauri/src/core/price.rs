// 物价台账
//
// ⚠️ 只做手工记录。不自动抓价 —— 爬第三方站有法律风险，读游戏违反红线 R1，
//    两条路都不走。你在游戏里看到什么价就记什么价。
//
// ★ 为什么需要：
//   收益 = 产出 × 单价 − 成本。同一个材料赛季初和赛季末能差几倍，
//   "什么时候出货、什么时候囤"靠的是价格走势，不是单次记忆。
//
// ★ 一个刻意的设计：observed_at 与 created_at 分开。
//   你可能今天才把上周看到的价格补录进来 —— 那时"记录时间"是今天，
//   但"观察时间"是上周。混为一谈会让走势图整体右移，读出错误的趋势。

use rusqlite::Connection;
use serde::{Deserialize, Serialize};

/// ★ 单物品价格历史的返回上限（设计常量，不是随手写的数）。
///
/// 为什么是 500：
///   物价是**手工录入**的，同一个物品在同一个游戏里的观察记录，
///   正常量级是几十条；就算跨多个区服、连记两个赛季，500 也远远够用。
///   这个数存在的意义不是「少查一点」，而是**防止一张只增不减的表
///   在长期使用后把查询 + 序列化 + 前端渲染一起拖死**。
///   真需要突破 500 的那天，改这一个常量即可 —— 不要在代码里散落魔法数字。
const LIST_LIMIT: i64 = 500;

#[derive(Debug, Clone, Serialize)]
pub struct PriceRow {
    pub id: i64,
    pub game_id: i64,
    pub item_code: String,
    pub item_name: String,
    pub price: i64,
    pub unit: Option<String>,
    pub server_name: Option<String>,
    pub note: Option<String>,
    pub observed_at: i64,
    /// 相比上一次记录的变化百分比；首次记录为 None
    pub change_pct: Option<f64>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct AddPrice {
    pub game_id: i64,
    pub item_code: String,
    pub item_name: String,
    pub price: i64,
    pub unit: Option<String>,
    pub server_name: Option<String>,
    pub note: Option<String>,
    /// 不传则用当前时间
    pub observed_at: Option<i64>,
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// 列出某物品的价格历史（时间正序），并算出每次相比上一次的变化百分比
pub fn list_prices(
    conn: &Connection,
    game_id: i64,
    item_code: &str,
) -> Result<Vec<PriceRow>, String> {
    // ★ LIMIT 必须配「最新优先」的排序，顺序不能反：
    //   若直接在原来的 ASC 后面加 LIMIT，被截掉的是**最新**的记录 ——
    //   等于行情图记满 500 条之后就再也不动了（历史全在、最新全丢）。
    //   所以先按 observed_at DESC 取最近的 LIST_LIMIT 条，再翻回正序输出，
    //   外层 ORDER BY 与改动前完全一致，调用方看到的仍是时间正序。
    //   ⚠️ LIMIT 在内层子查询里，外层后面只剩 ORDER BY，不会出现
    //      「ORDER BY 跟在 LIMIT 后面」这种非法顺序。
    let sql = format!(
        "SELECT id, game_id, item_code, item_name, price, unit, server_name, note, observed_at
           FROM (SELECT id, game_id, item_code, item_name, price, unit, server_name, note, observed_at
                   FROM price_records
                  WHERE game_id = ?1 AND item_code = ?2
                  ORDER BY observed_at DESC, id DESC
                  LIMIT {})
          ORDER BY observed_at ASC, id ASC",
        LIST_LIMIT
    );
    let mut st = conn.prepare(&sql).map_err(|e| e.to_string())?;

    let raw: Vec<(
        i64,
        i64,
        String,
        String,
        i64,
        Option<String>,
        Option<String>,
        Option<String>,
        i64,
    )> = st
        .query_map(rusqlite::params![game_id, item_code], |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get(2)?,
                r.get(3)?,
                r.get(4)?,
                r.get(5)?,
                r.get(6)?,
                r.get(7)?,
                r.get(8)?,
            ))
        })
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;

    let mut out = Vec::with_capacity(raw.len());
    let mut prev: Option<i64> = None;
    for r in raw {
        // ★ 上次价格为 0 时算不出百分比（除零），返回 None 而不是 inf/NaN
        let pct = match prev {
            Some(p) if p > 0 => Some((r.4 - p) as f64 / p as f64 * 100.0),
            _ => None,
        };
        out.push(PriceRow {
            id: r.0,
            game_id: r.1,
            item_code: r.2,
            item_name: r.3,
            price: r.4,
            unit: r.5,
            server_name: r.6,
            note: r.7,
            observed_at: r.8,
            change_pct: pct,
        });
        prev = Some(r.4);
    }
    Ok(out)
}

/// ★ v4.26.0 A2：取某物品**最新**一条物价。
///
/// 为什么需要它：
///   A2 要回答「宝图这类没有通货编号的产出，值多少钱」。
///   答案只能来自物价台账（用户自己录的单价），而折算只需要**最新**那一条 ——
///   没有它，收益汇总里那堆非通货产出就永远是"只能按数量记"。
///
/// ★ 命中顺序：先按**规范编号**查，查不到再按原始传入值查。
///   老数据里的 `item_code` 是直接写的中文名（A1 之前的历史），
///   两条路都试一遍才不会让"用户明明录过价、系统却说没录"。
///
/// ⚠️ 返回 `None` = 没录过价。这是**数据状态**不是错误，调用方必须留空而不是填 0。
pub fn latest_price(
    conn: &Connection,
    game_id: i64,
    item_code: &str,
) -> Result<Option<PriceRow>, String> {
    let row = conn
        .query_row(
            "SELECT id, game_id, item_code, item_name, price, unit, server_name, note, observed_at
               FROM price_records
              WHERE game_id=?1 AND item_code=?2
              ORDER BY observed_at DESC, id DESC
              LIMIT 1",
            rusqlite::params![game_id, item_code],
            |r| {
                Ok(PriceRow {
                    id: r.get(0)?,
                    game_id: r.get(1)?,
                    item_code: r.get(2)?,
                    item_name: r.get(3)?,
                    price: r.get(4)?,
                    unit: r.get(5)?,
                    server_name: r.get(6)?,
                    note: r.get(7)?,
                    observed_at: r.get(8)?,
                    // ★ 单条记录没有"上一次"可比，change_pct 一律 None
                    change_pct: None,
                })
            },
        )
        .ok();
    Ok(row)
}

/// ★ v4.26.0 A2：物价台账的「候选道具」清单（给录入下拉用）。
///
/// 为什么要它：
///   录入框是自由文本时，用户今天写「宝图」、明天写「藏宝图」，物价就又碎片化了 ——
///   这正是 A1 要根治的那类问题在物价台账里的翻版。
///   所以下拉只给**编号表里登记过的规范编号**，选中即写入 `code`，不再是自由文本。
///
/// ★ 未登记在编号表里的历史物价怎么办：
///   它们照常显示在 `list_price_items` 里（不清、不丢），只是不在候选下拉中 ——
///   "老数据能查到"与"新数据不碎片化"两件事都要成立。
#[derive(Debug, Clone, Serialize)]
pub struct PriceCatalogItem {
    /// 规范编号（写入 price_records.item_code 的值）
    pub code: String,
    pub name_cn: String,
    pub category: Option<String>,
    /// ★ 事实断言：能否折成钱。false 时界面要明说"登记为不可折钱"
    pub priceable: bool,
    pub is_currency: bool,
    /// ★ v4.67.0：默认参考单价（游戏币/个）。**不是价格真源** ——
    ///   只供界面把录入框预填上，用户确认后落进 price_records。
    pub default_unit_price: Option<i64>,
    pub note: Option<String>,
    /// 已录的最新单价（没有 = None）
    pub latest_price: Option<i64>,
    /// 已录条数
    pub price_count: i64,
    /// 最近一次观察时间
    pub last_at: Option<i64>,
}

pub fn price_catalog(conn: &Connection, game_id: i64) -> Result<Vec<PriceCatalogItem>, String> {
    let game_code: Option<String> = conn
        .query_row("SELECT code FROM games WHERE id=?1", [game_id], |r| r.get(0))
        .ok();
    let game_code = match game_code {
        Some(c) => c,
        // 游戏不存在 → 空清单而不是报错（界面会显示"先选一款游戏"）
        None => return Ok(Vec::new()),
    };

    let mut st = conn
        .prepare(
            "SELECT code, name_cn, category, is_currency, priceable, default_unit_price, note
               FROM item_registry WHERE game_code=?1
              ORDER BY priceable DESC, category, code",
        )
        .map_err(|e| e.to_string())?;
    let rows: Vec<(String, String, Option<String>, i64, i64, Option<i64>, Option<String>)> = st
        .query_map([&game_code], |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get(2)?,
                r.get(3)?,
                r.get(4)?,
                r.get(5)?,
                r.get(6)?,
            ))
        })
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;

    let mut out = Vec::with_capacity(rows.len());
    for (code, name_cn, category, is_currency, priceable, default_unit_price, note) in rows {
        let (latest, n, last_at): (Option<i64>, i64, Option<i64>) = conn
            // ★ 最新价必须用子查询单独取：把 `price` 裸列和 COUNT(*) 混在一条聚合查询里，
            //   SQLite 挑哪一行的 price 是**未定义**的（ORDER BY 对它不保证生效），
            //   结果就是"最新价"可能取到任意一条历史价。分开写才是确定的。
            .query_row(
                "SELECT (SELECT price FROM price_records p2
                           WHERE p2.game_id=?1 AND p2.item_code=?2
                           ORDER BY p2.observed_at DESC, p2.id DESC LIMIT 1),
                        COUNT(*), MAX(observed_at)
                   FROM price_records WHERE game_id=?1 AND item_code=?2",
                rusqlite::params![game_id, code],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .unwrap_or((None, 0, None));
        out.push(PriceCatalogItem {
            code,
            name_cn,
            category,
            priceable: priceable != 0,
            is_currency: is_currency != 0,
            default_unit_price,
            note,
            latest_price: latest,
            price_count: n,
            last_at,
        });
    }
    Ok(out)
}

/// ★ v4.26.0 A2：按「规范编号优先、原名兜底」取最新物价。
///
/// `canonical` 是 A1 编号表解析出来的规范编号（如 `baotu`），
/// `raw` 是任务数据里的原始写法（如「宝图」）。
/// 老库里的物价记录两种写法都可能存在，所以都查。
pub fn latest_price_any(
    conn: &Connection,
    game_id: i64,
    canonical: &str,
    raw: &str,
) -> Result<Option<PriceRow>, String> {
    if let Some(p) = latest_price(conn, game_id, canonical)? {
        return Ok(Some(p));
    }
    if raw != canonical {
        return latest_price(conn, game_id, raw);
    }
    Ok(None)
}

/// 某游戏已记录的全部物品（去重，带最新价与记录条数）
pub fn list_price_items(conn: &Connection, game_id: i64) -> Result<Vec<serde_json::Value>, String> {
    let mut st = conn
        .prepare(
            "SELECT item_code, item_name,
                    (SELECT price FROM price_records p2
                      WHERE p2.game_id = p1.game_id AND p2.item_code = p1.item_code
                      ORDER BY p2.observed_at DESC, p2.id DESC LIMIT 1) AS latest,
                    COUNT(*) AS n,
                    MAX(observed_at) AS last_at
               FROM price_records p1
              WHERE game_id = ?1
              GROUP BY item_code, item_name
              ORDER BY last_at DESC",
        )
        .map_err(|e| e.to_string())?;

    let rows = st
        .query_map(rusqlite::params![game_id], |r| {
            Ok(serde_json::json!({
                "item_code": r.get::<_, String>(0)?,
                "item_name": r.get::<_, String>(1)?,
                "latest_price": r.get::<_, i64>(2)?,
                "count": r.get::<_, i64>(3)?,
                "last_at": r.get::<_, i64>(4)?,
            }))
        })
        .map_err(|e| e.to_string())?;

    rows.collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())
}

pub fn add_price(conn: &Connection, req: &AddPrice) -> Result<i64, String> {
    let ts = now_ms();
    let code = req.item_code.trim();
    let name = req.item_name.trim();
    if code.is_empty() || name.is_empty() {
        return Err("物品名不能为空".to_string());
    }
    if req.price < 0 {
        return Err("价格不能为负".to_string());
    }
    let observed = req.observed_at.unwrap_or(ts);

    conn.execute(
        "INSERT INTO price_records
             (game_id, item_code, item_name, price, unit, server_name, note, observed_at, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
        rusqlite::params![
            req.game_id, code, name, req.price, req.unit,
            req.server_name, req.note, observed, ts
        ],
    )
    .map_err(|e| e.to_string())?;
    Ok(conn.last_insert_rowid())
}

pub fn delete_price(conn: &Connection, id: i64) -> Result<(), String> {
    conn.execute(
        "DELETE FROM price_records WHERE id = ?1",
        rusqlite::params![id],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

/// 更新一条物价记录的可编辑字段（价格 / 备注 / 观察时间）。
///
/// ★ 与 add_price 的分工：物价的正常姿势是"追加一条新观测"（走势图才有数据点），
///   但录错时用户要能就地改正某一条，而不是只能再录一条把错的顶下去。
#[derive(Debug, Clone, Deserialize)]
pub struct UpdatePrice {
    pub price: Option<i64>,
    pub note: Option<String>,
    pub observed_at: Option<i64>,
}

pub fn update_price(conn: &Connection, id: i64, req: &UpdatePrice) -> Result<(), String> {
    if req.price.is_none() && req.note.is_none() && req.observed_at.is_none() {
        return Err("没有要更新的字段".to_string());
    }
    if let Some(p) = req.price {
        if p < 0 {
            return Err("价格不能为负".to_string());
        }
    }
    let mut sets: Vec<&str> = Vec::new();
    let mut vals: Vec<rusqlite::types::Value> = Vec::new();
    if let Some(p) = req.price {
        sets.push("price = ?");
        vals.push(rusqlite::types::Value::Integer(p));
    }
    if let Some(ref n) = req.note {
        sets.push("note = ?");
        vals.push(rusqlite::types::Value::Text(n.clone()));
    }
    if let Some(t) = req.observed_at {
        sets.push("observed_at = ?");
        vals.push(rusqlite::types::Value::Integer(t));
    }
    vals.push(rusqlite::types::Value::Integer(id));
    let sql = format!("UPDATE price_records SET {} WHERE id = ?", sets.join(", "));
    let changed = conn
        .execute(&sql, rusqlite::params_from_iter(vals))
        .map_err(|e| e.to_string())?;
    if changed == 0 {
        return Err(format!("物价记录不存在（id={id}）"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 改价能落库、读回来是新值；负价 / 空更新 / 不存在 id 都报错。
    #[test]
    fn 改价落库且非法输入报错() {
        let c = mem();
        let g = first_game(&c);
        let id = add_price(
            &c,
            &AddPrice {
                game_id: g,
                item_code: "EDIT_ME".into(),
                item_name: "改价".into(),
                price: 100,
                unit: None,
                server_name: None,
                note: None,
                observed_at: Some(1_700_000_000_000),
            },
        )
        .unwrap();
        update_price(&c, id, &UpdatePrice { price: Some(250), note: Some("修正".into()), observed_at: None }).unwrap();
        let rows = list_prices(&c, g, "EDIT_ME").unwrap();
        let r = rows.iter().find(|r| r.id == id).unwrap();
        assert_eq!(r.price, 250);
        assert_eq!(r.note.as_deref(), Some("修正"));

        assert!(update_price(&c, id, &UpdatePrice { price: Some(-1), note: None, observed_at: None }).is_err(), "负价必须报错");
        assert!(update_price(&c, id, &UpdatePrice { price: None, note: None, observed_at: None }).is_err(), "没有要更新的字段必须报错");
        assert!(update_price(&c, 999999, &UpdatePrice { price: Some(1), note: None, observed_at: None }).is_err(), "不存在的 id 必须报错");
    }

    fn pct(prev: Option<i64>, cur: i64) -> Option<f64> {
        match prev {
            Some(p) if p > 0 => Some((cur - p) as f64 / p as f64 * 100.0),
            _ => None,
        }
    }

    #[test]
    fn first_record_has_no_change() {
        assert_eq!(pct(None, 1000), None, "首条记录没有上一次可比");
    }

    #[test]
    fn zero_prev_gives_none_not_infinity() {
        // 上次价为 0 时不能返回 inf/NaN —— 那会污染图表
        assert_eq!(pct(Some(0), 1000), None);
    }

    #[test]
    fn change_pct_is_correct() {
        assert!((pct(Some(100), 150).unwrap() - 50.0).abs() < 1e-9);
        assert!((pct(Some(200), 100).unwrap() - (-50.0)).abs() < 1e-9);
    }

    // ─────────── 以下为连库测试（内存库，完整跑一遍迁移）───────────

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

    /// ★ LIMIT 守卫：行程安全阀不能被后来人顺手删掉。
    ///
    /// 真的插入 LIST_LIMIT + 5 行再查，断言**只返回 LIST_LIMIT 行** ——
    /// 这是个会真失败的测试（删掉 LIMIT 后返回 505，测试立刻红），
    /// 不是静态断言「SQL 里有没有 LIMIT 这几个字」。
    #[test]
    fn 行情列表最多返回500行() {
        let c = mem();
        let g = first_game(&c);
        let n = LIST_LIMIT + 5;
        for i in 0..n {
            add_price(
                &c,
                &AddPrice {
                    game_id: g,
                    item_code: "TEST_ITEM".into(),
                    item_name: "测试物品".into(),
                    price: 1000 + i,
                    unit: None,
                    server_name: None,
                    note: None,
                    // 每条一个不同的观察时间，避免并列时排序不确定
                    observed_at: Some(1_700_000_000_000 + i),
                },
            )
            .unwrap();
        }

        let rows = list_prices(&c, g, "TEST_ITEM").unwrap();
        assert_eq!(
            rows.len() as i64, LIST_LIMIT,
            "插了 {} 行，返回 {} 行 —— LIMIT {} 是不是被删了？",
            n, rows.len(), LIST_LIMIT
        );

        // ★ 保留的必须是**最新**的 500 条：最后一条是第 n 条（price = 1000 + n - 1）。
        //   若有人把排序方向改回 ASC + LIMIT，这里会先红。
        assert_eq!(
            rows.last().unwrap().price,
            1000 + n - 1,
            "截断必须保留最新记录，否则行情图记满之后就停止更新"
        );
        // ★ 输出仍必须是时间正序（change_pct 的链式比较依赖这个顺序）
        assert!(
            rows.windows(2).all(|w| w[0].observed_at <= w[1].observed_at),
            "返回结果必须保持 observed_at 正序"
        );
    }

    // ─────────── v4.26.0 A2：非通货道具定价 ───────────

    fn game_by_code(c: &Connection, code: &str) -> i64 {
        c.query_row("SELECT id FROM games WHERE code=?1", [code], |r| r.get(0))
            .unwrap()
    }

    /// 最新价必须是**最近的**那条，不是第一条、也不是聚合查询随手挑的一条。
    ///
    /// ★ 这个测试针对的是"裸列 + COUNT(*) 混在聚合查询里"那个坑：
    ///   那种写法 ORDER BY 对裸列不保证生效，取到哪条是未定义的。
    #[test]
    fn 最新价取的是最近一条() {
        let c = mem();
        let g = game_by_code(&c, "mhxy");
        for (i, p) in [100i64, 300, 200].iter().enumerate() {
            add_price(
                &c,
                &AddPrice {
                    game_id: g,
                    item_code: "baotu".into(),
                    item_name: "宝图".into(),
                    price: *p,
                    unit: Some("张".into()),
                    server_name: None,
                    note: None,
                    observed_at: Some(1_700_000_000_000 + i as i64 * 86_400_000),
                },
            )
            .unwrap();
        }
        let p = latest_price(&c, g, "baotu").unwrap().unwrap();
        assert_eq!(p.price, 200, "最新价应是最后一条（200），不是最大值也不是第一条");
        assert_eq!(p.observed_at, 1_700_000_000_000 + 2 * 86_400_000);
    }

    /// 没录过价 → None（不是 0，也不是报错）。「没录价」和「价格是 0」是两回事。
    #[test]
    fn 没录过价返回空() {
        let c = mem();
        let g = game_by_code(&c, "mhxy");
        assert!(latest_price(&c, g, "从未录过的道具").unwrap().is_none());
        assert!(latest_price_any(&c, g, "baotu", "宝图").unwrap().is_none());
    }

    /// ★ 老库兼容：物价记录写的是中文名（A1 之前的自由文本），
    ///   用规范编号查不到时必须回退到原名 —— 否则"用户明明录过、系统说没录"。
    #[test]
    fn 老库用中文名录的价也能查到() {
        let c = mem();
        let g = game_by_code(&c, "mhxy");
        add_price(
            &c,
            &AddPrice {
                game_id: g,
                item_code: "宝图".into(),
                item_name: "宝图".into(),
                price: 12_000,
                unit: Some("张".into()),
                server_name: None,
                note: None,
                observed_at: Some(1_700_000_000_000),
            },
        )
        .unwrap();
        let p = latest_price_any(&c, g, "baotu", "宝图").unwrap().unwrap();
        assert_eq!(p.price, 12_000);
        assert_eq!(p.item_code, "宝图", "回退命中时应原样带回记录里的写法");
    }

    /// 候选清单来自 A1 编号表：必须带 priceable 这个事实断言，
    /// 且**不可折钱**的泛称/积分不能被伪装成可定价。
    #[test]
    fn 候选清单带出可否折钱的事实断言() {
        let c = mem();
        let g = game_by_code(&c, "mhxy");
        let cat = price_catalog(&c, g).unwrap();
        assert!(!cat.is_empty(), "编号表灌进来了，候选清单不该为空");

        let bt = cat.iter().find(|x| x.code == "baotu").expect("应能找到宝图");
        assert!(bt.priceable, "宝图为可交易道具（藏宝阁/摆摊常见成交物）→ 编号表标注 priceable=true，可走物价台账折钱");

        let agg = cat
            .iter()
            .find(|x| x.code == "stamina_vitality")
            .expect("应能找到体力/活力");
        assert_eq!(agg.category.as_deref(), Some("aggregate"));
        assert!(!agg.priceable, "斜杠拼盘是泛称，绝不能宣称可折钱");

        let mb = cat.iter().find(|x| x.code == "mhbar").expect("应能找到梦幻币");
        assert!(mb.priceable && mb.is_currency, "基准通货必然可折钱");
    }

    /// 已录过价的项，候选清单要带回最新价与条数（界面才能显示"已录 3 条"）
    #[test]
    fn 候选清单带回已录价与条数() {
        let c = mem();
        let g = game_by_code(&c, "mhxy");
        for (i, p) in [100i64, 150].iter().enumerate() {
            add_price(
                &c,
                &AddPrice {
                    game_id: g,
                    item_code: "mhbar".into(),
                    item_name: "梦幻币".into(),
                    price: *p,
                    unit: None,
                    server_name: None,
                    note: None,
                    observed_at: Some(1_700_000_000_000 + i as i64),
                },
            )
            .unwrap();
        }
        let cat = price_catalog(&c, g).unwrap();
        let mb = cat.iter().find(|x| x.code == "mhbar").unwrap();
        assert_eq!(mb.latest_price, Some(150));
        assert_eq!(mb.price_count, 2);
        assert!(mb.last_at.is_some());
    }
}
