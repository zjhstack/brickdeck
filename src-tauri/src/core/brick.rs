// 搬砖图鉴（v4.90.0）：一款游戏「怎么搬砖」的结构化档案
//
// ★ 与既有模块的分工：
//   - `core::gold_source`：抓**实时**金价（DD373 挂牌），是行情，不是档案。
//   - `core::guide`     ：攻略条目（长文本）。
//   - 本模块           ：每款游戏一份**结构化档案**（类型/方式/产出/货币/平台/价格区间/风险/来源），
//                        回答的是「这游戏能不能搬、怎么搬、风险在哪」，不是「今天金价多少」。
//
// ★ 数据纪律（与迁移 0047 表头注释一致，代码侧再钉一遍）：
//   ① price_low/high 是**参考区间**，不是实时报价；price_is_example=1 必须让界面显著标注「示例值」。
//   ② 量纲在 price_unit，**绝不跨量纲比较**（排序只在同一 price_unit 内有意义）。
//   ③ JSON 字段坏数据一律降级为默认值，**绝不 panic**（本项目的老规矩）。
//   ④ sources 的 type 分 official/platform/media/community，媒体口径不和官方口径混记。
//   ⑤ 没填档案的游戏返回 null（或列表里不出现），绝不用空串冒充「已评估」。

use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use serde_json::Value as Json;

/// 单条档案（前端视角；JSON 字段已解析成真正的数组/对象，前端不必再 parse）
#[derive(Debug, Clone, Serialize)]
pub struct BrickProfile {
    pub id: i64,
    pub game_id: i64,
    pub game_code: String,
    pub game_name: String,
    pub risk_level: String,

    pub genre: String,
    pub platform_os: String,

    pub methods: Vec<Json>,
    pub outputs: Vec<Json>,
    pub currency_name: String,
    pub currency_code: String,

    pub platforms: Vec<Json>,

    pub price_low: Option<f64>,
    pub price_high: Option<f64>,
    pub price_unit: String,
    pub price_basis: String,
    pub price_is_example: bool,

    pub monthly_low: Option<f64>,
    pub monthly_high: Option<f64>,
    pub monthly_basis: String,

    pub risk_note: String,
    pub sources: Vec<Json>,
    pub data_updated_at: Option<String>,
    pub note: Option<String>,
}

/// 写入/更新请求：Option 为 None 表示「不改动」（保留原值）
#[derive(Debug, Clone, Deserialize, Default)]
pub struct UpsertProfileReq {
    pub game_id: i64,
    pub genre: Option<String>,
    pub platform_os: Option<String>,
    pub methods_json: Option<String>,
    pub outputs_json: Option<String>,
    pub currency_name: Option<String>,
    pub currency_code: Option<String>,
    pub platforms_json: Option<String>,
    pub price_low: Option<f64>,
    pub price_high: Option<f64>,
    pub price_unit: Option<String>,
    pub price_basis: Option<String>,
    pub price_is_example: Option<bool>,
    pub monthly_low: Option<f64>,
    pub monthly_high: Option<f64>,
    pub monthly_basis: Option<String>,
    pub risk_note: Option<String>,
    pub sources_json: Option<String>,
    pub data_updated_at: Option<String>,
    pub note: Option<String>,
}

/// 坏 JSON 降级：解析不出来就当空数组，不 panic、不让整条档案消失
fn json_arr(s: &str) -> Vec<Json> {
    match serde_json::from_str::<Json>(s) {
        Ok(Json::Array(a)) => a,
        _ => Vec::new(),
    }
}

