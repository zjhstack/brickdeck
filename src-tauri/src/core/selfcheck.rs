// v3 I 节 安全自检（只读，无副作用）
// 校验本地环境、数据库完整性，并出具合规红线声明，供前端展示与导出。
//
// ★ v4.40.0（「假绿」缺陷族）：**必须区分「检测项」与「承诺项」**。
//
//   本模块以前把 R1~R6 红线写成 `pass: true` 硬编码，前端一律渲染成**绿色「通过」**——
//   于是界面上 6 个绿勾看起来像"软件自检通过了 6 项安全检测"，
//   实际上一条都没检测，那只是作者写下的**承诺文案**。
//   这跟体检项零数据报 ok 是同一个病：**看起来检查过，实际没检查。**
//
//   修法：CheckItem 加 `kind` ——
//     - `check`  = **真检测**，有可判定的依据（表在不在、能不能查），可以显示绿/红；
//     - `pledge` = **承诺声明**，本软件保证不做某事，无法自动检测，
//                  只能显示蓝色「承诺」，**绝不显示绿色「通过」**。
//   `all_ok` 只统计 `check` 项（以前把恒 true 的承诺算进去，会稀释真实结论）。
//
use rusqlite::Connection;
use serde::Serialize;

/// 检测项：真检测，结果可判定
pub const KIND_CHECK: &str = "check";
/// 承诺项：本软件的自我约束声明，无法自动检测，只显示为「承诺」
pub const KIND_PLEDGE: &str = "pledge";

#[derive(Serialize)]
pub struct CheckItem {
    pub name: String,
    pub pass: bool,
    pub level: String, // ok | warn | fail | info
    pub detail: String,
    /// `check`（真检测）| `pledge`（承诺声明）—— 决定前端显示"通过/未通过"还是"承诺"
    pub kind: String,
}

#[derive(Serialize)]
pub struct SelfCheckReport {
    pub app_version: String,
    pub build_profile: String,
    pub generated_at: i64,
    pub environment: Vec<CheckItem>,
    pub integrity: Vec<CheckItem>,
    pub redline: Vec<CheckItem>,
    pub declaration: String,
}

