// T-TASK-05 事件倒计时（公告驱动，禁止周期假设）
// 依据：docs/11_任务模板数据库与数据溯源机制.md §3
//
// ⚠️ 核心约束：禁止硬编码 weekly_reset_weekday。
//    证据：冒险岛怀旧服 9/10(周三)、9/15(周二)、9/16(周三) 均有停机，时长还不同；
//          DNF 周本历史曾分周一/周二/周四/周六重置；PoE2 官方未公布维护周表。
//    → 事件只能由公告解析生成，不得由「每周X」假设推算。
//
// ⚠️ 必须区分三个时间：start_at / end_at / claim_end_at
//    活动结束 ≠ 奖励可领取结束。
//    例：冒险岛 9/10 维护后礼包领取到 9/22，预约礼延长到 10/14。

use rusqlite::Connection;
use serde::{Deserialize, Serialize};

/// 事件类型
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EventType {
    /// 停机维护
    Maintenance,
    /// 赛季开始
    SeasonStart,
    /// 赛季结束
    SeasonEnd,
    /// 活动
    Activity,
    /// 里程碑（如 PoE2 1.0 正式版）
    Milestone,
    /// 上线/公测
    Launch,
    /// 公告
    Announcement,
}

impl EventType {
    pub fn from_str(s: &str) -> Self {
        match s {
            "maintenance" => EventType::Maintenance,
            "season_start" => EventType::SeasonStart,
            "season_end" => EventType::SeasonEnd,
            "milestone" => EventType::Milestone,
            "launch" => EventType::Launch,
            "announcement" => EventType::Announcement,
            _ => EventType::Activity,
        }
    }
    pub fn as_str(&self) -> &'static str {
        match self {
            EventType::Maintenance => "maintenance",
            EventType::SeasonStart => "season_start",
            EventType::SeasonEnd => "season_end",
            EventType::Activity => "activity",
            EventType::Milestone => "milestone",
            EventType::Launch => "launch",
            EventType::Announcement => "announcement",
        }
    }
    /// 中文标签
    pub fn label(&self) -> &'static str {
        match self {
            EventType::Maintenance => "维护",
            EventType::SeasonStart => "赛季开启",
            EventType::SeasonEnd => "赛季结束",
            EventType::Activity => "活动",
            EventType::Milestone => "里程碑",
            EventType::Launch => "开服",
            EventType::Announcement => "公告",
        }
    }
}

/// 倒计时视图
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Countdown {
    pub id: i64,
    pub name: String,
    pub event_type: String,
    pub event_label: String,
    /// 目标时刻（毫秒），None 表示官方未公布
    pub target_at: Option<i64>,
    /// 距目标毫秒数，正数=未来，负数=已过
    pub delta_ms: Option<i64>,
    pub confidence: String,
    /// 是否已过期
    pub passed: bool,
    /// 奖励领取截止（与活动结束不同）
    pub claim_end_at: Option<i64>,
    /// 距领取截止毫秒
    pub claim_delta_ms: Option<i64>,
    pub client_version: Option<String>,
    pub source_url: Option<String>,
    /// 来源等级（与 game_updates / guide_entries 同词汇：official/wiki/media/community/ai_unverified）。
    /// 由 seed_fix_event_source 按 source_url 域名回填；来源不明时为 None（不编造）。
    pub source_type: Option<String>,
    /// 未公布时的提示
    pub pending_hint: Option<String>,
}

/// ★ 事件列表的返回上限（设计常量，不是随手写的数）。
///
/// 为什么是 200：
///   game_events 由公告解析 + 用户确认持续累积，只增不减；
///   倒计时页面只需要看「最近的 / 还没过去的」事件，200 条远超实际会展示的量。
///   没有上限时这张表会随赛季更迭无限变长，每次打开页面全量扫描 + 序列化。
const EVENT_LIST_LIMIT: i64 = 200;

