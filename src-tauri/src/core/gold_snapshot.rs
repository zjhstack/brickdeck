// v4.34.0 · 金价本地快照（涨跌幅的地基）
//
// ★ 为什么必须有"上一期"：
//   「涨了 / 跌了」不是页面上的一个数，而是**两个时刻的数比出来的关系**。
//   v4.31.0 起的金价面板只有当下值，用户看不出方向，更没法回答"昨晚是多少"。
//   所以每采集一次就落一条 append-only 的记录，涨跌 = 本期 vs 上一期。
//
// ★ 诚实纪律（本项目命根子，本文件尤其容易踩）：
//   - 只有**一期**快照时，涨跌一律是 `None` + 说明"再刷新一次才能比"，**绝不编 0 或不显示**；
//   - 两期都没有有效报价时，也不编 —— 明说"没有报价可比"；
//   - 抓不到的行情**照样记一行**（status='unavailable' 写原因），
//     不记的话"昨天有、今天没了"会被误读成游戏关停；
//   - 百分比只在分母非 0 且确实拿得到分母时才算，分母为 0 时保留绝对值、放弃百分比。
//
// ★ 单位不归一：快照原样存 currency_unit（万金 / 万金币 / 亿金 / 万铜钱 / 万基纳 / 个），
//   nope —— 见下方实现：折算成"1 元能买多少**裸币**"只用于**比较**，
//   展示单位仍用原文。理由写在 `yuan_equivalent()` 的注释里。

use rusqlite::{Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

use crate::core::gold_source::GoldQuote;

/// 每款游戏最多保留的快照条数（超出滚掉最旧的）。
///
/// 为什么要有上限：自动刷新 24×7 跑，一条快照一行，一局跑一个月就是几万行。
/// 但快照是**时序**数据，留太少（比如只留最近 2 条）就退化成"只有涨跌、没有趋势"了。
/// 500 条 / 款 × 约 20 款 ≈ 1 万行、几百 KB，够看一个多月的走势，SQLite 毫无压力。
pub const KEEP_PER_GAME: usize = 500;

/// 一次采集的涨跌结果
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GoldMovement {
    pub game_code: String,
    pub game_name: String,
    pub source: String,
    pub source_url: String,
    pub currency_unit: Option<String>,
    /// 本期（最新一条快照）
    pub listed_price_cny: Option<f64>,
    pub currency_per_yuan: Option<f64>,
    pub yuan_per_currency: Option<f64>,
    pub as_of_ms: i64,
    /// 上期（同款游戏里紧邻本期之前的快照）
    pub prev_as_of_ms: i64,
    /// 相对上期的变化（**只有两期都有有效报价时才给**）
    pub delta: Option<GoldDelta>,
    /// 本期快照的取数状态与说明（unavailable 时会带上原因）
    pub status: String,
    pub message: String,
}

/// 一期相对上一期的变化
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GoldDelta {
    /// 1 元能买到的**裸币**数量之差（把"万/亿"量级还原成币，见 yuan_equivalent）
    pub delta_currency: f64,
    /// 变化占上期的百分比；上期为 0 时这里给 0、其余字段照实给
    pub delta_pct: f64,
    /// up = 1元能买的币变多（币贬值、金价跌）；down = 币变少（币升值、金价涨）；flat = 无变化
    pub direction: String,
    pub prev_currency_per_yuan: f64,
    pub prev_as_of_ms: i64,
}

/// 把「1 元 = N 万金币」这类站上写法还原成「1 元 = ? 裸币」。
///
/// ★ 为什么要折算：站上单位五花八门（金 / 万金币 / 亿金 / 万铜钱 / 万基纳 / 个），
///   直接比 `95.0000` 和 `0.2057` 会得出"跌了 99.8%"的荒唐结论。
///   量级前缀「万=1e4、亿=1e8」必须拆出来，剩下的才是同一个尺子的读数。
/// ★ 但**展示时必须用原文单位**（currency_unit 原样存原样显示）——
///   折算值只用于比较和算百分比，一旦拿去显示，"1 元 = 94.9993 金币"会让人
///   以为一块钱只能买不到一百金币（实际是 94.9 万）。
fn yuan_equivalent(per_yuan: f64, unit: Option<&str>) -> f64 {
    let u = unit.unwrap_or("").trim();
    if u.is_empty() {
        return per_yuan;
    }
    // 找量级前缀：从右往左挑第一个「亿」或「万」
    let mut scale = 1.0f64;
    for ch in u.chars() {
        match ch {
            '亿' => scale *= 1e8,
            '万' => scale *= 1e4,
            _ => {}
        }
    }
    per_yuan * scale
}

/// 一期都没有 / 只有一期时，面板要显示的**原话**。
/// 写死在代码里而不是让前端编一句，免得两边词不一致（界面在说谎的一种）。
pub const NO_PREV_NOTE: &str = "只有一期快照：再刷新一次才能比对涨跌，现在不给涨跌";
pub const NO_BOTH_PRICE_NOTE: &str = "两期里至少一期没有有效报价，无从比较涨跌";

/// 落一条快照（append-only）。返回实际写入的行数。
///
/// 抓不到的行情也写 —— 它们同样是"当期发生了什么"的证据，
/// 而且能让面板区分"这一款从有数据变成没数据"和"这一款本来就一直没数据"。
pub fn record(conn: &Connection, quotes: &[GoldQuote]) -> Result<usize, String> {
    let saved = crate::core::gold_source::now_ms();
    let mut n = 0usize;
    for q in quotes {
        conn.execute(
            "INSERT INTO gold_snapshot
               (game_code, game_name, source, source_url, listed_price_cny,
                currency_per_yuan, yuan_per_currency, currency_unit,
                status, message, as_of_ms, saved_ms)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12)",
            rusqlite::params![
                q.game_code,
                q.game_name,
                q.source,
                q.source_url,
                q.listed_price_cny,
                q.currency_per_yuan,
                q.yuan_per_currency,
                q.currency_unit,
                q.status,
                q.message,
                q.as_of_ms,
                saved,
            ],
        )
        .map_err(|e| format!("写入金价快照失败: {}", e))?;
        n += 1;
    }
    Ok(n)
}

/// 用户手动录入 / 文件导入的成交价输入（P2-1：manual + file 两态共用）。
///
/// ★ 合规边界（与 docs/P1-5_price_source.md 一致）：
///   - 这是**用户自己的数据**，后端只负责落盘与口径换算，**绝不替用户校验真伪**；
///   - 每条都强制带 `message = "人工录入，未独立核实"`，面板看到 manual/file 源就明白这是自记价；
///   - 不动现有自动抓取（dd373）那条链路，只在它之外叠加用户可控源。
///
/// ★ 口径换算：站上写法是「1元=N币」(currency_per_yuan) 或「1币=N元」(yuan_per_currency)，
///   两者至少给一个，另一个自动按 1/x 补；两个都给但互相矛盾（>5% 容差）则整条报错，
///   绝不静默覆盖一个去迁就另一个。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ManualPriceInput {
    pub game_code: String,
    pub game_name: String,
    /// "manual" = 界面单笔录入；"file" = 从 CSV/JSON 导入；其它值一律拒绝。
    pub source: String,
    pub source_url: Option<String>,
    pub listed_price_cny: Option<f64>,
    pub currency_per_yuan: Option<f64>,
    pub yuan_per_currency: Option<f64>,
    /// 游戏币单位原文（万金 / 金 / meso / 个 …），必须填，如实带出。
    pub currency_unit: Option<String>,
    /// 成交日期（Unix 毫秒）；None = 录入当下（series() 会按这个时刻归到成交当天）。
    pub as_of_ms: Option<i64>,
    pub message: Option<String>,
}

