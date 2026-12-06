// ★ v4.25.0 A1 · 道具编号域（item_registry / item_alias）
//
// 核心问题：`item` 是**中文显示名**，而取值引擎与汇率台账用的是**编号**，
// 两者混用已久（gen_task_seed.cjs 注释原话：「item 就是取值引擎的 item_code」）。
// 后果是同一个东西写成「银两」和「silver」就成了两个编号：
//   · 汇率台账按编号查汇率 → 查不到 → 收益永远折不成钱；
//   · 取值引擎按编号取观测值 → 同一个东西的两条观测互不通用。
// 本模块提供**名字 → 规范编号**的解析，让老数据（只有显示名）也能落到规范编号上。
//
// ★ 为什么"没登记"返回 None 而不是报错：
//   未登记是**数据状态**不是程序错误 —— 报错会让整条任务列表查询失败，
//   而返回 None 只是"这一项折不了钱"，界面照常显示数量。
//   有没有未登记项由 scripts/check_items.cjs 在**生成阶段**拦（验收标准：0 个），
//   不该等到运行时才炸。

use rusqlite::Connection;
use serde::{Deserialize, Serialize};

/// 登记表里的一项
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ItemEntry {
    pub game_code: String,
    pub code: String,
    pub name_cn: String,
    pub category: Option<String>,
    pub is_currency: bool,
    /// ★ 事实断言：这一项能不能折成钱。不确定一律 false（note 里写"待核实"）。
    pub priceable: bool,
    /// ★ v4.67.0：默认参考单价（游戏币/个）。
    ///
    /// ⚠️ **这不是价格真源** —— 真源永远是 `price_records`（物价台账）。
    ///   本列只在台账里查不到价时，给录入框一个**可编辑的初始值**：
    ///   界面把值填进框 → 用户确认后由 `add_price` 落进台账 → 之后一律读台账。
    ///   之所以放在库里而不是前端常量：单价会随区服/赛季变，写死进二进制改一次要重发版。
    pub default_unit_price: Option<i64>,
    pub note: Option<String>,
}

/// 显示名 / 别名 → 规范编号。
///
/// 命中顺序：别名表 → 编号表按 code 直查（历史数据里可能直接写了规范 code）。
/// 都查不到返回 `Ok(None)`，由调用方决定"折不了钱"怎么表达。
pub fn resolve_code(
    conn: &Connection,
    game_code: &str,
    name: &str,
) -> rusqlite::Result<Option<String>> {
    if name.is_empty() {
        return Ok(None);
    }
    let hit: Option<String> = conn
        .query_row(
            "SELECT code FROM item_alias WHERE game_code=?1 AND alias=?2",
            rusqlite::params![game_code, name],
            |r| r.get(0),
        )
        .ok();
    if let Some(code) = hit {
        return Ok(Some(code));
    }
    // 兜底：任务数据里可能直接写了规范 code
    let by_code: Option<String> = conn
        .query_row(
            "SELECT code FROM item_registry WHERE game_code=?1 AND code=?2",
            rusqlite::params![game_code, name],
            |r| r.get(0),
        )
        .ok();
    Ok(by_code)
}

/// 显示名 / 别名 → 完整登记项（含 priceable 这个事实断言）
pub fn resolve_item(
    conn: &Connection,
    game_code: &str,
    name: &str,
) -> rusqlite::Result<Option<ItemEntry>> {
    let Some(code) = resolve_code(conn, game_code, name)? else {
        return Ok(None);
    };
    get(conn, game_code, &code)
}

/// 按规范编号取登记项
pub fn get(conn: &Connection, game_code: &str, code: &str) -> rusqlite::Result<Option<ItemEntry>> {
    let mut stmt = conn.prepare(
        "SELECT game_code, code, name_cn, category, is_currency, priceable, default_unit_price, note
           FROM item_registry WHERE game_code=?1 AND code=?2",
    )?;
    let mut rows = stmt.query(rusqlite::params![game_code, code])?;
    if let Some(r) = rows.next()? {
        return Ok(Some(ItemEntry {
            game_code: r.get(0)?,
            code: r.get(1)?,
            name_cn: r.get(2)?,
            category: r.get(3)?,
            is_currency: r.get::<_, i64>(4)? != 0,
            priceable: r.get::<_, i64>(5)? != 0,
            default_unit_price: r.get(6)?,
            note: r.get(7)?,
        }));
    }
    Ok(None)
}

