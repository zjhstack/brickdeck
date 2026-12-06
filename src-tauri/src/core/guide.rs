// 攻略与搬砖方法库
// ══════════════════════════════════════════════════════════════
// ⚠️ 本模块只有"文字知识"的增删改查，不产生任何游戏操作。
//
// ★ 设计要点：
//   1. 每条资料必带 source_type + confidence，界面据此分色显示。
//      AI 整理的资料一律先落 'ai_unverified'，用户联网核对后才改成已核实。
//      —— 这是本项目的核心铁律：宁可显示"待核实"，也不冒充权威。
//   2. 查询刻意**不做动态 SQL**。
//      本项目在 SQL 占位符上栽过（checklist.rs 的 ?2/?3 参数数不匹配，
//      导致打卡接口必失败且不报错）。攻略库数据量很小（几百条），
//      统一"按 game_id 取回，再在 Rust 侧过滤"，彻底消灭参数绑定类 bug。

use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};

/// 分类：(代码, 中文名, 排序)
pub const CATEGORIES: &[(&str, &str)] = &[
    ("equip_spot", "装备搬取地点"),
    ("acquire", "获取途径"),
    ("power", "战力提升"),
    ("method", "搬砖方法"),
    ("pitfall", "避坑与规则"),
];

/// 来源类型：(代码, 中文名)。顺序即可信度从高到低。
pub const SOURCE_TYPES: &[(&str, &str)] = &[
    ("official", "官方公告"),
    ("wiki", "资料站/Wiki"),
    ("media", "权威媒体"),
    ("community", "社区经验"),
    ("ai_unverified", "AI 整理·未核实"),
];

pub fn category_label(code: &str) -> String {
    CATEGORIES
        .iter()
        .find(|(c, _)| *c == code)
        .map(|(_, n)| n.to_string())
        .unwrap_or_else(|| code.to_string())
}

pub fn source_label(code: &str) -> String {
    SOURCE_TYPES
        .iter()
        .find(|(c, _)| *c == code)
        .map(|(_, n)| n.to_string())
        .unwrap_or_else(|| code.to_string())
}

pub fn is_valid_category(code: &str) -> bool {
    CATEGORIES.iter().any(|(c, _)| *c == code)
}

pub fn is_valid_source(code: &str) -> bool {
    SOURCE_TYPES.iter().any(|(c, _)| *c == code)
}

// ───────────────────────── 数据结构 ─────────────────────────

