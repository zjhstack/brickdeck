// ★ v4.76.0 星元趋势（P1-1）
//
// 背景（与用户敲定的三件事）：
//   ① 粒度 = 按账号每日（镜像 account_health_daily 的收益粒度）
//   ② 来源 = 手动每日录入「+」一次性 CSV/JSON 导入
//   ③ 图表 = 累计 / 日增 可切换折线
//
// ⚠️ 全部只基于本地已记录的数据，不做任何游戏探测、不编任何星元值。
//   没有录入就是没有数据 —— 趋势图如实留白，绝不画 0 值线。

use rusqlite::Connection;
use serde::{Deserialize, Serialize};

/// 单账号单日星元录入请求（手动录入入口）
#[derive(Debug, Clone, Deserialize)]
pub struct UpsertXingyuan {
    pub account_id: i64,
    pub date: String,
    pub amount: i64,
    /// manual | import，默认 manual
    pub source: Option<String>,
    pub note: Option<String>,
}

/// 写入/更新某账号某天的星元值。
///
/// ★ 覆盖语义（不是 manual+派生 拆分）：星元的两条录入路径 —— 手动录入 与 一次性导入 ——
///   都是「写这一天的星元值」，后者只是批量版，不存在「多条来源相加」的需求，
///   所以直接覆盖（后写覆盖先写）。这与 revenue_cents 的派生口径**刻意不同**，
///   因为那里有「手工 + 场次 + 打卡 + 数量×单价」四路正交来源必须相加，
///   而这里只有「手动 vs 导入」两条等价路径，相加会把同一天的值翻倍。
///
/// ★ note 用 COALESCE：手动录入不覆盖导入时带回的备注、反之亦然，避免互相抹掉。
///   amount 永远覆盖 —— 因为同一天只有一个真实星元值。
pub fn upsert_xingyuan(conn: &Connection, req: UpsertXingyuan) -> rusqlite::Result<()> {
    let now = now_ms();
    let source = req.source.clone().unwrap_or_else(|| "manual".to_string());
    conn.execute(
        "INSERT INTO account_xingyuan_daily
           (account_id, date, xingyuan_amount, source, note, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6)
         ON CONFLICT(account_id, date) DO UPDATE SET
           xingyuan_amount = excluded.xingyuan_amount,
           source          = excluded.source,
           note            = COALESCE(excluded.note, account_xingyuan_daily.note),
           updated_at      = excluded.updated_at",
        rusqlite::params![req.account_id, req.date, req.amount, source, req.note, now],
    )?;
    Ok(())
}

/// 删除某账号某天的星元记录（按自然键 account_id + date）。
/// 返回删除的行数：0 = 那天本来就没录过（不是错误）。
pub fn delete_xingyuan(conn: &Connection, account_id: i64, date: &str) -> rusqlite::Result<usize> {
    conn.execute(
        "DELETE FROM account_xingyuan_daily WHERE account_id = ?1 AND date = ?2",
        rusqlite::params![account_id, date],
    )
}

/// 趋势图上的一个数据点：当天值 + 截至当天的累计值。
///
/// ★ 累计在前端决定显隐（累计视图 vs 日增视图都用这一个序列切字段），
///   不在这里拆成两张表 —— 一张表带两个字段，前端切换零成本。
#[derive(Debug, Clone, Serialize)]
pub struct XingyuanPoint {
    pub date: String,
    pub daily: i64,
    pub cumulative: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct XingyuanTrend {
    pub from: String,
    pub to: String,
    /// 真实有记录的天数（≠ 窗口天数；没记录的日子不补 0）
    pub days: i64,
    /// 请求窗口天数（0 = 全部历史）
    pub window_days: i64,
    pub points: Vec<XingyuanPoint>,
    /// 窗口内每日值之和
    pub total_amount: i64,
    pub has_data: bool,
    /// ★ v4.119.0：按账号拆分的序列，对齐到 `points` 的同一日期轴。
    ///   daily/cumulative 中 `None` = 该账号当天无记录（折线断点，绝不补 0）。
    ///   用于「分账号对比」视图：一眼看出哪些号产出高、哪些号摸鱼。
    ///   空 Vec = 没有任何账号在窗口内有记录（与 has_data=false 等价）。
    pub accounts: Vec<XingyuanAccountSeries>,
}

/// ★ v4.119.0：单个账号在窗口内的星元序列，对齐到 `XingyuanTrend.points` 的日期轴。
///
/// ★ 诚实性：缺失日期用 `None` 表示断点，绝不填 0（填 0 会被误读成「那天星元是 0」）。
///   - `daily`：`None` = 当天无记录。
///   - `cumulative`：首个记录日之前为 `None`；首个记录日之后，缺失日**沿用上次累计**（持有），
///     因为「累计总量」不会因为某天没记录而减少 —— 这是真实语义，不是编造。
#[derive(Debug, Clone, Serialize)]
pub struct XingyuanAccountSeries {
    pub account_id: i64,
    pub account_label: String,
    /// 对齐 `points` 日期轴的每日值；`None` = 该账号当天无记录。
    pub daily: Vec<Option<i64>>,
    /// 对齐同一日期轴的累计值；首个记录日之前为 `None`，之后沿用上次累计。
    pub cumulative: Vec<Option<i64>>,
}

/// 导出的一行台账（★ v4.86.0：导入通道的另一半）
///
/// 字段与**导入格式**对齐（`account_id` / `account_label` + `date` + `amount`），
/// 所以导出的文件可以**原样再导回来**，不用另写一套格式。
/// `source` / `note` 是导出才有的附加列，导入时忽略（导入只取账号/日期/数量）。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "snake_case")]
pub struct XingyuanExportRow {
    pub account_id: i64,
    pub account_label: String,
    pub date: String,
    pub amount: i64,
    pub source: String,
    pub note: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "snake_case")]
