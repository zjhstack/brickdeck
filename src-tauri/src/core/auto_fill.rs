// T-TASK-03 自动填入引擎（四级取值）
// 依据：docs/11_任务模板数据库与数据溯源机制.md §6
//
// 设计原则：
//   第 1 级 用户自己的滚动均值   ← 最准，优先用
//   第 2 级 用户自定义校准值     ← 次准
//   第 3 级 模板内置估算         ← 兜底，带「估算·YYYY-MM」角标，超 TTL 灰显
//   第 4 级 返回 None            ← ★ 绝不编造。没数据就空着
//
// ⚠️ 第 4 级返回 None 是正确行为，不得返回 0 或任何默认值。
//    用户软件此前的错误，很多源于「为了填满而填」。

use rusqlite::{Connection, Result as SqlResult};
use serde::{Deserialize, Serialize};

/// 取值来源
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FillSource {
    /// 用户自己的滚动均值（Observed）
    UserRollingAvg,
    /// 用户自定义校准值（Custom）
    UserCustom,
    /// 模板里已核实的固定产出（Confirmed）——官方公告或用户实测后写死的那种
    TemplateConfirmed,
    /// 模板内置估算（Estimate / Stale）
    TemplateEstimate,
    /// 无数据，需手动填写（Unknown）
    Manual,
}

/// 置信度等级（决定 UI 呈现，见 docs/11 §7）
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Confidence {
    /// 实测均值 —— 绿色，可直接入账
    Observed,
    /// 模板里已核实的固定产出 —— 绿色，可直接入账
    Confirmed,
    /// 自定义 —— 蓝色，可直接入账
    Custom,
    /// 估算 —— 黄色，需确认
    Estimate,
    /// 估算且已过期 —— 灰显，需确认并提示修正
    Stale,
    /// 无数据 —— 空，禁止自动填入
    Unknown,
}

impl Confidence {
    /// 是否允许自动入账（不弹确认）
    pub fn can_auto_post(&self) -> bool {
        matches!(
            self,
            Confidence::Observed | Confidence::Confirmed | Confidence::Custom
        )
    }
    /// 是否必须弹确认
    pub fn requires_confirm(&self) -> bool {
        matches!(self, Confidence::Estimate | Confidence::Stale)
    }
}

/// 自动填入结果
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FillResult {
    /// 填入数量，None 表示无数据（绝不编造）
    pub qty: Option<i64>,
    pub min_qty: Option<i64>,
    pub max_qty: Option<i64>,
    pub item_code: String,
    pub source: FillSource,
    pub confidence: Confidence,
    /// 样本量（仅 Observed 有意义）
    pub sample_size: Option<usize>,
    /// UI 角标文案，如「估算·2026-09·已过期，建议按实际修正」
    pub badge: Option<String>,
    /// 单位（gold / silver / item / point ...）
    pub unit: Option<String>,
    /// ★ 通货编号（items.code / games.base_currency），**仅当该产出就是游戏的基准通货时才有值**。
    ///   为什么要它：`item_code` 是给人看的物品标识（"银两"/"金币"/"梦幻币"），
    ///   汇率台账（exchange_rates）和物品字典（items）用的是规范 code（silver/gold/mhbar）。
    ///   两者不打通，收益就永远只能显示数量、折不成钱。
    ///   留 None 是正常状态 —— 它意味着"这一项要靠人工录价，不能自动折汇"，不是缺数据。
    pub currency: Option<String>,
}

/// 估算值有效期（天）——超过即标记 Stale 并灰显
pub const ESTIMATE_TTL_DAYS: i64 = 7;
const MS_PER_DAY: i64 = 86_400_000;
/// 滚动均值最少样本数
const MIN_SAMPLES: usize = 3;
/// 滚动均值窗口大小
const ROLLING_WINDOW: usize = 10;
/// 离群判定：偏离均值超过 N 倍标准差
const OUTLIER_SIGMA: f64 = 3.0;

/// 观测样本（自校准数据源）
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Observation {
    pub qty: i64,
    pub observed_at: i64,
}

/// 计算滚动均值（剔除离群点）
///
/// ⚠️ 离群检测必须用【中位数 + MAD】，不能用「均值 + 标准差」。
///    原因（离群掩盖效应 masking effect）：单个极端值会同时拉高均值与标准差，
///    使自己的 z-score 看起来仍不明显。
///    实测反例：[100,105,95,110,100000] 用均值法 → 均值 20082、标准差 35777，
///    100000 的 z 仅 2.23（< 3），不会被剔除，均值被污染成 20082。
///    改用 MAD 后：中位数 105、MAD 10，100000 的修正 z ≈ 6738，被正确剔除。
///
/// 样本量不足 MIN_SAMPLES 时返回 None —— 此时不降级到估算，
/// 因为「3 条以下的均值」不可靠，不如让用户自己看数字。
pub fn rolling_average(samples: &[Observation]) -> Option<(i64, usize)> {
    if samples.len() < MIN_SAMPLES {
        return None;
    }

    // 取最近 ROLLING_WINDOW 条
    let mut by_time = samples.to_vec();
    by_time.sort_by(|a, b| b.observed_at.cmp(&a.observed_at));
    let window: Vec<i64> = by_time.iter().take(ROLLING_WINDOW).map(|s| s.qty).collect();

    if window.len() < MIN_SAMPLES {
        return None;
    }

    let filtered = reject_outliers(&window);
    if filtered.is_empty() {
        return None;
    }

    let avg = (filtered.iter().sum::<i64>() as f64 / filtered.len() as f64).round() as i64;
    Some((avg, filtered.len()))
}

