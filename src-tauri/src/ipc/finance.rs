// T-COST-01 / T-RATE-01 IPC：成本反摊与汇率台账
// ⚠️ 只做本地计算与记录。不抓取任何第三方平台行情。

use rusqlite::Connection;
use std::sync::Mutex;
use tauri::State;

use crate::core::cost::{
    self, AllocationRequest, AllocationResult, CostItem, TargetCostRequest, TargetCostResult,
    UpsertCost,
};
use crate::core::currency;
use crate::core::exchange::{
    self, BulkRateRow, BulkResult, NetProceeds, ParseLine, RateRecord, RateSuggestion, RecordRate,
};
use crate::core::log;
use crate::core::payout::{self, PayoutGuide};
use crate::core::risk::{self, RiskReport};
use crate::core::integrity::{self, IntegrityReport, TemplateGap};

type Db = Mutex<Connection>;

#[tauri::command]
pub fn list_costs(db: State<Db>) -> Result<Vec<CostItem>, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    // 复用 allocate 的读取逻辑（days=30, 无时长时 hourly=0）
    let r = cost::allocate(
        &conn,
        AllocationRequest {
            days: 30,
            play_minutes: 0,
            revenue_cents: 0,
            game_id: None,
        },
    )
    .map_err(|e| e.to_string())?;
    Ok(r.items)
}

#[tauri::command]
pub fn save_cost(db: State<Db>, cost: UpsertCost) -> Result<i64, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    cost::upsert_cost(&conn, cost).map_err(|e| e.to_string())
}

/// 删除一条成本项。本体在 core::cost::delete_cost。
#[tauri::command]
pub fn delete_cost(db: State<Db>, id: i64) -> Result<(), String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    cost::delete_cost(&conn, id).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn allocate_cost(db: State<Db>, req: AllocationRequest) -> Result<AllocationResult, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    cost::allocate(&conn, req).map_err(|e| e.to_string())
}

/// ★ v4.62.0 T-D04：养成 / Build 目标成本透视
///
/// 按 scope 把已登记成本项聚到一个具体目标（游戏 / 账号 / 角色），全局项始终并入。
/// 只做聚合，不编路线模板、不估算练级耗时（见 `core::cost::cost_by_target` 的诚实边界注释）。
#[tauri::command]
pub fn cost_by_target(db: State<Db>, req: TargetCostRequest) -> Result<TargetCostResult, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    cost::cost_by_target(&conn, req).map_err(|e| e.to_string())
}

/// 计算到手价
///
/// ★ 这里曾有两个必须记住的坑（都真实存在过）：
///   1. `average_rate(&conn, game_id, "gold", 10)` —— 币种**写死成 gold**，
///      于是只有 DNF 算得对；诛仙的银两、梦幻西游的梦幻币、
///      PoE2 的混沌石全都被套上了 DNF 金价。
///   2. `.unwrap_or(0.003)` —— 台账里没有汇率时，用了一个**凭空写死的汇率**兜底。
///      那个 0.003 是 0004_cost_health.sql 注释里的举例（100万金币=30元），
///      示例值被抄成了生产兜底值 → 用户没录任何汇率却看到了一个"算出来"的金额。
///   现在：币种来自调用方或该游戏的 base_currency；没有汇率就如实返回未折算。
#[tauri::command]
pub fn calc_net_proceeds(
    db: State<Db>,
    game_id: i64,
    platform: String,
    qty: i64,
    ratio: Option<f64>,
    currency_code: Option<String>,
) -> Result<NetProceeds, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;

    // 币种：调用方指定优先，否则取该游戏的基准通货
    let code = match currency_code.filter(|c| !c.trim().is_empty()) {
        Some(c) => Some(c),
        None => currency::base_currency(&conn, game_id).map_err(|e| e.to_string())?,
    };
    let code = match code {
        Some(c) => c,
        None => {
            return Ok(exchange::net_proceeds_no_rate(
                qty,
                "",
                "该游戏没有设置基准通货，无法折算。请先在游戏信息里补上 base_currency".to_string(),
            ))
        }
    };

    // 未传偏离度时按默认费率；传了则查档位
    let (fee, rejected) = match ratio {
        Some(r) => {
            exchange::fee_for_ratio(&conn, game_id, &platform, r).map_err(|e| e.to_string())?
        }
        None => (50, false), // 默认 5%
    };

    // ★ 没有汇率就**不折算**。不返回 0 元，也不用任何默认汇率。
    let rate = currency::latest_rate(&conn, game_id, &code).map_err(|e| e.to_string())?;
    let rate = match rate {
        Some(r) => r,
        None => {
            let name = currency::currency_name(&conn, game_id, &code).unwrap_or_else(|| code.clone());
            return Ok(exchange::net_proceeds_no_rate(
                qty,
                &code,
                format!(
                    "汇率台账里还没有「{}（{}）」的成交记录，算不得到手价。\
                     到「汇率台账」把你自己的真实成交价记一笔，这里就会开始按你的行情算。",
                    name, code
                ),
            ));
        }
    };

    Ok(exchange::net_proceeds(
        qty,
        &rate.currency_code,
        rate.cents_per_unit,
        fee,
        rejected,
    ))
}