pub struct XingyuanExport {
    pub from: String,
    pub to: String,
    pub rows: Vec<XingyuanExportRow>,
    /// 行数（= rows.len()，前端不用再算一遍）
    pub count: usize,
    /// 窗口内每日值之和
    pub total_amount: i64,
}

/// 导出星元台账的原始行（按账号 × 日期，未聚合）。
///
/// ★ 为什么不能用 `xingyuan_trend` 代替导出：trend 是按日期 **SUM 聚合**后的序列，
///   丢掉了账号维度 —— 导出来的文件里没有账号，**导不回去**（导入必须知道是哪个账号）。
///   导出要能闭环，就得给原始行。
///
/// 与 trend 同口径：只导**真实记录过的行**，绝不补 0、绝不补空日期。
pub fn export_xingyuan(
    conn: &Connection,
    game_id: Option<i64>,
    days: i64,
) -> rusqlite::Result<XingyuanExport> {
    let raw_to = today_local();
    // 与 xingyuan_trend 完全一致的上界口径：窗口模式到今天，全部历史放到极远，
    // 否则晚于今天的手填日期会被漏掉。
    let to_bound = if days > 0 { raw_to.clone() } else { "9999-12-31".to_string() };
    let from = if days > 0 { shift_days(&raw_to, -(days - 1)) } else { "0001-01-01".to_string() };

    let mut stmt = conn.prepare(
        "SELECT h.account_id, h.date, h.xingyuan_amount,
                COALESCE(h.source, 'manual'), h.note
           FROM account_xingyuan_daily h
           JOIN accounts a ON a.id = h.account_id
          WHERE h.date >= ?1 AND h.date <= ?2
            AND (?3 IS NULL OR a.game_id = ?3)
          ORDER BY h.date, h.account_id",
    )?;
    let accounts = load_accounts(conn, game_id)?;
    let rows = stmt
        .query_map(rusqlite::params![from, to_bound, game_id], |r| {
            let aid: i64 = r.get(0)?;
            Ok(XingyuanExportRow {
                account_id: aid,
                account_label: label_of(aid, &accounts),
                date: r.get(1)?,
                amount: r.get(2)?,
                source: r.get(3)?,
                note: r.get(4)?,
            })
        })?
        .filter_map(Result::ok)
        .collect::<Vec<_>>();

    let total_amount = rows.iter().map(|r| r.amount).sum::<i64>();
    let count = rows.len();
    Ok(XingyuanExport {
        from,
        to: if days > 0 { raw_to } else { to_bound },
        rows,
        count,
        total_amount,
    })
}

/// ★ v4.119.0：把 per-(account, date) 的原始聚合，对齐到 `date_axis`（= trend.points 的日期序列），
/// 产出每个账号的 `daily` / `cumulative` 向量。
///
/// 设计要点（守住诚实红线）：
///   - 日期轴用 `date_axis`（按 YYYY-MM-DD 升序的联合日期），所有账号共用同一条 X 轴才能叠加对比。
///   - `daily`：`None` = 该账号当天无记录。
///   - `cumulative`：首个记录日之前为 `None`；之后沿用上次累计（持有），缺失日不回退、不补 0。
///
/// 纯函数 → 易测；不碰数据库，只做内存对齐。
pub fn build_account_series(
    date_axis: &[String],
    raw: &[(i64, String, i64)],
    labels: &std::collections::HashMap<i64, String>,
) -> Vec<XingyuanAccountSeries> {
    use std::collections::BTreeMap;

    // 按账号分组，再按日期（BTreeMap 自动按 YYYY-MM-DD 升序）累计每日值
    let mut by_acct: BTreeMap<i64, BTreeMap<String, i64>> = BTreeMap::new();
    for (aid, date, amt) in raw {
        by_acct
            .entry(*aid)
            .or_default()
            .insert(date.clone(), *amt);
    }

    let mut out = Vec::with_capacity(by_acct.len());
    for (aid, dmap) in by_acct {
        let first_date = dmap.keys().next().cloned(); // BTreeMap 首键 = 最早记录日
        let mut daily = Vec::with_capacity(date_axis.len());
        let mut cumulative = Vec::with_capacity(date_axis.len());
        let mut cum: Option<i64> = None;
        for date in date_axis {
            let amt = dmap.get(date).copied();
            daily.push(amt);
            match amt {
                Some(a) => {
                    cum = Some(cum.unwrap_or(0).saturating_add(a));
                    cumulative.push(cum);
                }
                None => {
                    if first_date.as_deref().map_or(false, |f| date.as_str() < f) {
                        // 首个记录日之前：累计无意义 → None
                        cumulative.push(None);
                    } else if cum.is_some() {
                        // 首个记录日之后：缺失日持有上次累计（真实语义）
                        cumulative.push(cum);
                    } else {
                        cumulative.push(None);
                    }
                }
            }
        }
        out.push(XingyuanAccountSeries {
            account_id: aid,
            account_label: labels
                .get(&aid)
                .cloned()
                .unwrap_or_else(|| aid.to_string()),
            daily,
            cumulative,
        });
    }
    out
}

