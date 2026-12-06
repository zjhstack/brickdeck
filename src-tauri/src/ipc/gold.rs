// v4.31.0 金价行情 IPC（只读采集公开网页，不碰游戏、不碰账号）
//
// ★ v4.34.0 追加：快照相关命令。
//   采集 → 落快照 → 比对上一期 → 给涨跌。拆成几条命令的理由：
//   · gold_refresh           = 采集 +（可选）落盘，一次拿回最新结果（自动刷新走这条）；
//   · gold_snapshot_movements = 只比对已落盘的快照，不联网（手动「看涨跌」走这条）；
//   · gold_snapshot_stats    = 只报快照行数 / 覆盖款数 / 最早最近，不联网；
//   · gold_lineup_coverage   = sync 命令，只报 14 款阵容的覆盖情况，不联网不落盘。
//   自动刷新默认**关**且由前端驱动，后端不自己起线程 ——
//   起了无名线程没人关得掉，出网失败还会留下没人看的错误日志。

use rusqlite::Connection;
use std::sync::Mutex;
use tauri::State;

type Db = Mutex<Connection>;

use crate::core::gold_bridge;
use crate::core::gold_source::{self, GoldQuote};
use crate::core::gold_snapshot;

/// 拉取各来源站的游戏币行情。
///
/// ★ 返回的是**真实采集结果**：抓到的游戏 status="ok" 带价格；
///   抓不到的 status="unavailable" 并在 message 里写明原因。
///   任何情况下后端都不会凭空补一个价格 —— 界面直接如实展示这份结果。
#[tauri::command]
pub async fn gold_quotes() -> Result<Vec<GoldQuote>, String> {
    let quotes = tauri::async_runtime::spawn_blocking(gold_source::all_quotes)
        .await
        .map_err(|e| format!("金价采集线程异常: {}", e))?;
    Ok(quotes)
}

/// 采集一轮：返回最新行情，并可选地把这一轮落成本地快照。
///
/// `record=true` 写入 gold_snapshot（append-only），此后涨跌幅就有"上一期"可比。
#[tauri::command]
pub async fn gold_refresh(db: State<'_, Db>, record: Option<bool>) -> Result<Vec<GoldQuote>, String> {
    let quotes = gold_quotes().await?;
    if record == Some(true) {
        let conn = db.lock().map_err(|e| e.to_string())?;
        gold_snapshot::record(&conn, &quotes).map_err(|e| format!("落快照失败: {}", e))?;
        gold_snapshot::purge(&conn).map_err(|e| format!("清理旧快照失败: {}", e))?;
    }
    Ok(quotes)
}

/// 比对每款游戏最近两条快照，算出涨跌幅。
///
/// 只有一期、或两期里有一期没报价时，delta 一律为 None 并带原因（不编 0）。
#[tauri::command]
pub async fn gold_snapshot_movements(db: State<'_, Db>) -> Result<Vec<gold_snapshot::GoldMovement>, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    gold_snapshot::movements(&conn)
}

/// 快照库现状：总条数 / 覆盖游戏数 / 最早与最近一次落盘时刻。
#[tauri::command]
pub async fn gold_snapshot_stats(db: State<'_, Db>) -> Result<gold_snapshot::SnapshotStats, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    gold_snapshot::stats(&conn)
}

/// 读一款游戏近 `days` 天的**日线**走势（按北京时间自然日聚合，每天取当天最后一次采集）。
///
/// ★ v4.77.0 新增。快照本来就一直在落（`gold_refresh(record:true)`），
///   但此前**没有任何命令能把历史读出来** —— 数据攒着没人用，用户只能看"本期 vs 上期"。
///   这条命令把本地已采到的历史变成一条真正的走势曲线。
/// ★ 不联网、不补数据：没采集过的日子不出点，采集了但没报价的日子出点但数值为 null。
#[tauri::command]
pub async fn gold_price_trend(
    db: State<'_, Db>,
    game_name: String,
    days: i32,
) -> Result<gold_snapshot::GoldSeries, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    gold_snapshot::series(&conn, &game_name, days)
}

/// 读自动刷新配置（默认关 + 30 分钟，绝不偷偷联网）。
#[tauri::command]
pub async fn gold_refresh_cfg_get(db: State<'_, Db>) -> Result<gold_snapshot::RefreshCfg, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    gold_snapshot::cfg_get(&conn)
}

/// 写自动刷新配置。间隔非法时**报错**，不做静默钳制（钳了会让人以为设成功了）。
#[tauri::command]
pub async fn gold_refresh_cfg_set(
    db: State<'_, Db>,
    enabled: bool,
    interval_min: i32,
) -> Result<gold_snapshot::RefreshCfg, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    gold_snapshot::cfg_set(&conn, enabled, interval_min)
}

#[tauri::command]
pub fn gold_lineup_coverage() -> Vec<gold_source::LineupCoverage> {
    gold_source::lineup_coverage()
}

