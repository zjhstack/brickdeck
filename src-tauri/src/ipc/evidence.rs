// Phase 3：收益逐项溯源 —— 给定一条收益行（物品），回放它来自哪几次记账。
//
// ⚠️ 只读查询。不读游戏进程、不读内存、不修改任何数据。
//
// ★ 为什么需要：
//   用户看到「金币 +1,200」时，根本无从判断这是哪次记账来的、是实测还是估算。
//   本命令把该物品的**明细样本**按时间倒序回放出来，每条带角色名、日期、
//   数量、来源类型、置信度 —— 让人一眼看出"这条数是哪条记账来的"。
//
// ★ 口径与 earnings_summary 的 provenance 字段对齐：
//   - 只取 qty>0 的完整体记账（无数据不进收益行，这里也不回放）
//   - confidence 沿用 measured / mixed / estimate 同一套归类
//   - 查不到返回空数组，**绝不返回假数据**

use chrono::TimeZone;
use rusqlite::{Connection, Result as SqlResult};
use serde::{Deserialize, Serialize};
use tauri::State;

use crate::core::earnings::{confidence_raw, parse_outputs};

type Db = std::sync::Mutex<Connection>;

/// 单次回溯最多扫多少**记账记录**（防止超大区间把这一次查询拖死）。
///
/// 触到这个上限时**必须如实上报**（`scan_capped`），
/// 因为此时 `matched` 只是**下限** —— 把它当总数给用户看，就是谎报样本量。
const MAX_SCAN: i64 = 5000;

/// 溯源回放的整体结果。
///
/// ★ v4.49.0：以前这里直接返回 `Vec<EarningEvidence>`，
///   解析不了的 `outputs_json` 被 `continue` 静默吃掉 —— 用户看到"就这 3 条"，
///   实际上库里有 5 条、其中 2 条格式坏了。溯源面板的全部价值就是"这条数是哪次记账来的"，
///   在这个场景里静默丢样本 = 谎报样本量。
/// ★ 口径纪律（v4.49.1）：**字段名必须等于它真实的含义。**
///
/// v4.49.0 出过一个自相矛盾的坑：SQL 里写的是 `LIMIT ?`（截的是**记账记录**），
/// 界面文案却说「样本数超过单次上限」—— 于是会出现
/// 「样本数超过上限 50 条，此处只回放最近 3 条」这种**自己打自己脸**的句子。
/// 根因是**后端拿着 A 口径的数值，前端按 B 口径念出来**。
///
/// 修法：**让每个字段的含义唯一且可在文档里自证**，并要求前端照抄这套定义：
/// - `scanned`   = 实际扫过并检查过的**记账记录**条数（不受下面这些影响）
/// - `matched`   = 扫过的记录里、该物品的 qty>0 **明细样本总数**（**真实值，永不受 limit 裁剪**）
/// - `returned`  = 实际装进 `rows` 的条数 = `min(matched, limit)`
/// - `truncated` = `matched > limit`（由 matched 真实值得出，不再靠"可能还有"去猜）
/// - `scan_capped` = 扫描触及硬上限 → **`matched` 是下限，真实值可能更多，不许当结论用**
#[derive(Debug, Clone, Serialize)]
pub struct EvidenceResult {
    pub rows: Vec<EarningEvidence>,
    /// 实际扫过并检查过的**记账记录**条数（含 qty<=0、被 item_key 过滤掉的）
    pub scanned: i64,
    /// 该物品在已扫记录里的明细样本**总数**（真实值，不受 limit 裁剪）
    pub matched: i64,
    /// `outputs_json` 完全无法解析、未参与回放的记账记录条数
    pub unreadable: i64,
    /// 实际返回的样本条数 = min(matched, limit)
    pub returned: i64,
    /// 是否超过单次回放上限（matched > limit）
    pub truncated: bool,
    /// 扫描触及 `MAX_SCAN` 硬上限 —— 此时 `matched` 只是**下限**，不许当结论用
    pub scan_capped: bool,
    /// 实际生效的回放上限
    pub limit: i64,
}