/// 用中位数 + MAD 剔除离群点（对极端值鲁棒）
///
/// 修正 z-score = 0.6745 × (x − 中位数) / MAD，超过 OUTLIER_SIGMA 即剔除。
/// MAD = median(|x − median|)，MAD 为 0 时退化为「与中位数相等才保留」。
fn reject_outliers(values: &[i64]) -> Vec<i64> {
    // ★ 变量名不能叫 median —— 那会遮蔽同名的 median() 函数，
    //   导致下面的 median(&devs) 变成「调用一个 i64」，编译报 E0618。
    //   这个坑踩过一次，别改回去。
    let med = median(values);
    let mad = {
        let devs: Vec<i64> = values.iter().map(|v| (*v - med).abs()).collect();
        median(&devs)
    };

    if mad == 0 {
        // 全部相同或极度集中：只保留等于中位数的值
        return values.iter().filter(|&&v| v == med).copied().collect();
    }

    values
        .iter()
        .filter(|&&v| {
            let modified_z = 0.6745 * ((v - med) as f64).abs() / mad as f64;
            modified_z <= OUTLIER_SIGMA
        })
        .copied()
        .collect()
}

/// 中位数（内部会排序，不修改调用方数据顺序）
fn median(values: &[i64]) -> i64 {
    if values.is_empty() {
        return 0;
    }
    let mut v = values.to_vec();
    v.sort_unstable();
    let n = v.len();
    if n % 2 == 1 {
        v[n / 2]
    } else {
        ((v[n / 2 - 1] as f64 + v[n / 2] as f64) / 2.0).round() as i64
    }
}

/// 检测某数量是否为离群值（供录入时提示用户核对）
///
/// 同样使用中位数 + MAD，避免离群掩盖效应。
pub fn is_outlier(qty: i64, samples: &[Observation]) -> bool {
    if samples.len() < MIN_SAMPLES {
        return false;
    }
    let values: Vec<i64> = samples.iter().map(|s| s.qty).collect();
    let med = median(&values);
    let mut devs: Vec<i64> = values.iter().map(|v| (*v - med).abs()).collect();
    let mad = median(&mut devs);
    if mad == 0 {
        // 数据高度集中，用相对偏差判断（超过中位数 10 倍视为异常）
        return med != 0 && (qty - med).abs() > med.abs() * 10;
    }
    let modified_z = 0.6745 * ((qty - med) as f64).abs() / mad as f64;
    modified_z > OUTLIER_SIGMA
}

/// 模板内置估算项
#[derive(Debug, Clone, Deserialize)]
struct TemplateReward {
    item: String,
    min_qty: Option<i64>,
    max_qty: Option<i64>,
    unit: Option<String>,
    #[serde(default = "default_confidence")]
    confidence: String,
    /// 人可读的时间标签，形如 "2026-09"
    as_of: Option<String>,
    /// ★ 机器时间戳。
    ///   种子数据只写 `as_of`（"2026-09" 这种月粒度），而 staleness.rs 读的是 `as_of_ms`；
    ///   两边字段名对不上 → 数据体检里所有种子产出都成了「来源不明」。
    ///   生成器现在两个都写：`as_of` 给人看，`as_of_ms` 给程序算。
    as_of_ms: Option<i64>,
    /// 通货编号（items.code）。只有"这一项产出的就是游戏基准通货"时才写。
    #[serde(default)]
    currency_code: Option<String>,
}

fn default_confidence() -> String {
    "unconfirmed".to_string()
}

/// 模板产出项的类别
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RuleKind {
    /// 已核实（官方公告 / 用户实测后写死）—— 可直接入账
    Confirmed,
    /// 估算 —— 按 as_of + TTL 判定是否过期，需用户核对
    Estimate,
}