/// ★ v4.56.0：返回类型从 `i64`（汇率 id）换成 `RateWriteResult`。
///   多带一个 `recomputed_days` —— 补完价到底把哪几天的金额补上了，
///   界面要如实说，就得有个真数；只回 id 的话前端只能猜（猜就是撒谎）。
#[tauri::command]
pub fn record_exchange(
    db: State<Db>,
    req: RecordRate,
) -> Result<exchange::RateWriteResult, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    exchange::record_rate(&conn, req).map_err(|e| e.to_string())
}

/// ★ v4.57.0：成交金额「建议值」的只读查询。
///
/// 只在用户要录一笔汇率、且该币种已有历史成交时给一个参照；
/// 系统**绝不**把建议代填进台账（代填 = 把可能不是真实成交的数写进去）。
/// 要不要采纳、采纳多少，一律由用户点「填入建议值」决定。
#[tauri::command]
pub fn suggest_rate(
    db: State<Db>,
    game_id: i64,
    currency_code: String,
    qty: i64,
) -> Result<RateSuggestion, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    exchange::suggest_rate(&conn, game_id, &currency_code, qty, 10).map_err(|e| e.to_string())
}

/// ★ v4.24.0 A3：批量粘贴的**解析预览**（只解析、不写库）。
///
/// 逐行返回成功/失败，失败行**一定带回原因** —— 静默丢弃等于数据凭空消失。
/// 命中外部参考区间且偏离 >3 倍时附 `warn`（只提醒复核，不覆盖用户的值）。
#[tauri::command]
pub fn parse_rate_preview(
    db: State<Db>,
    text: String,
    default_game_code: Option<String>,
) -> Result<Vec<ParseLine>, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    Ok(exchange::parse_rate_text(
        &conn,
        &text,
        default_game_code.as_deref(),
    ))
}

/// ★ v4.24.0 A3：批量写入汇率。逐行独立写，单行失败不影响其它行。
#[tauri::command]
pub fn record_rates_bulk(db: State<Db>, rows: Vec<BulkRateRow>) -> Result<BulkResult, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    Ok(exchange::record_rates_bulk(&conn, rows))
}

#[tauri::command]
pub fn list_rates(
    db: State<Db>,
    game_id: i64,
    currency_code: String,
    limit: Option<i64>,
) -> Result<Vec<RateRecord>, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    exchange::recent_rates(&conn, game_id, &currency_code, limit.unwrap_or(20))
        .map_err(|e| e.to_string())
}

/// ★ v4.86.0：导出汇率成交台账（不带 limit，币种留空 = 全部币种）。只读命令。
///
/// 导入通道（`record_rates_bulk`）的另一半 —— 自己录的真实成交价得能备份。
#[tauri::command]
pub fn export_rates(
    db: State<Db>,
    game_id: i64,
    currency_code: Option<String>,
) -> Result<Vec<RateRecord>, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    exchange::export_rates(&conn, game_id, currency_code.as_deref()).map_err(|e| e.to_string())
}

/// 更新一条汇率记录（cents_per_unit / 手续费 / 平台 / 备注 / 置信度 / 观察时间），
/// 并按该游戏重算先前缺汇率折不出钱的那些天。本体在 core::exchange::update_rate。
#[tauri::command]
pub fn update_rate(db: State<Db>, id: i64, req: exchange::UpdateRate) -> Result<usize, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    exchange::update_rate(&conn, id, &req).map_err(|e| e.to_string())
}

/// 删除一条汇率记录，并按该游戏重算派生收益。本体在 core::exchange::delete_rate。
#[tauri::command]
pub fn delete_rate(db: State<Db>, id: i64) -> Result<usize, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    exchange::delete_rate(&conn, id).map_err(|e| e.to_string())
}

