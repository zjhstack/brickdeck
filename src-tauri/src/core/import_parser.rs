// T-TASK-xx Phase 2 导入式自动打卡（解析层）
//
// 场景：用户从游戏里把"角色 + 今天刷了哪些任务"导出成一坨文本，
//       贴进来 → 解析成「角色 × 任务」的预览 → 点一次确认才落库。
//
// ⚠️ 本模块**只解析、只预览，绝不写库**。落库由父层调 record_completion_batch。
//    BrickDeck 是只读决策支持工具，不探测游戏、不替用户判断任务做没做。
//
// ★ 设计哲学（与 bulk_import.rs 一致）：
//   - 容忍脏输入：分隔符乱七八糟、偶尔多几个空格都能吃下；
//   - 给用户确认后再落库，绝不静默写入；
//   - 解析不出的角色/任务/整行，原样返回，让用户自己改；
//   - 幂等由 record_batch 的 `skipped` 兜底，解析层不做"是否已打卡"的去重判断。
//
// ★ 支持的输入格式（三种都要命中）：
//   1) 角色名<分隔符>任务1,任务2   （分隔符可为 Tab/空格/全角空格/|/:/： 混合，任务间用 , / 、 等）
//   2) 角色名: 任务1 / 任务2
//   3) 纯角色名一行             → 展开成"该角色当日全部任务"（最常见粘贴场景）
//
// ★ 边界：只支持有任务模板的游戏（诛仙世界/DNF/梦幻西游/PoE2）。
//   冒险岛、永恒之塔2、火炬之光暂不支持——前端在无模板时禁用导入即可，
//   解析层无需感知具体游戏，它只看"这个游戏 + 这个 cycle 下有没有模板"。

use std::collections::{HashMap, HashSet};

use rusqlite::{Connection, params};

/// 预览结果（前端照单展示，不做任何二次加工）
#[derive(Debug, Clone, serde::Serialize)]
pub struct CheckinImportPreview {
    /// 命中（角色 × 任务）的全部条目，等用户确认后逐个落库
    pub matched: Vec<MatchedTarget>,
    /// 解析出角色名、但库里找不到对应角色（原样返回，让用户自己改）
    pub unknown_characters: Vec<String>,
    /// 解析出任务名、但库里找不到对应模板（原样返回）
    pub unknown_tasks: Vec<String>,
    /// 彻底解析不出结构的行（原样返回，让用户自己改）
    pub skipped_lines: Vec<String>,
    /// 非空行总数（用于界面"共解析 N 行"）
    pub total_lines: usize,
}

/// 一条命中：某个角色的某个任务，可直接交给 record_completion_batch
#[derive(Debug, Clone, serde::Serialize)]
pub struct MatchedTarget {
    pub template_id: i64,
    pub account_id: i64,
    pub character_id: i64,
    pub character_name: String,
    pub task_name: String,
}

/// 角色名 / 任务名的归一化：
///   trim → 转小写（大小写不敏感）→ 去「丷」→ 去全角空格 → 折叠所有空白。
/// 这样"角色乙"与"角色乙"、"DNF　日常"与"dnf 日常"都能对上。
fn normalize(s: &str) -> String {
    s.trim()
        .to_lowercase()
        .replace('\u{4e37}', "") // 丷
        .replace('\u{3000}', " ")
        .split_whitespace()
        .collect::<Vec<&str>>()
        .join(" ")
}

/// 角色名 ↔ 任务串 之间的分隔符（第一个命中即切）
fn is_char_task_sep(c: char) -> bool {
    matches!(c, ':' | '：' | '|' | '\t' | '\u{3000}' | ' ')
}

/// 任务串内部的任务分隔符
fn is_task_sep(c: char) -> bool {
    matches!(
        c,
        ',' | '，' | '/' | '、' | '|' | '；' | ';' | '\t' | '\u{3000}' | ' '
    )
}