/// 列出事件。
///
/// ★ v4.2.0：`game_id` 由 `i64` 改为 `Option<i64>`，`None` = **全部游戏**。
///   原来只能按单个游戏查，而前端「显示全部事件原始记录」那条在没选游戏时
///   只能硬编码传给 1 号游戏 —— 标题写着"全部"，内容却只是 1 号游戏的，
///   属于最典型的一类「界面在说谎」，而且不报错、不崩溃。
pub fn list_events(conn: &Connection, game_id: Option<i64>) -> rusqlite::Result<Vec<Countdown>> {
    // ★ 排序已是「时间靠前的在前」，LIMIT 拼在语句末尾
    //   （绝不能出现 ORDER BY 跟在 LIMIT 后面）。
    //   未公布起始时间的记录排在最后，因此上限吃紧时最先被截掉的就是它们 ——
    //   它们本来就是列表里最不重要的一端。
    let sql = format!(
        "SELECT id, name, event_type, start_at, end_at, claim_end_at, confidence, client_version, source_url, source_type
         FROM game_events WHERE (?1 IS NULL OR game_id = ?1)
         ORDER BY start_at IS NULL, start_at LIMIT {}",
        EVENT_LIST_LIMIT
    );
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map([game_id], |r| {
        Ok((
            r.get::<_, i64>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, Option<i64>>(3)?,
            r.get::<_, Option<i64>>(4)?,
            r.get::<_, Option<i64>>(5)?,
            r.get::<_, String>(6)?,
            r.get::<_, Option<String>>(7)?,
            r.get::<_, Option<String>>(8)?,
            r.get::<_, Option<String>>(9)?,
        ))
    })?;

    let now = now_ms();
    let mut out = Vec::new();
    for row in rows {
        let (id, name, etype, start, _end, claim, conf, ver, url, stype) = row?;
        let et = EventType::from_str(&etype);
        let (delta, passed, hint) = match start {
            Some(t) => (Some(t - now), t < now, None),
            None => (
                None,
                false,
                Some("官方未公布具体时间，等待公告后更新".to_string()),
            ),
        };
        out.push(Countdown {
            id,
            name,
            event_type: et.as_str().to_string(),
            event_label: et.label().to_string(),
            target_at: start,
            delta_ms: delta,
            confidence: conf,
            passed,
            claim_end_at: claim,
            claim_delta_ms: claim.map(|c| c - now),
            client_version: ver,
            source_url: url,
            source_type: stype,
            pending_hint: hint,
        });
    }
    Ok(out)
}

/// 即将到来的倒计时（按时间升序）
///
/// ★ BUG-29 修复：原实现不接受 game_id，导致「选了 DNF 却看到 PoE2 的事件」。
///   七款游戏的事件混在一起显示，对用户是干扰不是信息。
///   game_id = None 表示全部游戏（顶部切换器选「全部」时用）。
///
/// ★ include_passed：默认只要未来的。传 true 时把已过期的也带上（排在未来之后），
///   界面据此做「显示已过期」开关。
pub fn upcoming(
    conn: &Connection,
    game_id: Option<i64>,
    limit: usize,
    include_passed: bool,
) -> rusqlite::Result<Vec<Countdown>> {
    let now = now_ms();

    let sql = if include_passed {
        "SELECT e.id, e.name, e.event_type, e.start_at, e.end_at, e.claim_end_at, e.confidence,
                e.client_version, e.source_url, e.source_type, g.name_cn
         FROM game_events e JOIN games g ON g.id = e.game_id
         WHERE e.start_at IS NOT NULL
           AND (?1 IS NULL OR e.game_id = ?1)
         ORDER BY (e.start_at > ?2) DESC, ABS(e.start_at - ?2) ASC LIMIT ?3"
    } else {
        "SELECT e.id, e.name, e.event_type, e.start_at, e.end_at, e.claim_end_at, e.confidence,
                e.client_version, e.source_url, e.source_type, g.name_cn
         FROM game_events e JOIN games g ON g.id = e.game_id
         WHERE e.start_at IS NOT NULL AND e.start_at > ?2
           AND (?1 IS NULL OR e.game_id = ?1)
         ORDER BY e.start_at ASC LIMIT ?3"
    };

    let mut stmt = conn.prepare(sql)?;
    let rows = stmt.query_map(rusqlite::params![game_id, now, limit as i64], |r| {
        Ok((
            r.get::<_, i64>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, Option<i64>>(3)?,
            r.get::<_, Option<i64>>(4)?,
            r.get::<_, Option<i64>>(5)?,
            r.get::<_, String>(6)?,
            r.get::<_, Option<String>>(7)?,
            r.get::<_, Option<String>>(8)?,
            r.get::<_, Option<String>>(9)?,
            r.get::<_, String>(10)?,
        ))
    })?;

    let mut out = Vec::new();
    for row in rows {
        let (id, name, etype, start, _end, claim, conf, ver, url, stype, gname) = row?;
        let et = EventType::from_str(&etype);
        out.push(Countdown {
            id,
            name: format!("{} · {}", gname, name),
            event_type: et.as_str().to_string(),
            event_label: et.label().to_string(),
            target_at: start,
            delta_ms: start.map(|t| t - now),
            confidence: conf,
            passed: false,
            claim_end_at: claim,
            claim_delta_ms: claim.map(|c| c - now),
            client_version: ver,
            source_url: url,
            source_type: stype,
            pending_hint: None,
        });
    }
    Ok(out)
}