/// 校验 + 写入一条或多条手动成交价。
///
/// 直接复用 `record()` 的 INSERT（source 已是 'manual'/'file'，status='ok'，
/// series() 会按 as_of_ms 把手动回填的历史成交归到成交当天而非录入当天）。
/// 任一条非法 → 整批报错（不落半截）。
pub fn record_manual(conn: &Connection, items: &[ManualPriceInput]) -> Result<usize, String> {
    if items.is_empty() {
        return Err("没有可记录的成交价".to_string());
    }
    let now = crate::core::gold_source::now_ms();
    let mut quotes: Vec<GoldQuote> = Vec::with_capacity(items.len());
    for (i, it) in items.iter().enumerate() {
        let name = it.game_name.trim();
        if name.is_empty() {
            return Err(format!("第 {} 条缺游戏名（game_name 不能为空）", i + 1));
        }
        let unit = it.currency_unit.as_ref().map(|s| s.trim().to_string());
        if unit.as_deref().unwrap_or("").is_empty() {
            return Err(format!(
                "第 {} 条（{}）缺游戏币单位（currency_unit 必须填，如 万金 / 金 / meso）",
                i + 1,
                name
            ));
        }
        let per_yuan = it.currency_per_yuan;
        let yuan_per = it.yuan_per_currency;
        // 至少填一个；另一个自动算（1/x）。两个都给且矛盾 → 报错，不静默覆盖。
        let (per_yuan, yuan_per) = match (per_yuan, yuan_per) {
            (None, None) => {
                return Err(format!(
                    "第 {} 条（{}）必须填「1元=N币」或「1币=N元」至少一个",
                    i + 1,
                    name
                ))
            }
            (Some(p), None) => (Some(p), Some(1.0 / p)),
            (None, Some(y)) => (Some(1.0 / y), Some(y)),
            (Some(p), Some(y)) => {
                if p > 0.0
                    && y > 0.0
                    && (1.0 / p - y).abs() > y * 0.05 + 5e-5
                {
                    return Err(format!(
                        "第 {} 条（{}）「1元=N币 {}」与「1币=N元 {}」不自洽，请核对",
                        i + 1,
                        name,
                        p,
                        y
                    ));
                }
                (Some(p), Some(y))
            }
        };
        let src = match it.source.trim() {
            "manual" | "file" => it.source.trim().to_string(),
            "" => "manual".to_string(),
            other => {
                return Err(format!(
                    "第 {} 条 source 只能是 manual / file，收到 {}",
                    i + 1,
                    other
                ))
            }
        };
        let msg = match it.message.as_ref() {
            Some(m) if !m.trim().is_empty() => m.trim().to_string(),
            _ => "人工录入，未独立核实".to_string(),
        };
        let as_of = it.as_of_ms.unwrap_or(now);
        quotes.push(GoldQuote {
            game_code: it.game_code.trim().to_string(),
            game_name: name.to_string(),
            source: src,
            source_url: it
                .source_url
                .clone()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_default(),
            listed_price_cny: it.listed_price_cny,
            currency_per_yuan: per_yuan,
            yuan_per_currency: yuan_per,
            currency_unit: unit,
            status: "ok".to_string(),
            message: msg,
            as_of_ms: as_of,
        });
    }
    record(conn, &quotes)
}

/// 逐款游戏滚掉老快照，每款只留最近 KEEP_PER_GAME 条**自动源**。
///
/// ★ P2-1 改动：只清 `source NOT IN ('manual','file')` 的自动采集行。
///   手动录入 / 文件导入是用户自己记的、可能跨越很久历史，不该被 500 上限误伤滚掉；
///   而且手动数据量小、是「自己的数据」，保留价值高。自动刷新 24×7 跑才会短时间爆量，
///   才需要这个上限来压住库体积。
pub fn purge(conn: &Connection) -> Result<usize, String> {
    // 只在自动源里做 ROW_NUMBER 分区 + 截断，手动/文件行自始至终不动。
    let sql = format!(
        "DELETE FROM gold_snapshot
           WHERE source NOT IN ('manual', 'file')
             AND id IN (
               SELECT id FROM (
                 SELECT id, ROW_NUMBER() OVER (PARTITION BY game_code ORDER BY id DESC) AS rn
                   FROM gold_snapshot
                  WHERE source NOT IN ('manual', 'file')
               ) WHERE rn > {KEEP_PER_GAME}
             )"
    );
    let n = conn.execute(&sql, []).map_err(|e| format!("清理旧快照失败: {}", e))?;
    Ok(n)
}

/// 自动刷新配置
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RefreshCfg {
    pub enabled: bool,
    pub interval_min: i32,
}

/// 允许的配置区间（应用层校验，迁移里不加 CHECK）
pub const INTERVAL_MIN: i32 = 5;
pub const INTERVAL_MAX: i32 = 720;