/// 按日期聚合星元（真实存在的日期，绝不补 0），并计算累计。
///
/// - `game_id`：`None` = 全部游戏
/// - `days`：窗口天数（7/30/90）；`<= 0` = 全部历史
///
/// ★ 诚实性核心：返回的 points 只含数据库里**真实记录过的日期**。
///   没记录的日子既不插入 0 点、也不画 0 值线 —— 否则会被误读成「那天星元是 0 / 没产出」。
pub fn xingyuan_trend(
    conn: &Connection,
    game_id: Option<i64>,
    days: i64,
) -> rusqlite::Result<XingyuanTrend> {
    let raw_to = today_local();
    // ★ 窗口模式：上界 = 今天（窗口右端）。
    //   「全部历史」模式：上界放到极远，确保**所有已记录日期**都被纳入——
    //   否则用 `to=今天` 作上界会把任何晚于今天的记录（例如用户手填了未来日期）漏掉。
    let to_bound = if days > 0 {
        raw_to.clone()
    } else {
        "9999-12-31".to_string()
    };
    let from = if days > 0 {
        shift_days(&raw_to, -(days - 1))
    } else {
        "0001-01-01".to_string()
    };

    let mut stmt = conn.prepare(
        "SELECT h.date, COALESCE(SUM(h.xingyuan_amount), 0)
           FROM account_xingyuan_daily h
           JOIN accounts a ON a.id = h.account_id
          WHERE h.date >= ?1 AND h.date <= ?2
            AND (?3 IS NULL OR a.game_id = ?3)
          GROUP BY h.date
          ORDER BY h.date",
    )?;
    let rows = stmt.query_map(rusqlite::params![from, to_bound, game_id], |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))
    })?;

    let mut points = Vec::new();
    let mut cum = 0i64;
    let mut total = 0i64;
    for row in rows {
        let (date, daily) = row?;
        cum = cum.saturating_add(daily);
        total = total.saturating_add(daily);
        points.push(XingyuanPoint {
            date,
            daily,
            cumulative: cum,
        });
    }

    // ★ v4.119.0：按账号拆分的序列（对齐到上面的 date 轴）。
    //   先取 (account_id, date, SUM) 的原始聚合，再交给纯函数对齐。
    let accounts_all = load_accounts(conn, game_id)?;
    let labels: std::collections::HashMap<i64, String> = accounts_all
        .iter()
        .map(|(id, label)| (*id, label.clone()))
        .collect();
    let mut astmt = conn.prepare(
        "SELECT h.account_id, h.date, COALESCE(SUM(h.xingyuan_amount), 0)
           FROM account_xingyuan_daily h
           JOIN accounts a ON a.id = h.account_id
          WHERE h.date >= ?1 AND h.date <= ?2
            AND (?3 IS NULL OR a.game_id = ?3)
          GROUP BY h.account_id, h.date
          ORDER BY h.account_id, h.date",
    )?;
    let raw: Vec<(i64, String, i64)> = astmt
        .query_map(rusqlite::params![from, to_bound, game_id], |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)?))
        })?
        .filter_map(Result::ok)
        .collect();
    let date_axis: Vec<String> = points.iter().map(|p| p.date.clone()).collect();
    let accounts = build_account_series(&date_axis, &raw, &labels);

    // ★ 实有记录时 `to` 取真实最新一天；没记录才回退到今天（窗口右端）。
    //   这样「最近一天」显示的是真有数据的那天，而不是永远显示今天。
    let to = if points.is_empty() {
        raw_to.clone()
    } else {
        points.last().unwrap().date.clone()
    };

    let days_rec = points.len() as i64;
    Ok(XingyuanTrend {
        from,
        to,
        days: days_rec,
        window_days: days,
        points,
        total_amount: total,
        has_data: days_rec > 0,
        accounts,
    })
}