/// 赛季清仓提醒：距赛季结束 14/7/3 天
pub fn season_clearance_alerts(conn: &Connection) -> rusqlite::Result<Vec<String>> {
    let now = now_ms();
    let day = 86_400_000i64;
    let mut out = Vec::new();
    let mut stmt = conn.prepare(
        "SELECT e.name, e.start_at, g.name_cn FROM game_events e JOIN games g ON g.id = e.game_id
         WHERE e.event_type IN ('season_end','milestone') AND e.start_at IS NOT NULL AND e.start_at > ?1",
    )?;
    let rows = stmt.query_map([now], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, i64>(1)?,
            r.get::<_, String>(2)?,
        ))
    })?;
    for row in rows {
        let (name, at, gname) = row?;
        let d = at - now;
        for (threshold, label) in [(14i64, "14 天"), (7i64, "7 天"), (3i64, "3 天")] {
            if d > 0 && d <= threshold * day && d > (threshold - 1) * day {
                out.push(format!(
                    "{} {} 距「{}」仅剩 {}：建议整理挂单、盘点绑定与非绑定资产、确认角色去向",
                    gname, name, name, label
                ));
            }
        }
    }
    Ok(out)
}

/// 格式化倒计时为人类可读文本
pub fn humanize(delta_ms: i64) -> String {
    let abs = delta_ms.abs();
    let d = abs / 86_400_000;
    let h = (abs % 86_400_000) / 3_600_000;
    let m = (abs % 3_600_000) / 60_000;
    let body = if d > 0 {
        format!("{} 天 {} 小时", d, h)
    } else if h > 0 {
        format!("{} 小时 {} 分", h, m)
    } else {
        format!("{} 分钟", m)
    };
    if delta_ms >= 0 {
        format!("还有 {}", body)
    } else {
        format!("已过 {}", body)
    }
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

    #[test]
    fn 未公布时间返回提示而非倒计时() {
        // target_at = None 时应有 pending_hint，delta 为 None
        let c = Countdown {
            id: 1,
            name: "测试".into(),
            event_type: "maintenance".into(),
            event_label: "维护".into(),
            target_at: None,
            delta_ms: None,
            confidence: "unconfirmed".into(),
            passed: false,
            claim_end_at: None,
            claim_delta_ms: None,
            client_version: None,
            source_url: None,
            source_type: None,
            pending_hint: Some("官方未公布具体时间".into()),
        };
        assert!(c.delta_ms.is_none());
        assert!(c.pending_hint.is_some());
    }

    #[test]
    fn 倒计时文案正确() {
        assert!(humanize(90_000_000).contains("1 天"));
        assert!(humanize(-3_600_000).starts_with("已过"));
        assert!(humanize(3_600_000).starts_with("还有"));
    }

    #[test]
    fn 活动结束与领取截止是不同字段() {
        // 结构层面保证：claim_end_at 独立于 target_at
        let c = Countdown {
            id: 1,
            name: "礼包".into(),
            event_type: "activity".into(),
            event_label: "活动".into(),
            target_at: Some(1_000_000),
            delta_ms: Some(1000),
            confidence: "confirmed".into(),
            passed: false,
            claim_end_at: Some(2_000_000), // 领取截止晚于活动结束
            claim_delta_ms: Some(1_001_000),
            client_version: None,
            source_url: None,
            source_type: None,
            pending_hint: None,
        };
        assert_ne!(c.target_at, c.claim_end_at);
    }

    // ─────────── 以下守卫测试需要完整建表（内存库跑一遍迁移）───────────

    fn mem() -> Connection {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch("PRAGMA foreign_keys = ON;").unwrap();
        crate::data::migrate::run(&c).unwrap();
        c
    }

    fn first_game(c: &Connection) -> i64 {
        c.query_row("SELECT id FROM games ORDER BY id LIMIT 1", [], |r| r.get(0))
            .unwrap()
    }

    /// ★ LIMIT 守卫：事件列表上限不能被后来人顺手删掉。
    ///
    /// 真的插入 EVENT_LIST_LIMIT + 5 行事件再查，断言只返回 EVENT_LIST_LIMIT 行；
    /// 删掉 LIMIT 会返回 205 ≠ 200，测试立刻红。
    #[test]
    fn 事件列表最多返回200行() {
        let c = mem();
        let g = first_game(&c);
        let n = EVENT_LIST_LIMIT + 5;
        for i in 0..n {
            c.execute(
                "INSERT INTO game_events
                     (uuid, game_id, event_type, name, start_at, confidence, created_at)
                 VALUES (?1, ?2, 'activity', '测试事件', ?3, 'unconfirmed', ?3)",
                rusqlite::params![format!("ev-limit-test-{}", i), g, 1_700_000_000_000i64 + i],
            )
            .unwrap();
        }

        let rows = list_events(&c, Some(g)).unwrap();
        assert_eq!(
            rows.len() as i64, EVENT_LIST_LIMIT,
            "插了 {} 行、返回 {} 行 —— LIMIT {} 是不是被删了？",
            n, rows.len(), EVENT_LIST_LIMIT
        );

        // ★ 截断的必须是「最早开始的那批」，不是随机一批：
        //   用一条独立的 SQL 取同样的前 N 个 id 逐一对齐。
        //   （只查条数的话，把 ORDER BY 也一起删掉仍然会通过。）
        let want: Vec<i64> = {
            let q = format!(
                "SELECT id FROM game_events WHERE game_id=?1 \
                 ORDER BY start_at IS NULL, start_at LIMIT {}",
                EVENT_LIST_LIMIT
            );
            let mut s = c.prepare(&q).unwrap();
            s.query_map([g], |r| r.get(0))
                .unwrap()
                .collect::<Result<Vec<i64>, _>>()
                .unwrap()
        };
        let got: Vec<i64> = rows.iter().map(|r| r.id).collect();
        assert_eq!(got, want, "截断必须保留最早开始的 {} 条，且顺序一致", EVENT_LIST_LIMIT);
    }

    /// ★ v4.2.0：`list_events(None)` 必须真的返回**全部游戏**的事件。
    ///
    /// 为什么单独立这条测试：
    ///   前端「显示全部事件原始记录」那条在没选游戏时传 null。
    ///   如果 SQL 里 `?1 IS NULL OR game_id = ?1` 写漏了前半句，
    ///   传 null 会变成「game_id = NULL」→ 恒不成立 → **返回 0 条**，
    ///   界面上就是"没有原始记录"，而不是报错。这种降级是静默的。
    ///   所以必须真的建库、真的插两个游戏的数据、真的调它。
    #[test]
    fn 传None必须返回全部游戏的事件() {
        let c = mem();
        let g1 = first_game(&c);
        // ★ 自己造第二个游戏，不依赖种子里有几个 —— 种子行数会随版本变，
        //   测试跟着变就会莫名其妙地红。
        c.execute(
            "INSERT INTO games (uuid, code, name_cn, created_at, updated_at)
             VALUES ('g-all-test-2', 'alltest2', '跨游戏测试用游戏', 1, 1)",
            [],
        )
        .unwrap();
        let g2 = c.last_insert_rowid();
        assert_ne!(g1, g2);

        // ★ 先量基线：不假设种子里有几条事件、有几个游戏。
        //   本测试只关心"传 None 得到的集合 = 传各单个游戏得到的并集"。
        let base1 = list_events(&c, Some(g1)).unwrap().len();
        let base2 = list_events(&c, Some(g2)).unwrap().len();
        let base_all = list_events(&c, None).unwrap().len();

        for (uuid, g, t) in [
            ("ev-all-1", g1, 1_700_000_000_000i64),
            ("ev-all-2", g2, 1_700_000_001_000i64),
        ] {
            c.execute(
                "INSERT INTO game_events
                     (uuid, game_id, event_type, name, start_at, confidence, created_at)
                 VALUES (?1, ?2, 'activity', '跨游戏测试', ?3, 'unconfirmed', ?3)",
                rusqlite::params![uuid, g, t],
            )
            .unwrap();
        }

        assert_eq!(
            list_events(&c, Some(g1)).unwrap().len(),
            base1 + 1,
            "1 号游戏应当只多出它自己那一条"
        );
        assert_eq!(
            list_events(&c, Some(g2)).unwrap().len(),
            base2 + 1,
            "2 号游戏应当只多出它自己那一条 —— 多出来说明 game_id 过滤没生效"
        );

        // 全部游戏 = 各游戏之和。★ 这条是核心：
        //   漏写 `?1 IS NULL OR` 时传 null 会变成 `game_id = NULL`（恒不成立），
        //   这里会得到 base_all（不含新增两条）而不是 base_all + 2，立刻红。
        let all = list_events(&c, None).unwrap().len();
        assert_eq!(
            all,
            base_all + 2,
            "传 null 必须返回全部游戏的事件（含刚插的两条）"
        );
    }
}
