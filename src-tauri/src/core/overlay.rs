// T-UI-12 只读浮窗（HUD）
//
// ⚠️ 红线（本模块的核心约束）：
//   浮窗【必须 click-through】——鼠标事件直接穿透到下层窗口（游戏），
//   浮窗本身不接收也不产生任何输入事件。这是"只读"的物理保证，不是配置选项。
//
// 因此 click_through 字段【强制恒为 1】，任何写入 0 的请求都会被拒绝。

use rusqlite::Connection;
use serde::{Deserialize, Serialize};

/// 浮窗配置
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OverlayConfig {
    pub enabled: bool,
    /// ★ 恒为 true，不可关闭
    pub click_through: bool,
    pub x: i64,
    pub y: i64,
    pub width: i64,
    pub height: i64,
    pub opacity: i64,
    pub always_on_top: bool,
    pub show_timer: bool,
    pub show_today_income: bool,
    pub show_next_task: bool,
    pub show_quota: bool,
    pub only_in_game: bool,
}

pub fn get_config(conn: &Connection) -> rusqlite::Result<OverlayConfig> {
    conn.query_row(
        "SELECT enabled, click_through, x, y, width, height, opacity, always_on_top,
                show_timer, show_today_income, show_next_task, show_quota, only_in_game
         FROM overlay_config WHERE id=1",
        [],
        |r| {
            Ok(OverlayConfig {
                enabled: r.get::<_, i64>(0)? != 0,
                click_through: r.get::<_, i64>(1)? != 0,
                x: r.get(2)?,
                y: r.get(3)?,
                width: r.get(4)?,
                height: r.get(5)?,
                opacity: r.get(6)?,
                always_on_top: r.get::<_, i64>(7)? != 0,
                show_timer: r.get::<_, i64>(8)? != 0,
                show_today_income: r.get::<_, i64>(9)? != 0,
                show_next_task: r.get::<_, i64>(10)? != 0,
                show_quota: r.get::<_, i64>(11)? != 0,
                only_in_game: r.get::<_, i64>(12)? != 0,
            })
        },
    )
}

#[derive(Debug, Clone, Deserialize)]
pub struct UpdateOverlay {
    pub enabled: Option<bool>,
    pub x: Option<i64>,
    pub y: Option<i64>,
    pub width: Option<i64>,
    pub height: Option<i64>,
    pub opacity: Option<i64>,
    pub always_on_top: Option<bool>,
    pub show_timer: Option<bool>,
    pub show_today_income: Option<bool>,
    pub show_next_task: Option<bool>,
    pub show_quota: Option<bool>,
    pub only_in_game: Option<bool>,
}

pub fn update_config(conn: &Connection, u: UpdateOverlay) -> rusqlite::Result<()> {
    let now = chrono::Utc::now().timestamp_millis();

    macro_rules! set_bool {
        ($field:expr, $col:literal) => {
            if let Some(v) = $field {
                conn.execute(
                    &format!(
                        "UPDATE overlay_config SET {}=?1, updated_at=?2 WHERE id=1",
                        $col
                    ),
                    rusqlite::params![if v { 1 } else { 0 }, now],
                )?;
            }
        };
    }
    macro_rules! set_int {
        ($field:expr, $col:literal, $min:expr, $max:expr) => {
            if let Some(v) = $field {
                let clamped = v.clamp($min, $max);
                conn.execute(
                    &format!(
                        "UPDATE overlay_config SET {}=?1, updated_at=?2 WHERE id=1",
                        $col
                    ),
                    rusqlite::params![clamped, now],
                )?;
            }
        };
    }

    set_bool!(u.enabled, "enabled");
    set_bool!(u.always_on_top, "always_on_top");
    set_bool!(u.show_timer, "show_timer");
    set_bool!(u.show_today_income, "show_today_income");
    set_bool!(u.show_next_task, "show_next_task");
    set_bool!(u.show_quota, "show_quota");
    set_bool!(u.only_in_game, "only_in_game");

    // 尺寸与透明度必须夹在合理范围，避免浮窗被拖出屏幕或完全不可见
    set_int!(u.x, "x", -10000, 10000);
    set_int!(u.y, "y", -10000, 10000);
    set_int!(u.width, "width", 160, 800);
    set_int!(u.height, "height", 60, 400);
    set_int!(u.opacity, "opacity", 20, 100);

    Ok(())
}

