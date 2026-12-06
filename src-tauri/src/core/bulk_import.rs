// T-DATA-13 角色批量导入
//
// 场景：106 个角色逐个手填不现实。用户直接把游戏里的名单粘贴进来，
//       一行一个账号，格式如：
//
//         1001 白银区   角色甲 / 角色乙 / 角色丙
//         1003 白银区    角色丁 / 角色戊 / 角色己
//         1002 青云区    角色庚 / 角色辛 / 角色壬
//
// ⚠️ 只做本地台账录入，不做任何游戏探测。
//
// ★ 为什么做成「粘贴文本」而不是表单：
//   用户的原始数据本来就是这种从游戏里复制出来的排版，
//   让他重新整理成 CSV 反而增加负担。容忍脏输入，是这个功能存在的意义。

use rusqlite::Connection;

/// 解析结果（给用户确认后再落库，绝不静默写入）
#[derive(Debug, Clone, serde::Serialize)]
pub struct ImportPreview {
    /// 解析出的账号数（通行证 · 区服 去重后）
    pub account_count: usize,
    /// 解析出的角色数
    pub character_count: usize,
    /// 每一行解析出的明细
    pub lines: Vec<ImportLine>,
    /// 无法解析的行（原样返回，让用户自己改）
    pub skipped: Vec<String>,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct ImportLine {
    pub pass_id: String,
    pub server: String,
    pub characters: Vec<String>,
    /// 该通行证在文本中出现的所有区服（用于提示跨区服）
    pub all_servers: Vec<String>,
}

/// 把一行文本拆成 (通行证, 区服, 角色列表)
///
/// 容忍的分隔情况：
///   - 空格 / Tab / 全角空格
///   - 角色之间用 / 、| 、，, 、顿号 分隔
///   - 角色名里本身带的特殊符号（如「丷」）不影响
fn parse_line(raw: &str) -> Option<(String, String, Vec<String>)> {
    // 统一全角空格与 Tab 为普通空格
    let line: String = raw
        .replace('\u{3000}', " ")
        .replace('\t', " ")
        .trim()
        .to_string();
    if line.is_empty() {
        return None;
    }

    // 按空白切分：第 1 段=通行证，第 2 段=区服，其余=角色
    let mut parts: Vec<String> = Vec::new();
    for seg in line.split_whitespace() {
        // 角色段内部可能无空格地粘在一起，如 "角色甲/角色乙/角色丙"
        // 这里先整体收集，后面再按分隔符拆角色
        parts.push(seg.to_string());
    }
    if parts.len() < 3 {
        return None;
    }

    let pass_id = parts[0].clone();
    let server = parts[1].clone();

    // 剩余部分拼起来再按分隔符拆角色
    let rest = parts[2..].join(" ");
    let chars: Vec<String> = split_characters(&rest);

    if pass_id.is_empty() || server.is_empty() || chars.is_empty() {
        return None;
    }

    Some((pass_id, server, chars))
}

/// 拆角色名：支持 / | ，, 、 以及连续空格
fn split_characters(s: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for seg in s.split(|c| matches!(c, '/' | '|' | '，' | ',' | '、' | '\\' | '／')) {
        let name = seg.trim().to_string();
        // 去掉角色名尾部可能残留的分隔痕迹
        let name = name.trim_matches(|c| c == ' ' || c == '.').to_string();
        if !name.is_empty() {
            out.push(name);
        }
    }
    out
}

/// 预览：解析文本，不写库
pub fn preview(conn: &Connection, game_id: i64, text: &str) -> rusqlite::Result<ImportPreview> {
    let mut lines: Vec<ImportLine> = Vec::new();
    let mut skipped: Vec<String> = Vec::new();

    for raw in text.lines() {
        match parse_line(raw) {
            Some((pass_id, server, characters)) => {
                // 同一通行证 + 同一区服 合并（文本里可能分多行写）
                if let Some(existing) = lines
                    .iter_mut()
                    .find(|l| l.pass_id == pass_id && l.server == server)
                {
                    for c in characters {
                        if !existing.characters.contains(&c) {
                            existing.characters.push(c);
                        }
                    }
                } else {
                    lines.push(ImportLine {
                        pass_id,
                        server,
                        characters,
                        all_servers: vec![],
                    });
                }
            }
            None => {
                let t = raw.trim();
                if !t.is_empty() {
                    skipped.push(t.to_string());
                }
            }
        }
    }

    // 回填 all_servers：同一通行证出现过的所有区服
    for i in 0..lines.len() {
        let pass = lines[i].pass_id.clone();
        let servers: Vec<String> = lines
            .iter()
            .filter(|l| l.pass_id == pass)
            .map(|l| l.server.clone())
            .collect();
        lines[i].all_servers = servers;
    }

    let character_count = lines.iter().map(|l| l.characters.len()).sum();

    // game_id 参与校验：游戏不存在时直接报错，避免后面写入外键失败
    let exists: i64 = conn.query_row("SELECT COUNT(*) FROM games WHERE id=?1", [game_id], |r| {
        r.get(0)
    })?;
    if exists == 0 {
        return Err(rusqlite::Error::QueryReturnedNoRows);
    }

    Ok(ImportPreview {
        account_count: lines.len(),
        character_count,
        lines,
        skipped,
    })
}

/// 落库：按预览结果写入 accounts / characters
///
/// ★ 幂等设计：
///   - servers 按 (game_id, name) 复用
///   - accounts 按 (通行证·区服) 生成固定 uuid，重复导入不会产生新账号
///   - characters 按 (账号uuid, 名字) 生成固定 uuid，同名不会重复
/// 用户可以放心重复粘贴。
pub fn commit(conn: &Connection, game_id: i64, text: &str) -> rusqlite::Result<CommitResult> {
    let pv = preview(conn, game_id, text)?;
    let now = now_ms();

    let mut accounts_created = 0usize;
    let mut chars_created = 0usize;
    let mut chars_existing = 0usize;

    for line in &pv.lines {
        // 1) 区服
        let srv_uuid = format!("s-g{}-{}", game_id, slug(&line.server));
        conn.execute(
            "INSERT OR IGNORE INTO servers (uuid, game_id, name, region, is_official, created_at)
             VALUES (?1, ?2, ?3, 'CN', 1, ?4)",
            rusqlite::params![srv_uuid, game_id, line.server, now],
        )?;
        let server_id: i64 =
            conn.query_row("SELECT id FROM servers WHERE uuid=?1", [&srv_uuid], |r| {
                r.get(0)
            })?;

        // 2) 账号：uuid 固定 = a-g{game}-{通行证}-{区服slug}
        let acc_uuid = format!(
            "a-g{}-{}-{}",
            game_id,
            slug(&line.pass_id),
            slug(&line.server)
        );
        let label = format!("{} · {}", line.pass_id, line.server);

        // 跨区服提示写进 note
        let note: Option<String> = if line.all_servers.len() > 1 {
            let others: Vec<&String> = line
                .all_servers
                .iter()
                .filter(|s| *s != &line.server)
                .collect();
            Some(format!(
                "通行证 {}，同账号另有区服：{}",
                line.pass_id,
                others
                    .iter()
                    .map(|s| s.as_str())
                    .collect::<Vec<_>>()
                    .join("、")
            ))
        } else {
            None
        };

        let before: i64 = conn.query_row(
            "SELECT COUNT(*) FROM accounts WHERE uuid=?1",
            [&acc_uuid],
            |r| r.get(0),
        )?;

        conn.execute(
            "INSERT OR IGNORE INTO accounts (uuid, game_id, server_id, label, status, note, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, 'active', ?5, ?6, ?6)",
            rusqlite::params![acc_uuid, game_id, server_id, label, note, now],
        )?;
        if before == 0 {
            accounts_created += 1;
        }

        let account_id: i64 =
            conn.query_row("SELECT id FROM accounts WHERE uuid=?1", [&acc_uuid], |r| {
                r.get(0)
            })?;

        // 3) 角色：第一个设为主角色
        for (i, name) in line.characters.iter().enumerate() {
            let ch_uuid = format!("{}-c{}", acc_uuid, slug(name));
            let is_main = if i == 0 { 1 } else { 0 };

            let existed: i64 = conn.query_row(
                "SELECT COUNT(*) FROM characters WHERE uuid=?1",
                [&ch_uuid],
                |r| r.get(0),
            )?;

            if existed > 0 {
                // 已存在：只补 is_main（首个角色），不动用户改过的其他字段
                if is_main == 1 {
                    conn.execute(
                        "UPDATE characters SET is_main=1, updated_at=?1 WHERE uuid=?2",
                        rusqlite::params![now, ch_uuid],
                    )?;
                }
                chars_existing += 1;
                continue;
            }

            // ★ v4.73.3：sort_order 由触发器统一赋「末尾序号」（见 0041 迁移）。
            //   这里不写 sort_order 列，让它走 DEFAULT 0 从而触发触发器。
            conn.execute(
                "INSERT INTO characters (uuid, account_id, name, is_main, status, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, 'active', ?5, ?5)",
                rusqlite::params![ch_uuid, account_id, name, is_main, now],
            )?;
            chars_created += 1;
        }
    }

    Ok(CommitResult {
        accounts_created,
        chars_created,
        chars_existing,
        skipped: pv.skipped,
    })
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct CommitResult {
    pub accounts_created: usize,
    pub chars_created: usize,
    pub chars_existing: usize,
    pub skipped: Vec<String>,
}

/// 生成 url/文件名安全的短标识（中文保留，SQLite 不在乎）
fn slug(s: &str) -> String {
    s.chars().filter(|c| !c.is_whitespace()).collect::<String>()
}

fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_user_format() {
        // 用户实际给的格式：空格+斜杠混用
        let (p, s, c) = parse_line("1001 白银区   角色甲/ 角色乙 / 角色丙").unwrap();
        assert_eq!(p, "1001");
        assert_eq!(s, "白银区");
        assert_eq!(c, vec!["角色甲", "角色乙", "角色丙"]);
    }

    #[test]
    fn parse_tab_separated() {
        let (p, s, c) = parse_line("1003 白银区\t角色丁 / 角色戊 / 角色己").unwrap();
        assert_eq!(p, "1003");
        assert_eq!(s, "白银区");
        assert_eq!(c, vec!["角色丁", "角色戊", "角色己"]);
    }

    #[test]
    fn parse_fullwidth_space() {
        let (p, s, c) = parse_line("1004　白银区　角色癸 / 角色子 / 角色丑").unwrap();
        assert_eq!(p, "1004");
        assert_eq!(s, "白银区");
        assert_eq!(c, vec!["角色癸", "角色子", "角色丑"]);
    }

    #[test]
    fn parse_chinese_comma() {
        let (p, s, c) = parse_line("1002 雪岭区 角色巳，角色午，角色未").unwrap();
        assert_eq!(p, "1002");
        assert_eq!(s, "雪岭区");
        assert_eq!(c, vec!["角色巳", "角色午", "角色未"]);
    }

    #[test]
    fn reject_garbage() {
        assert!(parse_line("").is_none());
        assert!(parse_line("只有两个词").is_none());
        assert!(parse_line("   ").is_none());
    }

    #[test]
    fn merge_same_account() {
        let text = "1002 白银区 角色寅 / 角色卯\n8588 白银区 角色辰";
        let merged = {
            let mut lines: Vec<ImportLine> = Vec::new();
            for raw in text.lines() {
                if let Some((p, s, c)) = parse_line(raw) {
                    if let Some(e) = lines.iter_mut().find(|l| l.pass_id == p && l.server == s) {
                        for x in c {
                            if !e.characters.contains(&x) {
                                e.characters.push(x);
                            }
                        }
                    } else {
                        lines.push(ImportLine {
                            pass_id: p,
                            server: s,
                            characters: c,
                            all_servers: vec![],
                        });
                    }
                }
            }
            lines
        };
        assert_eq!(merged.len(), 1, "同通行证同区服应合并为一条");
        assert_eq!(merged[0].characters.len(), 3);
    }

    #[test]
    fn slug_strips_spaces() {
        assert_eq!(slug("1002 · 白银区"), "1002·白银区");
    }
}
