// 个人待办（M-E4 / G1）纯逻辑层
//
// 与排班引擎（core/schedule.rs）**互补、不合并**：
//   排班管的是「游戏里的周期任务」——节奏由官方周期重置规则决定，改不了；
//   这里管的是「人自己的事」——交电费、换绑、续费、卖装备、请假，没有游戏周期、不随版本重置。
//   合并会让排班表里混进一堆没有 game_id 的孤儿行，两条清单互相污染。
//
// 诚实线（与全项目一致）：
//   · 标题为空 / 超长 / 日期不是合法日期 / 优先级不认识 / game_id 指向不存在的游戏
//     → 一律**报错**，绝不静默入库成一条怪数据。
//   · 列表查不到就是空，不做任何"补几条示例"的填充（填充 = 界面在说谎）。
//
// 不依赖 Tauri、不碰文件系统，只吃 &Connection。

use rusqlite::Connection;
use serde::Serialize;
use std::time::{SystemTime, UNIX_EPOCH};

/// 允许出现的优先级。**唯一真源**：前端下拉与后端校验都读它，避免两边枚举漂移。
pub const PRIORITIES: &[&str] = &["high", "normal", "low"];
/// 允许出现的状态：只有开/完成两态（不做 archived，理由见迁移脚本）。
pub const STATUSES: &[&str] = &["open", "done"];

/// 标题字数上限。待办是短清单，超过这个长度说明该进「攻略/备注」而不是待办。
pub const TITLE_MAX: usize = 200;
/// 备注上限。
pub const NOTE_MAX: usize = 2000;

/// 默认分页上限。待办是一张**人手动维护的小清单**（通常几十条），
/// 没有上限时全表 ORDER BY + 一次查空会让列表页随着使用越来越慢。
const LIST_LIMIT: i64 = 500;

#[derive(Debug, Clone, Serialize)]
pub struct TodoItem {
    pub id: i64,
    pub title: String,
    pub note: Option<String>,
    pub game_id: Option<i64>,
    pub game_name: Option<String>,
    /// 'YYYY-MM-DD' 或 null
    pub due_date: Option<String>,
    /// high | normal | low
    pub priority: String,
    /// open | done
    pub status: String,
    pub created_at: i64,
    pub done_at: Option<i64>,
}

// ---------------------------------------------------------------- 校验

/// 日期必须是真日历上的 'YYYY-MM-DD'。
///
/// ★ 用正则还不够：**2026-02-31 也能过正则**（`\d{4}-\d{2}-\d{2}` 只数位数）。
///   这种"看起来像日期"的串进库，界面会显示一个根本不存在的日子，
///   排序时还会把别的待办挤下去 —— 属于典型的静默假数据。
///   所以先形状校验、再让 chrono 说它到底是不是个合法日期。
pub fn validate_due_date(s: &str) -> Result<(), String> {
    if s.len() != 10 || s.as_bytes()[4] != b'-' || s.as_bytes()[7] != b'-' {
        return Err(format!(
            "截止日期必须是 YYYY-MM-DD 格式，收到：{}（示例：2026-10-08）",
            s
        ));
    }
    let (y, m, d) = (
        &s[0..4], &s[5..7], &s[8..10],
    );
    let (y, m, d) = (
        y.parse::<i32>().map_err(|_| format!("日期年份解析失败：{}", s))?,
        m.parse::<u32>().map_err(|_| format!("日期月份解析失败：{}", s))?,
        d.parse::<u32>().map_err(|_| format!("日期日解析失败：{}", s))?,
    );
    chrono::NaiveDate::from_ymd_opt(y, m, d).map(|_| ()).ok_or_else(|| {
        format!("{} 不是真实存在的日期（2 月只有 28/29 天，月份只有 1–12 月）", s)
    })
}

fn validate_priority(p: &Option<String>) -> Result<(), String> {
    match p {
        None => Ok(()), // 没传 = 用 DEFAULT 'normal'
        Some(s) if s.trim().is_empty() => Ok(()), // 传了空串也当没传，别让用户被一个空字符串判错
        Some(s) if PRIORITIES.contains(&s.as_str()) => Ok(()),
        Some(s) => Err(format!(
            "优先级 {} 不认识，只能是 {} 之一",
            s,
            PRIORITIES.join(" / ")
        )),
    }
}