/// 一条收益明细样本（即某次记账里、对应物品的那个产出项）
#[derive(Debug, Clone, Serialize)]
pub struct EarningEvidence {
    pub completion_id: i64,
    pub account_label: String,
    pub character_name: Option<String>,
    /// 记账发生日期（YYYY-MM-DD）
    pub occurred_on: String,
    pub qty: i64,
    pub unit: Option<String>,
    /// ★ v4.49.0：原始置信度档，**不压成 3 档**。
    ///   observed / confirmed / custom / estimate / stale / unknown
    ///   溯源时用户要能看出"这条是过期了"还是"这条压根没数据"，
    ///   两者都报 `estimate` 等于把"我不知道"说成"我估算了一下"。
    pub confidence: String,
    /// 该次记账的 completed_at（毫秒），便于前端二次排序/展示
    pub as_of_ms: Option<i64>,
    /// 来源类型（中文可读）：实测滚动均值 / 用户自定义 / 模板已确认 / 模板估算 / 手动录入
    pub source_type: String,
}

#[derive(Debug, Deserialize)]
pub struct EvidenceReq {
    pub game_id: i64,
    /// "account" | "game" | "all"
    pub scope: String,
    pub scope_id: Option<i64>,
    /// 要溯源的物品 code（与 EarningLine.item_code 对齐）
    pub item_key: String,
    pub period_start_ms: i64,
    pub period_end_ms: i64,
    /// 最多回放多少条样本（前端默认只展示前 5，这里给足余量）
    pub limit: Option<i64>,
}

#[tauri::command]
pub fn earning_evidence(db: State<Db>, req: EvidenceReq) -> Result<EvidenceResult, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    build_evidence(&conn, &req).map_err(|e| e.to_string())
}

/// 取某物品在指定区间、指定范围内的所有记账样本，按时间倒序（最新在前）。
pub fn build_evidence(conn: &Connection, req: &EvidenceReq) -> SqlResult<EvidenceResult> {
    let mut sql = String::from(
        "SELECT tc.id, tc.completed_at, a.label, ch.name, tc.fill_source, tc.outputs_json
           FROM task_completions tc
           JOIN task_templates t ON t.id = tc.template_id
           LEFT JOIN accounts a ON a.id = tc.account_id
           LEFT JOIN characters ch ON ch.id = tc.character_id
          WHERE tc.completed_at >= ?1 AND tc.completed_at < ?2
            AND t.archived_at IS NULL",
    );
    let mut prms: Vec<rusqlite::types::Value> = vec![
        rusqlite::types::Value::Integer(req.period_start_ms),
        rusqlite::types::Value::Integer(req.period_end_ms),
    ];
    if req.game_id > 0 {
        sql.push_str(&format!(" AND t.game_id = ?{}", prms.len() + 1));
        prms.push(rusqlite::types::Value::Integer(req.game_id));
    }
    // scope=account 时再按账号收窄；game / all 不额外收窄
    if req.scope == "account" {
        if let Some(sid) = req.scope_id {
            sql.push_str(&format!(" AND tc.account_id = ?{}", prms.len() + 1));
            prms.push(rusqlite::types::Value::Integer(sid));
        }
    }
    sql.push_str(" ORDER BY tc.completed_at DESC");

    // ★ v4.49.1：这里**不再写 LIMIT**。
    //   v4.49.0 用 `LIMIT limit+1` 当"多取一条"探针，但 **LIMIT 截的是记账记录**，
    //   而前端按"样本条数"念出来 —— 于是出现「样本数超过上限 50 条，此处只回放最近 3 条」
    //   这种自相矛盾的句子。**根因是后端拿 A 口径的数，前端按 B 口径念。**
    //   现在 `matched` 必须是**真实总数**（永不受 limit 裁剪），`limit` 只决定装多少条进 rows。
    let limit = req.limit.unwrap_or(200).max(1);

    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt
        .query_map(rusqlite::params_from_iter(prms), |r| {
            Ok((
                r.get::<_, i64>(0)?,             // tc.id
                r.get::<_, i64>(1)?,             // tc.completed_at
                r.get::<_, Option<String>>(2)?,  // a.label
                r.get::<_, Option<String>>(3)?,  // ch.name
                r.get::<_, String>(4)?,          // tc.fill_source
                r.get::<_, Option<String>>(5)?,  // tc.outputs_json
            ))
        })?;

    let mut out: Vec<EarningEvidence> = Vec::new();
    let mut scanned = 0i64;
    let mut matched = 0i64;
    let mut unreadable = 0i64;
    let mut scan_capped = false;

    for row in rows {
        // 扫描预算见底：还有更早的记账没扫到 → 如实上报，不许把 matched 当总数用。
        // 它此时只是**下限**，界面必须照这个口径说出来。
        if scanned >= MAX_SCAN {
            scan_capped = true;
            break;
        }
        let (cid, completed_at, acct_label, ch_name, fill_source, json) = row?;
        scanned += 1;
        let fills = match parse_outputs(json.as_deref()) {
            Some(f) => f,
            // ★ 解析失败**不再静默丢弃**：计入 unreadable 并随结果返回。
            //   界面据此告诉用户"另有 N 条格式异常未参与回放"，
            //   而不是让人以为区间内就这几次记账。
            None => {
                unreadable += 1;
                continue;
            }
        };
        for f in fills {
            let qty = match f.qty {
                Some(q) if q > 0 => q,
                _ => continue,
            };
            // ★ 只回放目标物品的明细；别的物品不串场
            if f.item_code != req.item_key {
                continue;
            }
            matched += 1;
            // matched 照数，**它是真实总数**；rows 只装前 limit 条
            if (out.len() as i64) < limit {
                out.push(EarningEvidence {
                    completion_id: cid,
                    account_label: acct_label.clone().unwrap_or_default(),
                    character_name: ch_name.clone(),
                    occurred_on: fmt_date(completed_at),
                    qty,
                    unit: f.unit.clone(),
                    confidence: confidence_raw(f.confidence).to_string(),
                    as_of_ms: Some(completed_at),
                    source_type: source_label(&fill_source),
                });
            }
        }
    }

    let returned = out.len() as i64;
    Ok(EvidenceResult {
        rows: out,
        scanned,
        matched,
        unreadable,
        returned,
        // truncated 由 matched 的**真实值**得出 —— 不再靠"多取一条"去猜
        truncated: matched > limit,
        scan_capped,
        limit,
    })
}