#[derive(Debug, Clone, Serialize)]
pub struct GuideRow {
    pub id: i64,
    pub game_id: i64,
    pub category: String,
    pub category_label: String,
    pub title: String,
    pub summary: String,
    pub body: String,
    pub location: String,
    pub source_url: String,
    pub source_type: String,
    pub source_label: String,
    pub confidence: String,
    pub tags: String,
    pub game_version: String,
    pub sort_order: i64,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SaveGuide {
    /// 有值 = 更新，无值 = 新增
    #[serde(default)]
    pub id: Option<i64>,
    pub game_id: i64,
    pub category: String,
    pub title: String,
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub body: String,
    #[serde(default)]
    pub location: String,
    #[serde(default)]
    pub source_url: String,
    #[serde(default)]
    pub source_type: String,
    #[serde(default)]
    pub confidence: String,
    #[serde(default)]
    pub tags: String,
    #[serde(default)]
    pub game_version: String,
    #[serde(default)]
    pub sort_order: Option<i64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct UpdateRow {
    pub id: i64,
    pub game_id: i64,
    pub version: String,
    pub title: String,
    pub summary: String,
    pub body: String,
    pub impact: String,
    pub source_url: String,
    pub source_type: String,
    pub source_label: String,
    pub confidence: String,
    pub announced_at: Option<i64>,
    pub recorded_at: i64,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SaveUpdate {
    #[serde(default)]
    pub id: Option<i64>,
    pub game_id: i64,
    #[serde(default)]
    pub version: String,
    pub title: String,
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub body: String,
    #[serde(default)]
    pub impact: String,
    #[serde(default)]
    pub source_url: String,
    #[serde(default)]
    pub source_type: String,
    #[serde(default)]
    pub confidence: String,
    #[serde(default)]
    pub announced_at: Option<i64>,
}

// ───────────────────────── 攻略条目 ─────────────────────────

fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

/// ★ v4.22.0：把 seed SQL 里的**字面量 `\n`** 还原成真换行。
///
/// 病根在 SQLite：它**不解释反斜杠转义**，`'第一行\n第二行'` 存进去的是
/// 「反斜杠 + n」两个字符 —— 不是换行。
/// 而 `scripts/seed_*.sql` 全是手写 SQL 字符串，于是：
///   · 界面：`.gl-body` 用 `white-space: pre-wrap`，老老实实把 `\n` 当两个**可见字符**渲染，
///     43 条基线攻略的正文全显示成 `…三类更清楚：\n1) 任务型…`；
///   · AI：`digest()` 用 `body.replace('\n', "；")` 想压成一行，但库里根本没有真换行，
///     于是模型读到的是带 `\n` 字面量的文本。
///
/// 为什么修在**读取边界**而不是改数据：
///   ① seed 是幂等插入（INSERT OR IGNORE / WHERE NOT EXISTS），改 seed **不会**覆盖老库里已有的行，
///      只对新库生效 —— 现网数据不会有任何变化；
///   ② 用户自己编辑过的正文可能含真换行，批量 UPDATE 会误伤；
///   ③ 归一化是纯函数且**幂等**：真换行里没有反斜杠，跑第二遍结果不变。读的时候归一，
///      写回去时自然就变成真换行，数据会自愈。
///
/// ⚠️ 只处理 `\n` / `\t` 两个序列。不认识的转义一律保持原样 ——
///    宁可少改，也不要在正文里把用户写的 `\d` 这类文本吃掉。
fn unescape_seed_text(s: String) -> String {
    if !s.contains('\\') {
        return s;
    }
    s.replace("\\n", "\n").replace("\\t", "\t")
}

fn map_guide(r: &rusqlite::Row) -> rusqlite::Result<GuideRow> {
    let category: String = r.get(2)?;
    let source_type: String = r.get(8)?;
    Ok(GuideRow {
        id: r.get(0)?,
        game_id: r.get(1)?,
        category_label: category_label(&category),
        category,
        title: r.get(3)?,
        summary: unescape_seed_text(r.get::<_, Option<String>>(4)?.unwrap_or_default()),
        body: unescape_seed_text(r.get::<_, Option<String>>(5)?.unwrap_or_default()),
        location: r.get::<_, Option<String>>(6)?.unwrap_or_default(),
        source_url: r.get::<_, Option<String>>(7)?.unwrap_or_default(),
        source_label: source_label(&source_type),
        source_type,
        confidence: r.get(9)?,
        tags: r.get::<_, Option<String>>(10)?.unwrap_or_default(),
        game_version: r.get::<_, Option<String>>(11)?.unwrap_or_default(),
        sort_order: r.get(12)?,
        created_at: r.get(13)?,
        updated_at: r.get(14)?,
    })
}

const GUIDE_COLS: &str = "id, game_id, category, title, summary, body, location, source_url, \
                          source_type, confidence, tags, game_version, sort_order, created_at, updated_at";

/// ★ 攻略列表的返回上限（设计常量，不是随手写的数）。
///
/// 为什么是 300：
///   攻略条目是**人工整理**的，一款游戏正常情况下几十条；300 已覆盖
///   「多版本、多分类」的极端情况。列表要走「全量读 → 内存过滤 → 序列化」，
///   没有上限时会随积累无限变慢；300 是「够用」与「不把界面拖死」的取舍。
const GUIDE_LIST_LIMIT: i64 = 300;

/// ★ 版本更新列表的返回上限（设计常量）。
///
/// 为什么是 200：
///   版本更新记录天然按时间累积（每周/每赛季一条），是典型的只增不减表；
///   界面上只需要看最近的更新，200 条远超人会往下翻的量。
const UPDATE_LIST_LIMIT: i64 = 200;

/// 按游戏取攻略；分类/可信度/关键词过滤都在内存里做（见文件头说明）
pub fn list_guides(
    conn: &Connection,
    game_id: i64,
    category: Option<&str>,
    source_type: Option<&str>,
    confidence: Option<&str>,
    keyword: Option<&str>,
) -> Result<Vec<GuideRow>, String> {
    // ★ 分页常量拼在语句末尾（ORDER BY 之后），后面不再拼任何东西
    let sql = format!(
        "SELECT {} FROM guide_entries WHERE game_id = ?1 ORDER BY sort_order ASC, id ASC LIMIT {}",
        GUIDE_COLS, GUIDE_LIST_LIMIT
    );
    let mut stmt = conn.prepare(&sql).map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map(params![game_id], |r| map_guide(r))
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;

    let kw = keyword.map(|k| k.trim().to_lowercase()).filter(|k| !k.is_empty());
    Ok(rows
        .into_iter()
        .filter(|g| category.map(|c| g.category == c).unwrap_or(true))
        .filter(|g| source_type.map(|s| g.source_type == s).unwrap_or(true))
        .filter(|g| confidence.map(|c| g.confidence == c).unwrap_or(true))
        .filter(|g| match &kw {
            None => true,
            Some(k) => {
                g.title.to_lowercase().contains(k)
                    || g.summary.to_lowercase().contains(k)
                    || g.body.to_lowercase().contains(k)
                    || g.location.to_lowercase().contains(k)
                    || g.tags.to_lowercase().contains(k)
            }
        })
        .collect())
}

pub fn save_guide(conn: &Connection, req: &SaveGuide) -> Result<i64, String> {
    let title = req.title.trim();
    if title.is_empty() {
        return Err("标题不能为空".into());
    }
    if !is_valid_category(&req.category) {
        return Err(format!(
            "分类不合法：{}（可选：{}）",
            req.category,
            CATEGORIES.iter().map(|(c, _)| *c).collect::<Vec<_>>().join("/")
        ));
    }
    // ★ 来源必须显式给，且不接受空值 —— 无来源的攻略等于没来源的传言
    let source = if req.source_type.trim().is_empty() {
        "ai_unverified"
    } else {
        req.source_type.trim()
    };
    if !is_valid_source(source) {
        return Err(format!("来源类型不合法：{}", source));
    }
    let confidence = if req.confidence.trim().is_empty() {
        "unconfirmed"
    } else {
        req.confidence.trim()
    };
    if confidence != "confirmed" && confidence != "unconfirmed" {
        return Err("confidence 只能是 confirmed 或 unconfirmed".into());
    }
    let ts = now_ms();

    match req.id {
        Some(id) => {
            let n = conn
                .execute(
                    "UPDATE guide_entries SET game_id=?1, category=?2, title=?3, summary=?4, body=?5,
                        location=?6, source_url=?7, source_type=?8, confidence=?9, tags=?10,
                        game_version=?11, sort_order=?12, updated_at=?13
                     WHERE id=?14",
                    params![
                        req.game_id,
                        req.category,
                        title,
                        req.summary.trim(),
                        req.body.trim(),
                        req.location.trim(),
                        req.source_url.trim(),
                        source,
                        confidence,
                        req.tags.trim(),
                        req.game_version.trim(),
                        req.sort_order.unwrap_or(0),
                        ts,
                        id
                    ],
                )
                .map_err(|e| e.to_string())?;
            if n == 0 {
                return Err(format!("要更新的攻略不存在（id={}）", id));
            }
            Ok(id)
        }
        None => {
            conn.execute(
                "INSERT INTO guide_entries
                    (game_id, category, title, summary, body, location, source_url, source_type,
                     confidence, tags, game_version, sort_order, created_at, updated_at)
                 VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?13)",
                params![
                    req.game_id,
                    req.category,
                    title,
                    req.summary.trim(),
                    req.body.trim(),
                    req.location.trim(),
                    req.source_url.trim(),
                    source,
                    confidence,
                    req.tags.trim(),
                    req.game_version.trim(),
                    req.sort_order.unwrap_or(0),
                    ts
                ],
            )
            .map_err(|e| e.to_string())?;
            Ok(conn.last_insert_rowid())
        }
    }
}

pub fn delete_guide(conn: &Connection, id: i64) -> Result<(), String> {
    let n = conn
        .execute("DELETE FROM guide_entries WHERE id = ?1", params![id])
        .map_err(|e| e.to_string())?;
    if n == 0 {
        return Err(format!("要删除的攻略不存在（id={}）", id));
    }
    Ok(())
}

/// 把某游戏的攻略压成一段纯文本，供外部 AI 当作背景资料（配合 MCP 只读导出）。
///
/// ★ 安全：只包含攻略文字，绝不包含任何密钥/授权码。
///
/// ★ v4.167.0：内嵌 AI 对话已移除，本函数不再有 IPC 入口（`guide_digest` 已删）；
///   但下面两条安全回归测试仍以它为被测对象（「摘要绝不包含疑似密钥字段名」等），
///   且「把攻略压成纯文本」这个能力本身与外部 AI 只读对接仍是配套的，故保留。
pub fn digest(conn: &Connection, game_id: i64, limit: usize) -> Result<String, String> {
    let all = list_guides(conn, game_id, None, None, None, None)?;
    let mut out = String::new();
    let mut used = 0usize;
    for g in all.iter() {
        if used >= limit {
            break;
        }
        used += 1;
        out.push_str(&format!(
            "- [{}][{}] {}｜{}\n",
            g.category_label,
            g.source_label,
            g.title,
            if g.summary.is_empty() { "（无摘要）" } else { &g.summary }
        ));
        if !g.location.is_empty() {
            out.push_str(&format!("  地点：{}\n", g.location));
        }
        if !g.body.is_empty() {
            let body: String = g.body.chars().take(300).collect();
            out.push_str(&format!("  详情：{}\n", body.replace('\n', "；")));
        }
    }
    if out.is_empty() {
        out.push_str("（该游戏还没有任何攻略条目）");
    }
    Ok(out)
}

// ───────────────────────── 游戏更新记录 ─────────────────────────

fn map_update(r: &rusqlite::Row) -> rusqlite::Result<UpdateRow> {
    let source_type: String = r.get(8)?;
    Ok(UpdateRow {
        id: r.get(0)?,
        game_id: r.get(1)?,
        version: r.get::<_, Option<String>>(2)?.unwrap_or_default(),
        title: r.get(3)?,
        summary: unescape_seed_text(r.get::<_, Option<String>>(4)?.unwrap_or_default()),
        body: unescape_seed_text(r.get::<_, Option<String>>(5)?.unwrap_or_default()),
        impact: unescape_seed_text(r.get::<_, Option<String>>(6)?.unwrap_or_default()),
        source_url: r.get::<_, Option<String>>(7)?.unwrap_or_default(),
        source_label: source_label(&source_type),
        source_type,
        confidence: r.get(9)?,
        announced_at: r.get(10)?,
        recorded_at: r.get(11)?,
    })
}

const UPDATE_COLS: &str = "id, game_id, version, title, summary, body, impact, source_url, \
                           source_type, confidence, announced_at, recorded_at";

pub fn list_updates(conn: &Connection, game_id: i64, keyword: Option<&str>) -> Result<Vec<UpdateRow>, String> {
    let sql = format!(
        // announced_at 可空：未确认公布时间的一律排在最后，绝不编造时间
        // ★ LIMIT 拼在末尾：排序已经是「最新优先」，截掉的是最老的那批
        //   （以及排在最后的「未确认公布时间」记录 —— 它们是列表里最不重要的一端）
        "SELECT {} FROM game_updates WHERE game_id = ?1 \
         ORDER BY (announced_at IS NULL) ASC, announced_at DESC, recorded_at DESC LIMIT {}",
        UPDATE_COLS, UPDATE_LIST_LIMIT
    );
    let mut stmt = conn.prepare(&sql).map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map(params![game_id], |r| map_update(r))
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;

    let kw = keyword.map(|k| k.trim().to_lowercase()).filter(|k| !k.is_empty());
    Ok(rows
        .into_iter()
        .filter(|u| match &kw {
            None => true,
            Some(k) => {
                u.title.to_lowercase().contains(k)
                    || u.summary.to_lowercase().contains(k)
                    || u.body.to_lowercase().contains(k)
                    || u.impact.to_lowercase().contains(k)
                    || u.version.to_lowercase().contains(k)
            }
        })
        .collect())
}

pub fn save_update(conn: &Connection, req: &SaveUpdate) -> Result<i64, String> {
    let title = req.title.trim();
    if title.is_empty() {
        return Err("更新标题不能为空".into());
    }
    let source = if req.source_type.trim().is_empty() {
        "ai_unverified"
    } else {
        req.source_type.trim()
    };
    if !is_valid_source(source) {
        return Err(format!("来源类型不合法：{}", source));
    }
    let confidence = if req.confidence.trim().is_empty() {
        "unconfirmed"
    } else {
        req.confidence.trim()
    };
    let ts = now_ms();

    match req.id {
        Some(id) => {
            let n = conn
                .execute(
                    "UPDATE game_updates SET game_id=?1, version=?2, title=?3, summary=?4, body=?5,
                        impact=?6, source_url=?7, source_type=?8, confidence=?9, announced_at=?10
                     WHERE id=?11",
                    params![
                        req.game_id,
                        req.version.trim(),
                        title,
                        req.summary.trim(),
                        req.body.trim(),
                        req.impact.trim(),
                        req.source_url.trim(),
                        source,
                        confidence,
                        req.announced_at,
                        id
                    ],
                )
                .map_err(|e| e.to_string())?;
            if n == 0 {
                return Err(format!("要更新的记录不存在（id={}）", id));
            }
            Ok(id)
        }
        None => {
            conn.execute(
                "INSERT INTO game_updates
                    (game_id, version, title, summary, body, impact, source_url, source_type,
                     confidence, announced_at, recorded_at)
                 VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11)",
                params![
                    req.game_id,
                    req.version.trim(),
                    title,
                    req.summary.trim(),
                    req.body.trim(),
                    req.impact.trim(),
                    req.source_url.trim(),
                    source,
                    confidence,
                    req.announced_at,
                    ts
                ],
            )
            .map_err(|e| e.to_string())?;
            Ok(conn.last_insert_rowid())
        }
    }
}

pub fn delete_update(conn: &Connection, id: i64) -> Result<(), String> {
    let n = conn
        .execute("DELETE FROM game_updates WHERE id = ?1", params![id])
        .map_err(|e| e.to_string())?;
    if n == 0 {
        return Err(format!("要删除的记录不存在（id={}）", id));
    }
    Ok(())
}

/// 攻略库统计（给界面顶部显示"共 N 条，其中 M 条待核实"）
///
/// ★ v4.49.2：这四个数以前是**数列表长度**得到的 —— `stats()` 调
///   `list_guides(.., None, None, None, None)` / `list_updates(.., None)`，
///   而这两个函数**无论参数怎么传都自带 `LIMIT`**（300 / 200）。
///   于是界面顶部那行「条目总数」其实是**上限**：攻略超过 300 条时它永远显示 300，
///   而且 `核实率`（`confirmed / total`）的分母也跟着错。
///   这就是 `AGENTS.md` §8.22 —— 字段名叫「总数」，数出来的却是被裁过的条数。
///
///   ⇒ 统计一律走 SQL `COUNT(*)`，与列表的 `LIMIT` **彻底解耦**：
///     列表可以有上限（渲染需要），统计必须有真值（结论需要）。
#[derive(Debug, Clone, Serialize)]
pub struct GuideStats {
    /// 该游戏的攻略条目**真实总数**（不受列表 LIMIT 影响）
    pub total: i64,
    pub unverified: i64,
    pub confirmed: i64,
    /// 版本更新记录的**真实总数**
    pub updates: i64,
    /// 列表接口单次最多返回多少条。
    /// `total > list_limit` 时界面必须说明「只列出了最近的一部分」，不许装作全在这儿。
    pub list_limit: i64,
}

pub fn stats(conn: &Connection, game_id: i64) -> Result<GuideStats, String> {
    let one = |sql: &str| -> Result<i64, String> {
        conn.query_row(sql, params![game_id], |r| r.get::<_, i64>(0))
            .map_err(|e| e.to_string())
    };
    Ok(GuideStats {
        total: one("SELECT COUNT(*) FROM guide_entries WHERE game_id = ?1")?,
        unverified: one(
            "SELECT COUNT(*) FROM guide_entries WHERE game_id = ?1 AND confidence <> 'confirmed'",
        )?,
        confirmed: one(
            "SELECT COUNT(*) FROM guide_entries WHERE game_id = ?1 AND confidence = 'confirmed'",
        )?,
        updates: one("SELECT COUNT(*) FROM game_updates WHERE game_id = ?1")?,
        list_limit: GUIDE_LIST_LIMIT,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mem() -> Connection {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch("PRAGMA foreign_keys = ON;").unwrap();
        crate::data::migrate::run(&c).unwrap();
        c
    }

    /// ★ v4.50.0：2026-06-06 联网核实的入库结果必须真的在库里。
    ///
    /// 这条守卫的作用不是"检查内容对不对"，而是**防"脚本被挪错位置 / 被注释掉 / 被门控吃掉"**
    /// —— 本轮 seed 差点因为排在 `SEED_GUIDE` 的 is_empty 门控之前，
    /// 把基线攻略静默吃掉；守卫当场逮住。同一类事故必须有守卫钉死。
    #[test]
    fn 联网核实入库的周期重置与红线攻略确实在库() {
        let c = mem();

        // ① 梦幻西游周常：周一 00:00 unconfirmed → 周二 08:00 confirmed
        let (t, wd, conf, en): (Option<String>, Option<i64>, String, i64) = c
            .query_row(
                "SELECT reset_time, reset_weekday, confidence, enabled
                   FROM cycle_reset_rules WHERE uuid='cr-mhxy-weekly'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .unwrap();
        assert_eq!(t.as_deref(), Some("08:00"), "梦幻西游周重置时刻应按官方公告改为 08:00");
        assert_eq!(wd, Some(2), "梦幻西游周重置日应为周二（官方维护公告）");
        assert_eq!(conf, "confirmed");
        assert_eq!(en, 1);

        // ② 新增 wow 的两条规则
        let wow_w: i64 = c
            .query_row(
                "SELECT COUNT(*) FROM cycle_reset_rules WHERE uuid IN ('cr-wow-weekly','cr-wow-daily')",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(wow_w, 2, "wow 的 daily / weekly 两条规则都应入库");

        // ③ ★ 天下3 必须是 enabled=0 —— 维护日在周二/周三交替，给个错的星期几比不给更糟
        let (tx3_en, tx3_wd): (i64, Option<i64>) = c
            .query_row(
                "SELECT enabled, reset_weekday FROM cycle_reset_rules WHERE uuid='cr-tx3-weekly'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(tx3_en, 0, "天下3 维护日不确定 ⇒ 必须 enabled=0（不产生倒计时）");
        assert_eq!(tx3_wd, None, "连星期几都不确定 ⇒ 不得填 reset_weekday");

        // ④ 剑网3《苍生铸世》全量重置事件
        let jx3: i64 = c
            .query_row(
                "SELECT COUNT(*) FROM game_events WHERE uuid='ev-jx3-cangsheng-v4500'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(jx3, 1, "剑网3 10-29 等级压回 50 级的全量重置事件必须入库");

        // ⑤ 永恒之塔2 红线攻略（aion2 / aion2g 两条）
        let aion: i64 = c
            .query_row(
                "SELECT COUNT(*) FROM guide_entries WHERE title LIKE '永恒之塔2%官方明文禁止第三方买卖%'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(aion, 2, "aion2 / aion2g 两条红线攻略都应入库");
    }

    fn first_game(c: &Connection, code: &str) -> i64 {
        c.query_row("SELECT id FROM games WHERE code=?1", params![code], |r| r.get(0))
            .unwrap()
    }

    /// ★ 清空某游戏在 seed 里带来的攻略条目。
    ///
    /// 为什么每个"断言精确行数"的测试都必须先调它：
    ///   mem() 走的是完整的 migrate::run()，其中包含 seed —— 也就是说
    ///   测试库一开始就有 40 多条真实攻略和若干条更新记录。
    ///   只要断言里出现 `== 1` 这种精确数字，就一定会被 seed 的行数干扰
    ///   （表现为 "left: 2, right: 1" 这类与被测逻辑无关的失败）。
    fn clear_guides(c: &Connection, game_id: i64) {
        for e in list_guides(c, game_id, None, None, None, None).unwrap() {
            delete_guide(c, e.id).unwrap();
        }
    }

    fn clear_updates(c: &Connection, game_id: i64) {
        for u in list_updates(c, game_id, None).unwrap() {
            delete_update(c, u.id).unwrap();
        }
    }

    #[test]
    fn 分类与来源的白名单是完整的() {
        assert!(is_valid_category("equip_spot"));
        assert!(is_valid_category("acquire"));
        assert!(is_valid_category("power"));
        assert!(!is_valid_category("bogus"));
        assert!(is_valid_source("official"));
        assert!(is_valid_source("media"));
        assert!(is_valid_source("ai_unverified"));
        assert!(!is_valid_source("hearsay"));
        // 权威媒体档：代码与中文名都要能对上，界面不能显示英文代码
        assert_eq!(source_label("media"), "权威媒体");
        // 每个分类都要有中文名，界面上不能显示英文代码
        for (c, n) in CATEGORIES {
            assert_eq!(category_label(c), *n);
            assert!(!n.is_empty());
        }
    }

    #[test]
    fn 新增攻略后能按游戏查出来() {
        let c = mem();
        let g = first_game(&c, "zsx");
        let id = save_guide(
            &c,
            &SaveGuide {
                id: None,
                game_id: g,
                category: "equip_spot".into(),
                title: "测试地点".into(),
                summary: "摘要".into(),
                body: "正文".into(),
                location: "某地图".into(),
                source_url: "https://example.com".into(),
                source_type: "community".into(),
                confidence: "unconfirmed".into(),
                tags: "测试".into(),
                game_version: String::new(),
                sort_order: None,
            },
        )
        .unwrap();
        assert!(id > 0);
        let rows = list_guides(&c, g, None, None, None, None).unwrap();
        assert!(rows.iter().any(|r| r.title == "测试地点"));
        let one = rows.iter().find(|r| r.title == "测试地点").unwrap();
        assert_eq!(one.category_label, "装备搬取地点");
        assert_eq!(one.source_label, "社区经验");
    }

    #[test]
    fn 不带来源时默认标记为未核实() {
        // ★ 这是本模块最重要的一条：绝不能让无来源的内容显示成"已核实"
        let c = mem();
        let g = first_game(&c, "zsx");
        save_guide(
            &c,
            &SaveGuide {
                id: None,
                game_id: g,
                category: "method".into(),
                title: "无来源条目".into(),
                summary: String::new(),
                body: String::new(),
                location: String::new(),
                source_url: String::new(),
                source_type: String::new(),
                confidence: String::new(),
                tags: String::new(),
                game_version: String::new(),
                sort_order: None,
            },
        )
        .unwrap();
        let rows = list_guides(&c, g, None, None, None, Some("无来源条目")).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].source_type, "ai_unverified");
        assert_eq!(rows[0].confidence, "unconfirmed");
    }

    #[test]
    fn 非法分类被拒绝() {
        let c = mem();
        let g = first_game(&c, "zsx");
        let e = save_guide(
            &c,
            &SaveGuide {
                id: None,
                game_id: g,
                category: "瞎写的".into(),
                title: "x".into(),
                summary: String::new(),
                body: String::new(),
                location: String::new(),
                source_url: String::new(),
                source_type: String::new(),
                confidence: String::new(),
                tags: String::new(),
                game_version: String::new(),
                sort_order: None,
            },
        )
        .unwrap_err();
        assert!(e.contains("分类不合法"), "{}", e);
    }

    #[test]
    fn 更新攻略走的是update不是新增() {
        let c = mem();
        let g = first_game(&c, "dnf");
        let base = SaveGuide {
            id: None,
            game_id: g,
            category: "power".into(),
            title: "战力".into(),
            summary: "旧".into(),
            body: String::new(),
            location: String::new(),
            source_url: String::new(),
            source_type: "wiki".into(),
            confidence: "confirmed".into(),
            tags: String::new(),
            game_version: String::new(),
            sort_order: None,
        };
        let id = save_guide(&c, &base).unwrap();
        let before = list_guides(&c, g, None, None, None, None).unwrap().len();

        let mut edit = base.clone();
        edit.id = Some(id);
        edit.summary = "新".into();
        save_guide(&c, &edit).unwrap();

        let after = list_guides(&c, g, None, None, None, None).unwrap();
        assert_eq!(after.len(), before, "更新不该新增行");
        assert_eq!(after.iter().find(|r| r.id == id).unwrap().summary, "新");
    }

    #[test]
    fn 更新不存在的id会报错而不是静默成功() {
        let c = mem();
        let g = first_game(&c, "dnf");
        let e = save_guide(
            &c,
            &SaveGuide {
                id: Some(999999),
                game_id: g,
                category: "power".into(),
                title: "x".into(),
                summary: String::new(),
                body: String::new(),
                location: String::new(),
                source_url: String::new(),
                source_type: "wiki".into(),
                confidence: "confirmed".into(),
                tags: String::new(),
                game_version: String::new(),
                sort_order: None,
            },
        )
        .unwrap_err();
        assert!(e.contains("不存在"), "{}", e);
    }

    #[test]
    fn 删除不存在的id会报错() {
        let c = mem();
        assert!(delete_guide(&c, 999999).is_err());
        assert!(delete_update(&c, 999999).is_err());
    }

    #[test]
    fn 关键词过滤覆盖标题与正文() {
        let c = mem();
        let g = first_game(&c, "zsx");
        // ★ 先清空该游戏已 seed 的条目。
        //   踩过的坑：mem() 会跑完整迁移 + seed，库里本来就有 40+ 条攻略，
        //   其中 seed 文案里就含"北荒""银两""日常"这些词 ——
        //   不清空的话断言拿到的是 seed 的行数，不是本次插入的行数，
        //   测试会以"2 != 1"这种和被测逻辑无关的方式失败。
        clear_guides(&c, g);
        save_guide(
            &c,
            &SaveGuide {
                id: None,
                game_id: g,
                category: "equip_spot".into(),
                title: "北荒战云掉落".into(),
                summary: "银两产出".into(),
                body: String::new(),
                location: String::new(),
                source_url: String::new(),
                source_type: "community".into(),
                confidence: "unconfirmed".into(),
                tags: "银两,日常".into(),
                game_version: String::new(),
                sort_order: None,
            },
        )
        .unwrap();
        assert_eq!(list_guides(&c, g, None, None, None, Some("北荒")).unwrap().len(), 1);
        assert_eq!(list_guides(&c, g, None, None, None, Some("银两")).unwrap().len(), 1);
        assert_eq!(list_guides(&c, g, None, None, None, Some("日常")).unwrap().len(), 1);
        assert_eq!(list_guides(&c, g, None, None, None, Some("不存在词")).unwrap().len(), 0);
    }

    #[test]
    fn 未确认公布时间的更新排在最后() {
        let c = mem();
        let g = first_game(&c, "poe2");
        // ★ 同上：poe2 在 seed 里已经有更新记录，先清干净再断言顺序。
        clear_updates(&c, g);
        save_update(
            &c,
            &SaveUpdate {
                id: None,
                game_id: g,
                version: String::new(),
                title: "有时间的".into(),
                summary: String::new(),
                body: String::new(),
                impact: String::new(),
                source_url: String::new(),
                source_type: "official".into(),
                confidence: "confirmed".into(),
                announced_at: Some(1_700_000_000_000),
            },
        )
        .unwrap();
        save_update(
            &c,
            &SaveUpdate {
                id: None,
                game_id: g,
                version: String::new(),
                title: "没时间的".into(),
                summary: String::new(),
                body: String::new(),
                impact: String::new(),
                source_url: String::new(),
                source_type: "ai_unverified".into(),
                confidence: "unconfirmed".into(),
                announced_at: None,
            },
        )
        .unwrap();
        let rows = list_updates(&c, g, None).unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].title, "有时间的", "未确认时间的必须排最后，不能编个时间顶到前面");
        assert_eq!(rows[1].title, "没时间的");
    }

    #[test]
    fn 摘要在没有数据时给出可读提示而不是空白() {
        let c = mem();
        let g = first_game(&c, "tli");
        // 火炬之光目前没有 seed 条目；为稳妥起见仍显式清空一次，
        // 免得将来给它补了 seed 之后这条测试莫名其妙地挂掉。
        clear_guides(&c, g);
        let d = digest(&c, g, 20).unwrap();
        assert!(d.contains("还没有任何攻略条目"), "{}", d);
    }

    #[test]
    fn 种子攻略与更新记录确实入库了() {
        // ★ 回归守卫，专门盯一个"不报错的坏结果"：
        //   seed_guides.sql / seed_game_updates.sql 用的是
        //     INSERT OR IGNORE ... SELECT ... FROM games g WHERE g.code='xxx'
        //   这种写法有个臭名昭著的失败模式 —— 一旦 SELECT 匹配不到任何行
        //   （比如 games.code 写错、或 seed 执行顺序排在了账号 seed 之前），
        //   它会**静默插入 0 行且完全不报错**，界面就是一片空白。
        //   本项目 2026-09 就因为同一类问题白排查过一轮（见 DEVLOG BUG-27）。
        //   所以这里必须显式断言行数 —— "命令执行成功"不等于"数据真的进去了"。
        let c = mem();

        let total: i64 = c
            .query_row("SELECT COUNT(*) FROM guide_entries", [], |r| r.get(0))
            .unwrap();
        assert!(
            total >= 30,
            "攻略种子没入库（当前 {} 条）。检查 seed_guides.sql 里的 WHERE g.code 是否与 games 表一致",
            total
        );

        let upd: i64 = c
            .query_row("SELECT COUNT(*) FROM game_updates", [], |r| r.get(0))
            .unwrap();
        assert!(upd >= 5, "更新记录种子没入库（当前 {} 条）", upd);

        // ★ v4.22.0：留白补齐之后，**每一款游戏都必须真的有内容**（含 v4.27.0 新增的四款）。
        //   在此之前只有 zsx/dnf/mhxy/poe2 四款被断言 —— 于是
        //   ms / aion2 / tli 三款"只有一条『为什么这里是空的』说明"的状态
        //   可以长期存在而不触发任何告警（实测：三款各 1 条，全是 pitfall）。
        //   这不是漏填，但"没有知识层"这件事必须被机器看见，否则下一个人会以为已经补过了。
        for code in ["zsx", "dnf", "mhxy", "poe2", "ms", "tli", "aion2", "wow", "nh", "jx3", "d4", "wowf", "ro3", "lom", "bdo", "la"] {
            let g = first_game(&c, code);
            let n = list_guides(&c, g, None, None, None, None).unwrap().len();
            assert!(n > 0, "{} 一条攻略都没有 —— seed 里的 g.code 是不是写错了？", code);
            let u = list_updates(&c, g, None).unwrap().len();
            assert!(u > 0, "{} 一条更新记录都没有", code);
        }

        // ★ 铁律守卫：AI 整理的内容必须标成"待核实"，
        //   绝不允许 source_type=ai_unverified 却挂着 confidence=confirmed。
        let fake: i64 = c
            .query_row(
                "SELECT COUNT(*) FROM guide_entries \
                 WHERE source_type='ai_unverified' AND confidence<>'unconfirmed'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(fake, 0, "AI 整理的条目必须同时是 unconfirmed，不能冒充已核实");
    }

    /// ★ v4.13.0 回归守卫：基线种子与「联网核实内容」必须**同时**在库里。
    ///
    /// 踩过的坑（必须看完再改 migrate.rs 的 seed 顺序）：
    ///   核实脚本（SEED_VERIFY_* / SEED_FIX_CYCLE_*）往 `guide_entries` / `game_updates` 插行。
    ///   而 `SEED_GUIDE` / `SEED_GAME_UPDATES` 是 **is_empty 门控**的 ——
    ///   核实脚本一旦排在门控**之前**，门控就会看到"表非空"从而**静默跳过整个基线种子**。
    ///   实测后果：`guide_entries` 只剩核实脚本新增的 4 条，基线 30+ 条一条都没有，
    ///   界面一片空白且**完全不报错**。
    ///
    /// 这条守卫盯的就是"两者共存"：
    ///   · 只断言总数 → 门控被吃掉时总数变成 4，若阈值定低了可能漏过去；
    ///   · 所以**同时**断言"基线特征行在"与"核实特征行也在"。
    #[test]
    fn 基线攻略与核实内容必须同时在库_门控顺序不能被踩() {
        let c = mem();

        // ① 基线特征：seed_guides.sql 覆盖的四款游戏都得有内容
        for code in ["zsx", "dnf", "mhxy", "poe2"] {
            let g = first_game(&c, code);
            let n = list_guides(&c, g, None, None, None, None).unwrap().len();
            assert!(
                n > 0,
                "{} 一条基线攻略都没有 —— 若你刚往 guide_entries 加过插入脚本，\
                 多半是它被排到了 SEED_GUIDE 的 is_empty 门控之前，把基线种子静默吃掉了",
                code
            );
        }

        // ② 核实特征：v4.13.0 新增的「诚实空态」条目也必须真的进了库
        let empty_note: i64 = c
            .query_row(
                "SELECT COUNT(*) FROM guide_entries WHERE tags LIKE '%诚实空态%'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert!(
            empty_note >= 3,
            "「诚实空态」条目只有 {} 条（应>=3：火炬/永恒之塔2/PoE2 各一条）—— \
             核实脚本没跑，或被 is_empty 门控挡在了外面",
            empty_note
        );

        // ③ 总数：基线 + 核实内容叠在一起的量级，单独看能兜住"基线整批消失"
        let total: i64 = c
            .query_row("SELECT COUNT(*) FROM guide_entries", [], |r| r.get(0))
            .unwrap();
        assert!(
            total >= 33,
            "guide_entries 只有 {} 条 —— 基线种子约 30 条 + 核实新增 3~4 条才对。\
             若数字接近核实新增的条数（3~4），说明基线被门控跳过了",
            total
        );
    }

    /// ★ v4.22.0 回归守卫：三款留白游戏**必须真的有知识层**，而不只是"一条说明"。
    ///
    /// 为什么要单独守这一条：
    ///   v4.13.0 给 ms / tli / aion2 各留了一条 `category=pitfall` 的「为什么这里是空的」。
    ///   那是对的 —— 但它同时制造了一种**看起来很完整**的假象：
    ///   `SELECT COUNT(*) FROM guide_entries WHERE game_id=X` 返回 1，
    ///   "攻略库"页上那一栏有内容、能点开，于是没人会再去看一眼里面写了什么。
    ///   实测（2026-09-28 对真库统计）：三款都只有 1 条，且全是 pitfall ——
    ///   **没有任何一条"怎么做 / 在哪做 / 怎么变强"**。
    ///
    ///   所以这里不满足于"表非空"，而是**排除 pitfall 之后必须还有内容**。
    ///   pitfall 是"为什么空"的说明书，不是攻略本身；把两者混为一谈，
    ///   就等于让"我曾解释过为什么没数据"冒充"我有数据"。
    #[test]
    fn 留白补齐的三款游戏必须有非pitfall的知识层() {
        let c = mem();

        for code in ["ms", "tli", "aion2"] {
            let g = first_game(&c, code);
            let n: i64 = c
                .query_row(
                    "SELECT COUNT(*) FROM guide_entries WHERE game_id=?1 AND category<>'pitfall'",
                    [g],
                    |r| r.get(0),
                )
                .unwrap();
            assert!(
                n >= 3,
                "{} 的非 pitfall 攻略只有 {} 条（应>=3）—— \
                 『为什么这里是空的』不算攻略，知识层（怎么做/在哪做/怎么变强）必须真的存在。\
                 检查 scripts/seed_guides_4220.sql 是否已挂进 seed_verified_content()",
                code,
                n
            );

            // 知识层不能全靠 AI 未核实条目撑着：至少要有官方/资料站口径的硬内容
            let sourced: i64 = c
                .query_row(
                    "SELECT COUNT(*) FROM guide_entries \
                      WHERE game_id=?1 AND category<>'pitfall' \
                        AND source_type IN ('official','wiki')",
                    [g],
                    |r| r.get(0),
                )
                .unwrap();
            assert!(
                sourced >= 2,
                "{} 的非 pitfall 攻略里，官方/资料站来源只有 {} 条（应>=2）—— \
                 剩下的全是 ai_unverified 的话，等于整块知识层没有可核实的依据",
                code,
                sourced
            );
        }

        // ★ 冒险岛怀旧服的官方组队任务：模板必须真的生成出来。
        //   这一条盯的是生成器那边的静默断链 —— `cycle='unlimited'` 在
        //   DB / Rust / 前端三处早就支持，唯独 gen_task_seed.cjs 的 CYCLE_ORDER
        //   只枚举了四个周期，于是 JSON 里写了也生成不出 SQL（数据在、库里没有、界面空白）。
        let party: i64 = c
            .query_row(
                "SELECT COUNT(*) FROM task_templates \
                  WHERE cycle='unlimited' AND category='party_quest' AND archived_at IS NULL",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert!(
            party >= 2,
            "官方组队任务模板只有 {} 条（应>=2：月妙的年糕 / 第一次同行任务）。\
             检查 data/tasks/ms.json 的 cycles.unlimited，以及 gen_task_seed.cjs 的 \
             CYCLE_ORDER 是否包含 'unlimited'（少了它就会静默生成 0 行）",
            party
        );

        // ★ 这两条模板必须**一条产出都没有**：官方没公布掉落，
        //   填任何物品名都等于暗示"会掉这个"。
        let leaking: i64 = c
            .query_row(
                "SELECT COUNT(*) FROM task_templates \
                  WHERE category='party_quest' AND rewards_json NOT IN ('[]','')",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(
            leaking, 0,
            "有 {} 条组队任务的 rewards_json 非空 —— 官方未公布产出，必须留空数组，不许编造",
            leaking
        );
    }

    /// ★ v4.22.0 回归守卫：seed SQL 里的**字面量 `\n`** 必须在读取时还原成真换行。
    ///
    /// 病根在 SQLite 不解释反斜杠转义，`'第一行\n第二行'` 存进去是「反斜杠 + n」。
    /// 而 `.gl-body` 用 `white-space: pre-wrap` —— 它会老老实实把 `\n`
    /// 当两个**可见字符**渲染。43 条基线攻略的正文因此在界面上全是
    /// `…三类更清楚：\n1) 任务型…`，而且 AI 读到的摘要里也是这个形态。
    ///
    /// 这条测试同时钉三件事：
    ///   ① 数据层**仍然**存着字面量（说明修的是读取层，不是偷偷改了数据）；
    ///   ② 读取层返回的文本里**不再有**字面量 `\n`；
    ///   ③ 归一化幂等（真换行不含反斜杠，跑第二遍不变）——否则写回会把换行越改越多。
    #[test]
    fn 种子正文的字面换行必须在读取时归一化() {
        let c = mem();
        let g = first_game(&c, "zsx");

        // ① 数据层：raw SQL 查出来的 body 里必须存在字面量 `\n`
        let raw_n: i64 = c
            .query_row(
                "SELECT COUNT(*) FROM guide_entries WHERE game_id=?1 AND body LIKE '%\\n%'",
                [g],
                |r| r.get(0),
            )
            .unwrap();
        assert!(
            raw_n > 0,
            "数据层里一条含字面量 `\\n` 的正文都没有 —— 这条守卫已失去意义，\
             要么 seed 写法变了（改成真换行了），要么查询条件失效"
        );

        // ② 读取层：返回给界面/AI 的文本里不允许再有字面量 `\n`
        let rows = list_guides(&c, g, None, None, None, None).unwrap();
        assert!(
            !rows.iter().any(|r| r.body.contains("\\n")),
            "仍有条目返回了字面量 `\\n` —— 界面会把它当两个可见字符渲染（白底黑字写着 \\n）"
        );
        let with_nl = rows
            .iter()
            .find(|r| r.body.contains('\n'))
            .expect("没有任何一条攻略正文含真换行 —— 归一化根本没生效");
        assert!(
            !with_nl.body.contains("\\t"),
            "`\\t` 同样需要归一化，否则 tab 会以字面量形态显示"
        );

        // ③ 幂等：把已归一化的文本再归一化一次，必须一字不变
        assert_eq!(
            unescape_seed_text(with_nl.body.clone()),
            with_nl.body,
            "归一化不幂等 —— 写回时会把换行越改越多"
        );
    }

    #[test]
    fn 摘要绝不包含疑似密钥字段名() {
        // ★ 安全回归：digest 的文字会被拼进 AI 提示词，
        //   它只能包含攻略内容，不能带上任何凭证字段。
        let c = mem();
        let g = first_game(&c, "zsx");
        let d = digest(&c, g, 100).unwrap();
        for bad in ["api_key", "authorization", "Bearer", "sk-"] {
            assert!(!d.contains(bad), "摘要里出现了不该有的字样 `{}`", bad);
        }
    }

    /// ★ LIMIT 守卫：攻略列表与版本更新列表的上限都不能被顺手删掉。
    ///
    /// 两条查询各自插入「上限 + 5」行再查，断言返回行数恰好等于上限。
    /// 删掉任一 LIMIT 都会返回「上限 + 5」，测试立刻红。
    /// ⚠️ 必须用 game_id 过滤后的行数断言：库里还有 seed 带来的其它游戏数据。
    #[test]
    fn 攻略与更新列表都有返回上限() {
        let c = mem();
        let g = first_game(&c, "zsx");

        // ① 攻略条目：GUIDE_LIST_LIMIT
        let gn = GUIDE_LIST_LIMIT + 5;
        for i in 0..gn {
            c.execute(
                "INSERT INTO guide_entries
                     (game_id, category, title, source_type, confidence, sort_order, created_at, updated_at)
                 VALUES (?1, 'method', ?2, 'community', 'confirmed', 0, ?3, ?3)",
                params![g, format!("限流测试攻略 {}", i), 1_700_000_000_000i64 + i],
            )
            .unwrap();
        }
        let rows = list_guides(&c, g, None, None, None, None).unwrap();
        assert_eq!(
            rows.len() as i64, GUIDE_LIST_LIMIT,
            "该游戏插了 {} 条攻略、返回 {} 条 —— LIMIT {} 是不是被删了？",
            gn, rows.len(), GUIDE_LIST_LIMIT
        );

        // ② 版本更新：UPDATE_LIST_LIMIT
        let un = UPDATE_LIST_LIMIT + 5;
        for i in 0..un {
            c.execute(
                "INSERT INTO game_updates
                     (game_id, title, source_type, confidence, announced_at, recorded_at)
                 VALUES (?1, ?2, 'official', 'confirmed', ?3, ?3)",
                params![g, format!("限流测试更新 {}", i), 1_700_000_000_000i64 + i],
            )
            .unwrap();
        }
        let ups = list_updates(&c, g, None).unwrap();
        assert_eq!(
            ups.len() as i64, UPDATE_LIST_LIMIT,
            "该游戏插了 {} 条更新、返回 {} 条 —— LIMIT {} 是不是被删了？",
            un, ups.len(), UPDATE_LIST_LIMIT
        );
    }

    /// ★ v4.49.2 **本次修复的核心守卫**：统计数字必须是**真实总数**，不是列表长度。
    ///
    /// 改之前 `stats()` 是数列表长度得到的，而 `list_guides` / `list_updates`
    /// **自带 `LIMIT` 300 / 200**，于是界面顶部那行「条目总数」超过上限以后
    /// 永远显示 300 —— 字段名叫总数，数出来的却是上限。
    /// 同时`核实率 = confirmed / total` 的分母也跟着错。
    ///
    /// **这条在旧实现下必然失败**：插 305 条只会数出 300。
    #[test]
    fn 统计总数不受列表上限影响() {
        let c = mem();
        let g = first_game(&c, "zsx");

        // ★ seed 可能已经给 zsx 带了攻略/更新 —— 先取基线、用**差值**断言，
        //   不要假定这张表是空的（本项目单测反复踩过的老坑）。
        let base = stats(&c, g).unwrap();

        let gt = GUIDE_LIST_LIMIT + 5; // 305
        for i in 0..gt {
            // 只让前 3 条 confirmed，其余 unconfirmed —— 顺便验证分档计数也走真值
            let conf = if i < 3 { "confirmed" } else { "unconfirmed" };
            c.execute(
                "INSERT INTO guide_entries
                     (game_id, category, title, source_type, confidence, sort_order, created_at, updated_at)
                 VALUES (?1, 'method', ?2, 'community', ?3, 0, ?4, ?4)",
                params![g, format!("统计口径测试 {}", i), conf, 1_700_000_000_000i64 + i],
            )
            .unwrap();
        }
        let ut = UPDATE_LIST_LIMIT + 5; // 205
        for i in 0..ut {
            c.execute(
                "INSERT INTO game_updates
                     (game_id, title, source_type, confidence, announced_at, recorded_at)
                 VALUES (?1, ?2, 'official', 'confirmed', ?3, ?3)",
                params![g, format!("统计口径测试更新 {}", i), 1_700_000_000_000i64 + i],
            )
            .unwrap();
        }

        let st = stats(&c, g).unwrap();
        assert_eq!(
            st.total,
            base.total + gt,
            "库里共 {} 条攻略（基线 {} + 新插 {}），`条目总数` 必须报全 —— \
             报成不超过 {} 就是拿列表上限冒充总数",
            base.total + gt,
            base.total,
            gt,
            GUIDE_LIST_LIMIT
        );
        assert_eq!(
            st.confirmed,
            base.confirmed + 3,
            "分档计数也要走真值，不许被列表上限截掉"
        );
        assert_eq!(
            st.unverified,
            base.unverified + gt - 3,
            "未核实数同样必须是真值"
        );
        assert_eq!(
            st.updates,
            base.updates + ut,
            "更新记录也必须报全（旧实现会卡在列表上限 {}）",
            UPDATE_LIST_LIMIT
        );
        assert_eq!(
            st.list_limit, GUIDE_LIST_LIMIT,
            "同时要把列表上限如实带出去 —— 前端据此说明「列表只列出一部分」"
        );

        // 顺带钉死：列表本身**仍然**应该有上限（渲染需要），两者解耦而不是把 LIMIT 删掉
        assert_eq!(
            list_guides(&c, g, None, None, None, None).unwrap().len() as i64,
            GUIDE_LIST_LIMIT,
            "列表该有的上限不能被删掉 —— 我们要的是「统计真、列表有界」，不是「都变无限」"
        );
    }
}
