// T-RATE-01 藏宝阁/交易行汇率台账
//
// 核心问题：「卖 100 万金币，我实际能拿到多少？」
// 报价不是到手价——要扣手续费，且手续费常随报价偏离度跳档惩罚。
//
// ⚠️ 数据来源只能是【用户录入的成交价】或【官方公开的寄售规则】。
//    不得抓取第三方交易平台实时行情（合规风险 + 数据不可靠）。

use rusqlite::Connection;
use serde::{Deserialize, Serialize};

/// 汇率记录
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RateRecord {
    pub id: i64,
    pub currency_code: String,
    pub cents_per_unit: f64,
    pub units_per_yuan: f64,
    pub fee_permille: i64,
    pub platform: Option<String>,
    pub source: String,
    pub confidence: String,
    pub observed_at: i64,
}

/// 到手价计算结果
#[derive(Debug, Clone, Serialize)]
pub struct NetProceeds {
    /// 数量
    pub qty: i64,
    /// 币种
    pub currency_code: String,
    /// 毛收入（分）
    pub gross_cents: i64,
    /// 手续费（分）
    pub fee_cents: i64,
    /// ★ 实际到手（分）
    pub net_cents: i64,
    /// 手续费率（千分比）
    pub fee_permille: i64,
    /// 是否无法上架
    pub rejected: bool,
    /// ★ 是否真的有一条汇率可用。
    ///   false 时 gross/fee/net 一律为 0，界面**必须**显示"未录入汇率"而不是「¥0.00」——
    ///   旧代码在没有汇率时用 `unwrap_or(0.003)` 编了一个汇率出来，
    ///   于是用户看到的是一个凭空算出的金额，比不显示更误导。
    pub has_rate: bool,
    /// 提示
    pub hint: Option<String>,
}

/// 计算到手价
///
/// `qty` 数量，`currency_code` 币种（items.code），`cents_per_unit` 每单位多少分，
/// `fee_permille` 手续费千分比
pub fn net_proceeds(
    qty: i64,
    currency_code: &str,
    cents_per_unit: f64,
    fee_permille: i64,
    rejected: bool,
) -> NetProceeds {
    if rejected {
        return NetProceeds {
            qty,
            currency_code: currency_code.to_string(),
            gross_cents: 0,
            fee_cents: 0,
            net_cents: 0,
            fee_permille,
            rejected: true,
            has_rate: true,
            hint: Some("报价偏离均价过大，无法上架".to_string()),
        };
    }
    let gross = (qty as f64 * cents_per_unit).round() as i64;
    let fee = (gross as f64 * fee_permille as f64 / 1000.0).round() as i64;
    let net = gross - fee;
    let hint = if fee_permille >= 300 {
        Some(format!(
            "⚠ 手续费高达 {}%，实际到手只有毛收入的 {:.0}%",
            fee_permille as f64 / 10.0,
            (1.0 - fee_permille as f64 / 1000.0) * 100.0
        ))
    } else {
        None
    };
    NetProceeds {
        qty,
        currency_code: currency_code.to_string(),
        gross_cents: gross,
        fee_cents: fee,
        net_cents: net,
        fee_permille,
        rejected: false,
        has_rate: true,
        hint,
    }
}

/// 没有汇率时的结果。
///
/// ★ 刻意把三个金额都留成 0 并置 `has_rate=false`，
///   由界面负责显示"—（未录入汇率）"。**不要**在这里塞任何默认汇率。
pub fn net_proceeds_no_rate(qty: i64, currency_code: &str, hint: String) -> NetProceeds {
    NetProceeds {
        qty,
        currency_code: currency_code.to_string(),
        gross_cents: 0,
        fee_cents: 0,
        net_cents: 0,
        fee_permille: 0,
        rejected: false,
        has_rate: false,
        hint: Some(hint),
    }
}

/// 按报价偏离均价的比率查手续费档位
pub fn fee_for_ratio(
    conn: &Connection,
    game_id: i64,
    platform: &str,
    ratio: f64,
) -> rusqlite::Result<(i64, bool)> {
    let mut stmt = conn.prepare(
        "SELECT fee_permille, is_rejected FROM fee_rules
         WHERE game_id=?1 AND platform=?2 AND ratio_min <= ?3 AND ?3 < ratio_max
         ORDER BY ratio_min LIMIT 1",
    )?;
    let r = stmt.query_row(rusqlite::params![game_id, platform, ratio], |r| {
        Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)? != 0))
    });
    match r {
        Ok(v) => Ok(v),
        Err(_) => Ok((0, false)), // 无规则时按 0 处理，由调用方提示未配置
    }
}

/// 记录一次成交（写入汇率台账）
#[derive(Debug, Clone, Deserialize)]
pub struct RecordRate {
    pub game_id: i64,
    pub server_id: Option<i64>,
    pub currency_code: String,
    /// 单位数量
    pub qty: i64,
    /// 成交金额（分）
    pub cents: i64,
    pub platform: Option<String>,
    pub fee_permille: Option<i64>,
    pub note: Option<String>,
}

/// ⚠️ 进程内自增序号：保证**同一毫秒**写入多条时 uuid 也不重复。
///
/// 原来的 uuid 是 `rate-{now_ms}`，批量导入同一毫秒的多行会撞
/// `exchange_rates.uuid` 的 UNIQUE 约束 —— 单行录入从来遇不到，
/// 一做批量导入就必然踩到（v4.24.0 A3 修复）。
static RATE_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

fn unique_rate_uuid() -> String {
    let n = RATE_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    format!("rate-{}-{}", now_ms(), n)
}

/// 写入一条汇率的结果。
///
/// ★ v4.56.0：多带一个「顺手重算了多少天的日收益」。
///   界面要说「按新价重算了 N 天」，必须拿这个真数 ——
///   拿常量糊弄等于把没做过的功算在自己头上，那和报错一样是撒谎。
#[derive(Debug, Clone, Serialize)]
pub struct RateWriteResult {
    pub id: i64,
    /// 本次补价后被重新折算的 (账号, 日期) 组合数。
    /// **0 是有意义的**：说明这款游戏还没有任何打卡记录，没什么可重算的。
    pub recomputed_days: usize,
}