/// 某款游戏登记了多少项（界面自检/数据体检用）
pub fn count_for_game(conn: &Connection, game_code: &str) -> rusqlite::Result<i64> {
    conn.query_row(
        "SELECT COUNT(*) FROM item_registry WHERE game_code=?1",
        [game_code],
        |r| r.get(0),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::migrate;

    fn db() -> Connection {
        let c = Connection::open_in_memory().unwrap();
        migrate::run(&c).unwrap();
        c
    }

    /// 种子真的进来了 —— 建了表却没数据，是本项目反复出现的"静默 0 行"家族。
    #[test]
    fn 种子把编号域灌进来了() {
        let c = db();
        let n: i64 = c
            .query_row("SELECT COUNT(*) FROM item_registry", [], |r| r.get(0))
            .unwrap();
        assert!(n >= 50, "编号域应有 50+ 项，实际 {n}（seed 没跑？）");
        let a: i64 = c
            .query_row("SELECT COUNT(*) FROM item_alias", [], |r| r.get(0))
            .unwrap();
        assert!(a >= n, "别名数({a})不应少于编号数({n}) —— name_cn 没并入别名集？");
    }

    /// 显示名解析 —— 「金币」在 DNF 下必须落到 gold
    #[test]
    fn 显示名解析到规范编号() {
        let c = db();
        assert_eq!(resolve_code(&c, "dnf", "金币").unwrap().as_deref(), Some("gold"));
        assert_eq!(resolve_code(&c, "zsx", "银两").unwrap().as_deref(), Some("silver"));
        assert_eq!(resolve_code(&c, "mhxy", "梦幻币").unwrap().as_deref(), Some("mhbar"));
    }

    /// ★ 别名统一：历史两种写法必须落到同一个编号，否则就是两个编号
    #[test]
    fn 别名统一后同物同码() {
        let c = db();
        let a = resolve_code(&c, "dnf", "金币").unwrap();
        let b = resolve_code(&c, "dnf", "gold").unwrap();
        assert_eq!(a, b, "「金币」与「gold」必须解析到同一编号，实际 {a:?} vs {b:?}");

        let x = resolve_code(&c, "zsx", "活跃度").unwrap();
        let y = resolve_code(&c, "zsx", "活跃度点").unwrap();
        assert_eq!(x, y, "「活跃度」与「活跃度点」必须解析到同一编号");
    }

    /// 没登记 → None，不是报错（未登记是数据状态，不该让查询整条失败）
    #[test]
    fn 未登记项返回空而不是报错() {
        let c = db();
        assert_eq!(resolve_code(&c, "zsx", "不存在的道具").unwrap(), None);
        assert_eq!(resolve_code(&c, "zsx", "").unwrap(), None);
        assert!(resolve_item(&c, "zsx", "不存在的道具").unwrap().is_none());
    }

    /// ★ priceable 是事实断言：泛称/非交易品一律不可定价。
    ///   聚合泛称（斜杠拼盘）若被标成可定价，A2 就会拿一个泛称去算钱。
    #[test]
    fn 泛称与积分类一律不可折钱() {
        let c = db();
        let e = resolve_item(&c, "mhxy", "体力/活力").unwrap().unwrap();
        assert_eq!(e.category.as_deref(), Some("aggregate"));
        assert!(!e.priceable, "斜杠拼盘是聚合泛称，不能宣称可折钱");

        let s = resolve_item(&c, "zsx", "帮贡").unwrap().unwrap();
        assert!(!s.priceable, "帮贡是积分，非交易品");
        assert!(!s.is_currency);
    }

    /// 各款游戏的基准通货都必须登记为 is_currency —— 汇率台账的键就是它
    /// ★ v4.74.0：base_currency 为空的游戏（官方未公布通货，如 lom）跳过——
    ///    「没公布」是诚实的数据状态，测试要断言的是「公布了就必须登记」。
    #[test]
    fn 每款游戏的基准通货都已登记为通货() {
        let c = db();
        let mut stmt = c
            .prepare("SELECT code, base_currency FROM games")
            .unwrap();
        let rows: Vec<(String, String)> = stmt
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap()
            .collect::<rusqlite::Result<Vec<_>>>()
            .unwrap();
        assert_eq!(
            rows.len(),
            28,
            "应有 28 款游戏（v4.74.0 新增 wowf/ro3/lom/bdo/la；v4.90.1 搬砖图鉴复核后新增 cs2/wf/yy16/dnd/tlbb/eve/df）"
        );
        for (g, base) in rows {
            if base.is_empty() {
                continue; // 官方未公布基准通货（lom）→ 留空即诚实，不逼出一个假币种
            }
            let e = resolve_item(&c, &g, &base)
                .unwrap()
                .unwrap_or_else(|| panic!("{g} 的基准通货 {base} 未登记进编号域"));
            assert!(e.is_currency, "{g}/{base} 应登记为 is_currency=1");
            assert!(e.priceable, "{g}/{base} 是基准通货，必然可折钱");
        }
    }
}