/// 从一行里切出 (角色名, 任务串)。找不到分隔符 → None。
///
/// ⚠️ 必须用 `char_indices()` —— 它给的是**字节**下标；`chars().enumerate()` 给的是**字符**下标，
///    两者只在纯 ASCII 下相等。中文一个字占 3 字节，"白银区:任务" 里 `:` 的字符下标是 4、
///    字节下标是 12，拿字符下标去切片会切在汉字中间 →
///    `byte index 4 is not a char boundary` panic（真实中文输入必崩，测试里就炸了 5 条）。
///    同理跳过分隔符要用 `len_utf8()` 而不是 `+ 1`：全角空格 `\u{3000}` 占 3 字节。
fn split_char_task(raw: &str) -> Option<(String, String)> {
    let (byte_idx, sep) = raw.char_indices().find(|(_, c)| is_char_task_sep(*c))?;
    let name = raw[..byte_idx].trim().to_string();
    let rest = raw[byte_idx + sep.len_utf8()..].trim().to_string();
    if name.is_empty() {
        return None; // 只有一个分隔符 / 前面是空的 → 解析不出结构
    }
    Some((name, rest))
}

/// 把任务串拆成多个任务 token（已 trim，去空）
fn split_tasks(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    for seg in s.split(is_task_sep) {
        let t = seg.trim().to_string();
        if !t.is_empty() {
            out.push(t);
        }
    }
    out
}