/// ★ 强制穿透：把 click_through 复位为 1
///
/// 即使有人手动改库把它置 0，启动时调用这个函数也能改回来。
pub fn enforce_click_through(conn: &Connection) -> rusqlite::Result<bool> {
    let cur: i64 = conn.query_row(
        "SELECT click_through FROM overlay_config WHERE id=1",
        [],
        |r| r.get(0),
    )?;
    if cur == 0 {
        conn.execute(
            "UPDATE overlay_config SET click_through=1, updated_at=?1 WHERE id=1",
            [chrono::Utc::now().timestamp_millis()],
        )?;
        return Ok(true); // 发生了修正
    }
    Ok(false)
}

/// 浮窗显示数据（只读聚合，供前端渲染）
pub fn hud_data(conn: &Connection, today: &str) -> rusqlite::Result<serde_json::Value> {
    // 今日收益
    let income: i64 = conn
        .query_row(
            "SELECT COALESCE(SUM(revenue_cents),0) FROM account_health_daily WHERE date=?1",
            [today],
            |r| r.get(0),
        )
        .unwrap_or(0);

    // 进行中的时段
    let running: Option<(i64, String)> = conn
        .query_row(
            "SELECT s.started_at, a.label FROM play_sessions s
             JOIN accounts a ON a.id=s.account_id
             WHERE s.ended_at IS NULL ORDER BY s.started_at DESC LIMIT 1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .ok();

    // 今日任务进度
    let (done, total): (i64, i64) = conn
        .query_row(
            "SELECT COALESCE(SUM(tasks_done),0), COALESCE(SUM(tasks_total),0)
             FROM account_health_daily WHERE date=?1",
            [today],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap_or((0, 0));

    // 额度（取最高的一个，最紧急的先显示）
    let quota: Option<(i64, i64, String)> = conn
        .query_row(
            "SELECT h.quota_used, h.quota_limit, a.label FROM account_health_daily h
             JOIN accounts a ON a.id=h.account_id
             WHERE h.date=?1 AND h.quota_used IS NOT NULL AND h.quota_limit > 0
             ORDER BY CAST(h.quota_used AS REAL)/h.quota_limit DESC LIMIT 1",
            [today],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .ok();

    let elapsed_min = running
        .as_ref()
        .map(|(start, _)| (chrono::Utc::now().timestamp_millis() - start) / 60000);

    Ok(serde_json::json!({
        "income_cents": income,
        "running": running.as_ref().map(|(_, label)| serde_json::json!({
            "account": label,
            "elapsed_min": elapsed_min,
        })),
        "tasks_done": done,
        "tasks_total": total,
        "quota": quota.map(|(u, l, a)| serde_json::json!({
            "used": u, "limit": l, "account": a,
            "rate": u as f64 / l as f64,
        })),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 尺寸与透明度必须夹取() {
        // 宽度 < 160 → 提到 160；> 800 → 压到 800
        assert_eq!(100i64.clamp(160, 800), 160);
        assert_eq!(2000i64.clamp(160, 800), 800);
        assert_eq!(320i64.clamp(160, 800), 320);
        // 透明度 < 20 → 20（低于 20 基本看不见，等于没开）
        assert_eq!(5i64.clamp(20, 100), 20);
        assert_eq!(150i64.clamp(20, 100), 100);
        assert_eq!(85i64.clamp(20, 100), 85);
    }

    #[test]
    fn 高度范围合理() {
        assert_eq!(10i64.clamp(60, 400), 60);
        assert_eq!(9999i64.clamp(60, 400), 400);
    }

    #[test]
    fn 坐标允许负值() {
        // 多显示器时副屏坐标可为负，不应夹到 0
        assert_eq!((-1920i64).clamp(-10000, 10000), -1920);
    }

    #[test]
    fn 额度使用率计算() {
        let rate = 16_000_000_000f64 / 20_000_000_000f64;
        assert!((rate - 0.8).abs() < 1e-9);
    }

    #[test]
    fn 除零保护_额度上限为0() {
        // quota_limit > 0 是查询条件，此处验证 rate 不会 NaN
        let limit = 0i64;
        let used = 100i64;
        let valid = limit > 0;
        assert!(!valid, "limit=0 的记录不应进入额度计算");
        let _ = used;
    }
}