/// 读配置；表还没行时给默认值（关 + 30 分钟），**不凭空开自动刷新**。
pub fn cfg_get(conn: &Connection) -> Result<RefreshCfg, String> {
    let row: Option<(i64, i32)> = conn
        .query_row(
            "SELECT enabled, interval_min FROM gold_refresh_cfg WHERE id=1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()
        .map_err(|e| e.to_string())?;
    Ok(match row {
        Some((1, m)) => RefreshCfg {
            enabled: true,
            interval_min: m,
        },
        Some((_, m)) => RefreshCfg {
            enabled: false,
            interval_min: m,
        },
        None => RefreshCfg {
            enabled: false,
            interval_min: 30,
        },
    })
}

/// 写配置。非法值一律拒绝并说明（不做静默 clamp —— clamp 会让人以为设成功了）。
pub fn cfg_set(conn: &Connection, enabled: bool, interval_min: i32) -> Result<RefreshCfg, String> {
    if !(INTERVAL_MIN..=INTERVAL_MAX).contains(&interval_min) {
        return Err(format!(
            "刷新间隔必须在 {}–{} 分钟之间，收到 {}",
            INTERVAL_MIN, INTERVAL_MAX, interval_min
        ));
    }
    let ms = crate::core::gold_source::now_ms();
    conn.execute(
        "INSERT INTO gold_refresh_cfg (id, enabled, interval_min, updated_ms) VALUES (1,?1,?2,?3)
         ON CONFLICT(id) DO UPDATE SET enabled=excluded.enabled,
                                       interval_min=excluded.interval_min,
                                       updated_ms=excluded.updated_ms",
        rusqlite::params![enabled as i64, interval_min, ms],
    )
    .map_err(|e| format!("写入刷新配置失败: {}", e))?;
    cfg_get(conn)
}

/// 快照库现状（面板顶上的角标用）
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SnapshotStats {
    pub rows: i64,
    pub games: i64,
    pub first_ms: Option<i64>,
    pub last_ms: Option<i64>,
}

pub fn stats(conn: &Connection) -> Result<SnapshotStats, String> {
    let (rows, games) = conn
        .query_row(
            "SELECT COUNT(*), COUNT(DISTINCT game_code) FROM gold_snapshot",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .map_err(|e| e.to_string())?;
    let bounds: Option<(i64, i64)> = conn
        .query_row(
            "SELECT MIN(saved_ms), MAX(saved_ms) FROM gold_snapshot",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()
        .map_err(|e| e.to_string())?;
    Ok(SnapshotStats {
        rows,
        games,
        first_ms: bounds.map(|b| b.0),
        last_ms: bounds.map(|b| b.1),
    })
}

/// 每款游戏的涨跌（取每款最近两期快照比对）
pub fn movements(conn: &Connection) -> Result<Vec<GoldMovement>, String> {
    // ★ 分两步取，而不是往下推一层"要不要给 delta"：
    //   一条 SQL 里算 LEAD/LAG 再 LEFT JOIN 回自己，olumn 名容易撞车（本项目吃过亏），
    //   而且"只有一期"这种状态需要能**分别**表达清楚，塞进 SQL 边界反而糊。
    // ★ ORDER BY 里必须带上 game_name：阵容外的页面 game_code 是空串，
    //   只按 code 分组会把「天堂:经典版」和「三角洲行动」并成一组，
    //   于是拿天堂的上一期去比三角洲的本期 —— 一条张冠李戴的假涨跌。
    let sql = "SELECT game_code, game_name, source, source_url, listed_price_cny,
                      currency_per_yuan, yuan_per_currency, currency_unit,
                      status, message, as_of_ms, saved_ms
                 FROM gold_snapshot
                ORDER BY game_code, game_name, id";
    let mut stmt = conn.prepare(sql).map_err(|e| e.to_string())?;
    let mut rows: Vec<(String, Vec<(GoldQuote, i64)>)> = Vec::new();
    // 哨兵初值（正常数据里不可能出现）：用空串当初值的话，「阵容外页面 code 为空串」
    // 的首行会被判成"和初值相同"而不建组，第一款游戏整段消失。
    // 哨兵初值（正常数据里不可能出现）：用空串当初值的话，「阵容外页面 code 为空串」
    // 的首行会被判成"和初值相同"而不建组，第一款游戏整段消失。
    let mut cur_code = String::from("sentinel-none");
    // ★ 光比对 code 不够：阵容外页面的 game_code 全是空串，
    //   只按 code 分组会把「天堂:经典版」和「三角洲行动」并成一组，
    //   于是拿天堂的上一期去比三角洲的本期 —— 一条张冠李戴的假涨跌。
    let mut cur_name = String::from("sentinel-none");
    {
        let mapped = stmt
            .query_map([], |r| {
                Ok((
                    GoldQuote {
                        game_code: r.get(0)?,
                        game_name: r.get(1)?,
                        source: r.get(2)?,
                        source_url: r.get(3)?,
                        listed_price_cny: r.get(4)?,
                        currency_per_yuan: r.get(5)?,
                        yuan_per_currency: r.get(6)?,
                        currency_unit: r.get(7)?,
                        status: r.get(8)?,
                        message: r.get(9)?,
                        as_of_ms: r.get(10)?,
                    },
                    r.get::<_, i64>(11)?,
                ))
            })
            .map_err(|e| e.to_string())?;
        for item in mapped {
            let (q, saved) = item.map_err(|e| e.to_string())?;
            if q.game_code != cur_code || q.game_name != cur_name {
                cur_code = q.game_code.clone();
                cur_name = q.game_name.clone();
                rows.push((cur_code.clone(), Vec::new()));
            }
            // 分组刚 push 出来必然存在；万一没有就是数据/顺序变了，
            // 这里 panic 好过静默丢掉一整款游戏的行情。
            match rows.last_mut() {
                Some(g) => g.1.push((q, saved)),
                None => return Err("快照分组异常：分组未创建".to_string()),
            }
        }
    }
    Ok(rows
        .into_iter()
        .filter_map(|(_, seq)| build_movement(seq))
        .collect())
}

/// 走势图上的一天一个点（按**北京时间自然日**聚合，每天取当天最后一次采集）。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GoldPoint {
    /// 北京时间自然日，YYYY-MM-DD
    pub date: String,
    /// 当天最后一次采集的落盘时刻（ms）
    pub saved_ms: i64,
    /// 该次采集对应的**数据**时刻（站上行情是几时的）
    pub as_of_ms: i64,
    /// 1 元能买多少（**原文单位**，展示用）；当天没取到报价时为 null
    pub currency_per_yuan: Option<f64>,
    /// 折算成裸币后的值（画同一把尺子的线用）；当天没取到报价时为 null
    pub bare_per_yuan: Option<f64>,
    pub listed_price_cny: Option<f64>,
    /// ok / unavailable 等；unavailable 时前端应显示为断点而不是 0
    pub status: String,
    /// 这一点的数据来源（dd373 / manual / file …）。手动/文件录入是用户自己的数据，
    /// 必须能审计到「这不是自动抓取来的」，所以逐点带出。
    pub source: String,
}

/// 一段区间内「首 vs 末」的变化。
///
/// ★ 与 `GoldDelta` 同一把尺子和同一套方向定义（别在这里另立一套）：
///   比较的是「1 元能买多少**裸币**」；变多 = 币贬值 = 金价跌（down），变少 = 币升值 = 金价涨（up）。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SeriesChange {
    /// 区间内**第一个有报价**的点（不一定是第一天 —— 第一天可能没取到报价）
    pub from_date: String,
    pub from_bare: f64,
    /// 区间内**最后一个有报价**的点
    pub to_date: String,
    pub to_bare: f64,
    /// 裸币口径之差
    pub delta_bare: f64,
    /// 相对起点的百分比；起点为 0 时给 0，其余字段照实给
    pub delta_pct: f64,
    /// up / down / flat
    pub direction: String,
    /// 两个点之间隔了多少个自然日（同一天则为 0）
    pub span_days: i64,
}

/// 一款游戏的日线序列。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GoldSeries {
    pub game_code: String,
    pub game_name: String,
    pub currency_unit: Option<String>,
    /// 按日期升序。**只有真正采集过的日子才有点** —— 没采集的日子既不补点也不补 0。
    pub points: Vec<GoldPoint>,
    /// 范围内采集过、但**没取到报价**的天数（如实披露，不静默吞掉）
    pub unavailable_days: i64,
    /// 区间首末对比。**不足两个有报价的点时为 None** —— 一个点比不出涨跌，绝不给 0。
    pub change: Option<SeriesChange>,
}

/// 单日序列允许查询的最大天数（再多也没意义：KEEP_PER_GAME=500 条按 30 分钟一次只够约 10 天）。
pub const SERIES_MAX_DAYS: i32 = 366;

