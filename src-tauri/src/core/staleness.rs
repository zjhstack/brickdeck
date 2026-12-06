// T-TASK-08 数据过期扫描与版本绑定检查
//
// ★ 解决「游戏一更新，之前填的数可能全变了」。
//
// 四类问题：
//   1. EXPIRED   估算值超过有效期（默认 7 天）
//   2. STALE     确定值太久没核实（默认 90 天）
//   3. REVIEW    客户端版本已变，数据可能跨版本失效
//   4. UNKNOWN   无 as_of 时间戳，来源不明
//
// ⚠️ 扫描只做【标记】，绝不自动修改或删除用户数据。
//    用户改一次真实值 → 记入 data_verifications → 该条目转为已核实。

use rusqlite::Connection;
use serde::{Deserialize, Serialize};

/// 问题等级
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StaleLevel {
    /// 尚可
    Fresh,
    /// 来源不明（无 as_of）
    Unknown,
    /// 太久未核实
    Stale,
    /// 估算已过期
    Expired,
    /// ★ 跨版本失效，最高优先
    Review,
}

impl StaleLevel {
    pub fn label(&self) -> &'static str {
        match self {
            StaleLevel::Fresh => "有效",
            StaleLevel::Unknown => "来源不明",
            StaleLevel::Stale => "待核实",
            StaleLevel::Expired => "已过期",
            StaleLevel::Review => "版本失效",
        }
    }
    pub fn css(&self) -> &'static str {
        match self {
            StaleLevel::Fresh => "bd-ok",
            StaleLevel::Unknown => "bd-gray",
            StaleLevel::Stale => "bd-warn",
            StaleLevel::Expired => "bd-warn",
            StaleLevel::Review => "bd-red",
        }
    }
    /// 排序权重（越大越紧急）
    pub fn weight(&self) -> i64 {
        match self {
            StaleLevel::Fresh => 0,
            StaleLevel::Unknown => 1,
            StaleLevel::Stale => 2,
            StaleLevel::Expired => 3,
            StaleLevel::Review => 4,
        }
    }
}

/// 单个待处理条目
#[derive(Debug, Clone, Serialize)]
pub struct StaleItem {
    pub level: String,
    pub label: String,
    pub css: String,
    pub weight: i64,
    /// 目标类型
    pub target_type: String,
    pub target_id: i64,
    pub game_code: String,
    pub game_name: String,
    /// 任务/事件名
    pub title: String,
    /// 具体产出项（如"金币"）
    pub item_key: Option<String>,
    /// 当前值展示
    pub value_text: Option<String>,
    pub confidence: String,
    /// 数据时间戳
    pub as_of: Option<i64>,
    /// 已过天数
    pub age_days: Option<i64>,
    /// 距过期还剩天数（负数=已过期）
    pub remain_days: Option<i64>,
    /// 绑定的版本
    pub bound_version: Option<String>,
    /// 当前版本
    pub current_version: Option<String>,
    /// 建议动作
    pub action: String,
}

