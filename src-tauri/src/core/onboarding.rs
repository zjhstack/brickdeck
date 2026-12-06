//! 上手进度 —— ★ v4.42.0
//!
//! ## 为什么要这个模块（真库实测证据，2026-10-04）
//!
//! 真库只读探针的结果：
//!
//! | 表 | 行数 |
//! |---|---|
//! | accounts / characters | **25 / 39** ← 用户有真实投入 |
//! | task_templates | 99（种子齐全） |
//! | **task_completions** | **0** ← 一次卡都没打过 |
//! | play_sessions / account_health_daily | 0 / 0 |
//! | **price_records / exchange_rates** | **0 / 0** ← 一笔行情都没录 |
//!
//! 同日日志（用户 02:16 启动）显示：反复触发的只有
//! `integrity 数据完整性体检` / `risk 风险总览` / `payout 变现提示`，
//! **一次打卡记录都没有**。
//!
//! ⇒ 用户建好了账号角色，但**没跨过"第一次录入"这一步**。
//! ⇒ 软件对一个 0 数据的用户，呈现的是「一堆报告说你什么都没记」，
//!   而不是「去做第一件事」。而数据进不来，后面所有
//!   收益 / 趋势 / ROI / 健康度 全都是死的 —— **这是唯一阻断性的问题**。
//!
//! ## 诚实纪律（AGENTS.md §8.7 / §8.9 / §8.10）
//!
//! - 每一步的 `done` **必须查真数据算出来**，一个都不许写死。
//!   写死的"已完成"就是 v4.40.0 扫掉的那类假绿。
//! - `count` 一并给出 —— 用户看得到"0 条"才判断得了这一步到底做没做，
//!   也避免"显示已完成但其实只有 1 条"这种含糊。
//! - 全部完成时 `all_done = true`，前端**不再显示**这张卡
//!   （引导卡赖在首页不走 = 噪音）。

use rusqlite::Connection;
use serde::{Deserialize, Serialize};

/// 单步上手状态
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OnboardingStep {
    /// 稳定键：account | checkin | price
    pub key: String,
    /// 这一步要做什么
    pub title: String,
    /// 为什么需要它（不做会怎样）
    pub why: String,
    /// ★ 由真实计数算出来的完成状态，不是写死的
    pub done: bool,
    /// 真实计数（如"39 个角色"）
    pub count: i64,
    /// 计数单位
    pub unit: String,
    /// 点击后跳转的页签 key
    pub go_tab: String,
    /// 按钮文案
    pub go_label: String,
}

/// 上手进度总览
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OnboardingStatus {
    pub steps: Vec<OnboardingStep>,
    /// 已完成步数
    pub done_count: i64,
    /// 总步数
    pub total_count: i64,
    /// 全部完成 —— 前端据此决定是否还显示引导卡
    pub all_done: bool,
}

/// 取一个计数。表不存在 / 查询失败都退回 0。
///
/// ★ 为什么不用 `?` 往上抛：`onboarding` 是首页第一屏要用的，
///   它自己崩了会让整个首页打不开 —— 引导功能不该有这种破坏力。
///   退回 0 的后果只是"这一步显示未完成"，是**诚实的降级**。
fn count(conn: &Connection, sql: &str) -> i64 {
    conn.query_row(sql, [], |r| r.get::<_, i64>(0)).unwrap_or(0)
}