/// 读一款游戏近 `days` 天的**日线**走势。
///
/// ★ 为什么要按自然日聚合：自动刷新是 30 分钟一次，直接把原始快照铺到图上，
///   30 天就是一千多个点，既画不动也读不出趋势；而且 `KEEP_PER_GAME` 会滚掉最旧的，
///   原始序列天然是**被截断**的（看着像"只有最近 10 天"，其实是留上限所致，不是没采）。
///   按天取当天最后一次，得到的才是"每天一个收盘价"，与用户「每天存一份」的直觉一致。
///
/// ★ 诚实纪律（与 `movements()` 同源，别在这里破例）：
///   - 没采集过的日子**不出现在 points 里**，绝不插 0（插 0 会把"没采"画成"金价归零"）；
///   - 采集了但没取到报价的日子**照样出一个点**，只是数值为 null（status='unavailable'），
///     前端画成断点；这样"昨天有、今天没"才看得出来，不会被误读成游戏关停；
///   - `unavailable_days` 单独计数，让界面能明说"其中 N 天没取到报价"。
pub fn series(conn: &Connection, game_name: &str, days: i32) -> Result<GoldSeries, String> {
    let name = game_name.trim();
    if name.is_empty() {
        return Err("游戏名不能为空".to_string());
    }
    if days < 1 {
        return Err("天数必须大于 0".to_string());
    }
    if days > SERIES_MAX_DAYS {
        return Err(format!("天数不能超过 {}", SERIES_MAX_DAYS));
    }
    let cutoff = crate::core::gold_source::now_ms() - (days as i64) * 86_400_000;

    // ★ P2-1 改动：按**成交时刻 as_of_ms** 归到对应的北京时间自然日，而不是录入时刻 saved_ms。
    //   理由：手动回填一笔「5 天前的成交价」时，saved_ms 是今天（录入当下），
    //   但那笔成交发生在 5 天前 —— 若按 saved_ms 归桶，它会被画到「今天」而非「成交当天」，
    //   日线就错位了。自动采集的数据 as_of_ms == saved_ms，两种口径等价，切换后既有结果完全不变。
    //   自然日一律按**北京时间 UTC+8** 切（与 cycle_reset 的口径一致；
    //   直接用 unixepoch 会把北京时间早上 8 点前的采集算到前一天去）。
    //   每天取「as_of_ms 最靠后」的那一条 = 该交易日最后一次成交（收盘价语义）；
    //   用 ROW_NUMBER 取 rn=1 比旧写法（MAX(saved_ms) 再 JOIN）更稳，不会因同一天
    //   多条同毫秒而重复出点。
    let sql = "SELECT date(s.as_of_ms / 1000 + 28800, 'unixepoch'),
                      s.saved_ms, s.as_of_ms,
                      s.currency_per_yuan, s.listed_price_cny, s.currency_unit,
                      s.status, s.game_code, s.source
                 FROM gold_snapshot s
                 JOIN (
                   SELECT id FROM (
                     SELECT id,
                            date(as_of_ms / 1000 + 28800, 'unixepoch') AS d,
                            ROW_NUMBER() OVER (
                              PARTITION BY date(as_of_ms / 1000 + 28800, 'unixepoch')
                              ORDER BY as_of_ms DESC, id DESC
                            ) AS rn
                       FROM gold_snapshot
                      WHERE game_name = ?1 AND as_of_ms >= ?2
                   ) WHERE rn = 1
                 ) t ON s.id = t.id
                WHERE s.game_name = ?1
                ORDER BY s.as_of_ms ASC";
    let mut stmt = conn.prepare(sql).map_err(|e| e.to_string())?;
    let mapped = stmt
        .query_map(rusqlite::params![name, cutoff], |r| {
            let per_yuan: Option<f64> = r.get(3)?;
            let unit: Option<String> = r.get(5)?;
            let bare = per_yuan.map(|v| yuan_equivalent(v, unit.as_deref()));
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, i64>(2)?,
                per_yuan,
                r.get::<_, Option<f64>>(4)?,
                unit,
                r.get::<_, String>(6)?,
                r.get::<_, String>(7)?,
                r.get::<_, String>(8)?,
                bare,
            ))
        })
        .map_err(|e| e.to_string())?;

    let mut points: Vec<GoldPoint> = Vec::new();
    let mut unavailable_days = 0i64;
    let mut game_code = String::new();
    // 单位取**最后一天**的；某天没取到报价时该天 unit 为 null，
    // 这时回退到序列里任意一天有值的单位，别让整条线失去单位。
    let mut unit_last: Option<String> = None;
    let mut unit_any: Option<String> = None;
    for row in mapped {
        let (date, saved_ms, as_of_ms, per_yuan, listed, unit, status, code, source, bare) =
            row.map_err(|e| e.to_string())?;
        game_code = code;
        if unit.is_some() {
            unit_last = unit.clone();
            if unit_any.is_none() {
                unit_any = unit.clone();
            }
        }
        if bare.is_none() {
            unavailable_days += 1;
        }
        points.push(GoldPoint {
            date,
            saved_ms,
            as_of_ms,
            currency_per_yuan: per_yuan,
            bare_per_yuan: bare,
            listed_price_cny: listed,
            status,
            source,
        });
    }
    // 首末对比：只拿**有报价**的点，且必须有两个才比（一个点比不出涨跌，绝不给 0）。
    let change = {
        let priced: Vec<&GoldPoint> = points
            .iter()
            .filter(|p| p.bare_per_yuan.is_some())
            .collect();
        if priced.len() < 2 {
            None
        } else {
            let a = priced.first().unwrap();
            let b = priced.last().unwrap();
            let from = a.bare_per_yuan.unwrap_or(0.0);
            let to = b.bare_per_yuan.unwrap_or(0.0);
            let delta = to - from;
            let pct = if from.abs() > f64::EPSILON {
                (delta / from) * 100.0
            } else {
                0.0
            };
            let direction = if (delta / from.abs().max(1e-9)).abs() < 1e-6 {
                "flat"
            } else if delta > 0.0 {
                // 1 元能买到的币变多 = 币贬值 = 对卖金的人来说金价**跌**
                "down"
            } else {
                "up"
            };
            let span_days = diff_days(&a.date, &b.date);
            Some(SeriesChange {
                from_date: a.date.clone(),
                from_bare: from,
                to_date: b.date.clone(),
                to_bare: to,
                delta_bare: delta,
                delta_pct: pct,
                direction: direction.to_string(),
                span_days,
            })
        }
    };

    Ok(GoldSeries {
        game_code,
        game_name: name.to_string(),
        currency_unit: unit_last.or(unit_any),
        points,
        unavailable_days,
        change,
    })
}

/// 两个 YYYY-MM-DD 之间隔了多少个自然日（同日返回 0，解析不出来返回 0 并照实给其余字段）。
///
/// ★ 不引入 chrono：只需要天数差，自己按平闰年算就够，多一个依赖不值当。
fn diff_days(a: &str, b: &str) -> i64 {
    fn to_ord(s: &str) -> Option<i64> {
        let p: Vec<&str> = s.split('-').collect();
        if p.len() != 3 {
            return None;
        }
        let y: i64 = p[0].parse().ok()?;
        let m: i64 = p[1].parse().ok()?;
        let d: i64 = p[2].parse().ok()?;
        if !(1..=12).contains(&m) || !(1..=31).contains(&d) {
            return None;
        }
        // 常见算法：把 3 月当一年的起点，避开闰年在年末的麻烦
        let yy = if m <= 2 { y - 1 } else { y };
        let mm = if m <= 2 { m + 12 } else { m };
        let era = if yy >= 0 { yy } else { yy - 399 } / 400;
        let yoe = yy - era * 400; // [0,399]
        let doy = (153 * (mm - 3) + 2) / 5 + d - 1; // [0,365]
        let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy; // [0,146096]
        Some(era * 146097 + doe - 719468)
    }
    match (to_ord(a), to_ord(b)) {
        (Some(x), Some(y)) => y - x,
        _ => 0,
    }
}