// ─────────────────────────────────────────────────────────────
// ★ v4.76.0：一次性 CSV/JSON 导入
//
// 文本格式（每行一条，分隔符容忍逗号/制表符/空白/中文逗号）：
//     账号标识, 日期(YYYY-MM-DD), 星元数量
//   账号标识 = 数字账号 id，或**精确匹配**的账号标签（label）。
//
// JSON 格式（对象数组）：
//     [{"account_id":1,"date":"2026-01-01","amount":100},
//      {"account_label":"1001 · 白银区","date":"2026-01-01","amount":50}]
//
// ★ 诚实性：解析不出的行、账号匹配不到的行，一律原样返回到 skipped，
//   绝不静默丢弃（静默丢 = 用户以为导入成功、其实少了一部分）。
// ─────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Serialize)]
pub struct XingyuanImportLine {
    pub account_id: i64,
    pub account_label: String,
    pub date: String,
    pub amount: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct XingyuanImportPreview {
    pub rows: Vec<XingyuanImportLine>,
    /// 原样行 + 失败原因
    pub skipped: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct XingyuanCommitResult {
    /// 真正写入/覆盖的行数
    pub written: usize,
    /// mode=skip 时，因已存在而被跳过的行数
    pub skipped_existing: usize,
    /// 解析失败 / 账号未匹配 的原始行（原因附后）
    pub skipped: Vec<String>,
}

/// 预览：解析文本，不写库。
pub fn preview_xingyuan_import(
    conn: &Connection,
    game_id: Option<i64>,
    text: &str,
) -> rusqlite::Result<XingyuanImportPreview> {
    let accounts = load_accounts(conn, game_id)?;
    let mut rows = Vec::new();
    let mut skipped = Vec::new();

    let trimmed = text.trim_start();
    if trimmed.starts_with('[') {
        // JSON 路径
        match serde_json::from_str::<serde_json::Value>(text) {
            Ok(serde_json::Value::Array(arr)) => {
                for v in arr {
                    let aid = v.get("account_id").and_then(|x| x.as_i64()).or_else(|| {
                        v.get("account_id")
                            .and_then(|x| x.as_f64())
                            .map(|f| f as i64)
                    });
                    let alabel = v
                        .get("account_label")
                        .and_then(|x| x.as_str())
                        .map(|s| s.to_string());
                    let date = v.get("date").and_then(|x| x.as_str()).map(|s| s.to_string());
                    let amount = v
                        .get("amount")
                        .and_then(|x| x.as_i64())
                        .or_else(|| v.get("amount").and_then(|x| x.as_f64()).map(|f| f as i64));
                    let token: Option<String> = match (aid, &alabel) {
                        (Some(id), _) => Some(id.to_string()),
                        (None, Some(l)) => Some(l.clone()),
                        _ => None,
                    };
                    let (date, amount) = match (date, amount) {
                        (Some(d), Some(a)) => (d, a),
                        _ => {
                            skipped.push(format!(
                                "{} → 缺 date 或 amount",
                                short_json(&v)
                            ));
                            continue;
                        }
                    };
                    match token {
                        Some(t) => match resolve_account_id(&t, &accounts) {
                            Some(id) => rows.push(XingyuanImportLine {
                                account_id: id,
                                account_label: label_of(id, &accounts),
                                date,
                                amount,
                            }),
                            None => skipped.push(format!(
                                "{} → 账号未匹配: {}",
                                short_json(&v),
                                t
                            )),
                        },
                        None => skipped.push(format!("{} → 缺账号标识", short_json(&v))),
                    }
                }
            }
            _ => skipped.push(
                "JSON 解析失败：应为对象数组 [{account_id|account_label, date, amount}]".to_string(),
            ),
        }
    } else {
        // 文本路径
        for raw in text.lines() {
            let line = raw.trim();
            if line.is_empty() {
                continue;
            }
            match parse_amount_line(line) {
                Some((acct, date, amount)) => match resolve_account_id(&acct, &accounts) {
                    Some(id) => {
                        rows.push(XingyuanImportLine {
                            account_id: id,
                            account_label: label_of(id, &accounts),
                            date,
                            amount,
                        });
                    },
                    None => skipped.push(format!("{} → 账号未匹配: {}", line, acct)),
                },
                None => skipped.push(format!("{} → 无法解析（需「账号标识, 日期, 数量」）", line)),
            }
        }
    }

    Ok(XingyuanImportPreview { rows, skipped })
}

/// 落库：按预览结果写入 account_xingyuan_daily。
///
/// - `mode = "overwrite"`：同 (账号, 日期) 已存在 → 覆盖星元值（source 标 import）。
/// - `mode = "skip"`：已存在 → 跳过，绝不吞掉那一行原来的手动/历史值。
///
/// ★ 幂等：uuid 式固定键不适用这里（主键是业务键 account_id+date），但
///   ON CONFLICT 保证重复提交同一份文本不会报错、不会重复计数。
pub fn commit_xingyuan_import(
    conn: &Connection,
    game_id: Option<i64>,
    text: &str,
    mode: &str,
) -> rusqlite::Result<XingyuanCommitResult> {
    let pv = preview_xingyuan_import(conn, game_id, text)?;
    let now = now_ms();
    let mut written = 0usize;
    let mut skipped_existing = 0usize;
    let skipped = pv.skipped.clone();

    for r in &pv.rows {
        if mode == "skip" {
            let exists: i64 = conn.query_row(
                "SELECT COUNT(*) FROM account_xingyuan_daily WHERE account_id=?1 AND date=?2",
                rusqlite::params![r.account_id, r.date],
                |x| x.get(0),
            )?;
            if exists > 0 {
                skipped_existing += 1;
                continue;
            }
        }
        conn.execute(
            "INSERT INTO account_xingyuan_daily
               (account_id, date, xingyuan_amount, source, note, created_at, updated_at)
             VALUES (?1, ?2, ?3, 'import', NULL, ?4, ?4)
             ON CONFLICT(account_id, date) DO UPDATE SET
               xingyuan_amount = excluded.xingyuan_amount,
               source          = 'import',
               updated_at      = excluded.updated_at",
            rusqlite::params![r.account_id, r.date, r.amount, now],
        )?;
        written += 1;
    }

    Ok(XingyuanCommitResult {
        written,
        skipped_existing,
        skipped,
    })
}

// ───────────────────────────── 内部工具 ─────────────────────────────

/// 把一行文本拆成 (账号标识, 日期, 数量)。
///
/// 容忍的分隔：逗号 / 制表符 / 空白 / 全角空格 / 中文逗号。
/// 账号标签可能含空格（如「1001 · 白银区」），所以：
///   · 先用日期（固定 YYYY-MM-DD）和末尾整数（数量）这两根「钉」定位，
///   · 中间剩下的全部当作账号标识并归一化空白后回贴。
fn parse_amount_line(raw: &str) -> Option<(String, String, i64)> {
    let line = raw.trim();
    if line.is_empty() {
        return None;
    }
    let date = find_date(line)?;
    // 去掉日期，剩下账号 + 数量
    let rest = line.replacen(&date, " ", 1);
    let toks: Vec<&str> = rest
        .split(|c| matches!(c, ',' | '\t' | '，' | ' ' | '　'))
        .filter(|s| !s.is_empty())
        .collect();
    if toks.len() < 2 {
        return None;
    }
    // 数量是最后一个 token
    let amount: i64 = match toks.last()?.parse::<i64>() {
        Ok(v) => v,
        Err(_) => return None,
    };
    // 账号标识 = 除最后一个 token 之外的全部，空白归一化回贴（处理标签里的空格）
    let acct = normalize_ws(&toks[..toks.len() - 1].join(" "));
    if acct.is_empty() {
        return None;
    }
    Some((acct, date, amount))
}

/// 在字符串里找第一个 YYYY-MM-DD。
///
/// ★ 必须在**字节切片**上做匹配，最后再 `String::from_utf8` 拼回 ——
///   不能对 `&str` 用 `s[i..i+10]` 按字节下标切片：一旦字符串里夹了中文（多字节 UTF-8），
///   下标很容易落在字符中间，Rust 会直接 panic（"byte index is not a char boundary"）。
///   日期本身是纯 ASCII，所以只取这 10 个 ASCII 字节转回 String 是安全的。
fn find_date(s: &str) -> Option<String> {
    let b = s.as_bytes();
    if b.len() < 10 {
        return None;
    }
    let mut i = 0usize;
    while i <= b.len() - 10 {
        let w = &b[i..i + 10];
        let mut ok = true;
        for (idx, &ch) in w.iter().enumerate() {
            let good = if idx == 4 || idx == 7 { ch == b'-' } else { ch.is_ascii_digit() };
            if !good {
                ok = false;
                break;
            }
        }
        if ok {
            // 边界保护：前后不应紧贴数字（避免把更长数字串截断误判）
            let prev_digit = i > 0 && b[i - 1].is_ascii_digit();
            let next_digit = i + 10 < b.len() && b[i + 10].is_ascii_digit();
            if prev_digit || next_digit {
                i += 1;
                continue;
            }
            return String::from_utf8(w.to_vec()).ok();
        }
        i += 1;
    }
    None
}

fn normalize_ws(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// 读取（可选按游戏过滤的）账号 (id, label) 列表
fn load_accounts(conn: &Connection, game_id: Option<i64>) -> rusqlite::Result<Vec<(i64, String)>> {
    let (sql, params): (&str, Vec<rusqlite::types::Value>) = match game_id {
        Some(g) => (
            "SELECT id, label FROM accounts WHERE game_id=?1",
            vec![g.into()],
        ),
        None => ("SELECT id, label FROM accounts", vec![]),
    };
    let mut stmt = conn.prepare(sql)?;
    let rows = stmt.query_map(rusqlite::params_from_iter(params.iter()), |r| {
        Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?))
    })?;
    rows.collect()
}

/// 解析账号标识 → 账号 id。数字优先按 id 匹配；否则按 label 精确（归一化）匹配。
/// 0 命中或歧义（同作用域内多个同标签）→ None（上层跳过并上报）。
fn resolve_account_id(token: &str, accounts: &[(i64, String)]) -> Option<i64> {
    let t = token.trim();
    if let Ok(id) = t.parse::<i64>() {
        return if accounts.iter().any(|(id2, _)| *id2 == id) {
            Some(id)
        } else {
            None
        };
    }
    let n = normalize_ws(t);
    let matches: Vec<i64> = accounts
        .iter()
        .filter(|(_, l)| normalize_ws(l) == n)
        .map(|(id, _)| *id)
        .collect();
    if matches.len() == 1 {
        Some(matches[0])
    } else {
        None
    }
}

fn label_of(id: i64, accounts: &[(i64, String)]) -> String {
    accounts
        .iter()
        .find(|(i, _)| *i == id)
        .map(|(_, l)| l.clone())
        .unwrap_or_default()
}

fn short_json(v: &serde_json::Value) -> String {
    v.to_string().chars().take(60).collect::<String>()
}

fn today_local() -> String {
    chrono::Local::now().format("%Y-%m-%d").to_string()
}

fn shift_days(date: &str, delta: i64) -> String {
    match chrono::NaiveDate::parse_from_str(date, "%Y-%m-%d") {
        Ok(d) => (d + chrono::Duration::days(delta))
            .format("%Y-%m-%d")
            .to_string(),
        Err(_) => date.to_string(),
    }
}

fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mem() -> Connection {
        let c = Connection::open_in_memory().unwrap();
        crate::data::migrate::run(&c).unwrap();
        c.execute(
            "INSERT INTO games (uuid, code, name_cn, created_at, updated_at)
             VALUES ('g-test','test','测试游戏',1,1)",
            [],
        )
        .unwrap();
        c
    }