/// 预览：把导出文本解析成「角色 × 任务」候选，**纯查询，绝不写库**。
///
/// `game_id` 限定角色与模板的归属；`cycle` 进一步把模板收窄到当前周期。
pub fn preview(
    conn: &Connection,
    game_id: i64,
    cycle: &str,
    text: &str,
) -> rusqlite::Result<CheckinImportPreview> {
    // 1) 该游戏下的全部角色（JOIN accounts 限定 game_id），建 归一化名 → 角色 索引
    let mut char_stmt = conn.prepare(
        "SELECT c.id, c.name, a.id
           FROM characters c
           JOIN accounts a ON a.id = c.account_id
          WHERE a.game_id = ?1",
    )?;
    let char_rows = char_stmt.query_map([game_id], |r| {
        Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)?))
    })?;
    // 归一化名 → (角色id, 账号id, 原始名)。重名只保留第一个。
    let mut char_map: HashMap<String, (i64, i64, String)> = HashMap::new();
    for row in char_rows {
        let (cid, cname, aid) = row?;
        let key = normalize(&cname);
        if !key.is_empty() && !char_map.contains_key(&key) {
            char_map.insert(key, (cid, aid, cname));
        }
    }

    // 2) 该游戏 + 该 cycle 的全部任务模板，建 归一化名/code → template_id 索引
    let mut tpl_stmt = conn.prepare(
        "SELECT id, name, task_code
           FROM task_templates
          WHERE game_id = ?1 AND cycle = ?2 AND archived_at IS NULL",
    )?;
    let tpl_rows = tpl_stmt.query_map(params![game_id, cycle], |r| {
        Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?))
    })?;
    let mut tpl_by_name: HashMap<String, i64> = HashMap::new();
    let mut tpl_by_code: HashMap<String, i64> = HashMap::new();
    // (template_id, 展示名) —— 展开"全部任务"与回查展示名用
    let mut templates: Vec<(i64, String)> = Vec::new();
    for row in tpl_rows {
        let (id, name, code) = row?;
        let nn = normalize(&name);
        if !nn.is_empty() {
            tpl_by_name.insert(nn, id);
        }
        let nc = normalize(&code);
        if !nc.is_empty() {
            tpl_by_code.insert(nc, id);
        }
        templates.push((id, name));
    }

    let mut matched: Vec<MatchedTarget> = Vec::new();
    let mut unknown_characters: Vec<String> = Vec::new();
    let mut unknown_tasks: Vec<String> = Vec::new();
    let mut skipped_lines: Vec<String> = Vec::new();
    let mut total_lines = 0usize;
    // 去重：unknown 列表原样返回但别刷一堆重复
    let mut seen_unk_ch: HashSet<String> = HashSet::new();
    let mut seen_unk_tk: HashSet<String> = HashSet::new();

    // 给某角色展开"当日全部任务"的闭包（format 3 / 空任务串用）
    let expand_all = |cid: i64, aid: i64, cname: &str, matched: &mut Vec<MatchedTarget>| {
        for (tid, tname) in &templates {
            matched.push(MatchedTarget {
                template_id: *tid,
                account_id: aid,
                character_id: cid,
                character_name: cname.to_string(),
                task_name: tname.clone(),
            });
        }
    };

    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() {
            continue;
        }
        total_lines += 1;

        // ── Pass 1：整行就是角色名（format 3 纯角色名一行）→ 展开全部任务
        let whole = normalize(line);
        if let Some((cid, aid, cname)) = char_map.get(&whole) {
            expand_all(*cid, *aid, cname, &mut matched);
            continue;
        }

        // ── Pass 2：切出 角色名 + 任务串
        match split_char_task(line) {
            None => {
                // 没分隔符、整行又不是角色名 → 彻底解析不出结构
                skipped_lines.push(line.to_string());
            }
            Some((name, rest)) => {
                let nkey = normalize(&name);
                match char_map.get(&nkey) {
                    None => {
                        // 角色名没找到：原样返回，仍顺手报告未知任务（若有）
                        if seen_unk_ch.insert(name.clone()) {
                            unknown_characters.push(name.clone());
                        }
                    }
                    Some((cid, aid, cname)) => {
                        let tasks = split_tasks(&rest);
                        if tasks.is_empty() {
                            // 角色已知但没给具体任务 → 展开全部
                            expand_all(*cid, *aid, cname, &mut matched);
                        } else {
                            for t in &tasks {
                                let tk = normalize(t);
                                let tpl = tpl_by_name.get(&tk).or_else(|| tpl_by_code.get(&tk));
                                match tpl {
                                    Some(tid) => {
                                        let disp = templates
                                            .iter()
                                            .find(|(i, _)| *i == *tid)
                                            .map(|(_, n)| n.clone())
                                            .unwrap_or_else(|| t.clone());
                                        matched.push(MatchedTarget {
                                            template_id: *tid,
                                            account_id: *aid,
                                            character_id: *cid,
                                            character_name: cname.clone(),
                                            task_name: disp,
                                        });
                                    }
                                    None => {
                                        if seen_unk_tk.insert(t.clone()) {
                                            unknown_tasks.push(t.clone());
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    Ok(CheckinImportPreview {
        matched,
        unknown_characters,
        unknown_tasks,
        skipped_lines,
        total_lines,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 建内存库 + 跑全部迁移（与 earnings.rs 的 mem() 同款）
    fn mem() -> Connection {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch("PRAGMA foreign_keys = ON;").unwrap();
        crate::data::migrate::run(&c).unwrap();
        c
    }

    /// 一条种子记录的句柄：迁移动过库之后 id 不可硬编码，全部用 last_insert_rowid 拿
    struct Seed {
        c: Connection,
        gid: i64,
        xiaoming: i64,
        xiaohong: i64,
        xiao: i64, // 名字带丷
        acct_a: i64,
        acct_b: i64,
    }

    /// 塞一个游戏 + 两个账号 + 若干角色 + 若干任务模板。
    /// ★ 不硬编码任何 id：迁移可能已经 seed 过 games.id=1，硬写会 UNIQUE 冲突。
    fn seed() -> Seed {
        let c = mem();
        c.execute(
            "INSERT INTO games (uuid, code, name_cn, created_at, updated_at)
             VALUES ('g1', 'test', '测试游戏', 1, 1)",
            [],
        )
        .unwrap();
        let gid = c.last_insert_rowid();

        let ins_acct = |c: &Connection, uuid: &str, label: &str| -> i64 {
            c.execute(
                "INSERT INTO accounts (uuid, game_id, label, created_at, updated_at)
                 VALUES (?1, ?2, ?3, 1, 1)",
                params![uuid, gid, label],
            )
            .unwrap();
            c.last_insert_rowid()
        };
        let acct_a = ins_acct(&c, "a1", "账号A");
        let acct_b = ins_acct(&c, "a2", "账号B");

        let ins_char = |c: &Connection, uuid: &str, aid: i64, name: &str| -> i64 {
            c.execute(
                "INSERT INTO characters (uuid, account_id, name, created_at, updated_at)
                 VALUES (?1, ?2, ?3, 1, 1)",
                params![uuid, aid, name],
            )
            .unwrap();
            c.last_insert_rowid()
        };
        let xiaoming = ins_char(&c, "c1", acct_a, "小明");
        let xiaohong = ins_char(&c, "c2", acct_a, "小红");
        let xiao = ins_char(&c, "c3", acct_b, "小\u{4e37}");

        // 模板：daily 三个任务（task_code 分别 d1/d2/d3）
        c.execute(
            "INSERT INTO task_templates
               (uuid, game_id, task_code, name, cycle, created_at, updated_at)
             VALUES ('t1', ?1, 'd1', '日常任务', 'daily', 1, 1),
                    ('t2', ?1, 'd2', '周常副本', 'daily', 1, 1),
                    ('t3', ?1, 'd3', '悬赏', 'daily', 1, 1)",
            [gid],
        )
        .unwrap();

        Seed { c, gid, xiaoming, xiaohong, xiao, acct_a, acct_b }
    }

    #[test]
    fn 格式1_分隔符命中() {
        let s = seed();
        let r = preview(&s.c, s.gid, "daily", "小明\t日常任务,周常副本").unwrap();
        assert_eq!(r.matched.len(), 2, "小明 应命中 日常任务 + 周常副本");
        assert!(r.matched.iter().all(|m| m.character_id == s.xiaoming && m.account_id == s.acct_a));
        assert_eq!(r.unknown_characters.len(), 0);
        assert_eq!(r.unknown_tasks.len(), 0);
        assert_eq!(r.total_lines, 1);
    }

    #[test]
    fn 格式2_冒号斜杠命中() {
        let s = seed();
        let r = preview(&s.c, s.gid, "daily", "小红: 悬赏 / 日常任务").unwrap();
        assert_eq!(r.matched.len(), 2);
        assert!(r.matched.iter().all(|m| m.character_id == s.xiaohong));
        let names: Vec<&str> = r.matched.iter().map(|m| m.task_name.as_str()).collect();
        assert!(names.contains(&"悬赏"));
        assert!(names.contains(&"日常任务"));
    }

    #[test]
    fn 格式3_纯角色名展开全部任务() {
        let s = seed();
        let r = preview(&s.c, s.gid, "daily", "小明").unwrap();
        assert_eq!(r.matched.len(), 3, "纯角色名应展开为该角色全部 3 个 daily 任务");
        assert!(r.matched.iter().all(|m| m.character_id == s.xiaoming));
    }

    #[test]
    fn 未识别角色不进matched() {
        let s = seed();
        let r = preview(&s.c, s.gid, "daily", "不存在的人: 日常任务").unwrap();
        assert_eq!(r.matched.len(), 0, "角色找不到则不应产生任何命中");
        assert_eq!(r.unknown_characters, vec!["不存在的人".to_string()]);
    }

    #[test]
    fn 空文本返回空不报错() {
        let s = seed();
        let r = preview(&s.c, s.gid, "daily", "   \n  \n ").unwrap();
        assert_eq!(r.matched.len(), 0);
        assert_eq!(r.unknown_characters.len(), 0);
        assert_eq!(r.unknown_tasks.len(), 0);
        assert_eq!(r.skipped_lines.len(), 0);
        assert_eq!(r.total_lines, 0);
    }

    #[test]
    fn 归一化生效_去丷与全角空格() {
        let s = seed();
        // "小丷" 是角色名；"DNF日常任务" 里 DNF 是干扰词，日常任务应命中
        let r = preview(&s.c, s.gid, "daily", "小\u{4e37}\u{3000}DNF　日常任务").unwrap();
        // 整行归一化后是 "小 dnf 日常任务" 不是纯角色名 → 走 Pass2 切分：
        // 第一个分隔符是全角空格，角色名 "小丷" 去丷后 = "小" 命中；
        // 任务串 "DNF 日常任务" → DNF 未识别，日常任务命中
        assert_eq!(r.matched.len(), 1, "去丷后 小/小丷 应归一化命中");
        assert_eq!(r.matched[0].character_id, s.xiao);
        assert_eq!(r.matched[0].task_name, "日常任务");
    }

    #[test]
    fn 未识别任务进unknown_tasks() {
        let s = seed();
        let r = preview(&s.c, s.gid, "daily", "小明: 不存在的任务").unwrap();
        assert_eq!(r.matched.len(), 0);
        assert_eq!(r.unknown_tasks, vec!["不存在的任务".to_string()]);
    }

    #[test]
    fn 无模板的cycle不产生命中() {
        let s = seed();
        // weekly 没有任何模板
        let r = preview(&s.c, s.gid, "weekly", "小明").unwrap();
        assert_eq!(r.matched.len(), 0, "weekly 无模板，纯角色名也不应展开");
    }
}