/// 用「按时间排序后最近的两条」算出一条 GoldMovement。
///
/// ★ 关键：一期都没有 / 只有一期 / 两期都没报价 —— 三种情况都要**如实区分**，
///   而不是统一塞个 0 了事（那等于告诉用户"没变化"，是编造）。
fn build_movement(seq: Vec<(GoldQuote, i64)>) -> Option<GoldMovement> {
    let mut seq = seq;
    seq.sort_by(|a, b| a.1.cmp(&b.1));
    let (cur, cur_saved) = seq.last().cloned()?;
    // 上一期 = 紧邻本期之前、且**同一款游戏**的那条（分组已按 code+name 拆好）。
    // 只取快照本身，落盘时刻（saved_ms）不参与比对——要比的是行情不是采集动作。
    let prev_q = match seq
        .iter()
        .rev()
        .skip(1)
        .find(|(q, _)| q.game_name == cur.game_name)
        .map(|(q, _)| q)
    {
        Some(q) => q.clone(),
        // 只有一期也算一条：把当期值照样给出去，但 delta 必须是 None + 明说"还比不了"，
        // 绝不能当成"没变化"（那是在编造）。
        None => {
            let mut m = single_movement(&cur, cur_saved);
            m.message = NO_PREV_NOTE.to_string();
            return Some(m);
        }
    };
    let delta = match (cur.currency_per_yuan, prev_q.currency_per_yuan) {
        (Some(now), Some(before)) => {
            let unit = cur.currency_unit.as_deref().or(prev_q.currency_unit.as_deref());
            let now_bare = yuan_equivalent(now, unit);
            let before_bare = yuan_equivalent(before, unit);
            let delta_currency = now_bare - before_bare;
            let delta_pct = if before_bare.abs() > f64::EPSILON {
                (delta_currency / before_bare) * 100.0
            } else {
                0.0
            };
            let direction = if (delta_currency / before_bare.max(1e-9)).abs() < 1e-6 {
                "flat"
            } else if delta_currency > 0.0 {
                // 1 元能买到的币变多 = 游戏币贬值 = 对卖金的人来说金价**跌**
                "down"
            } else {
                "up"
            };
            Some(GoldDelta {
                delta_currency,
                delta_pct,
                direction: direction.to_string(),
                prev_currency_per_yuan: before_bare,
                // 用「上一期**数据**的时刻」，不是上一期落盘的时刻：
                // 用户要回答的是"跟什么时候比"，不是"什么时候抓的"。
                prev_as_of_ms: prev_q.as_of_ms,
            })
        }
        // 两期至少有一期没报价：给不出任何 delta，同样不能当成 0。
        _ => {
            let mut m = single_movement(&cur, cur_saved);
            m.message = NO_BOTH_PRICE_NOTE.to_string();
            return Some(m);
        }
    };
    let mut m = single_movement(&cur, cur_saved);
    m.prev_as_of_ms = prev_q.as_of_ms;
    m.delta = delta;
    Some(m)
}