    fn add_account(c: &Connection, label: &str) -> i64 {
        c.execute(
            "INSERT INTO accounts (uuid, game_id, label, status, created_at, updated_at)
             VALUES (?1, (SELECT id FROM games WHERE code='test'), ?2, 'active', 1, 1)",
            rusqlite::params![format!("a-{}", label), label],
        )
        .unwrap();
        c.last_insert_rowid()
    }

    fn today() -> String {
        chrono::Local::now().format("%Y-%m-%d").to_string()
    }

    #[test]
    fn 解析一行文本_账号标签与数字id都能拆出() {
        // 标签含空格 + 中文逗号分隔
        let (a, d, amt) = parse_amount_line("1001 · 白银区，2026-01-01，120").unwrap();
        assert_eq!(a, "1001 · 白银区");
        assert_eq!(d, "2026-01-01");
        assert_eq!(amt, 120);

        // 数字账号 id
        let (a2, _, amt2) = parse_amount_line("7,2026-01-02,88").unwrap();
        assert_eq!(a2, "7");
        assert_eq!(amt2, 88);
    }

    #[test]
    fn 解析拒绝非法行() {
        assert!(parse_amount_line("").is_none());
        assert!(parse_amount_line("只有账号 没日期").is_none());
        assert!(parse_amount_line("账号 2026-01-01 不是数字").is_none());
    }

