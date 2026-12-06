// T-TASK-11 币种口径：把「产出物品」挂到「游戏基准通货」上，收益才能折成钱
//
// ★ 为什么必须单独一个模块（原来的链路断在哪）：
//   收益汇总（earnings.rs）产出的每一行只有「物品名 + 数量」，
//   而物品名是 data/tasks/*.json 里的自由文本 ——「银两」「金币」「梦幻币」「混沌石等值通货」。
//   与此同时库里另有三套规范编号，却没有任何一处代码去用它们：
//     ① games.base_currency —— 种子写了 7 款游戏，Rust 侧 0 处读取（死字段）
//     ② items.code          —— silver / gold / mhbar / chaos / ember / meso / kinah
//     ③ exchange_rates.currency_code —— 用户录入的成交汇率，key 就是 items.code
//   三套编号之间没有映射，于是「数量 → 钱」这一步在除 DNF 之外的游戏上根本走不通。
//
// ★ 另一个必须修掉的坑（账本上真实存在过）：
//   ipc/finance.rs 里 `average_rate(..., "gold", ...).unwrap_or(0.003)`。
//   那个 0.003 不是任何真实行情，它是 0004_cost_health.sql 注释里的**举例**：
//       「例：100万金币 = 30元 → 1金币 = 0.00003元 = 0.003分」
//   示例值被抄成了兜底值 → 用户没录任何汇率时，界面照样显示一个凭空算出来的金额。
//   本模块的立场：**没有汇率就没有金额**，返回 None，绝不返回 0，也绝不返回默认汇率。

use rusqlite::Connection;
use serde::{Deserialize, Serialize};

/// 一条可用的汇率快照（来自 exchange_rates 台账，只认用户自己录入的成交价）
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Rate {
    pub currency_code: String,
    /// 1 单位游戏币 = 多少分人民币
    pub cents_per_unit: f64,
    /// 手续费千分比
    pub fee_permille: i64,
    pub observed_at: i64,
    pub source: String,
    pub confidence: String,
}

/// 折算结果（分为单位，整数）
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Money {
    pub qty: i64,
    pub currency_code: String,
    pub gross_cents: i64,
    pub fee_cents: i64,
    /// 实际到手
    pub net_cents: i64,
    pub fee_permille: i64,
    /// 汇率观察时间，用于界面标注「按 X 时间的汇率折算」
    pub rate_observed_at: i64,
}

/// 某款游戏的基准通货（games.base_currency）
///
/// 返回 `None` = 库里没写。**不要**用任何默认值顶替 ——
/// 顶替出来的币种会去关联一份不存在的汇率，最后算出一个假的金额。
pub fn base_currency(conn: &Connection, game_id: i64) -> rusqlite::Result<Option<String>> {
    let r = conn.query_row(
        "SELECT base_currency FROM games WHERE id=?1",
        rusqlite::params![game_id],
        |r| r.get::<_, Option<String>>(0),
    );
    match r {
        Ok(v) => Ok(v.filter(|s| !s.trim().is_empty())),
        Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
        Err(e) => Err(e),
    }
}

/// 通货的显示名（items.name_cn），用于界面文案；找不到就回落到 code 本身
pub fn currency_name(conn: &Connection, game_id: i64, currency_code: &str) -> Option<String> {
    conn.query_row(
        "SELECT name_cn FROM items WHERE game_id=?1 AND code=?2",
        rusqlite::params![game_id, currency_code],
        |r| r.get::<_, String>(0),
    )
    .ok()
}

/// 取该游戏该币种最近一条汇率
///
/// ★ 只认 `user_input`。第三方平台行情不抓（合规风险），
///   所以台账里本来就只会有用户自己录的那一种来源。
pub fn latest_rate(
    conn: &Connection,
    game_id: i64,
    currency_code: &str,
) -> rusqlite::Result<Option<Rate>> {
    let r = conn.query_row(
        "SELECT currency_code, cents_per_unit, fee_permille, observed_at, source, confidence
           FROM exchange_rates
          WHERE game_id=?1 AND currency_code=?2
          ORDER BY observed_at DESC LIMIT 1",
        rusqlite::params![game_id, currency_code],
        |r| {
            Ok(Rate {
                currency_code: r.get(0)?,
                cents_per_unit: r.get(1)?,
                fee_permille: r.get(2)?,
                observed_at: r.get(3)?,
                source: r.get(4)?,
                confidence: r.get(5)?,
            })
        },
    );
    match r {
        Ok(v) => Ok(Some(v)),
        Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
        Err(e) => Err(e),
    }
}

/// 把数量折算成钱。
///
/// ★ 没有汇率 → 返回 `None`。
///   不返回 `Some(0)`（那会显示成「收益 0 元」，比不显示更误导），
///   也不返回默认汇率算出来的数（那是编的）。
pub fn monetize(qty: i64, rate: Option<&Rate>) -> Option<Money> {
    let rate = rate?;
    if qty <= 0 {
        return None;
    }
    if !rate.cents_per_unit.is_finite() || rate.cents_per_unit <= 0.0 {
        // 台账里出现 0 或非数，视为没有有效汇率，同样留空
        return None;
    }
    let gross = (qty as f64 * rate.cents_per_unit).round() as i64;
    let fee = (gross as f64 * rate.fee_permille as f64 / 1000.0).round() as i64;
    Some(Money {
        qty,
        currency_code: rate.currency_code.clone(),
        gross_cents: gross,
        fee_cents: fee,
        net_cents: gross - fee,
        fee_permille: rate.fee_permille,
        rate_observed_at: rate.observed_at,
    })
}