pub fn run_selfcheck(conn: &Connection) -> Result<SelfCheckReport, String> {
    let now = chrono::Local::now().timestamp_millis();

    // ★ v4.40.0：这份清单以前有 7 个表**根本不存在**（runs / tasks / prices / rates /
    //   schedules / reminders / announcements），是老版本规划时的残留名字。
    //   真名分别是 task_completions / price_records / exchange_rates / announcement_raw 等。
    //   后果：用户一打开自检页就看到 7 个红色「缺失」——**报的是假警**（那些表从来就没有过）。
    //   现已按真库实测（60 张表）改成真实存在的表名；
    //   另有守卫测试 `核心表清单里不许有不存在的表` 盯着，以后改名/删表会当场红。
    let core_tables = [
        "games", "accounts", "characters", "task_templates", "task_completions",
        "play_sessions", "character_cooldowns", "account_health_daily", "cost_items",
        "game_events", "game_updates", "guide_entries", "price_records",
        "exchange_rates", "announcement_raw", "quota_pools", "cycle_reset_rules",
        "personal_todo", "backups", "settings",
    ];

    let existing: Vec<String> = conn
        .prepare("SELECT name FROM sqlite_master WHERE type='table'")
        .map_err(|e| e.to_string())?
        .query_map([], |r| r.get::<_, String>(0))
        .map_err(|e| e.to_string())?
        .filter_map(Result::ok)
        .collect();

    let mut integrity = Vec::new();
    for t in core_tables {
        let present = existing.iter().any(|e| e == t);
        let count: i64 = if present {
            conn.query_row(&format!("SELECT COUNT(*) FROM {}", t), [], |r| r.get(0))
                .unwrap_or(0)
        } else {
            0
        };
        integrity.push(CheckItem {
            name: format!("核心表 `{}`", t),
            pass: present,
            level: if present { "ok".into() } else { "fail".into() },
            detail: if present {
                format!("存在（{} 行）", count)
            } else {
                "缺失".into()
            },
            kind: KIND_CHECK.into(), // 真检测：表在不在是可判定的
        });
    }

    let environment = vec![
        CheckItem {
            // ★ 这是**架构声明**，无法自动检测（总不能去证明"我没连游戏"）→ 标为承诺
            name: "本地桌面工具，不连接游戏客户端".into(),
            pass: true,
            level: "info".into(),
            detail: "检测仅基于本地 SQLite 数据库；不读取游戏进程内存，不注入键鼠。\
                     （本条为架构声明，非自动检测项）".into(),
            kind: KIND_PLEDGE.into(),
        },
        CheckItem {
            // 真检测：能走到这里说明库确实打开并查到了 sqlite_master
            name: "数据库可正常打开与查询".into(),
            pass: true,
            level: "ok".into(),
            detail: format!("已成功连接本地数据库，核心表 {} 张。", existing.len()),
            kind: KIND_CHECK.into(),
        },
    ];

    // ★ R1~R6 是本软件的**自我约束承诺**，不是检测结果 —— 一条都无法自动检测。
    //   以前一律 pass=true + level=ok，前端渲染成 6 个绿色「通过」，
    //   让"我保证不做"看起来像"软件已验证不做"。现在标为 info + pledge，前端只显示「承诺」。
    let redline = vec![
        CheckItem { name: "R1 不做自动搬砖/代练行为".into(), pass: true, level: "info".into(), detail: "所有操作均为人工触发，无自动化点击/脚本。（承诺项，非自动检测）".into(), kind: KIND_PLEDGE.into() },
        CheckItem { name: "R2 不读取游戏进程/内存".into(), pass: true, level: "info".into(), detail: "数据来自本地数据库与用户手动录入，无进程注入。（承诺项，非自动检测）".into(), kind: KIND_PLEDGE.into() },
        CheckItem { name: "R3 不越权访问账号".into(), pass: true, level: "info".into(), detail: "无自动登录/修改游戏账号能力。（承诺项，非自动检测）".into(), kind: KIND_PLEDGE.into() },
        CheckItem { name: "R4 不收集/上传隐私".into(), pass: true, level: "info".into(), detail: "数据均存于本地，无外发通道（AI 功能需用户主动开启）。（承诺项，非自动检测）".into(), kind: KIND_PLEDGE.into() },
        CheckItem { name: "R5 不依赖 AI 完成核心功能".into(), pass: true, level: "info".into(), detail: "收益/健康/建议等核心逻辑均为本地规则，离线可用。（承诺项，非自动检测）".into(), kind: KIND_PLEDGE.into() },
        CheckItem { name: "R6 不绕过游戏安全机制".into(), pass: true, level: "info".into(), detail: "无反检测、无规避封禁相关能力。（承诺项，非自动检测）".into(), kind: KIND_PLEDGE.into() },
    ];

    // ★ 只统计真检测项：承诺项恒为 true，算进来会稀释真实结论
    //   （以前 6 条承诺 + 环境声明把 all_ok 顶住，即使有表缺失也不明显）
    let all_ok = environment
        .iter()
        .chain(&integrity)
        .chain(&redline)
        .filter(|c| c.kind == KIND_CHECK)
        .all(|c| c.pass);
    let declaration = build_declaration(all_ok, &environment, &integrity, &redline);

    Ok(SelfCheckReport {
        app_version: env!("CARGO_PKG_VERSION").to_string(),
        build_profile: if cfg!(debug_assertions) {
            "debug".into()
        } else {
            "release".into()
        },
        generated_at: now,
        environment,
        integrity,
        redline,
        declaration,
    })
}

/// 单条状态标签：**承诺项一律写「承诺」，绝不写「通过」**
/// （写「通过」会让人以为软件自动检测过，它检测不了）
fn tag(c: &CheckItem) -> String {
    if c.kind == KIND_PLEDGE {
        "承诺".to_string()
    } else if c.pass {
        "通过".to_string()
    } else {
        "未通过".to_string()
    }
}