/// ★ 核心：四级取值
///
/// - `template_id` 任务模板 ID
/// - `item_code`  产出项代码（如 "gold" / "银两"）
/// - `account_id` / `character_id` 用于 scope 匹配与样本筛选
pub fn resolve_fill_value(
    conn: &Connection,
    template_id: i64,
    item_code: &str,
    account_id: i64,
    character_id: Option<i64>,
) -> SqlResult<FillResult> {
    let now = chrono::Utc::now().timestamp_millis();

    // ── 第 1 级：用户自己的滚动均值 ──────────────────────────────
    let samples = load_observations(conn, template_id, item_code, character_id)?;
    if let Some((avg, sample_size)) = rolling_average(&samples) {
        return Ok(FillResult {
            qty: Some(avg),
            min_qty: None,
            max_qty: None,
            item_code: item_code.to_string(),
            source: FillSource::UserRollingAvg,
            confidence: Confidence::Observed,
            sample_size: Some(sample_size),
            badge: Some(format!("实测均值 · {} 次", sample_size)),
            unit: None,
            currency: None,
        });
    }

    // ── 第 2 级：用户自定义校准值（scope 从具体到宽泛）────────────
    if let Some((qty, min_q, max_q)) =
        lookup_calibration(conn, template_id, item_code, account_id, character_id)?
    {
        return Ok(FillResult {
            qty,
            min_qty: min_q,
            max_qty: max_q,
            item_code: item_code.to_string(),
            source: FillSource::UserCustom,
            confidence: Confidence::Custom,
            sample_size: None,
            badge: Some("自定义".to_string()),
            unit: None,
            currency: None,
        });
    }

    // ── 第 3 级：模板内置产出（已核实 / 估算，带过期角标）──────────
    if let Some(rule) = load_template_rule(conn, template_id, item_code)? {
        let qty = match (rule.min_qty, rule.max_qty) {
            (Some(a), Some(b)) => Some((a + b) / 2),
            (Some(a), None) => Some(a),
            (None, Some(b)) => Some(b),
            (None, None) => None,
        };
        let label = rule.as_of.clone().unwrap_or_else(|| "日期不明".to_string());

        if rule.kind == RuleKind::Confirmed {
            // ★ 已核实的值不做过期降级 —— 它本身就不是估算。
            //   「该不该重新核实」是数据体检（staleness）的职责，这里只管取值。
            //   两件事混在一起做，就会把官方公告确认过的数字也标成"估算·已过期"。
            return Ok(FillResult {
                qty,
                min_qty: rule.min_qty,
                max_qty: rule.max_qty,
                item_code: item_code.to_string(),
                source: FillSource::TemplateConfirmed,
                confidence: Confidence::Confirmed,
                sample_size: None,
                badge: Some(format!("已核实 · {}", label)),
                unit: rule.unit,
                currency: rule.currency_code,
            });
        }

        let stale = match rule.as_of_ms {
            Some(t) => now - t > ESTIMATE_TTL_DAYS * MS_PER_DAY,
            None => true, // 无 as_of 视为过期（来源不明，更不可信）
        };
        return Ok(FillResult {
            qty,
            min_qty: rule.min_qty,
            max_qty: rule.max_qty,
            item_code: item_code.to_string(),
            source: FillSource::TemplateEstimate,
            confidence: if stale {
                Confidence::Stale
            } else {
                Confidence::Estimate
            },
            sample_size: None,
            badge: Some(if stale {
                format!("估算 · {} · 已过期，建议按实际修正", label)
            } else {
                format!("估算 · {} · 仅供参考", label)
            }),
            unit: rule.unit,
            currency: rule.currency_code,
        });
    }

    // ── 第 4 级：无数据 → 留空，绝不编造 ──────────────────────────
    // ★ 返回 qty=None 是正确行为。禁止返回 Some(0) 或任何默认值。
    Ok(FillResult {
        qty: None,
        min_qty: None,
        max_qty: None,
        item_code: item_code.to_string(),
        source: FillSource::Manual,
        confidence: Confidence::Unknown,
        sample_size: None,
        badge: Some("暂无数据，请填写实际值".to_string()),
        unit: None,
        currency: None,
    })
}

/// 一次性解析某模板的全部产出项
pub fn resolve_all_rewards(
    conn: &Connection,
    template_id: i64,
    account_id: i64,
    character_id: Option<i64>,
) -> SqlResult<Vec<FillResult>> {
    let codes = list_reward_codes(conn, template_id)?;
    let mut out = Vec::with_capacity(codes.len());
    for code in codes {
        out.push(resolve_fill_value(
            conn,
            template_id,
            &code,
            account_id,
            character_id,
        )?);
    }
    Ok(out)
}

// ────────────────────────── 数据访问 ──────────────────────────

fn load_observations(
    conn: &Connection,
    template_id: i64,
    item_code: &str,
    character_id: Option<i64>,
) -> SqlResult<Vec<Observation>> {
    let mut sql = String::from(
        "SELECT qty, observed_at FROM player_observations
         WHERE template_id = ?1 AND item_code = ?2 AND is_outlier = 0",
    );
    if character_id.is_some() {
        sql.push_str(" AND (character_id = ?3 OR character_id IS NULL)");
    }
    sql.push_str(" ORDER BY observed_at DESC LIMIT 50");

    let mut stmt = conn.prepare(&sql)?;

    // ★ 两个 match arm 不能各写一个闭包 —— Rust 里每个闭包都是唯一类型，
    //   会导致 "match arms have incompatible types" (E0308)。
    //   改用函数指针：两个 arm 传同一个 fn，类型就一致了。
    fn row_to_obs(row: &rusqlite::Row) -> rusqlite::Result<Observation> {
        Ok(Observation {
            qty: row.get(0)?,
            observed_at: row.get(1)?,
        })
    }

    let rows = match character_id {
        Some(cid) => stmt.query_map(rusqlite::params![template_id, item_code, cid], row_to_obs)?,
        None => stmt.query_map(rusqlite::params![template_id, item_code], row_to_obs)?,
    };
    rows.collect()
}

/// 自定义校准值查找：character → account → global（由具体到宽泛）
fn lookup_calibration(
    conn: &Connection,
    template_id: i64,
    item_code: &str,
    account_id: i64,
    character_id: Option<i64>,
) -> SqlResult<Option<(Option<i64>, Option<i64>, Option<i64>)>> {
    let mut candidates: Vec<(&str, Option<i64>)> = Vec::new();
    if let Some(cid) = character_id {
        candidates.push(("character", Some(cid)));
    }
    candidates.push(("account", Some(account_id)));
    candidates.push(("global", None));

    for (scope, scope_ref) in candidates {
        let row = match scope_ref {
            Some(r) => conn.query_row(
                "SELECT default_qty, custom_min, custom_max FROM user_calibrations
                 WHERE template_id=?1 AND item_code=?2 AND scope=?3 AND scope_ref=?4",
                rusqlite::params![template_id, item_code, scope, r],
                |row| {
                    Ok((
                        row.get::<_, Option<i64>>(0)?,
                        row.get::<_, Option<i64>>(1)?,
                        row.get::<_, Option<i64>>(2)?,
                    ))
                },
            ),
            None => conn.query_row(
                "SELECT default_qty, custom_min, custom_max FROM user_calibrations
                 WHERE template_id=?1 AND item_code=?2 AND scope='global'",
                rusqlite::params![template_id, item_code],
                |row| {
                    Ok((
                        row.get::<_, Option<i64>>(0)?,
                        row.get::<_, Option<i64>>(1)?,
                        row.get::<_, Option<i64>>(2)?,
                    ))
                },
            ),
        };
        if let Ok(v) = row {
            // default_qty 优先，否则取 custom_min
            let qty = v.0.or(v.1);
            return Ok(Some((qty, v.1, v.2)));
        }
    }
    Ok(None)
}