/// 由一条快照生成 GoldMovement 的骨架（delta 留空，由调用方填）。
fn single_movement(cur: &GoldQuote, cur_saved: i64) -> GoldMovement {
    GoldMovement {
        game_code: cur.game_code.clone(),
        game_name: cur.game_name.clone(),
        source: cur.source.clone(),
        source_url: cur.source_url.clone(),
        currency_unit: cur.currency_unit.clone(),
        listed_price_cny: cur.listed_price_cny,
        currency_per_yuan: cur.currency_per_yuan,
        yuan_per_currency: cur.yuan_per_currency,
        as_of_ms: cur.as_of_ms,
        prev_as_of_ms: cur_saved,
        delta: None,
        status: cur.status.clone(),
        message: cur.message.clone(),
    }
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

    fn q(code: &str, name: &str, per_yuan: Option<f64>, unit: Option<&str>, ms: i64) -> GoldQuote {
        GoldQuote {
            game_code: code.to_string(),
            game_name: name.to_string(),
            source: "dd373".to_string(),
            source_url: format!("https://www.dd373.com/s-{}.html", code),
            listed_price_cny: per_yuan.map(|_| 100.0),
            currency_per_yuan: per_yuan,
            yuan_per_currency: per_yuan.map(|p| 1.0 / p),
            currency_unit: unit.map(|s| s.to_string()),
            status: if per_yuan.is_some() { "ok" } else { "unavailable" }.to_string(),
            message: String::new(),
            as_of_ms: ms,
        }
    }

    #[test]
    fn 万与亿量级必须折算成裸币才能比() {
        // 95.0000 万金币 vs 100.0000 万金币：裸币口径 950,000 vs 1,000,000
        assert_eq!(yuan_equivalent(95.0, Some("万金币")), 950_000.0);
        assert_eq!(yuan_equivalent(100.0, Some("亿金")), 1e10);
        assert_eq!(yuan_equivalent(97.5, Some("金")), 97.5);
        // 表现层绝不能拿折算值当读数（1元=94.9993万金币 ≠ 94.9993金币）
        assert!(yuan_equivalent(94.9993, Some("万金币")) > 900_000.0);
    }

    #[test]
    fn 只有一期快照时照给当期值但涨跌必须是空而非零() {
        let c = db();
        record(&c, &[q("wow", "魔兽世界", Some(97.0), Some("金"), 1_000)]).unwrap();
        let ms = movements(&c).unwrap();
        assert_eq!(ms.len(), 1, "只有一期也要给一条，否则面板上这一款直接消失");
        assert_eq!(ms[0].currency_per_yuan, Some(97.0), "当期值必须照实给");
        assert!(
            ms[0].delta.is_none(),
            "只有一期时 delta 必须是 None（不能当 0 = 没变化）"
        );
        assert!(
            ms[0].message.contains("再刷新一次"),
            "要说明为什么没涨跌，实际: {}",
            ms[0].message
        );
    }

    #[test]
    fn 两期都有报价时给出方向与百分比() {
        let c = db();
        record(&c, &[q("wow", "魔兽世界", Some(97.0), Some("金"), 1_000)]).unwrap();
        record(&c, &[q("wow", "魔兽世界", Some(90.0), Some("金"), 2_000)]).unwrap();
        let ms = movements(&c).unwrap();
        assert_eq!(ms.len(), 1);
        let d = ms[0].delta.as_ref().expect("两期都有报价应算出 delta");
        // 1元从 97 金掉到 90 金 = 同一块钱能换到的币变少 = 游戏币升值 = 金价涨
        assert_eq!(d.direction, "up");
        assert!((d.delta_currency - (90.0 - 97.0)).abs() < 1e-9, "裸币差应为 -7");
        assert!(d.delta_pct < 0.0, "百分比应为负");
        assert_eq!(ms[0].as_of_ms, 2_000);
        assert_eq!(ms[0].prev_as_of_ms, 1_000);
    }

    #[test]
    fn 上期没报价时不给_delta_且不说没变化() {
        let c = db();
        record(&c, &[q("wow", "魔兽世界", None, None, 1_000)]).unwrap();
        record(&c, &[q("wow", "魔兽世界", Some(90.0), Some("金"), 2_000)]).unwrap();
        let ms = movements(&c).unwrap();
        assert_eq!(ms.len(), 1);
        assert!(
            ms[0].delta.is_none(),
            "上期没报价，delta 必须是 None（不能当成 0 = 没变化）"
        );
        assert!(ms[0].message.contains("无从比较"), "要说明原因");
    }

    #[test]
    fn 抓不到的行情照样进快照这样面板才能区分状态() {
        let c = db();
        let mut a = q("wow", "魔兽世界", Some(97.0), Some("金"), 1_000);
        record(&c, &[a.clone()]).unwrap();
        a.status = "unavailable".to_string();
        a.message = "该游戏页当前没有币商挂单".to_string();
        record(&c, &[a.clone()]).unwrap();
        let st = stats(&c).unwrap();
        assert_eq!(st.rows, 2, "unavailable 也要留痕，否则「昨天有今天没」无从判断");
        assert_eq!(st.games, 1);
    }

    #[test]
    fn 阵容外展示名不同的游戏不会被混成一条() {
        let c = db();
        record(&c, &[
            q("", "天堂:经典版", Some(50.0), Some("金"), 1_000),
            q("", "三角洲行动", Some(60.0), Some("金"), 1_000),
        ])
        .unwrap();
        record(&c, &[
            q("", "天堂:经典版", Some(55.0), Some("金"), 2_000),
            q("", "三角洲行动", Some(58.0), Some("金"), 2_000),
        ])
        .unwrap();
        let ms = movements(&c).unwrap();
        assert_eq!(ms.len(), 2, "两款阵容外游戏应各自算一条，不能共用空 code 分组");
        assert!(ms.iter().any(|m| m.game_name == "天堂:经典版" && m.delta.is_some()));
        assert!(ms.iter().any(|m| m.game_name == "三角洲行动" && m.delta.is_some()));
    }

    #[test]
    fn 刷新配置默认值是关且间隔合法() {
        let c = db();
        let cfg = cfg_get(&c).unwrap();
        assert!(!cfg.enabled, "默认必须关，绝不偷偷自动联网");
        assert_eq!(cfg.interval_min, 30);
        let _ = cfg_set(&c, true, 15).unwrap();
        assert!(cfg_get(&c).unwrap().enabled);
        assert_eq!(cfg_get(&c).unwrap().interval_min, 15);
    }

    #[test]
    fn 非法刷新间隔直接拒绝不做静默钳制() {
        let c = db();
        let e = cfg_set(&c, true, 0).unwrap_err();
        assert!(e.contains("5"), "错误信息应说清合法区间，实际: {}", e);
        assert!(cfg_set(&c, true, 100_000).is_err());
        // 被拒绝后配置不能被写脏
        assert!(!cfg_get(&c).unwrap().enabled);
    }

    #[test]
    fn 保留上限外的最旧快照会被清掉() {
        let c = db();
        let quotes: Vec<GoldQuote> = (0..(KEEP_PER_GAME + 12))
            .map(|i| q("wow", "魔兽世界", Some(90.0 + i as f64), Some("金"), 1_000 + i as i64))
            .collect();
        record(&c, &quotes).unwrap();
        assert_eq!(stats(&c).unwrap().rows, (KEEP_PER_GAME + 12) as i64);
        let n = purge(&c).unwrap();
        assert_eq!(n, 12usize, "多出来的最旧 12 条应被清掉");
        assert_eq!(stats(&c).unwrap().rows, KEEP_PER_GAME as i64);
    }

    /// 直接插一条**落盘时刻可控**的快照。
    /// `record()` 用的是 `now_ms()`，测「多天聚合」必须能自己指定 saved_ms。
    fn ins(c: &Connection, name: &str, per_yuan: Option<f64>, unit: Option<&str>, saved_ms: i64) {
        c.execute(
            "INSERT INTO gold_snapshot
               (game_code, game_name, source, source_url, listed_price_cny,
                currency_per_yuan, yuan_per_currency, currency_unit,
                status, message, as_of_ms, saved_ms)
             VALUES ('wow', ?1, 'dd373', 'https://www.dd373.com/x',
                     ?2, ?3, ?4, ?5, ?6, '', ?7, ?7)",
            rusqlite::params![
                name,
                per_yuan.map(|_| 100.0),
                per_yuan,
                per_yuan.map(|p| 1.0 / p),
                unit,
                if per_yuan.is_some() { "ok" } else { "unavailable" },
                saved_ms,
            ],
        )
        .unwrap();
    }

    /// 北京时间「今天 / 昨天 / 前天…」的**中午 12:00** 时间戳。
    /// 取中午是为了**彻底避开午夜跨日边界** —— 用 now_ms() 直接加减，
    /// 测试恰好跑在 23:59:59 时会随机失败（本项目不吃这种偶发红）。
    fn bj_noon(day_offset: i64) -> i64 {
        let bj = crate::core::gold_source::now_ms() + 8 * 3_600_000;
        let day = bj.div_euclid(86_400_000) + day_offset;
        day * 86_400_000 + 12 * 3_600_000 - 8 * 3_600_000
    }

    #[test]
    fn 同一天多次采集只出一个点且取当天最后一次() {
        let c = db();
        let d0 = bj_noon(0);
        ins(&c, "魔兽世界", Some(90.0), Some("金"), d0);
        ins(&c, "魔兽世界", Some(95.0), Some("金"), d0 + 60_000);
        let s = series(&c, "魔兽世界", 7).unwrap();
        assert_eq!(s.points.len(), 1, "同一天应聚合成一个点，实际: {:?}", s.points.len());
        assert_eq!(s.points[0].currency_per_yuan, Some(95.0), "应取当天最后一次（收盘价语义）");
        assert_eq!(s.currency_unit.as_deref(), Some("金"));
    }

    #[test]
    fn 没采集过的日子不补点也不补零() {
        let c = db();
        ins(&c, "魔兽世界", Some(90.0), Some("金"), bj_noon(-3));
        ins(&c, "魔兽世界", Some(95.0), Some("金"), bj_noon(0));
        let s = series(&c, "魔兽世界", 7).unwrap();
        assert_eq!(s.points.len(), 2, "中间没采的两天绝不能补点，实际: {}", s.points.len());
        assert_ne!(s.points[0].date, s.points[1].date);
        assert!(
            s.points.iter().all(|p| p.bare_per_yuan.is_some()),
            "有报价的日子不能出现 null，更不能用 0 冒充"
        );
    }

    #[test]
    fn 抓不到的日子照样出点但数值为_null_且单独计数() {
        let c = db();
        ins(&c, "魔兽世界", None, None, bj_noon(-1));
        ins(&c, "魔兽世界", Some(95.0), Some("金"), bj_noon(0));
        let s = series(&c, "魔兽世界", 7).unwrap();
        assert_eq!(s.points.len(), 2, "unavailable 那天也要留点，否则「昨天有今天没」无从判断");
        assert!(s.points[0].bare_per_yuan.is_none(), "没取到报价必须是 null，不能是 0");
        assert_eq!(s.points[0].status, "unavailable");
        assert_eq!(s.unavailable_days, 1, "要如实告诉界面有 1 天没取到报价");
        // 单位回退：最后一天没报价（unit 为 null）时，别让整条线失去单位
        assert_eq!(s.currency_unit.as_deref(), Some("金"));
    }

    #[test]
    fn 单位缺失时回退到序列里任意一天有值的单位() {
        let c = db();
        ins(&c, "魔兽世界", Some(90.0), Some("万金币"), bj_noon(-2));
        ins(&c, "魔兽世界", None, None, bj_noon(0));
        let s = series(&c, "魔兽世界", 7).unwrap();
        assert_eq!(s.currency_unit.as_deref(), Some("万金币"));
        assert_eq!(s.points.len(), 2);
        assert_eq!(s.unavailable_days, 1);
    }

    #[test]
    fn 日线按游戏隔离不会串() {
        let c = db();
        ins(&c, "魔兽世界", Some(90.0), Some("金"), bj_noon(0));
        ins(&c, "天堂:经典版", Some(50.0), Some("金"), bj_noon(-1));
        let s = series(&c, "魔兽世界", 7).unwrap();
        assert_eq!(s.points.len(), 1, "只应返回魔兽世界的点");
        assert_eq!(s.game_name, "魔兽世界");
        assert_eq!(s.points[0].currency_per_yuan, Some(90.0));
    }

    #[test]
    fn 天数与游戏名非法直接拒绝不做静默钳制() {
        let c = db();
        assert!(series(&c, "", 7).is_err(), "空游戏名应报错");
        assert!(series(&c, "   ", 7).is_err(), "纯空格也应报错");
        assert!(series(&c, "魔兽世界", 0).is_err(), "0 天应报错");
        assert!(series(&c, "魔兽世界", -1).is_err(), "负数天应报错");
        assert!(series(&c, "魔兽世界", SERIES_MAX_DAYS + 1).is_err(), "超过上限应报错");
    }

    #[test]
    fn 一款游戏都没有快照时返回空序列而不是报错() {
        let c = db();
        let s = series(&c, "查无此游", 30).unwrap();
        assert!(s.points.is_empty(), "没有快照应给空序列，界面才好提示「还没有快照」");
        assert_eq!(s.unavailable_days, 0, "没采集 ≠ 采集了但没报价，不能混计");
        assert!(s.change.is_none(), "没有点自然不该有涨跌");
    }

    #[test]
    fn 区间涨跌用首末两个有报价的点比且方向与movements一致() {
        let c = db();
        // 1元: 100 金 → 90 金 = 同一块钱能换的币变少 = 币升值 = 金价涨（up）
        ins(&c, "魔兽世界", Some(100.0), Some("金"), bj_noon(-2));
        ins(&c, "魔兽世界", Some(95.0), Some("金"), bj_noon(-1));
        ins(&c, "魔兽世界", Some(90.0), Some("金"), bj_noon(0));
        let ch = series(&c, "魔兽世界", 7).unwrap().change.expect("三个有报价的点应算出涨跌");
        assert_eq!(ch.from_date, bj_date(-2));
        assert_eq!(ch.to_date, bj_date(0));
        assert_eq!(ch.from_bare, 100.0);
        assert_eq!(ch.to_bare, 90.0);
        assert_eq!(ch.direction, "up", "1元能买的币变少 = 金价涨");
        assert!(ch.delta_pct < 0.0, "百分比应为 -10%，实际: {}", ch.delta_pct);
        assert_eq!(ch.span_days, 2);
    }

    #[test]
    fn 币贬值时方向是down() {
        let c = db();
        ins(&c, "魔兽世界", Some(90.0), Some("金"), bj_noon(-1));
        ins(&c, "魔兽世界", Some(100.0), Some("金"), bj_noon(0));
        let ch = series(&c, "魔兽世界", 7).unwrap().change.expect("两个有报价的点应算出涨跌");
        assert_eq!(ch.direction, "down", "1元能买的币变多 = 币贬值 = 金价跌");
        assert!(ch.delta_pct > 0.0);
    }

    #[test]
    fn 只有一个有报价的点时不给涨跌也不说没变化() {
        let c = db();
        ins(&c, "魔兽世界", Some(90.0), Some("金"), bj_noon(0));
        let s = series(&c, "魔兽世界", 7).unwrap();
        assert!(s.change.is_none(), "一个点比不出涨跌，绝不能给 0 冒充「没变化」");
        assert_eq!(s.points.len(), 1);
    }

    #[test]
    fn 第一天没取到报价时起点顺延到第一个有报价的点() {
        let c = db();
        ins(&c, "魔兽世界", None, None, bj_noon(-2));
        ins(&c, "魔兽世界", Some(100.0), Some("金"), bj_noon(-1));
        ins(&c, "魔兽世界", Some(90.0), Some("金"), bj_noon(0));
        let s = series(&c, "魔兽世界", 7).unwrap();
        let ch = s.change.expect("应有涨跌");
        assert_eq!(ch.from_date, bj_date(-1), "起点必须是第一个**有报价**的点，不是第一天");
        assert_eq!(ch.from_bare, 100.0);
        assert_eq!(s.unavailable_days, 1);
        assert_eq!(s.points.len(), 3, "没报价那天照样出点");
    }

    #[test]
    fn 万与亿量级混在一起时涨跌仍然算得对() {
        let c = db();
        // 95 万金币 vs 0.9 亿金：裸币口径 950,000 vs 90,000,000
        ins(&c, "魔兽世界", Some(95.0), Some("万金币"), bj_noon(-1));
        ins(&c, "魔兽世界", Some(0.9), Some("亿金"), bj_noon(0));
        let ch = series(&c, "魔兽世界", 7).unwrap().change.expect("应算出涨跌");
        assert_eq!(ch.from_bare, 950_000.0);
        assert_eq!(ch.to_bare, 90_000_000.0);
        assert_eq!(ch.direction, "down", "1元能买的币暴增 = 币大幅贬值");
    }

    #[test]
    fn 日期差按自然日算且跨月跨年正确() {
        assert_eq!(diff_days("2026-10-16", "2026-10-18"), 2);
        assert_eq!(diff_days("2026-10-18", "2026-10-18"), 0);
        assert_eq!(diff_days("2026-02-28", "2026-03-01"), 1, "2026 非闰年");
        assert_eq!(diff_days("2024-02-28", "2024-03-01"), 2, "2024 闰年");
        assert_eq!(diff_days("2025-12-31", "2026-01-01"), 1, "跨年");
        assert_eq!(diff_days("bad", "2026-01-01"), 0, "解析不出来给 0，不 panic");
    }

    // ─────────────── P2-1：手动/文件成交价（manual + file 两态） ───────────────

    /// 构造一条 ManualPriceInput，未指定的字段走默认（减少样板）。
    fn mp(
        name: &str,
        code: &str,
        unit: &str,
        per_yuan: Option<f64>,
        yuan_per: Option<f64>,
        as_of: Option<i64>,
        source: &str,
    ) -> ManualPriceInput {
        ManualPriceInput {
            game_code: code.to_string(),
            game_name: name.to_string(),
            source: source.to_string(),
            source_url: None,
            listed_price_cny: None,
            currency_per_yuan: per_yuan,
            yuan_per_currency: yuan_per,
            currency_unit: Some(unit.to_string()),
            as_of_ms: as_of,
            message: None,
        }
    }

    #[test]
    fn record_manual_校验缺字段报错() {
        let c = db();
        // 缺游戏名
        assert!(record_manual(&c, &[mp("", "", "金", Some(80.0), None, None, "manual")]).is_err());
        // 缺单位（currency_unit 必须填）
        assert!(record_manual(&c, &[mp("魔兽世界", "wow", "", Some(80.0), None, None, "manual")]).is_err());
        // 两个单价都不给
        assert!(record_manual(&c, &[mp("魔兽世界", "wow", "金", None, None, None, "manual")]).is_err());
        // source 非法
        assert!(record_manual(&c, &[mp("魔兽世界", "wow", "金", Some(80.0), None, None, "dd373")]).is_err());
        // 空表报错
        assert!(record_manual(&c, &[]).is_err());
    }

    #[test]
    fn record_manual_自动补反向比例并打标未核实() {
        let c = db();
        let n = record_manual(&c, &[mp("魔兽世界", "wow", "金", Some(80.0), None, None, "manual")]).unwrap();
        assert_eq!(n, 1, "应落 1 条");
        let m = movements(&c).unwrap();
        let m = m.iter().find(|m| m.game_name == "魔兽世界").expect("应有魔兽世界");
        assert_eq!(m.source, "manual", "source 必须标 manual 以便审计");
        assert_eq!(m.currency_per_yuan, Some(80.0));
        assert!((m.yuan_per_currency.unwrap() - 1.0 / 80.0).abs() < 1e-9, "反向比例应自动补 1/80");
        // 「未独立核实」标注写在**快照行**上（movements 因「只有一期」会把 message 改写成交代涨跌说明，
        // 所以这里直接查快照行确认标注确实落了库）。
        let row: (String, String) = c
            .query_row(
                "SELECT source, message FROM gold_snapshot WHERE source='manual' LIMIT 1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(row.0, "manual");
        assert!(
            row.1.contains("未独立核实"),
            "快照行必须默认标注人工录入未核实，实际: {}",
            row.1
        );
        assert_eq!(stats(&c).unwrap().rows, 1);
    }

    #[test]
    fn record_manual_双向矛盾报错不静默覆盖() {
        let c = db();
        // 1元=80金 与 1金=0.5元 完全不自洽（应为 1/80≈0.0125），必须报错
        assert!(
            record_manual(&c, &[mp("魔兽世界", "wow", "金", Some(80.0), Some(0.5), None, "manual")]).is_err()
        );
    }

    #[test]
    fn 手动回填历史成交会落在成交当天而非录入当天() {
        let c = db();
        // 用户今天录入一笔 5 天前的成交价（as_of_ms = 5 天前，saved_ms 自动=现在）
        let n = record_manual(
            &c,
            &[mp("魔兽世界", "wow", "金", Some(80.0), None, Some(bj_noon(-5)), "manual")],
        )
        .unwrap();
        assert_eq!(n, 1);
        // 今天另有一条自动采集
        ins(&c, "魔兽世界", Some(90.0), Some("金"), bj_noon(0));
        let s = series(&c, "魔兽世界", 7).unwrap();
        assert!(
            s.points.iter().any(|p| p.date == bj_date(-5)),
            "5 天前的手动成交必须出现在序列里；实际日期: {:?}",
            s.points.iter().map(|p| &p.date).collect::<Vec<_>>()
        );
        // 且 5 天前那点用的是用户记的 80（不是今天的 90），且来源标 manual 以便审计
        let hist = s.points.iter().find(|p| p.date == bj_date(-5)).unwrap();
        assert_eq!(hist.currency_per_yuan, Some(80.0), "回填点必须用用户记的成交价");
        assert_eq!(hist.source, "manual", "回填点必须标 manual 来源（可审计）");
    }

    #[test]
    fn record_manual_batch_批量导入进入日线() {
        let c = db();
        let items = vec![
            mp("魔兽世界", "wow", "金", Some(70.0), None, Some(bj_noon(-2)), "file"),
            mp("魔兽世界", "wow", "金", Some(75.0), None, Some(bj_noon(-1)), "file"),
            mp("魔兽世界", "wow", "金", Some(80.0), None, Some(bj_noon(0)), "file"),
        ];
        let n = record_manual(&c, &items).unwrap();
        assert_eq!(n, 3);
        let s = series(&c, "魔兽世界", 7).unwrap();
        assert_eq!(s.points.len(), 3, "三笔不同天的导入应出三个点");
        // 区间涨跌用首末（70 → 80）：1元能买的币变多 = 币贬值 = 金价跌（down）
        let ch = s.change.expect("三笔应能算出涨跌");
        assert_eq!(ch.from_bare, 70.0);
        assert_eq!(ch.to_bare, 80.0);
        assert_eq!(ch.direction, "down");
    }

    #[test]
    fn purge_只清自动源不清手动录入行() {
        let c = db();
        // 灌一堆自动源行（>KEEP_PER_GAME），并夹几条手动/file 行
        let auto: Vec<GoldQuote> = (0..(KEEP_PER_GAME + 20))
            .map(|i| q("wow", "魔兽世界", Some(90.0 + i as f64), Some("金"), 1_000 + i as i64))
            .collect();
        record(&c, &auto).unwrap();
        record_manual(&c, &[mp("魔兽世界", "wow", "金", Some(70.0), None, Some(bj_noon(-10)), "manual")])
            .unwrap();
        record_manual(&c, &[mp("魔兽世界", "wow", "金", Some(65.0), None, Some(bj_noon(-9)), "file")])
            .unwrap();
        let before = stats(&c).unwrap().rows;
        assert_eq!(before, (KEEP_PER_GAME + 20 + 2) as i64);
        let n = purge(&c).unwrap();
        // 只清自动源里超出的 20 条；两条手动/file 必须留着
        assert_eq!(n, 20usize, "应只清掉超出的 20 条自动源");
        let after = stats(&c).unwrap();
        assert_eq!(after.rows, (KEEP_PER_GAME + 2) as i64, "手动/file 行必须仍在");
        let manual_rows: i64 = c
            .query_row(
                "SELECT COUNT(*) FROM gold_snapshot WHERE source IN ('manual','file')",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(manual_rows, 2, "手动/file 行必须全部存活（2 条）");
    }
}

/// 测试用：北京时间第 N 天的日期串（与 `bj_noon` 同一套换算，保证自洽）。
#[cfg(test)]
fn bj_date(day_offset: i64) -> String {
    let bj = crate::core::gold_source::now_ms() + 8 * 3_600_000;
    let day = bj.div_euclid(86_400_000) + day_offset;
    // 由「北京日的序号」反推 UTC 日期串（不用 chrono，与 diff_days 同一套算法）
    let ord = day + 719_468; // 还原成 days-from-epoch 的天序号
    let era = if ord >= 0 { ord } else { ord - 146_096 } / 146_097;
    let doe = ord - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let (y, m) = if m <= 2 { (y + 1, m) } else { (y, m) };
    format!("{:04}-{:02}-{:02}", y, m, d)
}