/// 某游戏在汇率表里**实际出现过**的通货编号（含样本数与最新观测时间）
///
/// ★ v4.0.0 修的是什么：
///   「趋势报表」原来是在前端**硬编码**一份通货别名表
///     `['gold', '金币', 'meso', '银两']`
///   然后对每个游戏挨个去试（`list_rates`），命中一个就 break。
///   7 款游戏 × 4 个别名 = 最多 **28 次串行 IPC**。两个后果都是实打实的：
///     1) **静默漏币种**：梦幻西游的「梦幻币」、流放之路 2 的「chaos」（混沌石）、
///        火炬之光的「ember」、永恒之塔 2 的「kinah」——一个都不在别名表里，
///        于是这些游戏在该页面**永远空白**，而界面还会说"没有数据"。
///        这与项目里那条铁律直接冲突：**"不产出"和"取不到"是两件事**。
///     2) 首次进入该页要串行等 28 次请求，网格机器上明显卡顿。
///   改成后端一次 GROUP BY 查清：既不会漏币种，也只剩 1 次请求。
///
/// ⚠️ 这里刻意**不猜**币种名 —— 只回汇率表里真出现过的。
///    没出现过就返回空数组，前端如实说"还没有这个游戏的汇率样本"。
#[tauri::command]
pub fn list_rate_currencies(
    db: State<Db>,
    game_id: i64,
) -> Result<Vec<serde_json::Value>, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    let mut st = conn
        .prepare(
            "SELECT currency_code,
                    COUNT(*)                AS samples,
                    MAX(observed_at)        AS last_at
               FROM exchange_rates
              WHERE game_id = ?1
                AND currency_code IS NOT NULL AND TRIM(currency_code) <> ''
              GROUP BY currency_code
              ORDER BY samples DESC, currency_code",
        )
        .map_err(|e| e.to_string())?;
    let rows = st
        .query_map(rusqlite::params![game_id], |r| {
            Ok(serde_json::json!({
                "currency_code": r.get::<_, String>(0)?,
                "samples": r.get::<_, i64>(1)?,
                "last_at": r.get::<_, Option<i64>>(2)?,
            }))
        })
        .map_err(|e| e.to_string())?;
    rows.collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string())
}

/// 变现路径提示卡片（v4.5.0 / M-B1）
///
/// ★ 只提示官方渠道 + 风险 + 免责，**不承诺收益、不编网址**。
///   错误路径写结构化日志（core::log），但错误仍按现有纪律原样返回给前端 toast。
#[tauri::command]
pub fn payout_guide(db: State<Db>, game_id: i64) -> Result<PayoutGuide, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    match payout::payout_guide(&conn, game_id) {
        Ok(g) => Ok(g),
        Err(e) => {
            log::error_kv(
                "finance",
                "payout_guide",
                "生成变现提示失败",
                &[("game_id".into(), game_id.to_string()), ("err".into(), e.clone())],
            );
            Err(e)
        }
    }
}

/// 风险总览评估面（v4.6.0 / M-C 风险族 T-G01–G07）
///
/// ★ 只评估、不操作。汇总账号封禁 / 多开合规 / 汇率跳档 / 数据陈旧 /
///   收益可信度 / 周限额度红线 / 模板覆盖 七类风险，每条带数据证据。
///   错误路径写结构化日志，但原样返回给前端 toast。
#[tauri::command]
pub fn risk_assessment(db: State<Db>, game_id: i64) -> Result<RiskReport, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    match risk::risk_assessment(&conn, game_id) {
        Ok(r) => Ok(r),
        Err(e) => {
            log::error_kv(
                "finance",
                "risk_assessment",
                "生成风险总览失败",
                &[("game_id".into(), game_id.to_string()), ("err".into(), e.clone())],
            );
            Err(e)
        }
    }
}

/// 数据完整性复核（v4.6.0 / M-A 数据完整性 · 候选 6/7 数据诚实）
///
/// ★ 只查询、只报告，绝不改用户数据。覆盖周期键合法性 / 模板 cycle 合法 /
///   汇率陈旧 / 孤儿外键 / 死配额池，以及 game_events 空表的诚实提示。
#[tauri::command]
pub fn data_integrity(db: State<Db>) -> Result<IntegrityReport, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    match integrity::data_integrity(&conn) {
        Ok(r) => Ok(r),
        Err(e) => {
            log::error_kv(
                "finance",
                "data_integrity",
                "数据完整性体检失败",
                &[("err".into(), e.clone())],
            );
            Err(e)
        }
    }
}

/// 模板近空引导（v4.6.0 / 候选 6/7 数据诚实）
///
/// ★ 每款游戏的任务模板覆盖情况；近空时引导用户自建模板，绝不编攻略充数。
#[tauri::command]
pub fn template_gaps(db: State<Db>) -> Result<Vec<TemplateGap>, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    match integrity::template_gaps(&conn) {
        Ok(r) => Ok(r),
        Err(e) => {
            log::error_kv(
                "finance",
                "template_gaps",
                "模板近空扫描失败",
                &[("err".into(), e.clone())],
            );
            Err(e)
        }
    }
}