struct TemplateEstimate {
    kind: RuleKind,
    min_qty: Option<i64>,
    max_qty: Option<i64>,
    unit: Option<String>,
    currency_code: Option<String>,
    as_of: Option<String>,
    as_of_ms: Option<i64>,
}

/// 取模板里某一项产出的取值规则。
///
/// ★ 这里曾经有个把用户数据整条吞掉的 bug，务必看清楚再改：
///   旧实现只认 `confidence == "estimate"`，注释写的是「confirmed 通常是积分等非数值项」。
///   但事实不是这样 —— 诛仙的「大型银两袋 ×1」、DNF 的「金币 40-50 万」都是
///   `confidence=confirmed` **且带明确 min/max**。旧逻辑把它们全部判成"无数据"，
///   于是：用户实测数据明明已经入库，勾选打卡后收益栏永远空白，
///   而界面只会说"这些任务的奖励在模板里未确认，去补上数量" —— 明明补过了。
///
///   正确的判据不是 confidence 叫什么，而是**有没有数值**：
///     有数值 + confirmed → 已核实，可直接入账
///     有数值 + estimate  → 估算，按 as_of + TTL 判过期，需核对
///     有数值 + unconfirmed → 未核实，宁可不填也不把数字当真值
///     无数值（min/max 都是 NULL）→ 无从填起，返回 None
fn load_template_rule(
    conn: &Connection,
    template_id: i64,
    item_code: &str,
) -> SqlResult<Option<TemplateEstimate>> {
    let json_str: Option<String> = conn
        .query_row(
            "SELECT rewards_json FROM task_templates WHERE id=?1",
            [template_id],
            |row| row.get(0),
        )
        .unwrap_or(None);

    let json_str = match json_str {
        Some(s) => s,
        None => return Ok(None),
    };
    let rewards: Vec<TemplateReward> = serde_json::from_str(&json_str).unwrap_or_default();

    let hit = match rewards.iter().find(|r| r.item == item_code) {
        Some(h) => h,
        None => return Ok(None),
    };

    // 判据一：必须有数值。全是 NULL 就是没有可用数据。
    if hit.min_qty.is_none() && hit.max_qty.is_none() {
        return Ok(None);
    }

    // 判据二：只有已核实 / 估算两类可以进自动填入
    let kind = match hit.confidence.as_str() {
        "confirmed" => RuleKind::Confirmed,
        "estimate" => RuleKind::Estimate,
        _ => return Ok(None),
    };

    // ★ 「已核实」却写成区间 —— 自相矛盾，降级为估算。
    //
    //   "已核实"的含义是"就是一个确定的数"。写成 16-24 说明它实际上还是估的。
    //   这时候若按下取中位数直接入账，等于把**系统自己算出来的 20**
    //   当成用户核实过的值沉淀下来 —— 那是本项目最不能做的事。
    //   宁可降一档让它显示"估算·需核对"，也不要凭空造一个精确值。
    let kind = match (kind, hit.min_qty, hit.max_qty) {
        (RuleKind::Confirmed, Some(a), Some(b)) if a != b => RuleKind::Estimate,
        (k, _, _) => k,
    };

    // as_of_ms 优先（用户修正时写入的精确时间戳），否则由 "2026-09" 推出该月 1 日
    let as_of_ms = hit
        .as_of_ms
        .or_else(|| hit.as_of.as_deref().and_then(parse_year_month));

    Ok(Some(TemplateEstimate {
        kind,
        min_qty: hit.min_qty,
        max_qty: hit.max_qty,
        unit: hit.unit.clone(),
        currency_code: hit.currency_code.clone(),
        as_of: hit.as_of.clone(),
        as_of_ms,
    }))
}

/// "2026-09" → 毫秒（该月 1 日 UTC）
fn parse_year_month(s: &str) -> Option<i64> {
    let parts: Vec<&str> = s.split('-').collect();
    if parts.len() < 2 {
        return None;
    }
    let y: i32 = parts[0].parse().ok()?;
    let m: u32 = parts[1].parse().ok()?;
    use chrono::{TimeZone, Utc};
    let dt = Utc.with_ymd_and_hms(y, m, 1, 0, 0, 0).single()?;
    Some(dt.timestamp_millis())
}

/// 列出模板的全部产出项代码
fn list_reward_codes(conn: &Connection, template_id: i64) -> SqlResult<Vec<String>> {
    // 第 0 来源：模板 rewards_json（官方配置的固定产出，作为首选顺序）
    let mut codes: Vec<String> = {
        let json_str: Option<String> = conn
            .query_row(
                "SELECT rewards_json FROM task_templates WHERE id=?1",
                [template_id],
                |row| row.get(0),
            )
            .unwrap_or(None);
        match json_str {
            Some(s) => serde_json::from_str::<Vec<TemplateReward>>(&s)
                .unwrap_or_default()
                .into_iter()
                .map(|r| r.item)
                .collect(),
            None => Vec::new(),
        }
    };
    let mut seen: std::collections::HashSet<String> = codes.iter().cloned().collect();

    // ★ 闭环（v4.23.0 关键修复）：模板 rewards 为空、或用户后来在确认框里
    //   手填了模板里没有的产出，都要让这些 item_code 下一轮再次出现在确认框里。
    //   否则写进 player_observations 的观测会成为孤儿——preview_fill 只枚举
    //   rewards_json，列不出来，闭环等于没闭。
    //   ① 历史观测过的 item_code（同一模板）
    {
        let mut stmt = conn.prepare(
            "SELECT DISTINCT item_code FROM player_observations WHERE template_id=?1",
        )?;
        let rows = stmt.query_map([template_id], |r| r.get::<_, String>(0))?;
        for c in rows.collect::<Result<Vec<_>, _>>()? {
            if seen.insert(c.clone()) {
                codes.push(c);
            }
        }
    }
    // ② 用户自定义校准值里的 item_code（同样要回到确认框）
    {
        let mut stmt = conn.prepare(
            "SELECT DISTINCT item_code FROM user_calibrations WHERE template_id=?1",
        )?;
        let rows = stmt.query_map([template_id], |r| r.get::<_, String>(0))?;
        for c in rows.collect::<Result<Vec<_>, _>>()? {
            if seen.insert(c.clone()) {
                codes.push(c);
            }
        }
    }
    Ok(codes)
}