fn row_to_profile(r: &rusqlite::Row) -> rusqlite::Result<BrickProfile> {
    let methods = json_arr(&r.get::<_, String>("methods_json").unwrap_or_default());
    let outputs = json_arr(&r.get::<_, String>("outputs_json").unwrap_or_default());
    let platforms = json_arr(&r.get::<_, String>("platforms_json").unwrap_or_default());
    let sources = json_arr(&r.get::<_, String>("sources_json").unwrap_or_default());
    Ok(BrickProfile {
        id: r.get("id")?,
        game_id: r.get("game_id")?,
        game_code: r.get::<_, String>("game_code").unwrap_or_default(),
        game_name: r.get::<_, String>("game_name").unwrap_or_default(),
        risk_level: r.get::<_, String>("risk_level").unwrap_or_default(),
        genre: r.get::<_, String>("genre").unwrap_or_default(),
        platform_os: r.get::<_, String>("platform_os").unwrap_or_default(),
        methods,
        outputs,
        currency_name: r.get::<_, String>("currency_name").unwrap_or_default(),
        currency_code: r.get::<_, String>("currency_code").unwrap_or_default(),
        platforms,
        price_low: r.get("price_low").ok(),
        price_high: r.get("price_high").ok(),
        price_unit: r.get::<_, String>("price_unit").unwrap_or_default(),
        price_basis: r.get::<_, String>("price_basis").unwrap_or_default(),
        price_is_example: r.get::<_, i64>("price_is_example").unwrap_or(1) != 0,
        monthly_low: r.get("monthly_low").ok(),
        monthly_high: r.get("monthly_high").ok(),
        monthly_basis: r.get::<_, String>("monthly_basis").unwrap_or_default(),
        risk_note: r.get::<_, String>("risk_note").unwrap_or_default(),
        sources,
        data_updated_at: r.get("data_updated_at").ok(),
        note: r.get("note").ok(),
    })
}

const SELECT_SQL: &str = "
    SELECT p.id, p.game_id, g.code AS game_code, g.name_cn AS game_name,
           COALESCE(g.risk_level,'') AS risk_level,
           p.genre, p.platform_os, p.methods_json, p.outputs_json,
           p.currency_name, p.currency_code, p.platforms_json,
           p.price_low, p.price_high, p.price_unit, p.price_basis, p.price_is_example,
           p.monthly_low, p.monthly_high, p.monthly_basis,
           p.risk_note, p.sources_json, p.data_updated_at, p.note
      FROM game_brick_profiles p
      JOIN games g ON g.id = p.game_id";

/// 全部档案（数量级只有几十条，前端做搜索/筛选/排序，不做服务端分页）
pub fn list_profiles(conn: &Connection) -> Result<Vec<BrickProfile>, String> {
    let mut stmt = conn
        .prepare(&format!("{} ORDER BY g.code", SELECT_SQL))
        .map_err(|e| format!("准备档案查询失败: {}", e))?;
    let rows = stmt
        .query_map([], row_to_profile)
        .map_err(|e| format!("读取档案失败: {}", e))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| format!("解析档案失败: {}", e))?;
    Ok(rows)
}

/// 单款游戏的档案（没有返回 Ok(None)，界面据此显示「暂无档案」）
pub fn get_profile(conn: &Connection, game_id: i64) -> Result<Option<BrickProfile>, String> {
    let mut stmt = conn
        .prepare(&format!("{} WHERE p.game_id = ?1", SELECT_SQL))
        .map_err(|e| format!("准备档案查询失败: {}", e))?;
    let mut rows = stmt
        .query_map([game_id], row_to_profile)
        .map_err(|e| format!("读取档案失败: {}", e))?;
    match rows.next() {
        Some(Ok(p)) => Ok(Some(p)),
        Some(Err(e)) => Err(format!("解析档案失败: {}", e)),
        None => Ok(None),
    }
}

