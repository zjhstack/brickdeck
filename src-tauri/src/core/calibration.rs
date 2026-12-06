//! 自校准进度 —— 回答"这个任务还要记几次才能自动填值"
//!
//! ★ 为什么要有这个模块：
//!   自校准是整个产品的核心闭环（完成任务 → 填真实值 → 下次自动用你的均值）。
//!   但这个闭环有个门槛：`MIN_SAMPLES = 3`，样本不足时**不降级到估算**，
//!   而是留空让你手填。用户不知道还差几次，就不知道什么时候能"熬出头"。
//!   把这个进度显式展示出来，"再记 2 次就能自动填"比"不知道要记多少次"
//!   的体验差别巨大。
//!
//! ★ 一个必须守住的原则：**数字必须来自真实计数，不能推算**。
//!   样本数就是 `COUNT(*)`，启用状态就是 `rolling_average().is_some()`。
//!   任何"估计还差几次"的算法都会给出错误承诺。

use rusqlite::Connection;
use serde::Serialize;

use crate::core::auto_fill::{self, Observation};

/// 与 auto_fill.rs 保持一致。这里不重新定义，直接引用常量更安全。
const MIN_SAMPLES: usize = 3;

#[derive(Debug, Clone, Serialize)]
pub struct CalibRow {
    pub template_id: i64,
    pub task_code: String,
    pub name: String,
    pub cycle: String,
    /// 主要产出项的 item_code（取第一个 reward）
    pub item_code: String,
    /// 已采集的有效样本数（排除离群）
    pub samples: usize,
    /// 是否已启用滚动均值
    pub uses_rolling: bool,
    /// 距离启用还差几次。已启用为 0
    pub need_more: usize,
    /// 当前滚动均值（已启用才有）
    pub avg: Option<i64>,
}

/// 列出某游戏全部任务模板的自校准进度
pub fn progress(conn: &Connection, game_id: i64) -> rusqlite::Result<Vec<CalibRow>> {
    let mut stmt = conn.prepare(
        "SELECT id, task_code, name, cycle, rewards_json
         FROM task_templates
         WHERE game_id=?1 AND archived_at IS NULL
         ORDER BY CASE cycle WHEN 'daily' THEN 0 WHEN 'weekly' THEN 1
                             WHEN 'monthly' THEN 2 WHEN 'seasonal' THEN 3 ELSE 4 END",
    )?;

    let rows = stmt.query_map([game_id], |r| {
        Ok((
            r.get::<_, i64>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, String>(3)?,
            r.get::<_, Option<String>>(4)?,
        ))
    })?;

    let mut out = Vec::new();
    for row in rows {
        let (id, code, name, cycle, rewards) = row?;

        // 第一个产出项的 item_code。没有产出项的任务无法校准，直接给出 0 样本。
        let item_code = rewards
            .as_deref()
            .and_then(|s| serde_json::from_str::<Vec<serde_json::Value>>(s).ok())
            .and_then(|v| v.first().cloned())
            .and_then(|o| {
                // ★ 原先只读 `item_code`，而 rewards_json 里的字段名其实是 `item`
                //   （见 data/tasks/*.json、auto_fill::list_reward_codes）。
                //   字段名对不上 → item_code 恒为空 → 自校准面板对每一个任务都显示
                //   「0 样本，还需 3 次」，哪怕用户已经打了一个月卡。
                o.get("item_code")
                    .or_else(|| o.get("item"))
                    .and_then(|x| x.as_str())
                    .map(String::from)
            })
            .unwrap_or_default();

        let (samples, uses_rolling, avg) = if item_code.is_empty() {
            (0usize, false, None)
        } else {
            let hist = load_samples(conn, id, &item_code)?;
            let n = hist.len();
            match auto_fill::rolling_average(&hist) {
                Some((a, _)) => (n, true, Some(a)),
                None => (n, false, None),
            }
        };

        let need_more = if uses_rolling || samples >= MIN_SAMPLES {
            0
        } else {
            MIN_SAMPLES - samples
        };

        out.push(CalibRow {
            template_id: id,
            task_code: code,
            name,
            cycle,
            item_code,
            samples,
            uses_rolling,
            need_more,
            avg,
        });
    }

    Ok(out)
}

/// 取有效样本（排除离群）。与 completion::load_history 口径一致：
/// 只看 is_outlier=0，按时间倒序取最近 50 条。
fn load_samples(
    conn: &Connection,
    template_id: i64,
    item_code: &str,
) -> rusqlite::Result<Vec<Observation>> {
    let mut stmt = conn.prepare(
        "SELECT qty, observed_at FROM player_observations
         WHERE template_id=?1 AND item_code=?2 AND is_outlier=0
         ORDER BY observed_at DESC LIMIT 50",
    )?;
    // ★ 用函数指针而不是闭包：BUG-17/18 的教训，
    //   两个 match arm 各写闭包会导致 E0308（闭包类型唯一）。
    fn row_to_obs(r: &rusqlite::Row) -> rusqlite::Result<Observation> {
        Ok(Observation {
            qty: r.get(0)?,
            observed_at: r.get(1)?,
        })
    }
    let rows = stmt.query_map(rusqlite::params![template_id, item_code], row_to_obs)?;
    rows.collect()
}

#[derive(Debug, Clone, Serialize)]
pub struct CalibSummary {
    pub total: usize,
    /// 已启用滚动均值的任务数
    pub ready: usize,
    /// 已开始采集但还不够的任务数
    pub in_progress: usize,
    /// 一次样本都没有的任务数
    pub untouched: usize,
    /// 全部任务还需多少次观测才能全部启用
    pub remaining: usize,
}

/// 汇总。前端用来显示"还差 N 次观测，全部任务就能自动填值"
pub fn summary(rows: &[CalibRow]) -> CalibSummary {
    let total = rows.len();
    let ready = rows.iter().filter(|r| r.uses_rolling).count();
    let untouched = rows.iter().filter(|r| r.samples == 0).count();
    let in_progress = total - ready - untouched;
    let remaining = rows.iter().map(|r| r.need_more).sum();
    CalibSummary {
        total,
        ready,
        in_progress,
        untouched,
        remaining,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 种子库的每个任务都要能认出产出项() {
        // ★ 回归测试：这里原先只读 rewards_json 的 `item_code` 字段，
        //   而真实字段名是 `item`（见 data/tasks/*.json）。
        //   字段名对不上 → item_code 恒为空 → 自校准面板对每个任务都显示
        //   「0 样本，还需 3 次」，用户打再多卡也永远开启不了自动填值。
        let c = Connection::open_in_memory().unwrap();
        crate::data::migrate::run(&c).unwrap();
        let gid: i64 = c
            .query_row("SELECT id FROM games WHERE code='zsx'", [], |r| r.get(0))
            .unwrap();
        let rows = progress(&c, gid).unwrap();
        assert!(!rows.is_empty(), "诛仙应当有任务模板");
        for r in &rows {
            assert!(
                !r.item_code.is_empty(),
                "任务「{}」认不出产出项代码 —— 自校准会对它永远显示 0 样本",
                r.name
            );
        }
    }
}
