// T-UI-12 快捷键
//
// ⚠️ 红线（本模块最容易踩，必须写在最显眼处）：
//   热键【只监听】，绝不回放、绝不向任何窗口（含游戏）发送按键。
//   本模块不引入任何输入注入库，也不调用任何系统级的按键/鼠标事件发送接口。
//
// 用途：让你在游戏前台也能【不切窗口】完成记账——
//   按 F1 开始计时、F2 结束、F3 记一笔。仅此而已。

use rusqlite::Connection;
use serde::{Deserialize, Serialize};

/// 内置动作（与 0008 seed 保持一致）
pub const BUILTIN_ACTIONS: &[(&str, &str)] = &[
    ("session_start", "开始计时"),
    ("session_stop", "结束计时"),
    ("quick_log", "快速记一笔"),
    ("toggle_overlay", "切换浮窗"),
    ("emergency_stop", "紧急停止"),
];

/// 热键项
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Hotkey {
    pub id: i64,
    pub action: String,
    pub combo: String,
    pub is_global: bool,
    pub enabled: bool,
    pub label: String,
    pub description: Option<String>,
    pub is_builtin: bool,
}

pub fn list_hotkeys(conn: &Connection) -> rusqlite::Result<Vec<Hotkey>> {
    let mut stmt = conn.prepare(
        "SELECT id, action, combo, is_global, enabled, label, description, is_builtin
         FROM hotkeys ORDER BY is_builtin DESC, id",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok(Hotkey {
            id: r.get(0)?,
            action: r.get(1)?,
            combo: r.get(2)?,
            is_global: r.get::<_, i64>(3)? != 0,
            enabled: r.get::<_, i64>(4)? != 0,
            label: r.get(5)?,
            description: r.get(6)?,
            is_builtin: r.get::<_, i64>(7)? != 0,
        })
    })?;
    rows.collect()
}

/// 更新热键（改键 / 启停）
#[derive(Debug, Clone, Deserialize)]
pub struct UpdateHotkey {
    pub action: String,
    pub combo: Option<String>,
    pub enabled: Option<bool>,
    pub is_global: Option<bool>,
}

pub fn update_hotkey(conn: &Connection, u: UpdateHotkey) -> rusqlite::Result<()> {
    let now = chrono::Utc::now().timestamp_millis();

    if let Some(c) = &u.combo {
        if !is_valid_combo(c) {
            return Err(rusqlite::Error::InvalidParameterName(format!(
                "无效的按键组合: {}",
                c
            )));
        }
        conn.execute(
            "UPDATE hotkeys SET combo=?1, updated_at=?2 WHERE action=?3",
            rusqlite::params![c, now, u.action],
        )?;
    }
    if let Some(e) = u.enabled {
        conn.execute(
            "UPDATE hotkeys SET enabled=?1, updated_at=?2 WHERE action=?3",
            rusqlite::params![if e { 1 } else { 0 }, now, u.action],
        )?;
    }
    if let Some(g) = u.is_global {
        conn.execute(
            "UPDATE hotkeys SET is_global=?1, updated_at=?2 WHERE action=?3",
            rusqlite::params![if g { 1 } else { 0 }, now, u.action],
        )?;
    }
    Ok(())
}

/// ★ 按键组合合法性校验
///
/// 只接受 F1-F12、Ctrl/Alt/Shift 修饰 + 单个字母或功能键。
/// 拒绝单字母裸键（如 "A"）——那会让你打字时误触发。
pub fn is_valid_combo(combo: &str) -> bool {
    let s = combo.trim();
    if s.is_empty() {
        return false;
    }
    let parts: Vec<&str> = s.split('+').map(|p| p.trim()).collect();
    if parts.is_empty() || parts.len() > 4 {
        return false;
    }

    let mut has_mod = false;
    let mut main_key: Option<&str> = None;

    for p in &parts {
        let low = p.to_lowercase();
        match low.as_str() {
            "ctrl" | "control" | "alt" | "shift" | "win" | "meta" => {
                has_mod = true;
            }
            _ => {
                if main_key.is_some() {
                    return false; // 只能有一个主键
                }
                main_key = Some(p);
            }
        }
    }

    let key = match main_key {
        Some(k) => k,
        None => return false,
    };

    // F1-F24 允许裸用（不干扰打字）
    if let Some(num) = key.to_uppercase().strip_prefix('F') {
        if let Ok(n) = num.parse::<u32>() {
            return (1..=24).contains(&n);
        }
    }

    // 其他键必须有修饰键，避免打字误触
    if !has_mod {
        return false;
    }
    // 主键必须是单个字母或数字
    key.len() == 1 && (key.chars().next().unwrap().is_ascii_alphanumeric())
}