/// completed_at（毫秒）→ YYYY-MM-DD
///
/// ★ 必须用**本地时区（+08:00）**而不是 UTC：
///   北京时间早上 8 点前记的账，UTC 还停在前一天 23 点，
///   按 UTC 格式化会把今天的账显示成昨天 —— 逐条核对时这是致命的错位。
fn fmt_date(ms: i64) -> String {
    let tz = chrono::FixedOffset::east_opt(8 * 3600)
        .or_else(|| chrono::FixedOffset::east_opt(0))
        .unwrap();
    match chrono::Utc.timestamp_millis_opt(ms).single() {
        Some(dt) => dt.with_timezone(&tz).format("%Y-%m-%d").to_string(),
        None => String::new(),
    }
}

/// fill_source 原文 → 中文可读来源类型
fn source_label(s: &str) -> String {
    match s {
        "user_rolling_avg" => "实测滚动均值",
        "user_custom" => "用户自定义",
        "template_confirmed" => "模板已确认",
        "template_estimate" => "模板估算",
        "manual" => "手动录入",
        other => other,
    }
    .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    /// ★ 回归守卫：日期必须按本地时区（+08:00）算，不能按 UTC。
    ///   北京时间 2026-09-20 07:00 = UTC 2026-09-19 23:00。
    ///   按 UTC 取日期会得到 09-19 —— 早上 8 点前记的账会被算到前一天，
    ///   逐条核对时这是致命错位。
    #[test]
    fn 日期按本地时区而不是utc() {
        let ms = chrono::Utc
            .with_ymd_and_hms(2026, 9, 19, 23, 0, 0)
            .unwrap()
            .timestamp_millis();
        assert_eq!(fmt_date(ms), "2026-09-20", "UTC 23:00 应是北京时间次日 07:00");
    }

    #[test]
    fn 日期对中午无影响() {
        let ms = chrono::Utc
            .with_ymd_and_hms(2026, 9, 20, 4, 0, 0)
            .unwrap()
            .timestamp_millis();
        assert_eq!(fmt_date(ms), "2026-09-20");
    }

    #[test]
    fn 来源类型翻译成中文() {
        assert_eq!(source_label("user_rolling_avg"), "实测滚动均值");
        assert_eq!(source_label("template_estimate"), "模板估算");
        // 未知来源原样返回，不编造
        assert_eq!(source_label("whatever"), "whatever");
    }

    // ───────────────── v4.49.0 溯源诚实性 ─────────────────

    /// 区间上界要盖住夹具写的 `completed_at`（1e12 起步），否则一条都扫不到。
    fn ev_req(item: &str, limit: Option<i64>) -> EvidenceReq {
        EvidenceReq {
            game_id: 0,
            scope: "all".into(),
            scope_id: None,
            item_key: item.into(),
            period_start_ms: 0,
            period_end_ms: 9_000_000_000_000,
            limit,
        }
    }

    /// 造库：复用 migrate 已 seed 的模板与账号，插入指定条数的记账。
    ///
    /// ★ 刻意**不自己 INSERT games** —— migrate 会 seed 全套游戏/模板/账号，
    ///   自己插 id=1 会撞车（earnings.rs 的 seed_record 踩过同样的坑）。
    /// ★ 每条用不同 `cycle_key` —— (模板, 账号, 角色, 周期键) 上有唯一索引。
    fn ev_mem(outputs: &[&str]) -> Connection {
        let mut c = Connection::open_in_memory().unwrap();
        c.execute_batch("PRAGMA foreign_keys = ON;").unwrap();
        crate::data::migrate::run(&c).unwrap();
        let tpl: i64 = c
            .query_row("SELECT id FROM task_templates LIMIT 1", [], |r| r.get(0))
            .expect("migrate 应已 seed 模板");
        let acct: i64 = c
            .query_row("SELECT id FROM accounts LIMIT 1", [], |r| r.get(0))
            .unwrap();
        for (i, js) in outputs.iter().enumerate() {
            let at = 1_000_000_000_000i64 + i as i64 * 1000;
            c.execute(
                "INSERT INTO task_completions
                   (uuid, account_id, template_id, character_id, cycle_key, completed_at,
                    is_draft, fill_source, fill_confidence, outputs_json, created_at)
                 VALUES (?1, ?2, ?3, NULL, ?4, ?5, 0, 'manual', 'observed', ?6, ?5)",
                rusqlite::params![
                    format!("uu-ev-{i}"),
                    acct,
                    tpl,
                    format!("ck-ev-{i}"),
                    at,
                    js
                ],
            )
            .unwrap();
        }
        c
    }

    /// ★ 回归守卫：只有**确实还存在更多**时才报截断，绝不虚报。
    ///   旧代码直接 `LIMIT N`：命中 N 条时用户以为区间内就这几次记账。
    ///   v4.49.0 改用「多取一条」探针 —— 拿得出第 N+1 条才敢说还有，
    ///   拿不出就是"确实只有这些"，不拿"可能还有"去吓唬用户。
    #[test]
    fn 溯源确认还有更多时报截断() {
        let js = r#"[{"item_code":"金币","qty":100,"unit":"gold","confidence":"observed"}]"#;
        let c = ev_mem(&[js, js, js, js]);
        let r = build_evidence(&c, &ev_req("金币", Some(3))).unwrap();
        assert_eq!(r.returned, 3, "只回放到上限");
        assert!(r.truncated, "库里 4 条只回放 3 条，必须报『还有更多』");
    }

    #[test]
    fn 溯源刚好取完不谎报还有更多() {
        let js = r#"[{"item_code":"金币","qty":100,"unit":"gold","confidence":"observed"}]"#;
        let c = ev_mem(&[js, js, js]);
        // 命中数恰好 == limit，但探针取第 4 条取不到 → 确实只有 3 条
        let r = build_evidence(&c, &ev_req("金币", Some(3))).unwrap();
        assert_eq!(r.returned, 3);
        assert!(!r.truncated, "库里就 3 条，limit 恰好等于它，不能谎报还有更多");

        let c2 = ev_mem(&[js, js]);
        let r2 = build_evidence(&c2, &ev_req("金币", Some(10))).unwrap();
        assert_eq!(r2.returned, 2);
        assert!(!r2.truncated);
        assert_eq!(r2.matched, 2);
        assert_eq!(r2.unreadable, 0);
    }

    /// ★ 回归守卫：outputs_json 坏掉的记账必须计入 unreadable 上报，
    ///   绝不能静默 `continue` —— 旧版会让用户以为"就这几次"。
    #[test]
    fn 溯源遇到坏json如实计数而不是静默丢弃() {
        let good = r#"[{"item_code":"金币","qty":100,"unit":"gold","confidence":"observed"}]"#;
        let c = ev_mem(&[good, "{ 这不是 JSON", good]);
        let r = build_evidence(&c, &ev_req("金币", Some(100))).unwrap();
        assert_eq!(r.returned, 2, "两条好的照样回放");
        assert_eq!(r.unreadable, 1, "坏的那条必须如实上报，不能假装不存在");
        assert_eq!(r.scanned, 3, "扫过 3 条（含坏的那条）");
    }

    /// ★ 回归守卫：溯源要给**原始档位**，不能压成 3 档。
    ///   `stale`（已过期，该修正）和 `unknown`（压根没数据）压成 `estimate`，
    ///   等于把"我不知道"说成"我估算了一下"。
    #[test]
    fn 溯源保留原始置信度档位() {
        let c = ev_mem(&[
            r#"[{"item_code":"金币","qty":100,"confidence":"observed"}]"#,
            r#"[{"item_code":"金币","qty":100,"confidence":"stale"}]"#,
            r#"[{"item_code":"金币","qty":100,"confidence":"unknown"}]"#,
            r#"[{"item_code":"金币","qty":100,"confidence":"estimate"}]"#,
            r#"[{"item_code":"金币","qty":100}]"#,
        ]);
        let r = build_evidence(&c, &ev_req("金币", Some(100))).unwrap();
        // 夹具按 i 递增写 completed_at，倒序回放即 i 从大到小
        let got: Vec<&str> = r.rows.iter().map(|x| x.confidence.as_str()).collect();
        assert_eq!(
            got,
            vec!["custom", "estimate", "unknown", "stale", "observed"],
            "缺字段 = custom（用户确认过的真实值）；estimate / stale / unknown 必须各归各"
        );
        assert!(
            r.rows.iter().any(|x| x.confidence == "stale"),
            "已过期必须能被单独认出来，否则用户不会去修正它"
        );
    }

    /// ★ 回归守卫（v4.49.1）：**`matched` 必须是真实总数，不受回放上限影响。**
    ///
    /// 旧实现在 SQL 层写 `LIMIT limit+1` —— 截的是**记账记录**，
    /// 于是库里有 5 条、limit=2 时只扫到 3 条记录、`matched` 报 3，
    /// 前端再照着念「命中 3 条 · 样本数超过上限 2 条」—— 自己打自己脸。
    /// 现在 `matched` 由全量扫描得出，`limit` 只裁 `rows`。
    #[test]
    fn matched是真实总数不受回放上限影响() {
        let js = r#"[{"item_code":"金币","qty":100,"unit":"gold","confidence":"observed"}]"#;
        let c = ev_mem(&[js, js, js, js, js]);
        let r = build_evidence(&c, &ev_req("金币", Some(2))).unwrap();

        assert_eq!(r.matched, 5, "库里就是 5 条，matched 必须照实报总数不许被 limit 砍");
        assert_eq!(r.returned, 2, "rows 受单次回放上限约束");
        assert_eq!(r.rows.len(), 2);
        assert!(r.truncated, "matched(5) > limit(2) 就该报还有更多");
        assert_eq!(r.scanned, 5, "5 条记录都扫过了");
        assert!(!r.scan_capped, "没触到硬上限就不许祭出『可能偏少』的免责声明");
    }

    /// ★ 回归守卫：**少渲染不等于少命中**。
    ///   前端只 list 前 5 条是很常见的取舍，但必须同时给出 matched 让"还有多少"可查，
    ///   否则「下面只列 5 条」会被读成「就这 5 条」。
    #[test]
    fn 回放上限之外的命中数仍然可得() {
        let js = r#"[{"item_code":"金币","qty":100,"unit":"gold","confidence":"observed"}]"#;
        let c = ev_mem(&[js; 12]);
        let r = build_evidence(&c, &ev_req("金币", Some(5))).unwrap();
        assert_eq!(r.returned, 5);
        assert_eq!(r.matched, 12, "界面要能说出『命中 12 条、这里只列 5 条』");
        assert_eq!(r.matched - r.returned, 7, "被折叠的条数前端可直接算出来");
    }
}