pub fn record_rate(conn: &Connection, r: RecordRate) -> rusqlite::Result<RateWriteResult> {
    // ★ 汇率写入与「补价后重算」必须**同一次提交**：
    //   只写汇率不重算 ⇒ 用户看到的还是补价前的旧金额，这一步等于白做；
    //   先写后算、算失败却已经提交 ⇒ 界面报「保存失败」而汇率其实已经存了 ——
    //   那是比报错更糟的谎。要么都成，要么都不成。
    let tx = conn.unchecked_transaction()?;
    let id = insert_rate(&tx, &r)?;
    // ★ v4.56.0：补完价立刻把「先前缺汇率折不出钱」的那几天重算一遍。
    //   否则用户从打卡页跳过来补完汇率，回去看到的还是补价前的 0 元 ——
    //   「补了没用」和「压根没补上」长得一模一样。
    let recomputed_days = crate::core::health::reconcile_after_rate(&tx, r.game_id)?;
    tx.commit()?;
    Ok(RateWriteResult { id, recomputed_days })
}

/// 只写 `exchange_rates` 一行，不做任何派生。
///
/// ★ 与 `record_rate` 分开的原因：批量导入要写 N 行，若每行都触发一次
///   「重算这款游戏所有打卡日」，N 行就是把同一批天重算 N 遍 ——
///   结果虽然幂等（值不变），代价却是白跑。`record_rates_bulk` 因此
///   先逐行调这里，最后**按游戏去重**只重算一次。
fn insert_rate(conn: &Connection, r: &RecordRate) -> rusqlite::Result<i64> {
    if r.qty <= 0 || r.cents <= 0 {
        return Err(rusqlite::Error::InvalidParameterName(
            "数量与金额必须为正".to_string(),
        ));
    }
    let cpu = r.cents as f64 / r.qty as f64;
    let upy = r.qty as f64 / (r.cents as f64 / 100.0);
    let now = now_ms();

    conn.execute(
        "INSERT INTO exchange_rates
         (uuid, game_id, server_id, currency_code, cents_per_unit, units_per_yuan,
          fee_permille, source, source_note, platform, observed_at, confidence, created_at)
         VALUES (?1,?2,?3,?4,?5,?6,?7,'user_input',?8,?9,?10,'confirmed',?10)",
        rusqlite::params![
            unique_rate_uuid(),
            r.game_id,
            r.server_id,
            r.currency_code,
            cpu,
            upy,
            r.fee_permille.unwrap_or(0),
            r.note,
            r.platform,
            now
        ],
    )?;
    Ok(conn.last_insert_rowid())
}

/// 查询某游戏某币种最近 N 条汇率
pub fn recent_rates(
    conn: &Connection,
    game_id: i64,
    currency_code: &str,
    limit: i64,
) -> rusqlite::Result<Vec<RateRecord>> {
    let mut stmt = conn.prepare(
        "SELECT id, currency_code, cents_per_unit, units_per_yuan, fee_permille,
                platform, source, confidence, observed_at
         FROM exchange_rates WHERE game_id=?1 AND currency_code=?2
         ORDER BY observed_at DESC LIMIT ?3",
    )?;
    let rows = stmt.query_map(rusqlite::params![game_id, currency_code, limit], |r| {
        Ok(RateRecord {
            id: r.get(0)?,
            currency_code: r.get(1)?,
            cents_per_unit: r.get(2)?,
            units_per_yuan: r.get(3)?,
            fee_permille: r.get(4)?,
            platform: r.get(5)?,
            source: r.get(6)?,
            confidence: r.get(7)?,
            observed_at: r.get(8)?,
        })
    })?;
    rows.collect()
}

/// ★ v4.86.0：导出该游戏的汇率成交台账（**不带 limit、可选币种**）。
///
/// ★ 为什么不能复用 `recent_rates`：它带 `LIMIT ?3`，前端平时传的是 `limit: 20`。
///   拿那 20 条去"导出备份"，用户会以为自己备份了全部成交记录，实际只有最近 20 条
///   —— **假备份比没备份更危险**。所以导出单独走一条不带 LIMIT 的查询。
///
/// - `currency_code = None/空` → 该游戏**全部币种**（这是备份该有的口径）
/// - 指定了币种 → 只导该币种
pub fn export_rates(
    conn: &Connection,
    game_id: i64,
    currency_code: Option<&str>,
) -> rusqlite::Result<Vec<RateRecord>> {
    let code = currency_code.map(|s| s.trim()).filter(|s| !s.is_empty());
    let mut stmt = conn.prepare(
        "SELECT id, currency_code, cents_per_unit, units_per_yuan, fee_permille,
                platform, source, confidence, observed_at
           FROM exchange_rates
          WHERE game_id=?1 AND (?2 IS NULL OR currency_code=?2)
          ORDER BY currency_code, observed_at DESC",
    )?;
    let rows = stmt.query_map(rusqlite::params![game_id, code], |r| {
        Ok(RateRecord {
            id: r.get(0)?,
            currency_code: r.get(1)?,
            cents_per_unit: r.get(2)?,
            units_per_yuan: r.get(3)?,
            fee_permille: r.get(4)?,
            platform: r.get(5)?,
            source: r.get(6)?,
            confidence: r.get(7)?,
            observed_at: r.get(8)?,
        })
    })?;
    rows.collect()
}

/// 均价（最近 N 条的加权平均，按数量加权此处简化为算术平均）
pub fn average_rate(
    conn: &Connection,
    game_id: i64,
    currency_code: &str,
    limit: i64,
) -> rusqlite::Result<Option<f64>> {
    let rates = recent_rates(conn, game_id, currency_code, limit)?;
    if rates.is_empty() {
        return Ok(None);
    }
    let sum: f64 = rates.iter().map(|r| r.cents_per_unit).sum();
    Ok(Some(sum / rates.len() as f64))
}

/// ★ v4.57.0：成交金额「建议值」（仅供参照，绝不代填）。
///
/// 用户录一笔汇率时，成交金额（元）仍要手填 —— 这是 v4.56.0 收尾时
/// 明确保留的摩擦。但「该填多少」其实有迹可循：这款游戏这个币种，
/// 他自己历史录过的成交价就是最好的参照。于是这里给一个**只读的**建议：
///
///   - 取该币种最近 ≤10 条历史成交，算「每单位分（cents_per_unit）」的算术均值；
///   - 按用户当前想录的 `qty` 折算出建议成交金额：`qty * 均值`；
///   - 无历史记录时 `has_history=false`，且**绝不**编一个值
///     （与全项目「没有就明说、不替你造数据」的铁律一致）；
///   - 这是纯派生：单一真源在 Rust，前端只负责把建议摆出来，
///     用户点了「填入建议值」才真填 —— 系统绝不代填
///     （代填 = 把可能不是用户真实成交的数写进台账，污染整条折钱链路）。
#[derive(Debug, Clone, Serialize)]
pub struct RateSuggestion {
    /// 该币种是否已有历史成交记录
    pub has_history: bool,
    /// 建议的每单位分（来自历史均值）。无历史时为 None。
    pub cents_per_unit: Option<f64>,
    /// 按传入 qty 折算出的建议成交金额（分）。无历史 / qty 非正时为 None。
    pub suggested_cents: Option<i64>,
    /// 口径说明，界面原样展示：如「近 5 条成交均价」「最近 1 条成交价」「无历史，无法建议」。
    pub basis: String,
    /// 参与计算的样本条数（无历史为 0）。
    pub sample_count: i64,
}