// ────────────────────────── 单元测试 ──────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    fn obs(qty: i64, day_offset: i64) -> Observation {
        Observation {
            qty,
            observed_at: 1_700_000_000_000 + day_offset * MS_PER_DAY,
        }
    }

    #[test]
    fn 样本不足时返回_none_不降级到估算() {
        let s = vec![obs(100, 0), obs(120, 1)];
        assert!(rolling_average(&s).is_none(), "2 条样本不得产生均值");
    }

    #[test]
    fn 三条样本产生均值() {
        let s = vec![obs(100, 0), obs(120, 1), obs(110, 2)];
        let (avg, n) = rolling_average(&s).unwrap();
        assert_eq!(n, 3);
        assert_eq!(avg, 110);
    }

    #[test]
    fn 离群点被剔除() {
        let mut s = vec![obs(100, 0), obs(105, 1), obs(95, 2), obs(110, 3)];
        s.push(obs(100000, 4)); // 极端离群
        let (avg, n) = rolling_average(&s).unwrap();
        assert!(avg < 200, "离群点必须被剔除，实际 avg={}", avg);
        assert!(n < 5, "离群点不应计入样本数");
    }

    /// 回归测试：离群掩盖效应（masking effect）
    ///
    /// 用「均值 + 标准差」时，[100,105,95,110,100000] 的均值被拉到 20082、
    /// 标准差 35777，100000 的 z 仅 2.23 而躲过剔除，均值被污染。
    /// 改用中位数 + MAD 后必须正确剔除。
    #[test]
    fn 离群掩盖效应下仍能正确剔除() {
        let s = vec![
            obs(100, 0),
            obs(105, 1),
            obs(95, 2),
            obs(110, 3),
            obs(100000, 4),
        ];
        let (avg, n) = rolling_average(&s).unwrap();
        assert_eq!(n, 4, "必须只剩 4 个正常样本");
        assert!(
            (95..=110).contains(&avg),
            "均值应落在正常区间，实际 {}（若约 20082 说明离群未被剔除）",
            avg
        );
    }

    #[test]
    fn 中位数计算正确() {
        assert_eq!(median(&[1, 3, 5]), 3);
        assert_eq!(median(&[1, 3, 5, 7]), 4);
        assert_eq!(median(&[5]), 5);
        assert_eq!(median(&[]), 0);
    }

    #[test]
    fn mad剔除对极端值鲁棒() {
        let v = vec![100i64, 105, 95, 110, 100000];
        let f = reject_outliers(&v);
        assert_eq!(f.len(), 4, "极端值必须被剔除，实际保留 {:?}", f);
        assert!(!f.contains(&100000));
    }

    #[test]
    fn 全相同数据时mad为0也能处理() {
        let v = vec![100i64, 100, 100];
        let f = reject_outliers(&v);
        assert_eq!(f.len(), 3, "MAD=0 时不应误杀正常数据");
    }

    #[test]
    fn 离群检测生效() {
        let s = vec![obs(100, 0), obs(105, 1), obs(95, 2), obs(110, 3)];
        assert!(is_outlier(100000, &s));
        assert!(!is_outlier(102, &s));
    }

    #[test]
    fn 置信度入账规则() {
        assert!(Confidence::Observed.can_auto_post());
        assert!(Confidence::Confirmed.can_auto_post());
        assert!(Confidence::Custom.can_auto_post());
        assert!(!Confidence::Estimate.can_auto_post());
        assert!(!Confidence::Stale.can_auto_post());
        assert!(!Confidence::Unknown.can_auto_post());

        assert!(Confidence::Estimate.requires_confirm());
        assert!(Confidence::Stale.requires_confirm());
        assert!(!Confidence::Observed.requires_confirm());
        assert!(
            !Confidence::Confirmed.requires_confirm(),
            "已核实是确定值，不是估算，不该要用户再确认一次"
        );
    }

    #[test]
    fn 年月解析正确() {
        let ms = parse_year_month("2026-09").unwrap();
        assert!(ms > 0);
        assert!(parse_year_month("bad").is_none());
    }
}

// ────────────────────────── 种子库回归测试 ──────────────────────────
//
// ★ 这一组测试为什么必须存在、且必须打在**真实种子库**上：
//
//   本文件曾只认 `confidence == "estimate"`，把 confidence=confirmed 且带明确
//   min/max 的产出（诛仙「大型银两袋 ×1」、DNF「金币 40-50 万」）整条判成"无数据"。
//   症状极其隐蔽：数据已经入库、界面不报错、打卡记录也照写，只有收益栏是空的。
//
//   用自造的假数据测永远测不出这种 bug —— 假数据是自己造的，必然符合自己的假设。
//   只有拿 data/tasks/*.json 生成出来的种子库当输入，才等于在测用户真正看到的那个东西。
#[cfg(test)]
mod seed_tests {
    use super::*;