fn validate_status(s: &str) -> Result<(), String> {
    if STATUSES.contains(&s) {
        Ok(())
    } else {
        Err(format!("状态 {} 不认识，只能是 {} 之一", s, STATUSES.join(" / ")))
    }
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

// ---------------------------------------------------------------- 查询

fn map_row(r: &rusqlite::Row) -> Result<TodoItem, rusqlite::Error> {
    Ok(TodoItem {
        id: r.get(0)?,
        title: r.get(1)?,
        note: r.get(2)?,
        game_id: r.get(3)?,
        game_name: r.get(4)?,
        due_date: r.get(5)?,
        priority: r.get(6)?,
        status: r.get(7)?,
        created_at: r.get(8)?,
        done_at: r.get(9)?,
    })
}

/// 按到期日升序排序的 SQL 片段。
///
/// ★ `(due_date IS NULL)` 这个技巧：null 参与比较恒为 null（falsy），
///   所以「有到期日的排前面、没到期日的排后面」必须用 `IS NULL` 显式写，
///   直接 `ORDER BY due_date ASC` 会把**没填日期的（null）排在最后其实也不对**——
///   写成 `ORDER BY due_date IS NULL ASC, due_date ASC` 才是「先按有无分组、组内按日期升序」。
// ★ ORDER BY 里的每一列都必须带表别名前缀：
//   `LEFT JOIN games` 之后**两张表都有 id**（personal_todo.id 与 games.id），
//   裸写 `id ASC` 是 ambiguous column name，SQLite 直接报错、整条列表挂掉。
//   优先级同理要写 t.priority（games 表没这列，但同一个 SQL 片段统一加前缀更不容易出错）。
const ORDER_SQL: &str = "ORDER BY (t.status = 'open') DESC,
             CASE t.priority WHEN 'high' THEN 0 WHEN 'normal' THEN 1 WHEN 'low' THEN 2 ELSE 3 END ASC,
             t.due_date IS NULL ASC, t.due_date ASC, t.id ASC";

/// 列出待办。
///
/// - `game_id` = Some 时只看某一款游戏（null 游戏名的生活类待办**不会被漏掉**：
///   这里不能用 INNER JOIN， INNER JOIN 会把 game_id 为空的行整条吃掉，
///   "我明明记了条待办却不见了" 就是这么来的）。
/// - `show_done` = false 时只看未完成的（默认）。
pub fn list(conn: &Connection, game_id: Option<i64>, show_done: bool) -> Result<Vec<TodoItem>, String> {
    let mut sql = String::from(
        "SELECT t.id, t.title, t.note, t.game_id, g.name_cn, t.due_date, t.priority, t.status,
                t.created_at, t.done_at
           FROM personal_todo t
           LEFT JOIN games g ON g.id = t.game_id
          WHERE 1 = 1",
    );
    if !show_done {
        sql.push_str(" AND t.status = 'open'");
    }
    if let Some(gid) = game_id {
        sql.push_str(" AND (t.game_id = ");
        sql.push_str(&gid.to_string());
        sql.push_str(" OR t.game_id IS NULL)");
    }
    sql.push_str("\n          ");
    sql.push_str(ORDER_SQL);
    sql.push_str(&format!(" LIMIT {}", LIST_LIMIT));

    let mut stmt = conn.prepare(&sql).map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([], map_row)
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;
    Ok(rows)
}

/// 今日到期条数与已逾期条数，给界面顶部两个角标用。
///
/// 返回 `(today, overdue)`：
/// - `today` = 今天到期（due_date **等于** 今天）
/// - `overdue` = 今天**之前**就该办完的（due_date **小于** 今天；同一天的不算逾期）
///
/// ★ 这两个口径曾经写错过：把逾期写成 `due_date <= today`，于是"今天到期"的条目
///   同时被算进逾期，界面会出现「今天到期 1 · 已逾期 1」这种自相矛盾的数字。
///   今天到的**不算**逾期，逾期就是"早该办完还没办"。
pub fn due_soon_count(conn: &Connection, today: &str) -> Result<(usize, usize), String> {
    let today_n: usize = conn
        .query_row(
            "SELECT COUNT(*) FROM personal_todo
              WHERE status = 'open' AND due_date = ?1",
            rusqlite::params![today],
            |r| r.get(0),
        )
        .map_err(|e| e.to_string())?;
    let overdue: usize = conn
        .query_row(
            "SELECT COUNT(*) FROM personal_todo
              WHERE status = 'open' AND due_date IS NOT NULL AND due_date < ?1",
            rusqlite::params![today],
            |r| r.get(0),
        )
        .map_err(|e| e.to_string())?;
    Ok((today_n, overdue))
}

// ---------------------------------------------------------------- 写入

/// 新增待办。返回带游戏名的完整行（前端插入列表不用再查一次）。
pub fn add(
    conn: &Connection,
    title: &str,
    note: Option<&str>,
    game_id: Option<i64>,
    due_date: Option<&str>,
    priority: Option<String>,
) -> Result<TodoItem, String> {
    let title = title.trim();
    if title.is_empty() {
        return Err("待办标题不能为空（写点什么，哪怕就三个字）".into());
    }
    if title.chars().count() > TITLE_MAX {
        return Err(format!(
            "待办标题最多 {} 个字，现在有 {} 个",
            TITLE_MAX,
            title.chars().count()
        ));
    }
    validate_priority(&priority)?;
    if let Some(d) = due_date {
        if !d.trim().is_empty() {
            validate_due_date(d.trim())?;
        }
    }
    if let Some(n) = note {
        if n.chars().count() > NOTE_MAX {
            return Err(format!(
                "备注最多 {} 个字，现在有 {} 个",
                NOTE_MAX,
                n.chars().count()
            ));
        }
    }
    // ★ game_id 必须真存在：指向不存在的游戏 = 界面会显示一个查不到的游戏名，
    //   属于典型的界面在说谎。这里直接拦下。
    if let Some(gid) = game_id {
        let n: i64 = conn
            .query_row("SELECT COUNT(*) FROM games WHERE id = ?1", rusqlite::params![gid], |r| {
                r.get(0)
            })
            .map_err(|e| e.to_string())?;
        if n == 0 {
            return Err(format!("游戏 id {} 不存在，待办必须挂在真实存在的游戏上", gid));
        }
    }

    let ts = now_ms();
    {
        // ★ 所有 prepare 都先把 rusqlite 的错误转成 String：
        //   本函数是 Result<_, String>，函数里的 `?` 不做 From 转换，直接 `?` 编译不过
        //   （rusqlite::Error 没实现 Into<String>）。
        let mut stmt = conn.prepare(
            "INSERT INTO personal_todo (title, note, game_id, due_date, priority, status, created_at, done_at)
             VALUES (?1, ?2, ?3, ?4, ?5, 'open', ?6, NULL)",
        )
        .map_err(|e| e.to_string())?;
        stmt.execute(rusqlite::params![
            title,
            note.map(|s| s.trim()).filter(|s| !s.is_empty()),
            game_id,
            due_date.map(|s| s.trim()).filter(|s| !s.is_empty()),
            priority.unwrap_or_else(|| "normal".to_string()),
            ts,
        ])
        .map_err(|e| e.to_string())?;
    }
    let id = last_insert_id(conn)?;
    get(conn, id)?.ok_or_else(|| format!("刚写入的待办 {} 查不回来（写入疑似没提交）", id))
}

fn last_insert_id(conn: &Connection) -> Result<i64, String> {
    conn.query_row("SELECT last_insert_rowid()", [], |r| r.get(0))
        .map_err(|e| e.to_string())
}

/// 按 id 取一条（含游戏名）。
pub fn get(conn: &Connection, id: i64) -> Result<Option<TodoItem>, String> {
    let sql = "SELECT t.id, t.title, t.note, t.game_id, g.name_cn, t.due_date, t.priority, t.status,
                      t.created_at, t.done_at
                 FROM personal_todo t
                 LEFT JOIN games g ON g.id = t.game_id
                WHERE t.id = ?1";
    let mut stmt = conn.prepare(sql).map_err(|e| e.to_string())?;
    let mut rows = stmt
        .query_map(rusqlite::params![id], map_row)
        .map_err(|e| e.to_string())?;
    match rows.next() {
        Some(r) => Ok(Some(r.map_err(|e| e.to_string())?)),
        None => Ok(None),
    }
}

/// 标记完成 / 重开。`done` = None 表示取反（前端 checkbox 常见用法）。
pub fn set_done(conn: &Connection, id: i64, done: Option<bool>) -> Result<TodoItem, String> {
    let cur = get(conn, id)?;
    let item = cur.ok_or_else(|| format!("待办 {} 不存在（可能已被删除）", id))?;
    let want = done.unwrap_or(item.status != "done");
    let status = if want { "done" } else { "open" };
    validate_status(status)?;
    let ts = now_ms();
    // ★ 重开必须是 **NULL** 而不是 0：
    //   0 是个合法的时间戳（1970），`done_at = Some(0)` 会让界面认为"1970 年就完成了"，
    //   而且和"从没完成过"这两种状态在 UI 上分不开。
    conn.execute(
        "UPDATE personal_todo SET status = ?2, done_at = ?3 WHERE id = ?1",
        rusqlite::params![id, status, if want { Some(ts) } else { None::<i64> }],
    )
    .map_err(|e| e.to_string())?;
    get(conn, id)?.ok_or_else(|| "更新后查不回来".to_string())
}

/// 删除一条。返回结果，让前端能确认"确实删了"。
pub fn remove(conn: &Connection, id: i64) -> Result<bool, String> {
    let n = conn
        .execute("DELETE FROM personal_todo WHERE id = ?1", rusqlite::params![id])
        .map_err(|e| e.to_string())?;
    Ok(n > 0)
}

/// 清空已完成。返回删掉几条，0 条就是 0 条（不许假装删了）。
pub fn clear_done(conn: &Connection) -> Result<usize, String> {
    let n = conn
        .execute("DELETE FROM personal_todo WHERE status = 'done'", [])
        .map_err(|e| e.to_string())?;
    Ok(n)
}

// ---------------------------------------------------------------- 单测

#[cfg(test)]
mod tests {
    use super::*;
    use rusqlite::Connection;

    fn fresh() -> Connection {
        let c = Connection::open_in_memory().unwrap();
        c.execute(
            "CREATE TABLE personal_todo (
                 id INTEGER PRIMARY KEY AUTOINCREMENT, title TEXT NOT NULL, note TEXT,
                 game_id INTEGER, due_date TEXT, priority TEXT NOT NULL DEFAULT 'normal',
                 status TEXT NOT NULL DEFAULT 'open', created_at INTEGER NOT NULL, done_at INTEGER)",
            [],
        )
        .unwrap();
        c.execute(
            "CREATE TABLE games (id INTEGER PRIMARY KEY AUTOINCREMENT, uuid TEXT UNIQUE NOT NULL,
                 code TEXT UNIQUE NOT NULL, name_cn TEXT NOT NULL, vendor TEXT,
                 risk_level TEXT NOT NULL DEFAULT 'medium', base_currency TEXT, policy_note TEXT,
                 created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL)",
            [],
        )
        .unwrap();
        c.execute(
            "INSERT INTO games (uuid, code, name_cn, created_at, updated_at)
             VALUES ('g1','dnf','地下城与勇士',0,0)",
            [],
        )
        .unwrap();
        c.execute(
            "INSERT INTO personal_todo (title, note, game_id, due_date, priority, status, created_at, done_at)
             VALUES ('交电费', NULL, NULL, '2026-10-08', 'normal', 'open', 1, NULL)",
            [],
        )
        .unwrap();
        c.execute(
            "INSERT INTO personal_todo (title, note, game_id, due_date, priority, status, created_at, done_at)
             VALUES ('卖装备', NULL, 1, '2026-10-02', 'high', 'open', 2, NULL),
                    ('换绑手机', NULL, NULL, NULL, 'low', 'open', 3, NULL)",
            [],
        )
        .unwrap();
        c
    }

    #[test]
    fn 列表默认只给未完成的并按优先级与到期日排() {
        let c = fresh();
        let rows = list(&c, None, false).unwrap();
        let titles: Vec<_> = rows.iter().map(|r| r.title.as_str()).collect();
        // 排序键是「高→中→低」优先，其次才是到期日，最后才是没填日期的垫底：
        // 卖装备(high, 10-02) → 交电费(normal, 10-08) → 换绑手机(low, 没日期)
        // ⚠️ 别写成「先按日期排」：那样优先级就成了摆设，用户勾高优项得翻到底。
        assert_eq!(titles, vec!["卖装备", "交电费", "换绑手机"]);
        assert_eq!(rows[0].priority, "high");
        assert_eq!(rows[0].due_date.as_deref(), Some("2026-10-02"));
        assert_eq!(rows[2].due_date, None, "没填日期的必须垫底，不能混在有日期的里头");
    }

    #[test]
    fn 列表带游戏过滤时不能把生活类待办吃() {
        let c = fresh();
        let rows = list(&c, Some(1), false).unwrap();
        let titles: Vec<_> = rows.iter().map(|r| r.title.as_str()).collect();
        // 挂 DNF 的「卖装备」+ 没挂游戏的「换绑手机 / 交电费」都还在
        assert_eq!(titles.len(), 3, "INNER JOIN 会把 game_id 为空的行整条吃掉");
    }

    #[test]
    fn 列表会带上游戏中文名() {
        let c = fresh();
        let rows = list(&c, Some(1), false).unwrap();
        let dnf = rows.iter().find(|r| r.title == "卖装备").unwrap();
        assert_eq!(dnf.game_name.as_deref(), Some("地下城与勇士"));
        assert_eq!(dnf.game_id, Some(1));
    }

    #[test]
    fn 完成后再列就不该出现() {
        let c = fresh();
        assert!(set_done(&c, 2, Some(true)).unwrap().status == "done");
        let rows = list(&c, None, false).unwrap();
        assert!(!rows.iter().any(|r| r.id == 2));
        let all = list(&c, None, true).unwrap();
        assert!(all.iter().any(|r| r.id == 2));
    }

    #[test]
    fn 完成与重开会写入对应的时间戳() {
        let c = fresh();
        let d = set_done(&c, 2, None).unwrap();
        assert_eq!(d.status, "done");
        assert!(d.done_at.is_some(), "完成时必须记下完成时间");
        let o = set_done(&c, 2, None).unwrap();
        assert_eq!(o.status, "open");
        assert!(o.done_at.is_none(), "重开时必须把完成时间清掉，否则界面显示两个时间");
    }

    #[test]
    fn 空标题与超长标题都会被拦下() {
        let c = fresh();
        assert!(add(&c, "   ", None, None, None, None).is_err());
        let long = "x".repeat(TITLE_MAX + 1);
        assert!(add(&c, &long, None, None, None, None).is_err());
        assert_eq!(list(&c, None, true).unwrap().len(), 3, "被拦下的不该写进库");
    }

    #[test]
    fn 非法优先级直接报错不入库() {
        let c = fresh();
        assert!(add(&c, "测试", None, None, None, Some("紧急".into())).is_err());
        assert!(add(&c, "测试", None, None, None, Some("URGENT".into())).is_err());
        assert_eq!(list(&c, None, true).unwrap().len(), 3);
    }

    #[test]
    fn 日期只认真实存在的那一天() {
        let c = fresh();
        assert!(validate_due_date("2026-02-31").is_err(), "2 月 31 号不存在");
        assert!(validate_due_date("2026-13-01").is_err(), "没有 13 月");
        assert!(validate_due_date("2026-00-10").is_err(), "没有 0 月");
        assert!(validate_due_date("2026-10-32").is_err(), "没有 32 号");
        assert!(validate_due_date("2026-1-1").is_err(), "必须补零成 YYYY-MM-DD");
        assert!(validate_due_date("2026/10/08").is_err());
        assert!(validate_due_date("26-10-08").is_err());
        assert!(validate_due_date("").is_err());
        assert!(validate_due_date("2024-02-29").is_ok(), "2024 是闰年，2 月 29 号存在");
        assert!(validate_due_date("2026-02-29").is_err(), "2026 不是闰年");
        assert!(validate_due_date("2026-10-08").is_ok());
    }

    #[test]
    fn 不存在的游戏不许挂待办() {
        let c = fresh();
        assert!(add(&c, "测试", None, Some(999), None, None).is_err());
        assert_eq!(list(&c, None, true).unwrap().len(), 3);
    }

    #[test]
    fn 删除与清已完成都如实返回条数() {
        let c = fresh();
        assert!(!remove(&c, 9999).unwrap(), "删不存在的该返回 false");
        assert!(remove(&c, 1).unwrap());
        assert_eq!(list(&c, None, true).unwrap().len(), 2);
        assert!(set_done(&c, 2, Some(true)).is_ok());
        assert_eq!(clear_done(&c).unwrap(), 1);
        assert_eq!(clear_done(&c).unwrap(), 0, "已经清干净了就该老实说 0");
    }

    #[test]
    fn 今日与逾期计数口径() {
        let c = fresh();
        // fresh() 里有：2026-10-08 交电费（未到期）、2026-10-02 卖装备（逾期）、无日期换绑
        let (today_n, overdue_n) = due_soon_count(&c, "2026-10-08").unwrap();
        assert_eq!(today_n, 1, "今天到期的算 1 条");
        assert_eq!(overdue_n, 1, "其中 1 条是昨天及以前就该办的（逾期）");
        // 挪到明天看：原来"今天到期"的那条变成逾期 2 条（10-08 与 10-02），今天 0 条
        let (t2, o2) = due_soon_count(&c, "2026-10-09").unwrap();
        assert_eq!((t2, o2), (0, 2), "过了今天，这条就算逾期了；且逾期不会再重复算进今天");
        // 今天的和逾期的不能互相拆台：2026-10-08 这天，10-08 该算"今天"而不是"逾期"
        let (t3, o3) = due_soon_count(&c, "2026-10-08").unwrap();
        assert_eq!((t3, o3), (1, 1));
    }
}