/// 一步到位：某游戏某币种，把数量折成钱。无汇率返回 None。
pub fn monetize_in_game(
    conn: &Connection,
    game_id: i64,
    currency_code: &str,
    qty: i64,
) -> rusqlite::Result<Option<Money>> {
    let rate = latest_rate(conn, game_id, currency_code)?;
    Ok(monetize(qty, rate.as_ref()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seeded() -> Connection {
        let c = Connection::open_in_memory().unwrap();
        crate::data::migrate::run(&c).unwrap();
        c
    }

    fn game_id(c: &Connection, code: &str) -> i64 {
        c.query_row("SELECT id FROM games WHERE code=?1", [code], |r| r.get(0))
            .unwrap()
    }

    /// 塞一条汇率（模拟用户自己录了一笔成交）
    fn add_rate(c: &Connection, game_id: i64, code: &str, cents_per_unit: f64, fee: i64) {
        c.execute(
            "INSERT INTO exchange_rates
             (uuid, game_id, currency_code, cents_per_unit, units_per_yuan,
              fee_permille, source, observed_at, confidence, created_at)
             VALUES (?1,?2,?3,?4,?5,?6,'user_input',?7,'confirmed',?7)",
            rusqlite::params![
                format!("t-{}-{}", code, cents_per_unit),
                game_id,
                code,
                cents_per_unit,
                100.0 / cents_per_unit,
                fee,
                1_760_000_000_000i64
            ],
        )
        .unwrap();
    }

    #[test]
    fn 没有汇率不得返回金额() {
        let c = seeded();
        let g = game_id(&c, "mhxy");
        // 梦幻西游一条汇率都没录
        assert_eq!(
            monetize_in_game(&c, g, "mhbar", 200_000).unwrap(),
            None,
            "没有汇率就必须留空。返回 0 会让界面显示「收益 0 元」，\
             返回默认汇率则是编一个行情 —— 两条路都是假数据"
        );
    }

    #[test]
    fn 有汇率时金额按汇率与手续费计算() {
        let c = seeded();
        let g = game_id(&c, "dnf");
        // 1 金币 = 0.003 分（即 100 万金币 = 30 元），手续费 5%
        add_rate(&c, g, "gold", 0.003, 50);
        let m = monetize_in_game(&c, g, "gold", 1_000_000).unwrap().unwrap();
        assert_eq!(m.gross_cents, 3000);
        assert_eq!(m.fee_cents, 150);
        assert_eq!(m.net_cents, 2850);
        assert_eq!(m.currency_code, "gold");
    }

    #[test]
    fn 汇率不得跨游戏串用() {
        let c = seeded();
        let dnf = game_id(&c, "dnf");
        let zsx = game_id(&c, "zsx");
        add_rate(&c, dnf, "gold", 0.003, 50);
        // 诛仙的银两不能用 DNF 的金币汇率折算
        assert_eq!(
            monetize_in_game(&c, zsx, "silver", 10_000).unwrap(),
            None,
            "币种必须与游戏绑定。旧代码把币种写死成 gold，\
             等于拿 DNF 的行情给所有游戏算钱"
        );
    }

    #[test]
    fn 七款游戏都必须有基准通货且能在_items_里找到() {
        let c = seeded();
        let codes = [
            "zsx", "dnf", "ms", "aion2", "poe2", "tli", "mhxy",
            "wow", "nh", "jx3", "d4",
        ];
        for code in codes {
            let g = game_id(&c, code);
            let cur = base_currency(&c, g)
                .unwrap()
                .unwrap_or_else(|| panic!("{} 没有 base_currency，收益无从折算", code));
            assert!(
                currency_name(&c, g, &cur).is_some(),
                "{} 的基准通货 {} 在 items 表里找不到，币种口径已经漂了",
                code,
                cur
            );
        }
    }

    #[test]
    fn 数量为零或汇率无效时留空() {
        let c = seeded();
        let g = game_id(&c, "dnf");
        add_rate(&c, g, "gold", 0.003, 50);
        assert_eq!(monetize_in_game(&c, g, "gold", 0).unwrap(), None);
        assert_eq!(monetize_in_game(&c, g, "gold", -5).unwrap(), None);

        // 台账里出现 0 汇率（用户手滑录 0 元）—— 同样视为没有汇率
        let bad = Rate {
            currency_code: "gold".into(),
            cents_per_unit: 0.0,
            fee_permille: 0,
            observed_at: 0,
            source: "user_input".into(),
            confidence: "confirmed".into(),
        };
        assert_eq!(monetize(1_000_000, Some(&bad)), None);
    }
}