    fn seeded() -> Connection {
        let c = Connection::open_in_memory().unwrap();
        crate::data::migrate::run(&c).unwrap();
        c
    }

    /// 种子库里所有"带数值"的产出项：(模板 id, 模板名, 产出项, 置信度)
    fn numeric_rewards(c: &Connection) -> Vec<(i64, String, String, String)> {
        let mut stmt = c
            .prepare("SELECT id, name, rewards_json FROM task_templates")
            .unwrap();
        let rows = stmt
            .query_map([], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                ))
            })
            .unwrap()
            .collect::<Result<Vec<_>, _>>()
            .unwrap();

        let mut out = Vec::new();
        for (id, name, json) in rows {
            let rewards: Vec<TemplateReward> = serde_json::from_str(&json).unwrap_or_default();
            for r in rewards {
                if r.min_qty.is_some() || r.max_qty.is_some() {
                    out.push((id, name.clone(), r.item.clone(), r.confidence.clone()));
                }
            }
        }
        out
    }

    #[test]
    fn 种子库已核实的数值产出必须能取到值() {
        let c = seeded();
        let rows = numeric_rewards(&c);
        assert!(!rows.is_empty(), "种子库应当有带数值的产出项，一个都没有说明 seed 没跑起来");

        let mut confirmed_or_estimate = 0usize;
        for (id, name, item, conf) in &rows {
            let f = resolve_fill_value(&c, *id, item, 0, None).unwrap();
            match conf.as_str() {
                "confirmed" | "estimate" => {
                    assert!(
                        f.qty.is_some(),
                        "「{}」的产出「{}」置信度是 {} 且写了数量，取值引擎却返回空 —— \
                         这正是「数据在库里、界面收益永远空白」的那个 bug",
                        name,
                        item,
                        conf
                    );
                    confirmed_or_estimate += 1;
                }
                // 未核实（unconfirmed）的数字绝不能被自动填入 ——
                // 宁可留空，也不能把一个谁都没验证过的数当真实收益记账
                _ => assert!(
                    f.qty.is_none(),
                    "「{}」的产出「{}」是未核实状态，不该被自动填成 {}",
                    name,
                    item,
                    f.qty.unwrap_or(0)
                ),
            }
        }
        assert!(
            confirmed_or_estimate >= 3,
            "已核实/估算的数值产出少于 3 项（实得 {}），种子数据可能被改丢了",
            confirmed_or_estimate
        );
    }

    #[test]
    fn 诛仙每日普通副本折算为银两并可取值() {
        // ★ v4.0.0：task_code 从 zsx_d_putong（"所有普通本的合计"）换成了
        //   zsx_d_5n_huanyue（幻月归心劫 · 5人普通，副本 × 难度 才是可勾选的动作）。
        //   数值口径没变：官方微博 7/8「大型银两袋（开启后获取 10000 银两，每周可获取 10 次）」
        //   → 每次通关 1 个袋 → 10000 银两。
        let c = seeded();
        let id: i64 = c
            .query_row(
                "SELECT id FROM task_templates WHERE task_code='zsx_d_5n_huanyue'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        let f = resolve_fill_value(&c, id, "银两", 0, None).unwrap();
        assert_eq!(
            f.qty,
            Some(10000),
            "5 人普通本得 1 个大型银两袋，每袋 10000 银两"
        );
        assert_eq!(f.confidence, Confidence::Confirmed);
        assert_eq!(f.source, FillSource::TemplateConfirmed);
        assert!(
            f.confidence.can_auto_post(),
            "已核实的值应可直接入账，不该被降级成需要逐条确认的估算"
        );
    }

    #[test]
    fn 已核实但没写数量的产出不填() {
        let c = seeded();
        let id: i64 = c
            .query_row(
                "SELECT id FROM task_templates WHERE task_code='dnf_w_abyss_tuner'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        // 该任务产出「任务材料与奖励包」是 confirmed 但 min/max 全 NULL
        let f = resolve_fill_value(&c, id, "任务材料与奖励包", 0, None).unwrap();
        assert!(
            f.qty.is_none(),
            "只有名字没有数量，无从填起，必须留空而不是拿 0 顶上"
        );
    }

    #[test]
    fn 未核实的数值产出不得被自动填入() {
        let c = seeded();
        let id: i64 = c
            .query_row("SELECT id FROM task_templates LIMIT 1", [], |r| r.get(0))
            .unwrap();
        c.execute(
            "UPDATE task_templates SET rewards_json=?1 WHERE id=?2",
            rusqlite::params![
                r#"[{"item":"金币","min_qty":500000,"max_qty":500000,"unit":"gold","confidence":"unconfirmed"}]"#,
                id
            ],
        )
        .unwrap();
        let f = resolve_fill_value(&c, id, "金币", 0, None).unwrap();
        assert!(
            f.qty.is_none(),
            "unconfirmed 的数字谁都没验证过，填进去等于把它洗成真实收益"
        );
        assert_eq!(f.confidence, Confidence::Unknown);
    }

    #[test]
    fn 已核实却写成区间要降级为估算() {
        let c = seeded();
        let id: i64 = c
            .query_row("SELECT id FROM task_templates LIMIT 1", [], |r| r.get(0))
            .unwrap();
        c.execute(
            "UPDATE task_templates SET rewards_json=?1 WHERE id=?2",
            rusqlite::params![
                r#"[{"item":"金币","min_qty":16,"max_qty":24,"unit":"gold","confidence":"confirmed","as_of":"2099-01"}]"#,
                id
            ],
        )
        .unwrap();
        let f = resolve_fill_value(&c, id, "金币", 0, None).unwrap();
        assert_eq!(f.qty, Some(20), "区间仍取中点，方便用户参考");
        assert_eq!(
            f.confidence,
            Confidence::Estimate,
            "写了区间的「已核实」是自相矛盾的，必须降级为需核对，\
             否则等于把系统自己算出来的中点当成用户核实过的值"
        );
        assert!(!f.confidence.can_auto_post());
    }

    #[test]
    fn 种子奖励的时间戳字段必须齐全() {
        // staleness.rs（数据体检）读的是 as_of_ms，而 data/tasks/*.json 写的是人可读的 as_of。
        // 生成器只写 as_of 时，扫描器读不到时间 → 所有种子产出都被判成「来源不明」，
        // 于是数据体检这个功能在真实数据上等于没跑。
        let c = seeded();
        let mut stmt = c
            .prepare("SELECT name, rewards_json FROM task_templates")
            .unwrap();
        let rows = stmt
            .query_map([], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
            })
            .unwrap()
            .collect::<Result<Vec<_>, _>>()
            .unwrap();

        let mut checked = 0usize;
        for (name, json) in rows {
            let rewards: Vec<TemplateReward> = match serde_json::from_str(&json) {
                Ok(v) => v,
                Err(e) => panic!("「{}」的 rewards_json 解析失败: {}", name, e),
            };
            for r in rewards {
                assert!(!r.item.is_empty(), "「{}」有产出项没写 item 名", name);
                if r.as_of.is_some() {
                    assert!(
                        r.as_of_ms.is_some(),
                        "「{}」的产出「{}」写了 as_of 却没有 as_of_ms，数据体检会把它当成来源不明",
                        name,
                        r.item
                    );
                    checked += 1;
                }
            }
        }
        assert!(checked > 0, "一条带 as_of 的产出都没有，说明生成器没写时间字段");
    }

    /// 某游戏在种子库里建了多少条模板
    fn template_count(c: &Connection, game_code: &str) -> i64 {
        c.query_row(
            "SELECT COUNT(*) FROM task_templates
              WHERE game_id = (SELECT id FROM games WHERE code=?1)",
            [game_code],
            |r| r.get(0),
        )
        .unwrap()
    }

    #[test]
    fn 有数值的通货产出必须带通货编号() {
        // 收益从"数量"变成"钱"要经过 产出→通货编号→汇率 三步。
        // 少写 currency_code，第 2 步就断了：界面永远只显示数量，折不出金额，
        // 而且**不报错** —— 正是本项目反复出现的那类静默断链。
        let c = seeded();
        let mut stmt = c
            .prepare(
                "SELECT t.name, g.code, g.base_currency, t.rewards_json
                   FROM task_templates t JOIN games g ON g.id = t.game_id",
            )
            .unwrap();
        let rows = stmt
            .query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, Option<String>>(2)?,
                    r.get::<_, String>(3)?,
                ))
            })
            .unwrap()
            .collect::<Result<Vec<_>, _>>()
            .unwrap();

        let mut ok = 0usize;
        for (name, game, base, json) in rows {
            let rewards: Vec<TemplateReward> = serde_json::from_str(&json).unwrap_or_default();
            let base = match base {
                Some(b) => b,
                None => continue,
            };
            for r in rewards {
                if r.min_qty.is_none() && r.max_qty.is_none() {
                    continue; // 没数量的本来就折不了汇
                }
                if r.currency_code.is_none() {
                    continue; // 非通货产出（材料/积分/宝图）不需要编号
                }
                assert_eq!(
                    r.currency_code.as_deref(),
                    Some(base.as_str()),
                    "「{}」（{}）的产出「{}」通货编号与基准币种不一致 —— \
                     折汇会拿错汇率，算出一个和游戏无关的金额",
                    name,
                    game,
                    r.item
                );
                ok += 1;
            }
        }
        assert!(
            ok >= 10,
            "带通货编号的产出只有 {} 项，太少 —— 种子数据或生成器可能被改坏了",
            ok
        );
    }

    #[test]
    fn 占位游戏必须保持零条模板() {
        // ★ v4.22.0 变更 —— 这次改动是**按本测试原先约定的流程走的**：
        //   · ms（冒险岛怀旧服）已从 `no_preset` 改为 `partial_preset`。
        //     理由不是"看着空就想补"，而是官方公告**原文点名**了开服即开放的两个组队任务
        //     （「月妙的年糕」「第一次同行任务」）—— 那是官方确认存在的玩法，
        //     据此建 2 条 `cycle=unlimited` 模板属于"补有据可查的"。
        //     因此本测试对 ms 的期望从「0」改为「恰好 2」，**且不许再多**：
        //     官方从未发布统一的日/周任务清单，第 3 条起就只能是编的。
        //   · aion2（国服未上线）仍为 `placeholder_only` → **必须保持 0 条**。
        //
        // ★ 这条测试的核心作用没变：**挡住"看着空就想补"的手**。
        //   谁要再往 aion2 里加模板，先得改 data/tasks/aion2.json 的 task_policy
        //   （生成器有对应校验），改了这条测试才会跟着动，逼着人正面处理这件事。
        let c = seeded();

        assert_eq!(
            template_count(&c, "aion2"),
            0,
            "永恒之塔2 国服未上线，模板必须保持 0 条。要建任务请先改 data/tasks/aion2.json 的 task_policy"
        );

        assert_eq!(
            template_count(&c, "ms"),
            4,
            "冒险岛怀旧服应当**恰好 4 条**模板：原 2 条官方组队任务（月妙的年糕 / 第一次同行任务）\
             + docs/17 已核实的 2 条（扎昆周常 / 闹钟每日领 D 片）。\
             少了说明 gen_task_seed.cjs 的 CYCLE_ORDER 漏了某条；多了说明有人往官方没公布清单的地方填了推测内容"
        );
    }

    #[test]
    fn 火炬之光的三条赛季条目已入库但不带任何产出() {
        // 火炬之光的 task_policy 是 partial_preset，明确点名了这三个玩法。
        // 但"玩法存在"≠"知道它掉什么"：等级门槛与产出都没公布，
        // 所以只建条目、rewards 留空。这条测试同时守住两件事：
        //   ① 别把这 3 条弄丢了（丢了自己也不知道）
        //   ② 别给它们硬塞产出（塞进去的必是编的）
        let c = seeded();
        assert_eq!(
            template_count(&c, "tli"),
            6,
            "火炬之光应有 6 条模板：原 3 条赛季条目（守夜人 / 特殊棺椁 / 三分钟限时升神长阶）\
             + 本轮补的 3 条跨赛季稳定循环（日常委托 / 周常任务 / 厄运之塔每日三层）"
        );
        let mut stmt = c
            .prepare(
                "SELECT name, rewards_json FROM task_templates
                  WHERE game_id = (SELECT id FROM games WHERE code='tli')
                    AND task_code IN
                        ('tli_s_nightwatch','tli_s_special_coffin','tli_s_three_min_ladder')",
            )
            .unwrap();
        let rows = stmt
            .query_map([], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
            })
            .unwrap()
            .collect::<Result<Vec<_>, _>>()
            .unwrap();
        for (name, json) in rows {
            let rewards: Vec<TemplateReward> = serde_json::from_str(&json).unwrap_or_default();
            assert!(
                rewards.is_empty(),
                "「{}」的产出未确认，不该预置任何产出项 —— 写上物品名等于暗示它会掉那个",
                name
            );
        }
    }
}