pub fn onboarding_status(conn: &Connection) -> OnboardingStatus {
    let accounts = count(conn, "SELECT COUNT(*) FROM accounts");
    let characters = count(conn, "SELECT COUNT(*) FROM characters");
    let completions = count(conn, "SELECT COUNT(*) FROM task_completions");
    let rates = count(conn, "SELECT COUNT(*) FROM exchange_rates");
    let prices = count(conn, "SELECT COUNT(*) FROM price_records");

    let steps = vec![
        OnboardingStep {
            key: "account".into(),
            title: "录入账号与角色".to_string(),
            why: "没有角色就不知道该给谁打卡 —— 后面所有统计都是按角色算的。".to_string(),
            // ★ 两个都要有：只有账号没有角色，打卡页依然是空的
            done: accounts > 0 && characters > 0,
            count: characters,
            unit: format!("个角色（{} 个账号）", accounts),
            go_tab: "chars".into(),
            go_label: "去角色名录".into(),
        },
        OnboardingStep {
            key: "checkin".into(),
            title: "打第一次卡".to_string(),
            why: "完成记录是所有收益数字的来源。一天不打，今天的收益就永远是空的。".to_string(),
            done: completions > 0,
            count: completions,
            unit: "条完成记录".to_string(),
            go_tab: "check".into(),
            go_label: "去打卡".into(),
        },
        OnboardingStep {
            key: "price".into(),
            title: "记第一笔价".to_string(),
            why: "没有汇率/物价，游戏币折不成钱 —— 收益只能停在游戏币单位上。".to_string(),
            done: rates > 0 || prices > 0,
            count: rates + prices,
            unit: "条行情".to_string(),
            go_tab: "rate".into(),
            go_label: "去记汇率".into(),
        },
    ];

    let done_count = steps.iter().filter(|s| s.done).count() as i64;
    let total_count = steps.len() as i64;
    let all_done = done_count >= total_count;

    OnboardingStatus {
        steps,
        done_count,
        total_count,
        all_done,
    }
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

    /// 制造**确定空态**：migrate 会 seed 七款游戏及其账号/角色/模板，
    /// 不显式删掉就不是空态 —— 单测不许假定表为空（v4.41.0 已踩过）。
    fn empty_mem() -> Connection {
        let c = mem();
        for t in [
            "task_completions",
            "accounts",
            "characters",
            "exchange_rates",
            "price_records",
        ] {
            c.execute(&format!("DELETE FROM {}", t), []).unwrap();
        }
        c
    }

    /// 自建一条模板。
    ///
    /// ★ 不要依赖 seed 里的模板：`empty_mem()` 删过表后，
    ///   "第一个游戏"未必还有未归档模板（`SELECT ... LIMIT 1` 会 QueryReturnedNoRows）。
    ///   自己插一条才是确定态。
    fn add_tpl(c: &Connection, gid: i64, code: &str) -> i64 {
        c.execute(
            "INSERT INTO task_templates (uuid, game_id, task_code, name, cycle, created_at, updated_at)
             VALUES (?1,?2,?3,?4,'daily',0,0)",
            rusqlite::params![format!("t-{}", code), gid, code, code],
        )
        .unwrap();
        c.last_insert_rowid()
    }

    #[test]
    fn 空态时三步全部未完成且不谎报已就绪() {
        let c = empty_mem();
        let s = onboarding_status(&c);
        assert_eq!(s.total_count, 3);
        assert_eq!(s.done_count, 0, "一条数据都没有，一步都不许算完成");
        assert!(!s.all_done);
        for st in &s.steps {
            assert!(!st.done, "步骤 [{}] 不许在 0 条数据时报完成", st.key);
            assert_eq!(st.count, 0, "步骤 [{}] 计数必须是真的 0", st.key);
        }
    }

    #[test]
    fn 有角色但没打卡时只完成第一步() {
        let c = empty_mem();
        let gid: i64 = c
            .query_row("SELECT id FROM games LIMIT 1", [], |r| r.get(0))
            .unwrap();
        c.execute(
            "INSERT INTO accounts (uuid, game_id, label, status, created_at, updated_at)
             VALUES ('a-1',?1,'acc','active',0,0)",
            rusqlite::params![gid],
        )
        .unwrap();
        let aid = c.last_insert_rowid();
        c.execute(
            "INSERT INTO characters (uuid, account_id, name, created_at, updated_at)
             VALUES ('c-1',?1,'角色',0,0)",
            rusqlite::params![aid],
        )
        .unwrap();

        let s = onboarding_status(&c);
        assert_eq!(s.done_count, 1, "只有账号角色 → 仅第一步完成");
        assert!(!s.all_done);
        let checkin = s.steps.iter().find(|x| x.key == "checkin").unwrap();
        assert!(!checkin.done, "没打过卡就不许说打卡这步完成了");
        assert_eq!(checkin.count, 0);
    }

    #[test]
    fn 打了卡才把第二步算完成() {
        let c = empty_mem();
        let gid: i64 = c
            .query_row("SELECT id FROM games LIMIT 1", [], |r| r.get(0))
            .unwrap();
        c.execute(
            "INSERT INTO accounts (uuid, game_id, label, status, created_at, updated_at)
             VALUES ('a-1',?1,'acc','active',0,0)",
            rusqlite::params![gid],
        )
        .unwrap();
        let aid = c.last_insert_rowid();
        c.execute(
            "INSERT INTO characters (uuid, account_id, name, created_at, updated_at)
             VALUES ('c-1',?1,'角色',0,0)",
            rusqlite::params![aid],
        )
        .unwrap();
        let tid = add_tpl(&c, gid, "t1");
        c.execute(
            // ★ 这张表有 8 个 NOT NULL 列（uuid/account_id/cycle_key/completed_at/
            //   fill_source/fill_confidence/outputs_json/created_at），少一个就
            //   ConstraintViolation —— 别再一个个试，按 PRAGMA table_info 一次给全。
            "INSERT INTO task_completions
             (uuid, template_id, account_id, cycle_key, completed_at,
              fill_source, fill_confidence, outputs_json, created_at)
             VALUES ('t-1',?1,?2,'daily:2026-10-04',0,'manual','observed','[]',0)",
            rusqlite::params![tid, aid],
        )
        .unwrap();

        let s = onboarding_status(&c);
        let checkin = s.steps.iter().find(|x| x.key == "checkin").unwrap();
        assert!(checkin.done, "真打了卡就该算完成");
        assert_eq!(checkin.count, 1, "计数必须带上真实条数");
    }

    #[test]
    fn 每步的完成状态都由计数决定而不是写死() {
        let c = empty_mem();
        let s = onboarding_status(&c);
        // 反向守卫：任何一步都不许是"计数为 0 却报完成"
        for st in &s.steps {
            if st.count == 0 {
                assert!(
                    !st.done,
                    "步骤 [{}] 计数 0 却报完成 —— 这是写死的假绿",
                    st.key
                );
            }
        }
    }

    #[test]
    fn 三步都齐了才报全部完成() {
        let c = empty_mem();
        let gid: i64 = c
            .query_row("SELECT id FROM games LIMIT 1", [], |r| r.get(0))
            .unwrap();
        c.execute(
            "INSERT INTO accounts (uuid, game_id, label, status, created_at, updated_at)
             VALUES ('a-1',?1,'acc','active',0,0)",
            rusqlite::params![gid],
        )
        .unwrap();
        let aid = c.last_insert_rowid();
        c.execute(
            "INSERT INTO characters (uuid, account_id, name, created_at, updated_at)
             VALUES ('c-1',?1,'角色',0,0)",
            rusqlite::params![aid],
        )
        .unwrap();
        let tid = add_tpl(&c, gid, "t1");
        c.execute(
            // ★ 这张表有 8 个 NOT NULL 列（uuid/account_id/cycle_key/completed_at/
            //   fill_source/fill_confidence/outputs_json/created_at），少一个就
            //   ConstraintViolation —— 别再一个个试，按 PRAGMA table_info 一次给全。
            "INSERT INTO task_completions
             (uuid, template_id, account_id, cycle_key, completed_at,
              fill_source, fill_confidence, outputs_json, created_at)
             VALUES ('t-1',?1,?2,'daily:2026-10-04',0,'manual','observed','[]',0)",
            rusqlite::params![tid, aid],
        )
        .unwrap();
        c.execute(
            "INSERT INTO exchange_rates (uuid, game_id, currency_code, cents_per_unit, observed_at, created_at)
             VALUES ('r-1',?1,'gold',100,0,0)",
            rusqlite::params![gid],
        )
        .unwrap();

        let s = onboarding_status(&c);
        assert_eq!(s.done_count, 3, "三步都做了应报 3");
        assert!(s.all_done, "全做完 → all_done，前端据此收起引导卡");
    }
}