/// 扫描结果汇总
#[derive(Debug, Clone, Serialize)]
pub struct ScanResult {
    pub scanned_at: i64,
    /// **需要注意**的条数（= items.len()，即"有问题需要你看"的条数，不含 fresh）。
    ///
    /// ★ v4.49.2：本字段原名 `total`。
    ///   它从来**不是**"总共扫了多少条"，而是"其中有多少条需要处理" ——
    ///   名字比含义大一圈，于是前端把它当成"扫到的总数"用，
    ///   在 `attention == 0` 时直接下结论「数据全部有效」。
    ///   空库时这个结论是**空真陈述**（一个条目都没扫到，却说"全部有效"）。
    ///   ⇒ 字段名必须等于它的真实含义（`AGENTS.md` §8.22），改名 `attention`。
    ///   要判断"到底扫到没有"请用 `evaluated`（或 `scored`）。
    pub attention: usize,
    /// **本次真正扫到的条目总数**（有效 + 有问题 = `attention + fresh`）。
    ///
    /// ★ v4.49.2 新增（此前是函数内的局部变量、没往外给）。
    ///   前端要靠它区分两个长得一模一样的 0：
    ///     `evaluated == 0`            → 什么都没扫到，**无从判断**（不是"没问题"）
    ///     `evaluated > 0 && attention == 0` → 真的都有效
    ///   §8.14 那条纪律的配套要求：**给「没发现」补上分母**，结论才可查。
    pub evaluated: usize,
    /// 判定为「仍然有效」的条数。
    ///
    /// ★ v4.41.0：此前 fresh 恒为 0 —— 扫描循环里 `if level == Fresh { continue; }`
    ///   把有效项直接跳过了，从没计过数。于是 `base = total + fresh` 实际等于 total，
    ///   **分母只剩问题项**：90 条有效 + 10 条待核实的库会被算成 0 分（假红）。
    pub fresh: usize,
    pub unknown: usize,
    pub stale: usize,
    pub expired: usize,
    pub review: usize,
    pub items: Vec<StaleItem>,
    /// 健康分 0-100
    pub health_score: i64,
    /// ★ v4.41.0：本次扫描是否真的扫到了可评分的数据。
    ///
    /// false 表示**一条都没扫到**（空库 / 该游戏无模板），此时 health_score 给 0 而不是 100。
    /// 旧版空库会返回 `health_score = 100`，前端渲染成一个**绿色的「100 数据健康分」** ——
    /// 一条数据都没有却显示满分，这是典型的假绿（见 `AGENTS.md` §8.9）。
    /// 前端必须靠本字段决定「该显示分数还是显示『无可评分数据』」，不许只看 health_score。
    pub scored: bool,
    pub hint: Option<String>,
}

/// 默认有效期（天）
const DEFAULT_DAYS: (&str, &str, &str) = ("90", "7", "3");

fn setting_days(conn: &Connection, key: &str, default: &str) -> i64 {
    conn.query_row("SELECT value FROM settings WHERE key=?1", [key], |r| {
        r.get::<_, String>(0)
    })
    .unwrap_or_else(|_| default.to_string())
    .parse::<i64>()
    .unwrap_or(7)
}