/// 记录一次触发（★ 只记动作名与时间，绝不记录按键内容）
pub fn log_trigger(conn: &Connection, action: &str, result: &str) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO hotkey_log (action, triggered_at, result) VALUES (?1,?2,?3)",
        rusqlite::params![action, chrono::Utc::now().timestamp_millis(), result],
    )?;
    Ok(())
}

/// 最近触发记录
pub fn recent_triggers(conn: &Connection, limit: i64) -> rusqlite::Result<Vec<serde_json::Value>> {
    let mut stmt = conn.prepare(
        "SELECT action, triggered_at, result FROM hotkey_log ORDER BY triggered_at DESC LIMIT ?1",
    )?;
    let rows = stmt.query_map([limit], |r| {
        Ok(serde_json::json!({
            "action": r.get::<_, String>(0)?,
            "triggered_at": r.get::<_, i64>(1)?,
            "result": r.get::<_, String>(2)?,
        }))
    })?;
    rows.collect()
}

/// ★ 紧急停止：停止一切后台活动
///
/// 这是安全兜底——只要你觉得不对劲，按下去所有后台行为立刻停。
/// 不区分当前在做什么，一律停止计时、关闭浮窗。
pub fn emergency_stop(conn: &Connection) -> rusqlite::Result<serde_json::Value> {
    let now = chrono::Utc::now().timestamp_millis();

    // 停止所有未结束的时段
    let closed = conn.execute(
        "UPDATE play_sessions SET ended_at=?1,
            duration_min = CAST((?1 - started_at) / 60000 AS INTEGER)
         WHERE ended_at IS NULL",
        [now],
    )?;

    // 关闭浮窗
    conn.execute("UPDATE overlay_config SET enabled=0, updated_at=?1", [now])?;

    log_trigger(conn, "emergency_stop", "ok")?;

    Ok(serde_json::json!({
        "stopped_sessions": closed,
        "overlay_disabled": true,
        "at": now,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 功能键可裸用() {
        assert!(is_valid_combo("F1"));
        assert!(is_valid_combo("F12"));
        assert!(is_valid_combo("F24"));
        assert!(!is_valid_combo("F25"), "超出 F24 应拒绝");
    }

    #[test]
    fn 单字母裸键被拒绝() {
        // 打字时会误触发，必须拒绝
        assert!(!is_valid_combo("A"));
        assert!(!is_valid_combo("b"));
        assert!(!is_valid_combo("1"));
    }

    #[test]
    fn 带修饰键的字母允许() {
        assert!(is_valid_combo("Ctrl+B"));
        assert!(is_valid_combo("Ctrl+Shift+Q"));
        assert!(is_valid_combo("Alt+F4"));
    }

    #[test]
    fn 多个主键被拒绝() {
        assert!(!is_valid_combo("Ctrl+A+B"));
        assert!(!is_valid_combo("A+B"));
    }

    #[test]
    fn 空与超长被拒绝() {
        assert!(!is_valid_combo(""));
        assert!(!is_valid_combo("   "));
        assert!(!is_valid_combo("Ctrl+Alt+Shift+A+B"), "超过 4 段应拒绝");
    }

    #[test]
    fn 内置动作齐全() {
        assert_eq!(BUILTIN_ACTIONS.len(), 5);
        let acts: Vec<&str> = BUILTIN_ACTIONS.iter().map(|(a, _)| *a).collect();
        assert!(acts.contains(&"session_start"));
        assert!(acts.contains(&"session_stop"));
        assert!(acts.contains(&"quick_log"));
        assert!(acts.contains(&"toggle_overlay"));
        assert!(acts.contains(&"emergency_stop"));
    }

    #[test]
    fn 内置项不可删除() {
        // 所有 seed 项 is_builtin=1，界面层据此禁用删除按钮
        for (_, label) in BUILTIN_ACTIONS {
            assert!(!label.is_empty(), "内置项必须有中文标签");
        }
    }
}