/// 给一笔汇率成交金额一个历史参照建议。
///
/// ★ `qty` 是用户当前想录的数量；建议金额 = `qty * 历史每单位分均值`。
///   历史上哪怕录过别的量级（如 50 万 / 100 万），折算口径统一到「每单位」，
///   所以建议金额自然跟着用户这次的 qty 走，不需要他先调量级。
pub fn suggest_rate(
    conn: &Connection,
    game_id: i64,
    currency_code: &str,
    qty: i64,
    limit: i64,
) -> rusqlite::Result<RateSuggestion> {
    let rates = recent_rates(conn, game_id, currency_code, limit)?;
    if rates.is_empty() {
        return Ok(RateSuggestion {
            has_history: false,
            cents_per_unit: None,
            suggested_cents: None,
            basis: "该币种还没有历史成交记录，无法给建议值（系统不会替你编一个）".to_string(),
            sample_count: 0,
        });
    }
    let sum: f64 = rates.iter().map(|r| r.cents_per_unit).sum();
    let avg = sum / rates.len() as f64;
    let n = rates.len() as i64;
    let suggested = if qty > 0 {
        Some((qty as f64 * avg).round() as i64)
    } else {
        None
    };
    let basis = if n == 1 {
        "最近 1 条成交价".to_string()
    } else {
        format!("近 {} 条成交均价", n)
    };
    Ok(RateSuggestion {
        has_history: true,
        cents_per_unit: Some(avg),
        suggested_cents: suggested,
        basis,
        sample_count: n,
    })
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

// ═══════════════════════════════════════════════════════════════════════════
// A3 汇率录入体验（v4.24.0）· 批量粘贴解析 + 量级比对
// ═══════════════════════════════════════════════════════════════════════════
//
// ★ 为什么要有批量录入：`exchange_rates` 表几乎是空的 —— 手工一条条录太慢，
//   用户不会坚持。粘 10 行文本一次入账，才可能真的攒出自己的行情基线。
//
// ★ 两条铁律（与全项目一致）：
//   ① 解析失败的行**必须报错给用户**，绝不静默丢弃（静默丢弃 = 数据凭空消失，
//      正是本项目最忌讳的"静默"类缺陷）；
//   ② 量级比对**只提醒复核，绝不覆盖用户的值**（用户实测永远优先）。

/// 外部参考区间（来源：知识库 05_外部数据_通货行情.md §3，全部 unconfirmed）
#[derive(Debug, Clone, Serialize)]
pub struct RateReference {
    pub game_code: String,
    pub currency_code: String,
    pub ref_min: f64,
    pub ref_max: f64,
    pub as_of: Option<String>,
    /// 1 = 参考值本身存疑（多来源冲突）→ 只提醒，不做 >3 倍判定
    pub is_conflicting: i64,
    pub source_note: Option<String>,
}

/// 量级比对结论（只提醒，不改值）
#[derive(Debug, Clone, Serialize)]
pub struct MagnitudeVerdict {
    /// 偏离倍数
    pub ratio: f64,
    pub message: String,
    /// 参考值本身存疑时 = true：只展示参考，不下"录错"结论
    pub reference_unreliable: bool,
}

/// 取某游戏某币种的外部参考区间
pub fn reference_for(
    conn: &Connection,
    game_code: &str,
    currency_code: &str,
) -> Option<RateReference> {
    conn.query_row(
        "SELECT game_code, currency_code, ref_min, ref_max, as_of, is_conflicting, source_note
         FROM rate_reference_ranges WHERE game_code=?1 AND currency_code=?2",
        rusqlite::params![game_code, currency_code],
        |r| {
            Ok(RateReference {
                game_code: r.get(0)?,
                currency_code: r.get(1)?,
                ref_min: r.get(2)?,
                ref_max: r.get(3)?,
                as_of: r.get(4)?,
                is_conflicting: r.get(5)?,
                source_note: r.get(6)?,
            })
        },
    )
    .ok()
}

/// ★ 量级比对：录入值与参考区间相差 >3 倍时提示"请确认是否录错"。
///
/// **只返回提醒，绝不改值。**
/// 参考值本身存疑（is_conflicting=1）时**不下判定** —— 拿一个自己都打架的参考
/// 去判用户"录错了"，等于用一个谎去证另一个谎。
pub fn magnitude_check(cents_per_unit: f64, r: &RateReference) -> Option<MagnitudeVerdict> {
    if !cents_per_unit.is_finite() || cents_per_unit <= 0.0 {
        return None;
    }
    let hi = r.ref_max.max(r.ref_min);
    let lo = r.ref_min.min(r.ref_max);
    if hi <= 0.0 || lo <= 0.0 {
        return None;
    }
    let over = cents_per_unit / hi; // >1：高于参考上限
    let under = lo / cents_per_unit; // >1：低于参考下限
    let ratio = over.max(under);
    if ratio <= 3.0 {
        return None; // 3 倍以内属正常波动，不打扰用户
    }
    let dir = if over >= under { "高于" } else { "低于" };
    let as_of = r.as_of.clone().unwrap_or_else(|| "日期不详".to_string());
    let message = if r.is_conflicting == 1 {
        format!(
            "你录的值与参考区间（{}~{} 分/单位，{}）相差约 {:.1} 倍。\
             ⚠️ 该参考值本身多来源冲突、仅作对照，是否录错请你自行核对。",
            r.ref_min, r.ref_max, as_of, ratio
        )
    } else {
        format!(
            "你录的值{}参考区间约 {:.1} 倍（参考 {}~{} 分/单位，{}）。\
             请确认是否录错；确认无误可忽略 —— 系统不会替你改。",
            dir, ratio, r.ref_min, r.ref_max, as_of
        )
    };
    Some(MagnitudeVerdict {
        ratio,
        message,
        reference_unreliable: r.is_conflicting == 1,
    })
}

/// 单行解析结果。ok=false 时 reason 必填 —— **失败行绝不静默丢弃**。
#[derive(Debug, Clone, Serialize)]
pub struct ParseLine {
    pub line_no: usize,
    pub raw: String,
    pub ok: bool,
    pub game_code: Option<String>,
    pub currency_code: Option<String>,
    pub qty: Option<i64>,
    pub cents: Option<i64>,
    pub cents_per_unit: Option<f64>,
    /// 量级提醒（有参考区间且偏离 >3 倍时）
    pub warn: Option<String>,
    pub reason: Option<String>,
}

/// 从字符串里取第一个数字（返回 数值 + 结束字节下标）。仅扫 ASCII 数字与小数点。
fn take_number(s: &str) -> Option<(f64, usize)> {
    let b = s.as_bytes();
    let mut i = 0;
    while i < b.len() && !b[i].is_ascii_digit() {
        i += 1;
    }
    if i >= b.len() {
        return None;
    }
    let start = i;
    while i < b.len() && (b[i].is_ascii_digit() || b[i] == b'.') {
        i += 1;
    }
    let num: f64 = s[start..i].parse().ok()?;
    Some((num, i))
}

/// 数字后面紧跟的单位倍率：亿=1e8，万/w=1e4，千/k=1e3
fn unit_multiplier(s: &str, after: usize) -> f64 {
    let rest: String = s[after..].chars().take(1).collect();
    match rest.as_str() {
        "亿" => 1e8,
        "万" | "w" | "W" => 1e4,
        "千" | "k" | "K" => 1e3,
        _ => 1.0,
    }
}

/// 游戏别名 → code（长的排前面，避免 "ms" 命中别的词）
const GAME_ALIASES: &[(&str, &str)] = &[
    ("诛仙世界", "zsx"),
    ("流放之路", "poe2"),
    ("永恒之塔", "aion2"),
    ("火炬之光", "tli"),
    ("梦幻西游", "mhxy"),
    ("地下城", "dnf"),
    ("冒险岛", "ms"),
    ("诛仙", "zsx"),
    ("梦幻", "mhxy"),
    ("火炬", "tli"),
    ("aion2", "aion2"),
    ("poe2", "poe2"),
    ("mhxy", "mhxy"),
    ("zsx", "zsx"),
    ("dnf", "dnf"),
    ("tli", "tli"),
    ("poe", "poe2"),
    ("ms", "ms"),
];

/// 币种别名 → code。「金币」有歧义（dnf=gold / ms=meso），交给游戏的 base_currency 兜。
const CURRENCY_ALIASES: &[(&str, &str)] = &[
    ("银两", "silver"),
    ("梦幻币", "mhbar"),
    ("混沌石", "chaos"),
    ("神圣石", "divine"),
    ("初火源质", "ember"),
    ("余烬", "ember"),
    ("基纳", "kinah"),
    ("silver", "silver"),
    ("mhbar", "mhbar"),
    ("chaos", "chaos"),
    ("divine", "divine"),
    ("ember", "ember"),
    ("kinah", "kinah"),
];

/// 某游戏的基准通货（用于「金币」这类歧义词兜底）
fn base_currency(conn: &Connection, game_code: &str) -> Option<String> {
    conn.query_row(
        "SELECT base_currency FROM games WHERE code=?1",
        [game_code],
        |r| r.get::<_, Option<String>>(0),
    )
    .ok()
    .flatten()
}

/// 找第一个有效分隔符：= : ： → -> 或逗号。
///
/// ★ v4.28.0 M-A3：支持从 CSV 文件导入 —— 每行形如 `dnf 100万金币,52元`
///   （逗号等价于 `=`）也能解析。优先 `=`/`:`/`→`，这些优先于逗号，
///   所以 `金币=300元` 里的 `=` 仍正常切分；只有没有这些符号的行才落到逗号。
fn find_sep(s: &str) -> Option<(usize, usize)> {
    if let Some(i) = s.find('=') {
        return Some((i, 1));
    }
    if let Some(i) = s.find(':') {
        return Some((i, 1));
    }
    if let Some(i) = s.find("->") {
        return Some((i, 2));
    }
    if let Some(i) = s.find('→') {
        return Some((i, '→'.len_utf8()));
    }
    if let Some(i) = s.find(',') {
        return Some((i, 1));
    }
    None
}

/// ★ 批量解析汇率文本。每行形如：
///   `诛仙世界 100万银两 = 52元`
///   `dnf 100万金币=52元`
///   `100万金币 52元`（没写游戏时用 default_game_code）
///
/// 支持分隔符 `=` `:` `：` `=` `→` `->`，单位 `万/千/亿/w/k`。
/// 空行与 `#` 开头的行忽略；**其余解析不出来的行一律作为失败行返回**。
pub fn parse_rate_text(conn: &Connection, text: &str, default_game_code: Option<&str>) -> Vec<ParseLine> {
    let mut out = Vec::new();
    for (idx, raw_line) in text.lines().enumerate() {
        let line_no = idx + 1;
        let raw = raw_line.trim();
        if raw.is_empty() || raw.starts_with('#') || raw.starts_with("//") {
            continue; // 空行/注释不算失败，直接跳过
        }
        // 全角归一
        let norm: String = raw
            .replace('＝', "=")
            .replace('：', ":")
            .replace('，', ",")
            .replace('　', " ");

        let mut out_line = ParseLine {
            line_no,
            raw: raw.to_string(),
            ok: false,
            game_code: None,
            currency_code: None,
            qty: None,
            cents: None,
            cents_per_unit: None,
            warn: None,
            reason: None,
        };

        // ── 1. 认游戏 ──
        let mut game_code: Option<String> = None;
        let low = norm.to_lowercase();
        for (alias, code) in GAME_ALIASES {
            let al = alias.to_lowercase();
            if let Some(_pos) = low.find(&al) {
                game_code = Some(code.to_string());
                break;
            }
        }
        let game_code = match game_code.or_else(|| default_game_code.map(|s| s.to_string())) {
            Some(g) => g,
            None => {
                out_line.reason = Some("认不出是哪款游戏，且没有默认游戏（可在行首写游戏名，如「dnf 100万金币=52元」）".into());
                out.push(out_line);
                continue;
            }
        };
        out_line.game_code = Some(game_code.clone());

        // ── 2. 切左右（数量 = 金额）──
        // ⚠️ 分隔符要连长度一起记：'→' 是 3 字节 UTF-8，
        //    只按 `i+1` 切会切在字符中间直接 panic（&str 字节切片不是 char 边界就炸）。
        //    v4.28.0 M-A3：逗号也作为分隔符（CSV 导入），由 find_sep 统一处理。
        let sep: Option<(usize, usize)> = find_sep(&norm);
        let (left, right) = match sep {
            Some((i, len)) => {
                let l = norm[..i].trim();
                let r = norm[i + len..].trim().trim_start_matches('>').trim();
                (l.to_string(), r.to_string())
            }
            None => {
                // 没分隔符：最后一个数字当成金额，前面的当数量
                match split_trailing_number(&norm) {
                    Some((l, r)) => (l, r),
                    None => {
                        out_line.reason = Some("找不到分隔（= / : / →），也拆不出「数量 金额」两段".into());
                        out.push(out_line);
                        continue;
                    }
                }
            }
        };

        // ── 3. 数量 ──
        let qty = match take_number(&left) {
            Some((n, end)) => {
                let m = unit_multiplier(&left, end);
                let v = n * m;
                // 过大（>1e15）或不是正数都判失败，避免 i64 溢出与无意义的行
                if v <= 0.0 || v > 1e15 {
                    None
                } else {
                    Some(v.round() as i64)
                }
            }
            None => None,
        };
        let qty = match qty {
            Some(q) if q > 0 => q,
            _ => {
                out_line.reason = Some(format!("数量解析不出来或不是正数：「{}」", left));
                out.push(out_line);
                continue;
            }
        };

        // ── 4. 金额（元 → 分）──
        let cents = match take_number(&right) {
            Some((n, end)) => {
                let m = unit_multiplier(&right, end);
                let yuan = n * m;
                let c = (yuan * 100.0).round() as i64;
                if c > 0 { Some(c) } else { None }
            }
            None => None,
        };
        let cents = match cents {
            Some(c) => c,
            None => {
                out_line.reason = Some(format!("金额解析不出来或不是正数：「{}」", right));
                out.push(out_line);
                continue;
            }
        };

        // ── 5. 币种 ──
        let mut cur: Option<String> = None;
        for (alias, code) in CURRENCY_ALIASES {
            if norm.contains(alias) {
                cur = Some(code.to_string());
                break;
            }
        }
        let cur = match cur {
            Some(c) => c,
            None => {
                // 「金币」之类歧义词 → 用该游戏的基准通货
                match base_currency(conn, &game_code) {
                    Some(c) => c,
                    None => {
                        out_line.reason = Some(format!(
                            "认不出币种，且游戏 {} 没有基准通货（可在行里写明，如「银两」「混沌石」）",
                            game_code
                        ));
                        out.push(out_line);
                        continue;
                    }
                }
            }
        };

        let cpu = cents as f64 / qty as f64;
        out_line.ok = true;
        out_line.currency_code = Some(cur.clone());
        out_line.qty = Some(qty);
        out_line.cents = Some(cents);
        out_line.cents_per_unit = Some(cpu);
        if let Some(r) = reference_for(conn, &game_code, &cur) {
            if let Some(v) = magnitude_check(cpu, &r) {
                out_line.warn = Some(v.message);
            }
        }
        out.push(out_line);
    }
    out
}

/// 无分隔符时，把最后一个数字及其单位切成右段（金额），剩下的是左段（数量）。
fn split_trailing_number(s: &str) -> Option<(String, String)> {
    // 从右往左找最后一个数字的起点
    let b = s.as_bytes();
    let mut end = b.len();
    while end > 0 && !b[end - 1].is_ascii_digit() {
        end -= 1;
    }
    if end == 0 {
        return None;
    }
    let mut start = end;
    while start > 0 && (b[start - 1].is_ascii_digit() || b[start - 1] == b'.') {
        start -= 1;
    }
    let left = s[..start].trim().to_string();
    let right = s[start..].trim().to_string(); // 含单位（如 "52元"）
    if left.is_empty() {
        return None;
    }
    Some((left, right))
}

/// 批量写入的一行
#[derive(Debug, Clone, Deserialize)]
pub struct BulkRateRow {
    pub game_id: i64,
    pub currency_code: String,
    pub qty: i64,
    pub cents: i64,
    pub platform: Option<String>,
    pub note: Option<String>,
}

/// 批量写入结果
#[derive(Debug, Clone, Serialize)]
pub struct BulkResult {
    pub ok: usize,
    pub failed: usize,
    pub errors: Vec<String>,
    /// ★ v4.56.0：这批汇率写完后，被重新折算的 (账号, 日期) 组合数。
    ///   按游戏去重后重算，所以不会随行数线性膨胀。
    pub recomputed_days: usize,
}

/// ★ 批量写入汇率。逐行独立写，**单行失败不影响其它行**，失败原因逐条回传。
///
/// ⚠️ 修复了一个真实的坑：`record_rate` 的 uuid 原本是 `rate-{now_ms}`，
///    同一毫秒内写多条会撞 `uuid UNIQUE` 约束 —— 批量导入必然踩到。
///    现改为 `rate-{ms}-{seq}`（进程内原子自增），保证同毫秒也唯一。
pub fn record_rates_bulk(conn: &Connection, rows: Vec<BulkRateRow>) -> BulkResult {
    let mut ok = 0usize;
    let mut failed = 0usize;
    let mut errors: Vec<String> = Vec::new();
    // ★ v4.56.0：记下写成功了哪些游戏，供收尾去重重算
    let mut touched_games: Vec<i64> = Vec::new();
    for (i, r) in rows.iter().enumerate() {
        let no = i + 1;
        if r.qty <= 0 || r.cents <= 0 {
            errors.push(format!("第 {} 行：数量与金额必须为正", no));
            failed += 1;
            continue;
        }
        let req = RecordRate {
            game_id: r.game_id,
            server_id: None,
            currency_code: r.currency_code.clone(),
            qty: r.qty,
            cents: r.cents,
            platform: r.platform.clone(),
            fee_permille: None,
            note: r.note.clone(),
        };
        match insert_rate(conn, &req) {
            Ok(_) => { ok += 1; touched_games.push(r.game_id); }
            Err(e) => { failed += 1; errors.push(format!("第 {} 行写入失败：{}", no, e)); }
        }
    }
    // ★ 按游戏去重后各重算一次 —— 同款游戏写 10 行也只算一遍
    touched_games.sort_unstable();
    touched_games.dedup();
    let mut recomputed_days = 0usize;
    for gid in &touched_games {
        match crate::core::health::reconcile_after_rate(conn, *gid) {
            Ok(n) => recomputed_days += n,
            // ★ 不静默：汇率已经写进去了（那是用户的真实成交价，不能回滚），
            //   但"补完价金额没补上"这件事必须让用户知道 —— 否则他以为白补了。
            Err(e) => errors.push(format!(
                "第 {} 款游戏的汇率已写入，但补价后重算日收益失败（金额可能还是旧的）：{}",
                gid, e
            )),
        }
    }
    // `failed` 只数**没写进去的行**；重算失败另算一类问题（写进去了、只是金额没跟上），
    //   混进同一个数会让「失败 N 条」变成一句说不清的话。
    BulkResult {
        ok,
        failed,
        errors,
        recomputed_days,
    }
}

/// 更新一条汇率记录的可编辑字段。
///
/// ★ 与 record_rate 同一条铁律：改汇率与「改完后重算先前缺汇率折不出钱的那几天」
///   必须在同一次提交里（要么都成、要么都不成）—— 否则界面显示保存成功、
///   金额却还是补价前的旧数，「改了没用」和「压根没改上」长得一模一样。
#[derive(Debug, Clone, Deserialize)]
pub struct UpdateRate {
    pub cents_per_unit: Option<f64>,
    pub fee_permille: Option<i64>,
    pub platform: Option<String>,
    pub source_note: Option<String>,
    pub confidence: Option<String>,
    pub observed_at: Option<i64>,
}

pub fn update_rate(conn: &Connection, id: i64, req: &UpdateRate) -> rusqlite::Result<usize> {
    if req.cents_per_unit.is_none()
        && req.fee_permille.is_none()
        && req.platform.is_none()
        && req.source_note.is_none()
        && req.confidence.is_none()
        && req.observed_at.is_none()
    {
        return Err(rusqlite::Error::InvalidParameterName(
            "没有要更新的字段".to_string(),
        ));
    }
    if let Some(c) = req.cents_per_unit {
        if !c.is_finite() || c <= 0.0 {
            return Err(rusqlite::Error::InvalidParameterName(
                "每单位分必须是正数".to_string(),
            ));
        }
    }
    let tx = conn.unchecked_transaction()?;
    // 先取该行所属游戏（重算作用域）；取不到 = id 不存在，整件事不做
    let game_id: i64 = tx
        .query_row("SELECT game_id FROM exchange_rates WHERE id=?1", [id], |r| {
            r.get(0)
        })
        .map_err(|_| {
            rusqlite::Error::InvalidParameterName(format!("汇率记录不存在（id={id}）"))
        })?;

    let mut sets: Vec<&str> = Vec::new();
    let mut vals: Vec<rusqlite::types::Value> = Vec::new();
    if let Some(c) = req.cents_per_unit {
        sets.push("cents_per_unit = ?");
        vals.push(rusqlite::types::Value::Real(c));
    }
    if let Some(f) = req.fee_permille {
        sets.push("fee_permille = ?");
        vals.push(rusqlite::types::Value::Integer(f));
    }
    if let Some(ref p) = req.platform {
        sets.push("platform = ?");
        vals.push(rusqlite::types::Value::Text(p.clone()));
    }
    if let Some(ref n) = req.source_note {
        sets.push("source_note = ?");
        vals.push(rusqlite::types::Value::Text(n.clone()));
    }
    if let Some(ref cf) = req.confidence {
        sets.push("confidence = ?");
        vals.push(rusqlite::types::Value::Text(cf.clone()));
    }
    if let Some(t) = req.observed_at {
        sets.push("observed_at = ?");
        vals.push(rusqlite::types::Value::Integer(t));
    }
    vals.push(rusqlite::types::Value::Integer(id));
    let sql = format!("UPDATE exchange_rates SET {} WHERE id = ?", sets.join(", "));
    let changed = tx.execute(&sql, rusqlite::params_from_iter(vals))?;
    crate::core::health::reconcile_after_rate(&tx, game_id)?;
    tx.commit()?;
    Ok(changed)
}

/// 删除一条汇率记录，并按该游戏重算派生收益（与 update_rate 同一套原子性）。
pub fn delete_rate(conn: &Connection, id: i64) -> rusqlite::Result<usize> {
    let tx = conn.unchecked_transaction()?;
    let game_id: i64 = tx
        .query_row("SELECT game_id FROM exchange_rates WHERE id=?1", [id], |r| {
            r.get(0)
        })
        .map_err(|_| {
            rusqlite::Error::InvalidParameterName(format!("汇率记录不存在（id={id}）"))
        })?;
    let changed = tx.execute("DELETE FROM exchange_rates WHERE id=?1", [id])?;
    crate::core::health::reconcile_after_rate(&tx, game_id)?;
    tx.commit()?;
    Ok(changed)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 改价 / 删价都能落库、改删后触发重算不报错；改删不存在的 id 报错。
    #[test]
    fn 改价删价往返且触发重算不报错() {
        let c = db();
        let id = record_rate(
            &c,
            RecordRate {
                game_id: 1,
                server_id: None,
                currency_code: "gold".into(),
                qty: 1_000_000,
                cents: 4000,
                platform: Some("藏宝阁".into()),
                fee_permille: Some(50),
                note: None,
            },
        )
        .unwrap()
        .id;

        let changed = update_rate(
            &c,
            id,
            &UpdateRate {
                cents_per_unit: Some(0.005),
                fee_permille: Some(80),
                platform: None,
                source_note: Some("修正".into()),
                confidence: None,
                observed_at: None,
            },
        )
        .unwrap();
        assert_eq!(changed, 1);
        let got = recent_rates(&c, 1, "gold", 10)
            .unwrap()
            .into_iter()
            .find(|x| x.id == id)
            .unwrap();
        assert!((got.cents_per_unit - 0.005).abs() < 1e-9, "改价必须落库");
        assert_eq!(got.fee_permille, 80);

        assert_eq!(delete_rate(&c, id).unwrap(), 1);
        assert!(
            recent_rates(&c, 1, "gold", 10).unwrap().iter().all(|x| x.id != id),
            "删价必须移除该行"
        );
        assert!(update_rate(&c, 999999, &UpdateRate { cents_per_unit: Some(0.005), fee_permille: None, platform: None, source_note: None, confidence: None, observed_at: None }).is_err(), "改不存在的 id 必须报错");
        assert!(delete_rate(&c, 999999).is_err(), "删不存在的 id 必须报错");
    }

    #[test]
    fn 到手价扣除手续费正确() {
        // 100万金币，1金币=0.003分 → 毛收入 3000 分 = 30元
        // 手续费 5% (50‰) → 150 分，到手 2850 分 = 28.5元
        let p = net_proceeds(1_000_000, "gold", 0.003, 50, false);
        assert_eq!(p.gross_cents, 3000);
        assert_eq!(p.fee_cents, 150);
        assert_eq!(p.net_cents, 2850);
        assert_eq!(p.currency_code, "gold", "币种必须回传，不能是空字符串");
        assert!(p.has_rate);
    }

    #[test]
    fn 高手续费档位有警示() {
        // 30% 手续费
        let p = net_proceeds(1_000_000, "gold", 0.003, 300, false);
        assert_eq!(p.fee_cents, 900);
        assert_eq!(p.net_cents, 2100);
        assert!(p.hint.is_some(), "高手续费应有提示");
    }

    #[test]
    fn 无法上架时到手为0() {
        let p = net_proceeds(1_000_000, "gold", 0.003, 0, true);
        assert!(p.rejected);
        assert_eq!(p.net_cents, 0);
        assert!(p.hint.is_some());
    }

    #[test]
    fn 单位换算正确() {
        // 100万金币 = 30元 = 3000分
        // cents_per_unit = 3000/1000000 = 0.003
        // ★ 必须显式标注 f64：整数字面量相除时类型推断不出具体浮点类型，
        //   直接调 .abs() 会报 E0689（ambiguous numeric type），测试编译不过。
        let cpu: f64 = 3000.0 / 1_000_000.0;
        assert!((cpu - 0.003).abs() < 1e-9);
        // units_per_yuan = 1000000/30 ≈ 33333
        let upy: f64 = 1_000_000.0 / 30.0;
        assert!((upy - 33333.33).abs() < 1.0);
    }

    #[test]
    fn 零数量被拒绝() {
        let p = net_proceeds(0, "gold", 0.003, 50, false);
        assert_eq!(p.gross_cents, 0);
        assert_eq!(p.net_cents, 0);
    }

    #[test]
    fn 没有汇率时明确标记而不是编一个金额() {
        let p = net_proceeds_no_rate(1_000_000, "mhbar", "汇率台账里还没有 mhbar 的成交记录".into());
        assert!(!p.has_rate, "没汇率必须显式标出来，界面才能显示『未录入』");
        assert_eq!(p.net_cents, 0);
        assert_eq!(p.gross_cents, 0);
        assert_eq!(p.currency_code, "mhbar");
        assert!(p.hint.unwrap().contains("mhbar"));
    }

    // ────────────── A3 汇率批量录入 + 量级比对 ──────────────

    fn db() -> Connection {
        let c = Connection::open_in_memory().unwrap();
        crate::data::migrate::run(&c).unwrap();
        c
    }

    #[test]
    fn 批量粘贴十行能一次解析出十条() {
        let c = db();
        let text = [
            "诛仙世界 100万银两=52元",
            "dnf 100万金币=30元",
            "mhxy 100万梦幻币=77元",
            "poe2 10混沌石=39.9元",
            "ms 100万金币=13元",
            "tli 100余烬=28元",
            "aion2 100万基纳=5元",
            "zsx 50万银两=26元",
            "dnf 200万金币=60元",
            "mhxy 50万梦幻币=38.5元",
        ]
        .join("\n");
        let lines = parse_rate_text(&c, &text, Some("zsx"));
        let bad: Vec<_> = lines.iter().filter(|l| !l.ok).collect();
        assert_eq!(
            lines.len(),
            10,
            "10 行应全部产出结果；失败行: {:?}",
            bad.iter().map(|l| l.reason.clone()).collect::<Vec<_>>()
        );
        assert!(
            lines.iter().all(|l| l.ok),
            "10 行都要能解析：{:?}",
            bad.iter().map(|l| (l.line_no, l.reason.clone())).collect::<Vec<_>>()
        );
        // 「金币」是歧义词：dnf 应落到 gold，ms 应落到 meso（由 base_currency 兜）
        assert_eq!(lines[1].currency_code.as_deref(), Some("gold"));
        assert_eq!(lines[4].currency_code.as_deref(), Some("meso"));
    }

    #[test]
    fn 解析失败的行必须报错而不是静默丢弃() {
        let c = db();
        let text = "dnf 100万金币=30元\n这是一行完全没有数字的废话\n";
        let lines = parse_rate_text(&c, text, Some("dnf"));
        assert_eq!(lines.len(), 2, "失败行也要返回，绝不能静默丢掉");
        assert!(lines[0].ok, "第一行应解析成功");
        assert!(!lines[1].ok, "第二行必须标记失败");
        assert!(
            lines[1].reason.is_some(),
            "失败必须有原因，用户才知道改哪里"
        );
    }

    #[test]
    fn 逗号分隔的_csv_行也能解析() {
        // ★ v4.28.0 M-A3：CSV 文件导入 —— 逗号等价于 `=`
        let c = db();
        let text = [
            "dnf 100万金币,30元",
            "诛仙世界 50万银两,26元",
            "mhxy 100万梦幻币,77元",
        ]
        .join("\n");
        let lines = parse_rate_text(&c, &text, Some("zsx"));
        let bad: Vec<_> = lines.iter().filter(|l| !l.ok).collect();
        assert_eq!(
            lines.len(),
            3,
            "3 行应全部产出结果；失败行: {:?}",
            bad.iter().map(|l| l.reason.clone()).collect::<Vec<_>>()
        );
        assert!(
            lines.iter().all(|l| l.ok),
            "逗号分隔的 CSV 行都要能解析：{:?}",
            bad.iter().map(|l| (l.line_no, l.reason.clone())).collect::<Vec<_>>()
        );
        assert_eq!(lines[0].currency_code.as_deref(), Some("gold"));
        assert_eq!(lines[1].currency_code.as_deref(), Some("silver"));
        assert_eq!(lines[2].currency_code.as_deref(), Some("mhbar"));
    }

    #[test]
    fn 量级比对_三倍以内不打扰() {
        let c = db();
        let r = reference_for(&c, "zsx", "silver").expect("种子应有 zsx/silver 参考区间");
        assert!(
            magnitude_check(0.0052, &r).is_none(),
            "3 倍以内属正常波动，不该打扰用户"
        );
    }

    #[test]
    fn 量级比对_超过三倍必须提示请确认是否录错() {
        let c = db();
        let r = reference_for(&c, "zsx", "silver").unwrap();
        let v = magnitude_check(0.0005, &r).expect("偏离十几倍必须提示");
        assert!(v.ratio > 3.0);
        assert!(v.message.contains("请确认是否录错"));
        assert!(!v.reference_unreliable);
    }

    #[test]
    fn 参考值本身冲突时只提醒不判定() {
        let c = db();
        let r = reference_for(&c, "ms", "meso").expect("ms 参考区间应存在");
        assert_eq!(r.is_conflicting, 1, "冒险岛参考值本身多来源冲突");
        let v = magnitude_check(0.0001, &r).unwrap();
        assert!(
            v.reference_unreliable,
            "参考本身存疑时必须标记，界面才不会拿它当判据"
        );
        assert!(v.message.contains("仅作对照"));
    }

    #[test]
    fn 批量写入同一毫秒多条不撞_uuid_唯一约束() {
        let c = db();
        let rows: Vec<BulkRateRow> = (0..10)
            .map(|i| BulkRateRow {
                game_id: 1,
                currency_code: "gold".into(),
                qty: 1_000_000,
                cents: 3000 + i,
                platform: None,
                note: None,
            })
            .collect();
        let res = record_rates_bulk(&c, rows);
        assert_eq!(res.failed, 0, "不应有失败行：{:?}", res.errors);
        assert_eq!(res.ok, 10, "10 行必须全部入账 —— uuid 不能撞 UNIQUE");
    }

    #[test]
    fn 批量写入中单行不合法时其它行照常入账() {
        let c = db();
        let rows = vec![
            BulkRateRow {
                game_id: 1,
                currency_code: "gold".into(),
                qty: 1_000_000,
                cents: 3000,
                platform: None,
                note: None,
            },
            BulkRateRow {
                game_id: 1,
                currency_code: "gold".into(),
                qty: 0, // 非法
                cents: 3000,
                platform: None,
                note: None,
            },
        ];
        let res = record_rates_bulk(&c, rows);
        assert_eq!(res.ok, 1, "合法行照常入账");
        assert_eq!(res.failed, 1, "非法行必须报出来");
        assert!(res.errors[0].contains("第 2 行"));
    }

    // ────────────── v4.57.0 成交金额建议值 ──────────────

    #[test]
    fn 建议值_有历史时给近N条均价并按qty折算() {
        let c = db();
        // 同一币种录 3 条历史成交，每单位分分别为 0.003 / 0.004 / 0.005 → 均值 0.004
        for cents in [3000_i64, 4000, 5000] {
            let r = RecordRate {
                game_id: 1,
                server_id: None,
                currency_code: "gold".into(),
                qty: 1_000_000,
                cents,
                platform: None,
                fee_permille: None,
                note: None,
            };
            record_rate(&c, r).unwrap();
        }
        let s = suggest_rate(&c, 1, "gold", 1_000_000, 10).unwrap();
        assert!(s.has_history, "有历史必须 has_history=true");
        assert_eq!(s.sample_count, 3);
        assert_eq!(s.basis, "近 3 条成交均价");
        let cpu = s.cents_per_unit.expect("应有每单位分");
        assert!((cpu - 0.004).abs() < 1e-9, "均值应=0.004，实际 {}", cpu);
        assert_eq!(s.suggested_cents, Some(4000), "100万 * 0.004 = 4000 分 = 40 元");
    }

    #[test]
    fn 建议值_无历史时绝不编造() {
        let c = db();
        let s = suggest_rate(&c, 1, "meso", 1_000_000, 10).unwrap();
        assert!(!s.has_history, "无历史必须 has_history=false");
        assert_eq!(s.cents_per_unit, None, "不许编一个每单位分");
        assert_eq!(s.suggested_cents, None, "不许编一个成交金额");
        assert!(
            s.basis.contains("无法给建议值") || s.basis.contains("没有历史"),
            "口径必须说清无历史：{}", s.basis
        );
        assert_eq!(s.sample_count, 0);
    }

    #[test]
    fn 建议值_qty为0时不折算金额() {
        let c = db();
        let r = RecordRate {
            game_id: 1,
            server_id: None,
            currency_code: "gold".into(),
            qty: 1_000_000,
            cents: 4000,
            platform: None,
            fee_permille: None,
            note: None,
        };
        record_rate(&c, r).unwrap();
        let s = suggest_rate(&c, 1, "gold", 0, 10).unwrap();
        assert!(s.has_history);
        assert_eq!(s.suggested_cents, None, "qty=0 不该折算出任何金额");
        assert!(s.cents_per_unit.is_some(), "每单位分仍应能给出");
    }

    // ── v4.86.0：导出（导入通道的另一半） ──────────────────────────────

    /// 塞 n 条成交记录（币种 cur），返回落库条数
    fn seed_rates(c: &Connection, game: i64, cur: &str, n: usize) {
        for i in 0..n {
            record_rate(
                c,
                RecordRate {
                    game_id: game,
                    server_id: None,
                    currency_code: cur.into(),
                    qty: 1_000_000,
                    cents: 3000 + i as i64,
                    platform: Some("藏宝阁".into()),
                    fee_permille: Some(50),
                    note: Some("测试".into()),
                },
            )
            .unwrap();
        }
    }

    #[test]
    fn export_rates_不带limit_与recent_rates的20条上限形成对照() {
        let c = db();
        // 25 条 > 前端列表平时取的 limit=20
        seed_rates(&c, 1, "gold", 25);

        let recent = recent_rates(&c, 1, "gold", 20).unwrap();
        assert_eq!(recent.len(), 20, "recent_rates 受 LIMIT 限制");

        // ★ 导出必须是完整的：25 条一条不少，否则就是「假备份」
        let all = export_rates(&c, 1, None).unwrap();
        assert_eq!(all.len(), 25, "导出不带 LIMIT，应一条不少：否则用户以为备份了，实际只存了 20 条");
    }

    #[test]
    fn export_rates_币种留空导全部_指定则只导该币种() {
        let c = db();
        seed_rates(&c, 1, "gold", 3);
        seed_rates(&c, 1, "silver", 2);

        assert_eq!(export_rates(&c, 1, None).unwrap().len(), 5, "留空 = 全部币种");
        assert_eq!(export_rates(&c, 1, Some("")).unwrap().len(), 5, "空串等同留空");
        assert_eq!(export_rates(&c, 1, Some("gold")).unwrap().len(), 3);
        assert_eq!(export_rates(&c, 1, Some("silver")).unwrap().len(), 2);
        assert_eq!(export_rates(&c, 1, Some("没有的币种")).unwrap().len(), 0);
        // 别的游戏不受影响
        assert_eq!(export_rates(&c, 999, None).unwrap().len(), 0);
    }

    #[test]
    fn export_rates_如实带出溯源字段_不改写() {
        let c = db();
        seed_rates(&c, 1, "gold", 1);
        let r = export_rates(&c, 1, Some("gold")).unwrap().remove(0);
        assert_eq!(r.currency_code, "gold");
        assert_eq!(r.platform.as_deref(), Some("藏宝阁"));
        assert_eq!(r.fee_permille, 50);
        assert!(r.cents_per_unit > 0.0, "单价应为正，不填 0：{}", r.cents_per_unit);
        assert!(r.units_per_yuan > 0.0, "报价形式应一并带出（前端要用它展示「1元兑多少」）：{}", r.units_per_yuan);
        // 溯源字段如实回传（项目纪律：来源与置信度不许被美化）
        assert!(!r.source.is_empty());
        assert!(!r.confidence.is_empty());
    }
}