/// 执行全库扫描
pub fn scan(conn: &Connection, game_id: Option<i64>) -> rusqlite::Result<ScanResult> {
    let now = now_ms();
    let day = 86_400_000i64;

    let d_confirmed = setting_days(conn, "stale_days_confirmed", DEFAULT_DAYS.0);
    let d_estimate = setting_days(conn, "stale_days_estimate", DEFAULT_DAYS.1);
    let d_unconfirmed = setting_days(conn, "stale_days_unconfirmed", DEFAULT_DAYS.2);
    let version_enabled = setting_days(conn, "version_review_enabled", "1") != 0;

    // 当前版本表
    let mut cur_ver: std::collections::HashMap<i64, (Option<String>, Option<i64>)> =
        std::collections::HashMap::new();
    {
        let mut stmt = conn.prepare(
            "SELECT game_id, version, detected_at FROM game_versions WHERE is_current=1",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, Option<i64>>(2)?,
            ))
        })?;
        for r in rows {
            let (gid, v, at) = r?;
            cur_ver.insert(gid, (Some(v), at));
        }
    }

    // 最近核实表（用于重置计时）
    let mut last_verify: std::collections::HashMap<(String, i64, String), i64> =
        std::collections::HashMap::new();
    {
        let mut stmt = conn.prepare(
            "SELECT target_type, target_id, COALESCE(item_key,''), MAX(verified_at)
             FROM data_verifications GROUP BY target_type, target_id, item_key",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, i64>(3)?,
            ))
        })?;
        for r in rows {
            let (tt, tid, key, at) = r?;
            last_verify.insert((tt, tid, key), at);
        }
    }

    let mut items: Vec<StaleItem> = Vec::new();
    // ★ v4.41.0：判定为 Fresh 的条目不进 items，但必须单独计数——
    //   否则健康分的分母只剩"有问题的条目"，数据越多反而显得越不健康（假红）。
    let mut fresh_n: usize = 0;

    // ── 扫描任务模板的产出项 ──
    let sql = if game_id.is_some() {
        "SELECT t.id, t.game_id, g.code, g.name_cn, t.name, t.cycle, t.rewards_json,
                t.confidence, t.last_verified_at, t.expires_at, t.applicable_version
         FROM task_templates t JOIN games g ON g.id=t.game_id
         WHERE t.archived_at IS NULL AND t.game_id=?1"
    } else {
        "SELECT t.id, t.game_id, g.code, g.name_cn, t.name, t.cycle, t.rewards_json,
                t.confidence, t.last_verified_at, t.expires_at, t.applicable_version
         FROM task_templates t JOIN games g ON g.id=t.game_id
         WHERE t.archived_at IS NULL"
    };

    let mut stmt = conn.prepare(&sql)?;
    let rows = match game_id {
        Some(gid) => stmt.query_map([gid], map_template)?,
        None => stmt.query_map([], map_template)?,
    };

    for row in rows {
        let (tid, gid, gcode, gname, tname, _cycle, rewards_json, tconf, last_ver, exp, app_ver) =
            row?;

        let rewards: Vec<serde_json::Value> =
            serde_json::from_str(&rewards_json).unwrap_or_default();

        // 无产出项时，用模板本身的置信度判断
        if rewards.is_empty() {
            let (level, age, remain) = judge(
                &tconf,
                last_ver,
                exp,
                now,
                day,
                d_confirmed,
                d_estimate,
                d_unconfirmed,
            );
            if level != StaleLevel::Fresh {
                items.push(make_item(
                    level,
                    "task_template",
                    tid,
                    &gcode,
                    &gname,
                    &tname,
                    None,
                    None,
                    &tconf,
                    last_ver,
                    age,
                    remain,
                    app_ver.as_deref(),
                    cur_ver.get(&gid).and_then(|v| v.0.as_deref()),
                    version_enabled,
                ));
            } else {
                fresh_n += 1; // ★ v4.41.0：有效项也要计数，否则分母只剩问题项
            }
            continue;
        }

        for r in rewards {
            let item_name = r
                .get("item")
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .to_string();
            let conf = r
                .get("confidence")
                .and_then(|x| x.as_str())
                .unwrap_or("unconfirmed");
            let as_of_ms = r.get("as_of_ms").and_then(|x| x.as_i64());
            let min_q = r.get("min_qty").and_then(|x| x.as_i64());
            let max_q = r.get("max_qty").and_then(|x| x.as_i64());
            let unit = r.get("unit").and_then(|x| x.as_str()).unwrap_or("");

            // 该产出项最近核实时间
            let verified = last_verify
                .get(&("reward_item".to_string(), tid, item_name.clone()))
                .copied();

            let (mut level, age, remain) = judge(
                conf,
                verified.or(as_of_ms),
                exp,
                now,
                day,
                d_confirmed,
                d_estimate,
                d_unconfirmed,
            );

            // 无 as_of 且未核实 → 来源不明
            if as_of_ms.is_none() && verified.is_none() && conf != "confirmed" {
                level = StaleLevel::Unknown;
            }

            if level == StaleLevel::Fresh {
                fresh_n += 1; // ★ v4.41.0：有效项也要计数，否则分母只剩问题项
                continue;
            }

            let value_text = match (min_q, max_q) {
                (Some(a), Some(b)) if a != b => Some(format!("{}-{} {}", a, b, unit)),
                (Some(a), _) => Some(format!("{} {}", a, unit)),
                _ => None,
            };

            items.push(make_item(
                level,
                "reward_item",
                tid,
                &gcode,
                &gname,
                &tname,
                Some(item_name),
                value_text,
                conf,
                as_of_ms,
                age,
                remain,
                app_ver.as_deref(),
                cur_ver.get(&gid).and_then(|v| v.0.as_deref()),
                version_enabled,
            ));
        }
    }

    items.sort_by(|a, b| b.weight.cmp(&a.weight).then(a.game_code.cmp(&b.game_name)));

    let attention = items.len();
    // ★ v4.41.0：fresh 不能从 items 里数——items 只装**有问题**的条目，里面根本没有 fresh。
    //   改用在扫描循环里累计的真实值 `fresh_n`。
    let fresh = fresh_n;
    let mut unknown = 0usize;
    let mut stale = 0usize;
    let mut expired = 0usize;
    let mut review = 0usize;
    for it in &items {
        match it.level.as_str() {
            "unknown" => unknown += 1,
            "stale" => stale += 1,
            "expired" => expired += 1,
            "review" => review += 1,
            _ => {}
        }
    }

    // 真正扫到的条目总数（有效 + 有问题）—— 局部变量用 // 而非 ///（`///` 只能给 item 写文档）
    let evaluated: usize = attention + fresh;
    // 一条都没扫到 → 无从评分，health_score 不许给满分（假绿）
    let scored: bool = evaluated > 0;

    // 健康分：全部有效=100，每有一条问题扣分（review 扣最多）
    //
    // ★ 计数变量都是 usize，但 ScanResult.health_score 是 i64。
    //   必须先整体转成 i64 再运算——否则 usize / i64 没有实现 (E0277)。
    let penalty: i64 = (unknown * 1 + stale * 2 + expired * 3 + review * 5) as i64;
    let base: i64 = evaluated as i64; // 有效项也计入基数，避免少量数据就 0 分
    let health_score: i64 = if !scored {
        // ★ v4.41.0：空库给 0 分 + scored=false，由前端显示「无可评分数据」。
        //   旧版这里写 100 —— 一条数据都没有却渲染成绿色满分，用户会以为"都核实过了"。
        0
    } else {
        (100 - (penalty * 100 / base.max(1))).clamp(0, 100)
    };

    let hint = if !scored {
        Some(
            "还没有任何可核实的产出数据——无从评分，不是 100 分。\
             到「任务模板」里给模板填上产出项后，这里才会给出健康分。"
                .to_string(),
        )
    } else if attention == 0 {
        Some(format!("已扫描 {} 条产出数据，均未过期、来源也都清楚。", evaluated))
    } else if review > 0 {
        Some(format!(
            "有 {} 条因客户端版本变化需要复核——游戏更新后产出值经常改动，建议优先处理",
            review
        ))
    } else if expired > 0 {
        Some(format!(
            "有 {} 条估算值已过期，完成一次任务即可自动校准",
            expired
        ))
    } else {
        None
    };

    Ok(ScanResult {
        scanned_at: now,
        attention,
        evaluated,
        fresh,
        unknown,
        stale,
        expired,
        review,
        items,
        health_score,
        scored,
        hint,
    })
}