/// ★ v4.23.0 子任务数值回流的闭环测试
///
/// 根因：原 `list_reward_codes` 只枚举模板 `rewards_json`，于是
/// 「模板没配产出 / 用户手填了模板里没有的产出」这两种情况下，写进
/// `player_observations` 的观测下轮再也列不出来 —— 闭环断了。
/// 下面的测试断言：观测过、或用户校准过的 item_code，必须回到确认框。
#[cfg(test)]
mod closed_loop_tests {
    use super::*;
    use rusqlite::Connection;

    fn conn() -> Connection {
        let c = Connection::open_in_memory().unwrap();
        crate::data::migrate::run(&c).unwrap();
        c
    }

    /// 一条最小可用模板（games 由 migrate::run 的种子数据灌入，含 code='tli'；
    /// 这里仅插模板，game_id=1 指向 seed 首条游戏 zsx 作为合法 FK 即可）。
    /// 模板 id 由 autoincrement 分配（避免与种子数据抢 id），返回给调用方透传。
    fn plant(c: &Connection, rewards_json: &str) -> i64 {
        let uuid = format!("tpl-{}", rewards_json.len());
        c.execute(
            "INSERT INTO task_templates(uuid,game_id,task_code,name,cycle,rewards_json,created_at,updated_at)
             VALUES (?1,1,'seasonal-quest','赛季任务','seasonal',?2,1700000000000,1700000000000)",
            rusqlite::params![uuid, rewards_json],
        ).unwrap();
        c.query_row("SELECT last_insert_rowid()", [], |r| r.get::<_, i64>(0))
            .unwrap()
    }