/// 逐款「取价入口」清单：这款游戏去哪能看到真实挂牌价、是自动采还是人工取。
///
/// ★ v4.133.0。此前「无源」只告诉你没有数据，没告诉你**下一步该做什么**；
///   这条命令把 2026-11-05 的平台实测结论按游戏摊开给界面。
/// ★ sync、不联网、不落盘：纯常量表，点了就返回。
#[tauri::command]
pub fn gold_price_entry_points() -> Vec<gold_source::PriceEntry> {
    gold_source::price_entries()
}

/// 8 个平台的可采性台账（可采 / 需登录 / 加密 / 不可达 / 不适用）+ 实测证据。
///
/// ★ v4.133.0。面板用它回答「为什么只有 DD373 有数据」——每条都带日期与证据，
///   不是「我们懒得做」。sync、不联网。
#[tauri::command]
pub fn gold_platform_audit() -> Vec<gold_source::PlatformAudit> {
    gold_source::platform_audits()
}

/// 预览「把本次采集到的挂牌价写进汇率」——**不写库**，只给一张可核对/可勾选的表。
///
/// ★ v4.117.0：这是「金价 → 收益」那段一直缺的桥。真库 `exchange_rates` 长期 0 条，
///   于是 `account_health_daily` 最近 5 天的 `revenue_cents` 全是 0 ——
///   打卡在发生，只是没有汇率可乘。这里把 DD373 的公开价整理成 `cents_per_unit`，
///   并**逐行说明能不能写、为什么不能写**（单位认不出 / 币种对不上 / 你手填过）。
///
/// ★ 采集（联网）在锁外做：`spawn_blocking` 里跑完再拿库锁，
///   否则一次 3 秒的采集会把整个应用的其他 IPC 全堵住。
#[tauri::command]
pub async fn gold_rate_bridge_preview(
    db: State<'_, Db>,
) -> Result<gold_bridge::BridgePreview, String> {
    let quotes = tauri::async_runtime::spawn_blocking(gold_source::all_quotes)
        .await
        .map_err(|e| format!("金价采集线程异常: {}", e))?;
    let conn = db.lock().map_err(|e| e.to_string())?;
    gold_bridge::preview(&conn, &quotes)
}

/// 把用户勾选的行情写进 `exchange_rates`，并按游戏重算受影响日期的收益。
///
/// ★ `rows` 是预览原样回传，但**前端传来的数字一律不可信**：
///   `cents_per_unit` / `status` 都在后端按 `unit_raw` + `platform_per_yuan` 重算，
///   前端改了也写不进一个错的数量级（见 `core::gold_bridge::apply`）。
#[tauri::command]
pub fn gold_rate_bridge_apply(
    db: State<Db>,
    rows: Vec<gold_bridge::BridgeRow>,
    picked: Vec<String>,
) -> Result<gold_bridge::BridgeApplyResult, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    gold_bridge::apply(&conn, &rows, &picked)
}

/// 手动记一笔真实成交价（P2-1：manual + file 两态的「单笔」入口）。
///
/// ★ 合规边界：这是**用户自己的数据**，后端只负责落盘与口径换算，
///   **绝不替用户校验真伪**，每条自动打标「人工录入，未独立核实」。
///   不动现有自动抓取（dd373）链路，只在它之外叠加用户可控源。
/// ★ 单笔与批量共用 `record_manual` 的校验：任一条非法整批报错，不落半截。
#[tauri::command]
pub async fn gold_manual_record(
    db: State<'_, Db>,
    item: gold_snapshot::ManualPriceInput,
) -> Result<usize, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    gold_snapshot::record_manual(&conn, std::slice::from_ref(&item))
}

/// 批量手动记录（P2-1：CSV/JSON 文件导入的入口，source 由前端标 'file'）。
///
/// 每条都经 `record_manual` 的校验；任一条非法 → 整批报错（不因前几条已合法就落半截）。
/// 返回实际写入行数。录入完成请前端自行刷新 snapshots（movements / stats / trend）。
#[tauri::command]
pub async fn gold_manual_record_batch(
    db: State<'_, Db>,
    items: Vec<gold_snapshot::ManualPriceInput>,
) -> Result<usize, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    gold_snapshot::record_manual(&conn, &items)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 说明：Tauri 命令的 async 包装在单测里跑不了（需要 App 实例），
    /// 所以这里只断言**结构可序列化 / 模块接口可用**，
    /// 真正的快照逻辑在 core/gold_snapshot.rs 的单测里覆盖。
    #[test]
    fn 快照结构均可序列化() {
        fn assert_ser<T: serde::Serialize>(_: &T) {}
        let s = gold_snapshot::SnapshotStats {
            rows: 0,
            games: 0,
            first_ms: None,
            last_ms: None,
        };
        assert_ser(&s);
        let c = gold_snapshot::RefreshCfg {
            enabled: false,
            interval_min: 30,
        };
        assert_ser(&c);
        let d = gold_snapshot::GoldDelta {
            delta_currency: 0.0,
            delta_pct: 0.0,
            direction: "flat".to_string(),
            prev_currency_per_yuan: 0.0,
            prev_as_of_ms: 0,
        };
        assert_ser(&d);
    }
}