type TplRow = (
    i64,
    i64,
    String,
    String,
    String,
    String,
    String,
    String,
    Option<i64>,
    Option<i64>,
    Option<String>,
);

fn map_template(r: &rusqlite::Row) -> rusqlite::Result<TplRow> {
    Ok((
        r.get(0)?,
        r.get(1)?,
        r.get(2)?,
        r.get(3)?,
        r.get(4)?,
        r.get(5)?,
        r.get(6)?,
        r.get(7)?,
        r.get(8)?,
        r.get(9)?,
        r.get(10)?,
    ))
}

/// 判定等级
#[allow(clippy::too_many_arguments)]
fn judge(
    conf: &str,
    as_of_ms: Option<i64>,
    expires_at: Option<i64>,
    now: i64,
    day: i64,
    d_confirmed: i64,
    d_estimate: i64,
    d_unconfirmed: i64,
) -> (StaleLevel, Option<i64>, Option<i64>) {
    let age = as_of_ms.map(|t| (now - t) / day);

    // 明确过期时间优先
    if let Some(e) = expires_at {
        if e < now {
            return (StaleLevel::Expired, age, Some((e - now) / day));
        }
    }

    match conf {
        "confirmed" => {
            let lim = d_confirmed;
            match age {
                Some(a) if a > lim => (StaleLevel::Stale, age, Some(lim - a)),
                Some(a) => (StaleLevel::Fresh, age, Some(lim - a)),
                None => (StaleLevel::Unknown, None, None),
            }
        }
        "estimate" => {
            let lim = d_estimate;
            match age {
                Some(a) if a > lim => (StaleLevel::Expired, age, Some(lim - a)),
                Some(a) => (StaleLevel::Fresh, age, Some(lim - a)),
                None => (StaleLevel::Unknown, None, None),
            }
        }
        _ => {
            let lim = d_unconfirmed;
            match age {
                Some(a) if a > lim => (StaleLevel::Expired, age, Some(lim - a)),
                Some(a) => (StaleLevel::Fresh, age, Some(lim - a)),
                None => (StaleLevel::Unknown, None, None),
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn make_item(
    level: StaleLevel,
    target_type: &str,
    target_id: i64,
    gcode: &str,
    gname: &str,
    title: &str,
    item_key: Option<String>,
    value_text: Option<String>,
    conf: &str,
    as_of: Option<i64>,
    age_days: Option<i64>,
    remain_days: Option<i64>,
    bound_version: Option<&str>,
    current_version: Option<&str>,
    version_enabled: bool,
) -> StaleItem {
    // 版本不匹配 → 升级为最高等级
    let (level, version_note) = if version_enabled {
        match (bound_version, current_version) {
            (Some(b), Some(c)) if b != c => {
                (StaleLevel::Review, Some((b.to_string(), c.to_string())))
            }
            _ => (level, None),
        }
    } else {
        (level, None)
    };

    let action = match level {
        StaleLevel::Review => "游戏已更新，请按实际重新核对一次".to_string(),
        StaleLevel::Expired => "完成一次任务，用真实值覆盖".to_string(),
        StaleLevel::Stale => "建议重新核实（太久没看）".to_string(),
        StaleLevel::Unknown => "缺少来源时间，建议补一次实际值".to_string(),
        StaleLevel::Fresh => "无需处理".to_string(),
    };

    let (bv, cv) = match version_note {
        Some((b, c)) => (Some(b), Some(c)),
        None => (
            bound_version.map(|s| s.to_string()),
            current_version.map(|s| s.to_string()),
        ),
    };

    StaleItem {
        level: format!("{:?}", level).to_lowercase(),
        label: level.label().to_string(),
        css: level.css().to_string(),
        weight: level.weight(),
        target_type: target_type.to_string(),
        target_id,
        game_code: gcode.to_string(),
        game_name: gname.to_string(),
        title: title.to_string(),
        item_key,
        value_text,
        confidence: conf.to_string(),
        as_of,
        age_days,
        remain_days,
        bound_version: bv,
        current_version: cv,
        action,
    }
}

/// 记录一次核实（用户确认或修正）
#[derive(Debug, Clone, Deserialize)]
pub struct VerifyRequest {
    pub target_type: String,
    pub target_id: i64,
    pub item_key: Option<String>,
    pub result: String, // confirmed|corrected|invalid
    pub actual_value: Option<i64>,
    pub note: Option<String>,
    pub game_version: Option<String>,
}

pub fn record_verification(conn: &Connection, r: VerifyRequest) -> rusqlite::Result<i64> {
    let now = now_ms();
    conn.execute(
        "INSERT INTO data_verifications
         (uuid, target_type, target_id, item_key, verified_at, result, actual_value, note, game_version, created_at)
         VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?5)",
        rusqlite::params![
            format!("dv-{}-{}", r.target_id, now),
            // ★ 不能用 unwrap_or_default() —— 它会消耗掉 r.item_key，
            //   下面 `if let Some(key) = &r.item_key` 就变成借用已移动的值 (E0382)。
            //   as_deref() 只借用不移动，两个地方都能用。
            r.target_type, r.target_id, r.item_key.as_deref().unwrap_or_default(),
            now, r.result, r.actual_value, r.note, r.game_version
        ],
    )?;

    // 若是修正，同步更新模板中的实际值（仅 min/max qty）
    if r.result == "corrected" {
        if let Some(v) = r.actual_value {
            if let Some(key) = &r.item_key {
                update_reward_value(conn, r.target_id, key, v)?;
            }
        }
    }

    // 更新模板的 last_verified_at
    if r.target_type == "task_template" || r.target_type == "reward_item" {
        conn.execute(
            "UPDATE task_templates SET last_verified_at=?1 WHERE id=?2",
            rusqlite::params![now, r.target_id],
        )?;
    }

    Ok(conn.last_insert_rowid())
}

/// 修正某项产出的实际值
fn update_reward_value(
    conn: &Connection,
    tid: i64,
    item_key: &str,
    value: i64,
) -> rusqlite::Result<()> {
    let json: String = conn.query_row(
        "SELECT rewards_json FROM task_templates WHERE id=?1",
        [tid],
        |r| r.get(0),
    )?;
    let mut rewards: Vec<serde_json::Value> = serde_json::from_str(&json).unwrap_or_default();
    for r in rewards.iter_mut() {
        if r.get("item").and_then(|x| x.as_str()) == Some(item_key) {
            r["min_qty"] = serde_json::json!(value);
            r["max_qty"] = serde_json::json!(value);
            // 修正后转为「用户实测」，可信度最高
            r["confidence"] = serde_json::json!("confirmed");
            r["source_type"] = serde_json::json!("user_verified");
            r["as_of_ms"] = serde_json::json!(now_ms());
        }
    }
    let new_json = serde_json::to_string(&rewards).unwrap_or(json);
    conn.execute(
        "UPDATE task_templates SET rewards_json=?1 WHERE id=?2",
        rusqlite::params![new_json, tid],
    )?;
    Ok(())
}

/// 记录客户端版本
#[derive(Debug, Clone, Deserialize)]
pub struct VersionRequest {
    pub game_id: i64,
    pub version: String,
    pub released_at: Option<i64>,
    pub is_major: Option<bool>,
    pub note: Option<String>,
    pub source_url: Option<String>,
}

pub fn record_version(conn: &Connection, r: VersionRequest) -> rusqlite::Result<i64> {
    let now = now_ms();
    // 先把该游戏的其他版本置为非当前
    conn.execute(
        "UPDATE game_versions SET is_current=0 WHERE game_id=?1",
        [r.game_id],
    )?;
    conn.execute(
        "INSERT INTO game_versions
         (uuid, game_id, version, released_at, detected_at, is_current, is_major, note, source_url, confidence, created_at)
         VALUES (?1,?2,?3,?4,?5,1,?6,?7,?8,'confirmed',?5)
         ON CONFLICT(game_id, version) DO UPDATE SET
           is_current=1, detected_at=excluded.detected_at, is_major=excluded.is_major",
        rusqlite::params![
            format!("gv-{}-{}", r.game_id, r.version),
            r.game_id, r.version, r.released_at, now,
            if r.is_major.unwrap_or(false) { 1 } else { 0 },
            r.note, r.source_url
        ],
    )?;
    Ok(conn.last_insert_rowid())
}

/// 列出某游戏的版本历史
pub fn list_versions(conn: &Connection, game_id: i64) -> rusqlite::Result<Vec<serde_json::Value>> {
    let mut stmt = conn.prepare(
        "SELECT version, released_at, detected_at, is_current, is_major, note
         FROM game_versions WHERE game_id=?1 ORDER BY detected_at DESC",
    )?;
    let rows = stmt.query_map([game_id], |r| {
        Ok(serde_json::json!({
            "version": r.get::<_, String>(0)?,
            "released_at": r.get::<_, Option<i64>>(1)?,
            "detected_at": r.get::<_, i64>(2)?,
            "is_current": r.get::<_, i64>(3)? != 0,
            "is_major": r.get::<_, i64>(4)? != 0,
            "note": r.get::<_, Option<String>>(5)?,
        }))
    })?;
    rows.collect()
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: i64 = 86_400_000;

    #[test]
    fn 估算超过7天判定过期() {
        let now = 1_000_000_000_000;
        let (lv, _, remain) = judge("estimate", Some(now - 10 * DAY), None, now, DAY, 90, 7, 3);
        assert_eq!(lv, StaleLevel::Expired);
        assert!(remain.unwrap() < 0, "remain 应为负");
    }

    #[test]
    fn 估算3天内仍有效() {
        let now = 1_000_000_000_000;
        let (lv, _, _) = judge("estimate", Some(now - 3 * DAY), None, now, DAY, 90, 7, 3);
        assert_eq!(lv, StaleLevel::Fresh);
    }

    #[test]
    fn 确定值90天才过期() {
        let now = 1_000_000_000_000;
        // 30 天：确定值仍有效
        let (lv1, _, _) = judge("confirmed", Some(now - 30 * DAY), None, now, DAY, 90, 7, 3);
        assert_eq!(lv1, StaleLevel::Fresh);
        // 100 天：转待核实
        let (lv2, _, _) = judge("confirmed", Some(now - 100 * DAY), None, now, DAY, 90, 7, 3);
        assert_eq!(lv2, StaleLevel::Stale);
    }

    #[test]
    fn 无时间戳判定来源不明() {
        let now = 1_000_000_000_000;
        let (lv, age, _) = judge("estimate", None, None, now, DAY, 90, 7, 3);
        assert_eq!(lv, StaleLevel::Unknown);
        assert!(age.is_none());
    }

    #[test]
    fn 明确过期时间优先于置信度() {
        let now = 1_000_000_000_000;
        // 即使是 confirmed，只要 expires_at 已过就是 Expired
        let (lv, _, _) = judge("confirmed", Some(now), Some(now - DAY), now, DAY, 90, 7, 3);
        assert_eq!(lv, StaleLevel::Expired);
    }

    #[test]
    fn 版本不匹配升级为最高等级() {
        let item = make_item(
            StaleLevel::Fresh,
            "reward_item",
            1,
            "zsx",
            "诛仙世界",
            "测试",
            Some("银两".into()),
            None,
            "confirmed",
            Some(0),
            Some(0),
            Some(90),
            Some("1.0.3.10"),
            Some("1.0.3.15"),
            true,
        );
        assert_eq!(item.level, "review");
        assert_eq!(item.weight, 4);
        assert!(item.action.contains("游戏已更新"));
    }

    #[test]
    fn 版本一致时保持原等级() {
        let item = make_item(
            StaleLevel::Fresh,
            "reward_item",
            1,
            "zsx",
            "诛仙世界",
            "测试",
            Some("银两".into()),
            None,
            "confirmed",
            Some(0),
            Some(0),
            Some(90),
            Some("1.0.3.15"),
            Some("1.0.3.15"),
            true,
        );
        assert_eq!(item.level, "fresh");
    }

    #[test]
    fn 关闭版本检查时不升级() {
        let item = make_item(
            StaleLevel::Fresh,
            "reward_item",
            1,
            "zsx",
            "诛仙世界",
            "测试",
            Some("银两".into()),
            None,
            "confirmed",
            Some(0),
            Some(0),
            Some(90),
            Some("1.0.3.10"),
            Some("1.0.3.15"),
            false,
        );
        assert_eq!(item.level, "fresh");
    }

    #[test]
    fn 等级权重排序正确() {
        assert!(StaleLevel::Review.weight() > StaleLevel::Expired.weight());
        assert!(StaleLevel::Expired.weight() > StaleLevel::Stale.weight());
        assert!(StaleLevel::Stale.weight() > StaleLevel::Unknown.weight());
        assert!(StaleLevel::Unknown.weight() > StaleLevel::Fresh.weight());
    }

    // ────────────────────────────────────────────────────────────
    // ★ v4.41.0：健康分「假绿 / 假红」防回归守卫
    //
    //   旧缺陷：扫描循环把 Fresh 项 `continue` 掉且不计数，于是
    //     ① 空库 → base=0 → health_score=**100**，前端渲染成绿色满分（假绿：一条数据都没有）
    //     ② 90 条有效 + 10 条待核实 → base=10 → 0 分（假红：其实很健康）
    //   两条测试分别钉死这两端。
    // ────────────────────────────────────────────────────────────

    fn mem() -> Connection {
        let c = Connection::open_in_memory().unwrap();
        crate::data::migrate::run(&c).unwrap();
        c
    }

    /// 制造**确定空态**：migrate 会 seed 七款游戏及其内置模板，
    /// 不显式删掉就不是空态 —— 单测不许假定表为空。
    fn empty_mem() -> Connection {
        let c = mem();
        c.execute("DELETE FROM task_templates", []).unwrap();
        c
    }

    fn add_game(c: &Connection, code: &str) -> i64 {
        c.execute(
            "INSERT INTO games (uuid, code, name_cn, risk_level, created_at, updated_at)
             VALUES (?1,?2,?3,'medium',0,0)",
            rusqlite::params![format!("g-{}", code), code, code],
        )
        .unwrap();
        c.last_insert_rowid()
    }

    /// rewards_json 里每个产出项都会单独计一条（所以条目数 = 产出项总数）
    fn add_tpl(c: &Connection, gid: i64, code: &str, rewards: &str) {
        c.execute(
            "INSERT INTO task_templates
             (uuid, game_id, task_code, name, cycle, confidence, rewards_json, created_at, updated_at)
             VALUES (?1,?2,?3,?4,'daily','confirmed',?5,0,0)",
            rusqlite::params![format!("t-{}-{}", gid, code), gid, code, code, rewards],
        )
        .unwrap();
    }

    #[test]
    fn 零数据时健康分不给满分而是如实说无从评分() {
        let c = empty_mem();
        let r = scan(&c, None).unwrap();
        assert!(!r.scored, "没有可评分数据时 scored 必须为 false");
        assert_eq!(
            r.health_score, 0,
            "空库不许给 100 分 —— 一条数据都没有却显示绿色满分就是假绿"
        );
        let h = r.hint.clone().unwrap_or_default();
        assert!(h.contains("无从评分"), "hint 应如实说无从评分，实际：{}", h);
    }

    /// ★ v4.49.2：`attention` 与 `evaluated` 必须能区分两个长得一模一样的 0。
    ///   空库：什么都没扫到 → `evaluated == 0`，此时**无从判断**，不许说"全部有效"。
    #[test]
    fn 空库时扫到的总数为零() {
        let c = empty_mem();
        let r = scan(&c, None).unwrap();
        assert_eq!(r.evaluated, 0, "一条产出数据都没有，扫到的总数必须是 0");
        assert_eq!(r.attention, 0);
        assert!(!r.scored, "扫到 0 条就谈不上评分");
    }

    /// ★ v4.49.2 **本次修复的核心守卫**。
    ///
    /// 改之前只有 `total` 一个字段（含义其实是"需要注意的条数"），
    /// 「全部有效」与「一条都没扫到」两种情况的 `total` **都是 0** ——
    /// 前端拿不到任何依据去区分，只能一律显示「数据全部有效 ✓」，
    /// 于是空库被说成"都核实过了"（空真陈述）。
    ///
    /// 现在 `attention == 0` 但 `evaluated > 0` —— 前端才有资格说
    /// 「扫了 N 条，全部有效」。**这条在旧实现下拿不到 evaluated，必然编译不过/取不到值。**
    #[test]
    fn 全部有效时注意数为零但扫到的总数不为零() {
        let c = empty_mem();
        let gid = add_game(&c, "ut_allfresh");
        let now = now_ms();
        for i in 0..3 {
            add_tpl(
                &c,
                gid,
                &format!("f{}", i),
                &format!(
                    r#"[{{"item":"银两","confidence":"confirmed","as_of_ms":{},"min_qty":10,"unit":"金"}}]"#,
                    now
                ),
            );
        }
        let r = scan(&c, None).unwrap();
        assert_eq!(r.attention, 0, "全部在有效期内 —— 需要注意的条数应为 0");
        assert_eq!(
            r.evaluated, 3,
            "但确实扫到了 3 条。**不许因为'没问题'就把分母也说成 0** —— \
             前端要靠这个数说「已扫描 3 条，全部有效」，否则又变成空口无凭"
        );
        assert!(r.scored, "扫到了数据就该评分");
    }

    #[test]
    fn 有效项计入分母不再被算成零分() {
        let c = empty_mem();
        let gid = add_game(&c, "ut_fresh");
        let now = now_ms();
        // 9 条刚核实的确定值 → Fresh
        for i in 0..9 {
            add_tpl(
                &c,
                gid,
                &format!("f{}", i),
                &format!(
                    r#"[{{"item":"银两","confidence":"confirmed","as_of_ms":{},"min_qty":10,"unit":"金"}}]"#,
                    now
                ),
            );
        }
        // 1 条没有来源时间 → Unknown
        add_tpl(
            &c,
            gid,
            "u0",
            r#"[{"item":"银两","confidence":"unconfirmed","min_qty":1,"unit":"金"}]"#,
        );

        let r = scan(&c, Some(gid)).unwrap();
        assert!(r.scored, "有数据就该评分");
        assert_eq!(r.fresh, 9, "fresh 不再恒零 —— 有效项必须计数");
        assert_eq!(r.unknown, 1);
        // 旧版分母只有问题项（base=1）：100 - 1*100/1 = 0 分（假红）
        // 现在 base = 9 + 1 = 10：100 - 1*100/10 = 90
        assert_eq!(
            r.health_score, 90,
            "有效项必须计入分母，实际 {}",
            r.health_score
        );
    }
}