    #[test]
    fn 手动录入与累计趋势正确() {
        let c = mem();
        let aid = add_account(&c, "星元测试号");
        let t = today();
        upsert_xingyuan(
            &c,
            UpsertXingyuan {
                account_id: aid,
                date: t.clone(),
                amount: 100,
                source: Some("manual".into()),
                note: None,
            },
        )
        .unwrap();
        // 第二天
        let t2 = shift_days(&t, 1);
        upsert_xingyuan(
            &c,
            UpsertXingyuan {
                account_id: aid,
                date: t2.clone(),
                amount: 50,
                source: Some("manual".into()),
                note: None,
            },
        )
        .unwrap();

        let trend = xingyuan_trend(&c, None, 0).unwrap();
        assert!(trend.has_data);
        assert_eq!(trend.points.len(), 2);
        assert_eq!(trend.points[0].daily, 100);
        assert_eq!(trend.points[0].cumulative, 100);
        assert_eq!(trend.points[1].daily, 50);
        assert_eq!(trend.points[1].cumulative, 150);
        assert_eq!(trend.total_amount, 150);
    }

    #[test]
    fn 覆盖语义后写覆盖先写() {
        let c = mem();
        let aid = add_account(&c, "覆盖号");
        let t = today();
        upsert_xingyuan(
            &c,
            UpsertXingyuan {
                account_id: aid,
                date: t.clone(),
                amount: 100,
                source: Some("manual".into()),
                note: Some("初录".into()),
            },
        )
        .unwrap();
        upsert_xingyuan(
            &c,
            UpsertXingyuan {
                account_id: aid,
                date: t.clone(),
                amount: 999,
                source: Some("manual".into()),
                note: None, // 不带 note，不应抹掉原 note
            },
        )
        .unwrap();
        let amt: i64 = c
            .query_row(
                "SELECT xingyuan_amount FROM account_xingyuan_daily WHERE account_id=?1 AND date=?2",
                rusqlite::params![aid, t],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(amt, 999);
        let note: Option<String> = c
            .query_row(
                "SELECT note FROM account_xingyuan_daily WHERE account_id=?1 AND date=?2",
                rusqlite::params![aid, t],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(note.as_deref(), Some("初录"));
    }

    #[test]
    fn 导入预览按标签与id解析并上报未匹配() {
        let c = mem();
        // ★ 用迁移种子里不存在的唯一标签，避免与种子预置账号同标签导致歧义匹配
        let aid = add_account(&c, "星元导入测试-唯一ZZZ");
        let t = today();
        let text = format!(
            "星元导入测试-唯一ZZZ,{},120\n{}\n9999 · 不存在,{},50",
            t, t, t
        );
        let pv = preview_xingyuan_import(&c, None, &text).unwrap();
        // 第一行按标签命中，第二行（空/无效）被跳过，第三行账号不存在被跳过
        assert_eq!(pv.rows.len(), 1, "唯一标签应精确命中 1 个账号");
        assert_eq!(pv.rows[0].account_id, aid);
        assert_eq!(pv.rows[0].amount, 120);
        assert!(pv.skipped.len() >= 1, "账号不存在的行必须被上报，不能静默丢");
    }

    #[test]
    fn 导入提交覆盖与跳过两种模式() {
        let c = mem();
        let aid = add_account(&c, "导入号");
        let t = today();
        let text = format!("导入号,{},100", t);

        let r1 = commit_xingyuan_import(&c, None, &text, "overwrite").unwrap();
        assert_eq!(r1.written, 1);
        assert_eq!(r1.skipped_existing, 0);

        // 再提交一次：overwrite → 覆盖，written 仍 1；skip → 跳过，skipped_existing 1
        let r2 = commit_xingyuan_import(&c, None, &text, "overwrite").unwrap();
        assert_eq!(r2.written, 1);
        assert_eq!(r2.skipped_existing, 0);

        let r3 = commit_xingyuan_import(&c, None, &text, "skip").unwrap();
        assert_eq!(r3.written, 0);
        assert_eq!(r3.skipped_existing, 1);

        let amt: i64 = c
            .query_row(
                "SELECT xingyuan_amount FROM account_xingyuan_daily WHERE account_id=?1 AND date=?2",
                rusqlite::params![aid, t],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(amt, 100, "skip 模式不得改写已存在的值");
    }

    #[test]
    fn 空数据_has_data为假且趋势不补零() {
        let c = mem();
        let trend = xingyuan_trend(&c, None, 0).unwrap();
        assert!(!trend.has_data);
        assert_eq!(trend.points.len(), 0, "没有任何记录时趋势不得造假点");
    }

    #[test]
    fn 窗口过滤只返回窗口内真实日期() {
        let c = mem();
        let aid = add_account(&c, "窗口号");
        let t = today();
        // 一条在很久以前（应被窗口排除）
        upsert_xingyuan(
            &c,
            UpsertXingyuan {
                account_id: aid,
                date: "2000-01-01".to_string(),
                amount: 1,
                source: Some("manual".into()),
                note: None,
            },
        )
        .unwrap();
        upsert_xingyuan(
            &c,
            UpsertXingyuan {
                account_id: aid,
                date: t.clone(),
                amount: 200,
                source: Some("manual".into()),
                note: None,
            },
        )
        .unwrap();
        // 只看最近 7 天，2000 年那条必须被排除、且不补零
        let trend = xingyuan_trend(&c, None, 7).unwrap();
        assert_eq!(trend.points.len(), 1);
        assert_eq!(trend.points[0].daily, 200);
    }

    // ── v4.86.0：导出（导入通道的另一半） ──────────────────────────────

    #[test]
    fn export_xingyuan_导出原始行且能原样再导回去() {
        let c = mem();
        let a1 = add_account(&c, "账号甲");
        let a2 = add_account(&c, "账号乙");
        let d = today();
        for (a, amt) in [(a1, 120i64), (a2, 88i64)] {
            upsert_xingyuan(
                &c,
                UpsertXingyuan {
                    account_id: a,
                    date: d.clone(),
                    amount: amt,
                    source: Some("manual".into()),
                    note: Some("测试备注".into()),
                },
            )
            .unwrap();
        }

        // ★ 导出必须带账号维度 —— trend 是按日聚合的，丢掉了账号，导出来导不回去
        let ex = export_xingyuan(&c, None, 0).unwrap();
        assert_eq!(ex.count, 2, "应按「账号 × 日期」导原始行，不是按天聚合后的 1 行");
        assert_eq!(ex.total_amount, 208);
        let labels: Vec<String> = ex.rows.iter().map(|r| r.account_label.clone()).collect();
        assert!(labels.contains(&"账号甲".to_string()) && labels.contains(&"账号乙".to_string()));

        // 导出的文本能再被导入解析出来（格式自洽，不用另写一套）
        let text = format!("{}, {}, {}
{}, {}, {}",
            ex.rows[0].account_label, ex.rows[0].date, ex.rows[0].amount,
            ex.rows[1].account_label, ex.rows[1].date, ex.rows[1].amount);
        let pv = preview_xingyuan_import(&c, None, &text).unwrap();
        assert_eq!(pv.rows.len(), 2, "导出的文本应能被完整解析回 2 行");
        assert!(pv.skipped.is_empty(), "不该有解析不出的行：{:?}", pv.skipped);
        assert_eq!(pv.rows[0].account_id, ex.rows[0].account_id, "回导应命中同一个账号");
    }

    #[test]
    fn export_xingyuan_只导真实记录且不补零() {
        let c = mem();
        // 一条记录都没有 → 空导出，绝不编行、绝不补 0
        let ex = export_xingyuan(&c, None, 0).unwrap();
        assert_eq!(ex.count, 0);
        assert_eq!(ex.total_amount, 0);
        assert!(ex.rows.is_empty());

        let a = add_account(&c, "甲");
        upsert_xingyuan(&c, UpsertXingyuan {
            account_id: a, date: "2000-01-01".into(), amount: 50,
            source: None, note: None,
        }).unwrap();
        // 窗口 7 天：2000 年那条在窗口外，必须被排除
        assert_eq!(export_xingyuan(&c, None, 7).unwrap().count, 0);
        // 全部历史（days=0）：必须捞得到
        assert_eq!(export_xingyuan(&c, None, 0).unwrap().count, 1);
    }

    #[test]
    fn export_xingyuan_按游戏过滤与trend口径一致() {
        let c = mem();
        let a = add_account(&c, "甲");
        let d = today();
        upsert_xingyuan(&c, UpsertXingyuan {
            account_id: a, date: d.clone(), amount: 30,
            source: Some("import".into()), note: None,
        }).unwrap();
        let gid: i64 = c.query_row("SELECT id FROM games WHERE code='test'", [], |r| r.get(0)).unwrap();

        // 同游戏 → 捞得到；别的游戏 id → 0 行（口径与 xingyuan_trend 一致）
        assert_eq!(export_xingyuan(&c, Some(gid), 30).unwrap().count, 1);
        assert_eq!(export_xingyuan(&c, Some(gid + 999), 30).unwrap().count, 0);
        // source 如实带出，不改写
        assert_eq!(export_xingyuan(&c, Some(gid), 30).unwrap().rows[0].source, "import");
    }

    // ── v4.119.0：按账号拆分的序列对齐 ──────────────────────────────

    #[test]
    fn build_account_series_按账号对齐日期轴且缺失为断点() {
        // 日期轴（联合日期，升序）
        let axis = [
            "2026-01-01".to_string(),
            "2026-01-02".to_string(),
            "2026-01-03".to_string(),
            "2026-01-04".to_string(),
        ];
        // 甲：第 1、3 天有记录；乙：第 2 天有记录；丙（无标签兜底）
        let raw = vec![
            (1i64, "2026-01-01".to_string(), 10i64),
            (1i64, "2026-01-03".to_string(), 30i64),
            (2i64, "2026-01-02".to_string(), 20i64),
            (3i64, "2026-01-04".to_string(), 7i64),
        ];
        let mut labels = std::collections::HashMap::new();
        labels.insert(1i64, "甲".to_string());
        labels.insert(2i64, "乙".to_string());
        // 丙(3) 不放入 labels → 兜底成 id 字符串 "3"

        let s = build_account_series(&axis, &raw, &labels);
        assert_eq!(s.len(), 3, "三个账号各一条序列");

        // 按 id 升序：甲(1) 乙(2) 丙(3)
        assert_eq!(s[0].account_id, 1);
        assert_eq!(s[0].account_label, "甲");
        assert_eq!(s[1].account_id, 2);
        assert_eq!(s[1].account_label, "乙");
        assert_eq!(s[2].account_id, 3);
        assert_eq!(s[2].account_label, "3", "无标签应兜底成 id 字符串");

        // 甲：daily=[10,None,30,None]；累计：首录前=首录日，之后持有
        assert_eq!(s[0].daily, vec![Some(10), None, Some(30), None]);
        assert_eq!(s[0].cumulative, vec![Some(10), Some(10), Some(40), Some(40)]);

        // 乙：首日(01-01)在首录日(01-02)之前 → 累计 None；之后持有
        assert_eq!(s[1].daily, vec![None, Some(20), None, None]);
        assert_eq!(s[1].cumulative, vec![None, Some(20), Some(20), Some(20)]);

        // 丙：只有 01-04 有记录；之前累计全部 None
        assert_eq!(s[2].daily, vec![None, None, None, Some(7)]);
        assert_eq!(s[2].cumulative, vec![None, None, None, Some(7)]);
    }

    #[test]
    fn build_account_series_空输入返回空() {
        let axis = vec!["2026-01-01".to_string()];
        let labels = std::collections::HashMap::new();
        let s = build_account_series(&axis, &[], &labels);
        assert!(s.is_empty(), "没有任何账号记录时应返回空序列");
    }
}