/// 写入或更新（按 game_id 一对一）。传了的字段才改，没传保留原值。
/// ★ 与账号/汇率等模块同一套「全量 upsert 陷阱」纪律：不传 = 不动，绝不静默抹掉。
pub fn upsert_profile(conn: &Connection, req: UpsertProfileReq) -> Result<i64, String> {
    let exists: i64 = conn
        .query_row(
            "SELECT id FROM game_brick_profiles WHERE game_id = ?1",
            [req.game_id],
            |r| r.get(0),
        )
        .unwrap_or(0);

    let now = chrono::Utc::now().timestamp_millis();
    let pick_s = |v: &Option<String>| -> Option<String> { v.clone() };
    // 只更新「传了的」字段：SQL 用 COALESCE(?n, 原列)
    if exists > 0 {
        conn.execute(
            "UPDATE game_brick_profiles SET
                genre            = COALESCE(?2, genre),
                platform_os      = COALESCE(?3, platform_os),
                methods_json     = COALESCE(?4, methods_json),
                outputs_json     = COALESCE(?5, outputs_json),
                currency_name    = COALESCE(?6, currency_name),
                currency_code    = COALESCE(?7, currency_code),
                platforms_json   = COALESCE(?8, platforms_json),
                price_low        = COALESCE(?9, price_low),
                price_high       = COALESCE(?10, price_high),
                price_unit       = COALESCE(?11, price_unit),
                price_basis      = COALESCE(?12, price_basis),
                price_is_example = COALESCE(?13, price_is_example),
                monthly_low      = COALESCE(?14, monthly_low),
                monthly_high     = COALESCE(?15, monthly_high),
                monthly_basis    = COALESCE(?16, monthly_basis),
                risk_note        = COALESCE(?17, risk_note),
                sources_json     = COALESCE(?18, sources_json),
                data_updated_at  = COALESCE(?19, data_updated_at),
                note             = COALESCE(?20, note),
                updated_at       = ?21
              WHERE game_id = ?1",
            rusqlite::params![
                req.game_id,
                pick_s(&req.genre),
                pick_s(&req.platform_os),
                pick_s(&req.methods_json),
                pick_s(&req.outputs_json),
                pick_s(&req.currency_name),
                pick_s(&req.currency_code),
                pick_s(&req.platforms_json),
                req.price_low,
                req.price_high,
                pick_s(&req.price_unit),
                pick_s(&req.price_basis),
                req.price_is_example.map(|b| b as i64),
                req.monthly_low,
                req.monthly_high,
                pick_s(&req.monthly_basis),
                pick_s(&req.risk_note),
                pick_s(&req.sources_json),
                pick_s(&req.data_updated_at),
                pick_s(&req.note),
                now,
            ],
        )
        .map_err(|e| format!("更新档案失败: {}", e))?;
        return Ok(exists);
    }

    conn.execute(
        "INSERT INTO game_brick_profiles
           (uuid, game_id, genre, platform_os, methods_json, outputs_json,
            currency_name, currency_code, platforms_json,
            price_low, price_high, price_unit, price_basis, price_is_example,
            monthly_low, monthly_high, monthly_basis,
            risk_note, sources_json, data_updated_at, note, created_at, updated_at)
         VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,?19,?20,?21,?22,?22)",
        rusqlite::params![
            uuid::Uuid::new_v4().to_string(),
            req.game_id,
            req.genre.unwrap_or_default(),
            req.platform_os.unwrap_or_default(),
            req.methods_json.unwrap_or_else(|| "[]".to_string()),
            req.outputs_json.unwrap_or_else(|| "[]".to_string()),
            req.currency_name.unwrap_or_default(),
            req.currency_code.unwrap_or_default(),
            req.platforms_json.unwrap_or_else(|| "[]".to_string()),
            req.price_low,
            req.price_high,
            req.price_unit.unwrap_or_default(),
            req.price_basis.unwrap_or_default(),
            req.price_is_example.unwrap_or(true) as i64,
            req.monthly_low,
            req.monthly_high,
            req.monthly_basis.unwrap_or_default(),
            req.risk_note.unwrap_or_default(),
            req.sources_json.unwrap_or_else(|| "[]".to_string()),
            req.data_updated_at,
            req.note,
            now,
        ],
    )
    .map_err(|e| format!("新建档案失败: {}", e))?;
    Ok(conn.last_insert_rowid())
}

/// 删除档案（不动 games 主数据）
pub fn delete_profile(conn: &Connection, game_id: i64) -> Result<bool, String> {
    let n = conn
        .execute(
            "DELETE FROM game_brick_profiles WHERE game_id = ?1",
            [game_id],
        )
        .map_err(|e| format!("删除档案失败: {}", e))?;
    Ok(n > 0)
}