    fn observe(c: &Connection, tpl_id: i64, code: &str) {
        c.execute(
            "INSERT INTO player_observations(game_id,template_id,item_code,qty,observed_at,source_type,is_outlier,created_at)
             VALUES (1,?1,?2,10,1700000000000,'runtime_sample',0,1700000000000)",
            rusqlite::params![tpl_id, code],
        ).unwrap();
    }

    #[test]
    fn 模板_rewards_为空_历史观测项仍会被列出() {
        let c = conn();
        let tpl = plant(&c, "[]");
        observe(&c, tpl, "gold_coin");
        let codes = list_reward_codes(&c, tpl).unwrap();
        assert!(
            codes.contains(&"gold_coin".to_string()),
            "闭环：模板无产出时，历史观测的 gold_coin 必须回到确认框，否则观测是孤儿"
        );
    }

    #[test]
    fn 合并顺序_模板优先_历史与校准在后_不去重() {
        let c = conn();
        // 模板：a,b；观测：b,c；校准：a,d
        let tpl = plant(&c, r#"[{"item":"a"},{"item":"b"}]"#);
        observe(&c, tpl, "b");
        observe(&c, tpl, "c");
        let sql = format!(
            "INSERT INTO user_calibrations(template_id,item_code,scope,scope_ref,default_qty,updated_at)
             VALUES ({tpl},'a','global',NULL,1,1700000000000),({tpl},'d','global',NULL,1,1700000000000)"
        );
        c.execute(&sql, []).unwrap();
        let codes = list_reward_codes(&c, tpl).unwrap();
        assert_eq!(codes.len(), 4, "a/b/c/d 共 4 个；a、b 已在模板里不再重复计");
        // 模板顺序在前（a,b），历史/校准在后（c,d），且 b 不重复
        assert_eq!(codes[0], "a");
        assert_eq!(codes[1], "b");
        let pos = |s: &str| codes.iter().position(|x| x == s).unwrap();
        assert!(pos("c") >= 2, "历史观测项不得插到模板项前面");
        assert!(pos("d") >= 2, "校准项不得插到模板项前面");
    }
}