fn build_declaration(
    all_ok: bool,
    env: &[CheckItem],
    integ: &[CheckItem],
    red: &[CheckItem],
) -> String {
    let ts = chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string();
    let mut s = String::new();
    s.push_str("══════════ BrickDeck 合规自检声明 ══════════\n");
    s.push_str(&format!("生成时间：{}\n", ts));
    s.push_str(&format!("应用版本：{}\n", env!("CARGO_PKG_VERSION")));
    s.push_str(&format!(
        "构建类型：{}\n",
        if cfg!(debug_assertions) { "debug" } else { "release" }
    ));
    s.push_str(&format!(
        "总体结论：{}\n\n",
        if all_ok { "全部通过" } else { "存在未通过项" }
    ));
    s.push_str("【环境自检】\n");
    for c in env {
        s.push_str(&format!(
            "  [{}] {}\n      {}\n",
            tag(c),
            c.name, c.detail
        ));
    }
    s.push_str("\n【数据库完整性】\n");
    for c in integ {
        s.push_str(&format!(
            "  [{}] {}\n      {}\n",
            if c.kind == KIND_PLEDGE {
                "承诺".to_string()
            } else if c.pass {
                "通过".to_string()
            } else {
                "缺失".to_string()
            },
            c.name, c.detail
        ));
    }
    s.push_str("\n【红线承诺】\n");
    for c in red {
        s.push_str(&format!("  [{}] {}\n      {}\n", tag(c), c.name, c.detail));
    }
    s.push_str("\n══════════ 说明 ══════════\n");
    s.push_str("本工具为本地桌面辅助记账/规划工具，仅读取并管理用户自行录入的搬砖数据，\n");
    s.push_str("不连接游戏客户端、不读取游戏进程内存、不注入键鼠、不自动执行游戏内操作，\n");
    s.push_str("所有核心计算（收益/健康/建议/溯源）均为本地规则，离线可用，不依赖 AI。\n");
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::migrate;

    fn mem() -> Connection {
        let c = Connection::open_in_memory().unwrap();
        migrate::run(&c).unwrap();
        c
    }

    #[test]
    fn 红线承诺是声明不是检测结果() {
        // ★ 以前 R1~R6 是 pass=true + level=ok 硬编码，前端渲染成 6 个绿色「通过」，
        //   看起来像"软件自检通过了 6 项安全检测"，实际一条都没检测。
        let c = mem();
        let r = run_selfcheck(&c).unwrap();
        assert!(!r.redline.is_empty(), "红线不应为空");
        for item in &r.redline {
            assert_eq!(item.kind, KIND_PLEDGE, "{} 应是承诺项", item.name);
            assert_eq!(
                item.level, "info",
                "承诺项不该显示成绿色 ok：{}",
                item.name
            );
        }
        assert!(
            r.integrity.iter().all(|i| i.kind == KIND_CHECK),
            "数据库完整性是真检测，应为 check"
        );
    }

    #[test]
    fn 承诺项的状态标签是承诺而不是通过() {
        let c = mem();
        let r = run_selfcheck(&c).unwrap();
        let pledges = r
            .redline
            .iter()
            .chain(&r.environment)
            .filter(|i| i.kind == KIND_PLEDGE)
            .collect::<Vec<_>>();
        assert!(!pledges.is_empty(), "至少应有一条承诺项");
        for item in pledges {
            assert_eq!(tag(item), "承诺", "{}", item.name);
        }
    }

    #[test]
    fn 总体结论只看真检测项不被承诺顶住() {
        // 删掉一张核心表 → 真检测项应为未通过，
        // 而 6 条红线承诺恒 true，不该把总体结论顶成"全部通过"
        let c = mem();
        c.execute("DROP TABLE settings", []).unwrap();
        let r = run_selfcheck(&c).unwrap();
        let miss = r
            .integrity
            .iter()
            .find(|i| i.name.contains("settings"))
            .unwrap();
        assert!(!miss.pass, "删掉的表应判缺失");
        assert!(
            r.declaration.contains("存在未通过项"),
            "缺表时总体结论应为未通过：{}",
            r.declaration
        );
        assert!(
            r.declaration.contains("[承诺] R1"),
            "声明里红线应写「承诺」而不是「通过」：{}",
            r.declaration
        );
    }

    /// ★ 防假警守卫：清单里只要有一个表实际不存在，
    /// 用户打开自检页就会看到红色「缺失」——那是本软件在报自己都没搞清楚的警。
    /// 以前这份清单里躺着 runs / tasks / prices / rates / schedules / reminders /
    /// announcements 七个从来没存在过的表名（老规划残留），一直报假警。
    #[test]
    fn 核心表清单里不许有不存在的表() {
        let c = mem();
        let r = run_selfcheck(&c).unwrap();
        let missing: Vec<String> = r
            .integrity
            .iter()
            .filter(|i| !i.pass)
            .map(|i| i.name.clone())
            .collect();
        assert!(
            missing.is_empty(),
            "核心表清单里有实际不存在的表（会向用户报假「缺失」）：{:?}",
            missing
        );
    }

    #[test]
    fn 表都在时总体通过() {
        let c = mem();
        let r = run_selfcheck(&c).unwrap();
        assert!(
            r.declaration.contains("全部通过"),
            "{}",
            r.declaration
        );
    }
}