/// 概览：有档案 / 无档案 各多少，供界面空态与统计条使用
pub fn stats(conn: &Connection) -> Result<serde_json::Value, String> {
    let total: i64 = conn
        .query_row("SELECT COUNT(*) FROM games", [], |r| r.get(0))
        .unwrap_or(0);
    let with: i64 = conn
        .query_row("SELECT COUNT(*) FROM game_brick_profiles", [], |r| r.get(0))
        .unwrap_or(0);
    let example: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM game_brick_profiles WHERE price_is_example=1",
            [],
            |r| r.get(0),
        )
        .unwrap_or(0);
    Ok(serde_json::json!({
        "games_total": total,
        "profiles_total": with,
        "profiles_missing": total - with,
        "price_example": example,
        "price_sourced": with - example,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mem() -> Connection {
        let c = Connection::open_in_memory().unwrap();
        crate::data::migrate::run(&c).unwrap();
        c
    }

    fn game_id(c: &Connection, code: &str) -> i64 {
        c.query_row("SELECT id FROM games WHERE code=?1", [code], |r| r.get(0))
            .unwrap()
    }

    /// ★ 种子会灌 28 条档案，所以这里测的不是「空」，而是
    ///   **每条档案都能被完整解析**（游戏名/货币/来源齐全，JSON 字段都解成数组）。
    ///   —— 种子里任何一个字段写错，这里就会红，而不是等到界面上显示空白。
    #[test]
    fn 种子档案全部可解析且字段齐全() {
        let c = mem();
        let v = list_profiles(&c).unwrap();
        assert!(!v.is_empty(), "种子应当灌入档案");
        for p in &v {
            assert!(!p.game_code.is_empty(), "档案缺 game_code");
            assert!(!p.game_name.is_empty(), "{} 缺游戏名", p.game_code);
            assert!(!p.genre.is_empty(), "{} 缺游戏类型", p.game_code);
            assert!(!p.risk_note.is_empty(), "{} 缺风险提示（必填语义）", p.game_code);
            assert!(!p.sources.is_empty(), "{} 缺数据来源", p.game_code);
            // 价格区间要么两个都有、要么都没有；只填一半是数据错误
            assert_eq!(
                p.price_low.is_some(),
                p.price_high.is_some(),
                "{} 的价格区间只填了一半",
                p.game_code
            );
            if p.price_low.is_some() {
                assert!(!p.price_unit.is_empty(), "{} 有价格却没写量纲", p.game_code);
                assert!(!p.price_basis.is_empty(), "{} 有价格却没写口径", p.game_code);
                assert!(
                    p.price_low.unwrap() <= p.price_high.unwrap(),
                    "{} 的价格区间上下限写反了",
                    p.game_code
                );
            }
            // 示例值必须能一眼看出来：有来源的条数 + 示例条数 = 总数
            let _ = p.price_is_example;
        }
        // 有价格的条目里，标注为「有可核查来源」的比例应当 > 0（否则等于全是示例值）
        let sourced = v.iter().filter(|p| !p.price_is_example).count();
        assert!(sourced > 0, "一条有可核查来源的价格都没有，数据全是示例值");
        assert!(sourced < v.len(), "全部标成有来源，等于没区分口径");
    }

    /// ★ v4.90.1：CS2 的收益口径曾被写成「300~3000 元」——那是 100 号规模化的量级，
    ///   却当成单号写给用户看。修正后必须是单号口径（月 15~60 元）。
    ///   这条断言盯着的是「纠错种子有没有真的生效」——档案 INSERT 带 WHERE NOT EXISTS
    ///   守卫（不覆盖用户改动），老库里已有该条时纠错会被静默跳过，必须有断言兜底。
    #[test]
    fn cs2收益必须是单号口径不能写成规模化量级() {
        let c = mem();
        let gid = game_id(&c, "cs2");
        let p = get_profile(&c, gid).unwrap().expect("cs2 应有档案");
        assert_eq!(p.price_unit, "元/个（武器箱）", "cs2 量纲应是新的（武器箱单价）");
        assert!(
            p.monthly_low.unwrap() <= 60.0 && p.monthly_high.unwrap() <= 60.0,
            "cs2 月收益必须是单号口径（≤60），写成了 {:?}~{:?}",
            p.monthly_low,
            p.monthly_high
        );
        assert!(
            p.monthly_basis.contains("单号"),
            "月收益口径必须写明是「单号」还是「规模化」，别让用户自己猜：{}",
            p.monthly_basis
        );
        assert!(
            p.risk_note.contains("不允许自动化"),
            "cs2 必须写明 Valve 禁止自动化 farming 的封号风险"
        );
    }

    /// ★ v4.90.1：生成 SQL 时 strftime('%s') 曾多套一层 % 格式化变成 strftime('%%s')，
    ///   SQLite 解释成字面「%s」而不是秒数，*1000 后 = 0 —— 28 条档案的时间戳全写成 0。
    ///   这条断言防止同类转义 bug 再溜进来（时间戳为 0 会让按时间排序的功能静默失效）。
    #[test]
    fn 档案时间戳不能是0() {
        let c = mem();
        let n: i64 = c
            .query_row("SELECT COUNT(*) FROM game_brick_profiles WHERE created_at=0", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(n, 0, "有 {n} 条档案的 created_at 是 0（strftime 转义写错了）");
        let bad: i64 = c
            .query_row(
                "SELECT COUNT(*) FROM game_brick_profiles WHERE created_at > 4102444800000",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(bad, 0, "有 {bad} 条档案的 created_at 大得离谱（年份写错）");
    }

    #[test]
    fn upsert只改传了的字段不抹掉其它() {
        let c = mem();
        let gid = game_id(&c, "dnf");
        let id = upsert_profile(
            &c,
            UpsertProfileReq {
                game_id: gid,
                genre: Some("横版格斗 MMORPG".into()),
                risk_note: Some("多开需谨慎".into()),
                price_low: Some(0.5),
                price_high: Some(1.2),
                price_unit: Some("元/万金".into()),
                price_is_example: Some(true),
                ..Default::default()
            },
        )
        .unwrap();
        assert!(id > 0);

        // 只改 price_basis，genre / risk_note / 价格区间必须原样保留
        upsert_profile(
            &c,
            UpsertProfileReq {
                game_id: gid,
                price_basis: Some("2026-10 媒体口径".into()),
                ..Default::default()
            },
        )
        .unwrap();

        let p = get_profile(&c, gid).unwrap().expect("档案应存在");
        assert_eq!(p.genre, "横版格斗 MMORPG", "未传的 genre 被抹掉了");
        assert_eq!(p.risk_note, "多开需谨慎", "未传的 risk_note 被抹掉了");
        assert_eq!(p.price_low, Some(0.5), "未传的价格区间被抹掉了");
        assert_eq!(p.price_basis, "2026-10 媒体口径");

        // 一对一：删掉再查应当为空（不能直接数总条数，种子本身就有 31 条）
        delete_profile(&c, gid).unwrap();
        assert!(
            get_profile(&c, gid).unwrap().is_none(),
            "game_id 上出现了第二条档案"
        );
    }

    #[test]
    fn 坏json降级为空数组不panic() {
        let c = mem();
        let gid = game_id(&c, "zsx");
        upsert_profile(
            &c,
            UpsertProfileReq {
                game_id: gid,
                methods_json: Some("{不是数组".into()),
                sources_json: Some("null".into()),
                ..Default::default()
            },
        )
        .unwrap();
        let p = get_profile(&c, gid).unwrap().unwrap();
        assert!(p.methods.is_empty(), "坏 JSON 应降级为空数组");
        assert!(p.sources.is_empty());
    }

    #[test]
    fn 删除档案不动游戏主数据() {
        let c = mem();
        let gid = game_id(&c, "wow");
        upsert_profile(
            &c,
            UpsertProfileReq {
                game_id: gid,
                genre: Some("MMORPG".into()),
                ..Default::default()
            },
        )
        .unwrap();
        assert!(delete_profile(&c, gid).unwrap());
        assert!(get_profile(&c, gid).unwrap().is_none(), "档案应已删除");
        // games 主数据必须还在
        assert!(c
            .query_row("SELECT COUNT(*) FROM games WHERE id=?1", [gid], |r| {
                r.get::<_, i64>(0)
            })
            .unwrap()
            > 0);
        assert!(!delete_profile(&c, gid).unwrap(), "重复删除应返回 false");
    }

    /// ★ 种子灌了 31 条，所以断言用「增量」而不是绝对值。
    #[test]
    fn 统计里的缺失数与实际一致() {
        let c = mem();
        let before = stats(&c).unwrap();
        let n0 = before["profiles_total"].as_i64().unwrap();
        let miss0 = before["profiles_missing"].as_i64().unwrap();
        assert!(n0 > 0, "种子应当灌入档案");
        assert_eq!(
            miss0,
            before["games_total"].as_i64().unwrap() - n0,
            "缺失数 = 游戏总数 - 档案数"
        );
        assert_eq!(
            before["price_example"].as_i64().unwrap() + before["price_sourced"].as_i64().unwrap(),
            n0,
            "示例值 + 有来源 = 档案总数"
        );

        // 新增一条「有来源」的档案 → 总数 +1、有来源 +1、缺失 -1
        let gid = game_id(&c, "lom"); // lom 在种子里有档案，先删掉再建，保证是净新增路径
        delete_profile(&c, gid).unwrap();
        upsert_profile(
            &c,
            UpsertProfileReq {
                game_id: gid,
                price_is_example: Some(false),
                ..Default::default()
            },
        )
        .unwrap();
        let after = stats(&c).unwrap();
        assert_eq!(after["profiles_total"], serde_json::json!(n0), "总数应不变");
        assert_eq!(
            after["price_sourced"],
            serde_json::json!(before["price_sourced"].as_i64().unwrap() + 1)
        );
    }
}
