// Phase 0：提醒调度器（纯信息层 —— 只读 SQLite，只发 Tauri 事件，绝不触碰游戏）
//
// ★ 它做什么：
//   后台线程每 ~300 秒评估三类"该提醒用户"的条件，命中就通过
//   `app.emit("reminder", payload)` 推一条事件给前端，由 ReminderHost 转成 toast。
//
// ★ 它绝不做什么（对照 AGENTS.md 六条红线）：
//   - 不向任何游戏发输入 / 不读游戏内存 / 不做注入（R1/R2/R3）
//   - 不做任何批量账号操作（R4）
//   - 不写任何游戏数据，只 SELECT 应用自己的表（game_events / cycle_reset_rules /
//     task_templates 等），全部是"查询 + 提醒"。
//
// ★ 去重（debounce）：进程内 Mutex<HashMap<key, last_fired_unix_secs>>，
//   同一 key 在 24h 内只发一次。key 形如 "cycle:<game>:<cycle>:<规则uuid>" /
//   "stale:<target_type>:<id>" / "event:<id>"。
//   ★ v4.75.0：周期键带上了规则 uuid —— 同周期可配多条重置规则（周一+周四），
//     只按 game+cycle 去重会让第二条规则永远吞在第一条的键里（配了等于没配）。
//
// ★ 为什么用 std::thread 而不是 tauri::async_runtime：
//   本工程 Cargo.toml 中 tauri 用 features=[] 且明确"不引 tokio 运行时"，
//   故用后台 OS 线程 + sleep 循环，零额外依赖、不抢 Tauri 调度。

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use chrono::TimeZone;
use rusqlite::Connection;
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};

use crate::core::cycle_reset::{Cycle, describe_rule, humanize_delta, next_reset_at_ms};
use crate::core::notifier;
use crate::core::staleness;

/// 每次评估间隔（秒）
const TICK_SECS: u64 = 300;
/// 周期重置"临近"窗口：下一次重置落在未来 24h 内才提醒
const CYCLE_WINDOW_MS: i64 = 86_400_000;
/// 去重窗口（秒）：同一 key 24h 内只发一次
const DEBOUNCE_SECS: i64 = 86_400;

/// 推给前端的提醒载荷
#[derive(Debug, Clone, Serialize)]
pub struct ReminderPayload {
    /// 去重键（前端无需关心，原样回显即可）
    pub key: String,
    /// "info" | "warn"
    pub level: String,
    pub title: String,
    pub body: String,
}

/// scheduler_status 命令返回
#[derive(Debug, Clone, Serialize)]
pub struct SchedulerStatus {
    pub next_check_in_secs: i64,
    pub fired_count: i64,
    pub tick_count: i64,
}

/// 去重记录在 settings 表里的 key（v4.39.0：从内存改为持久化）
const FIRED_KEY: &str = "reminder_fired";

/// 每轮 tick 最多走**系统通道**（通知 + 提示音）的条数。
///
/// ★ 为什么要有这个上限（v4.39.0）：`fired` 去重表原本只存内存，重启即清零 →
///   每次开软件都把同一批提醒重新弹一遍；而一个 tick 可能命中几十条，
///   每条又要起两次 PowerShell（通知一次、提示音一次）→ 用户看到的是"黑框一个接一个 +
///   通知刷屏"。除了根治黑框（`core::proc`）与持久化去重，这里再给单轮上限，
///   超出的合并成一条摘要，避免骚扰。界面内的提醒列表不受影响，照旧完整。
const MAX_ANNOUNCE_PER_TICK: usize = 3;

/// 调度器（内部状态，通过 Arc 在后台线程与 IPC 命令间共享）
pub struct Scheduler {
    /// key -> 上次触发 unix 秒
    fired: Mutex<HashMap<String, i64>>,
    /// 是否已从库里加载过 fired（只在首次 tick 加载一次）
    fired_loaded: AtomicBool,
    fired_count: AtomicU64,
    tick_count: AtomicU64,
    last_tick: Mutex<Option<Instant>>,
}

impl Scheduler {
    pub fn new() -> Arc<Scheduler> {
        Arc::new(Scheduler {
            fired: Mutex::new(HashMap::new()),
            fired_loaded: AtomicBool::new(false),
            fired_count: AtomicU64::new(0),
            tick_count: AtomicU64::new(0),
            last_tick: Mutex::new(None),
        })
    }

    pub fn status(&self) -> SchedulerStatus {
        // ★ 与下面 tick() 同一套写法：锁中毒（曾有线程持锁 panic）不应让「查状态」也崩，
        //   取回内层继续读即可。
        let next = match *self.last_tick.lock().unwrap_or_else(|e| e.into_inner()) {
            Some(t) => {
                let e = t.elapsed().as_secs();
                if e < TICK_SECS {
                    (TICK_SECS - e) as i64
                } else {
                    0
                }
            }
            None => TICK_SECS as i64,
        };
        SchedulerStatus {
            next_check_in_secs: next,
            fired_count: self.fired_count.load(Ordering::Relaxed) as i64,
            tick_count: self.tick_count.load(Ordering::Relaxed) as i64,
        }
    }

    /// 跑一次评估并推送事件
    pub fn tick(&self, app: &AppHandle, now_ms: i64) {
        // 单独作用域：先把 db 连接、fired 锁用完并释放，再 emit，
        // 避免 app 还被 State 借用着时调用 emit。
        let out = {
            let db = app.state::<Mutex<Connection>>();
            let conn = db.lock().unwrap_or_else(|e| e.into_inner());
            let mut fired = self.fired.lock().unwrap_or_else(|e| e.into_inner());
            // ★ v4.39.0：首次 tick 从库里恢复去重记录（跨重启生效）。
            //   以前 fired 只在内存，重启即清零 → 每次开软件都把同一批提醒重弹一遍。
            if !self.fired_loaded.swap(true, Ordering::SeqCst) {
                *fired = load_fired(&conn);
            }
            let mut out: Vec<ReminderPayload> = Vec::new();
            run_once(&conn, now_ms, &mut fired, &mut out);
            save_fired(&conn, &fired);
            out
        };

        for (i, p) in out.iter().enumerate() {
            // ★ 纯信息推送：失败静默忽略，绝不影响主流程
            let _ = app.emit("reminder", p);
            // ★ v4.36.0（M-E2）：同一条提醒再走一遍系统通道（Windows 通知 + 提示音），
            //   这样窗口最小化 / 被游戏盖住时也收得到。
            //   announce 内部永不返回错误，只把失败写进启动日志。
            // ★ v4.39.0：单轮上限 —— 只给前 MAX_ANNOUNCE_PER_TICK 条走系统通道，
            //   避免"一次命中几十条 → 通知刷屏"。界面内提醒列表照旧完整。
            if i < MAX_ANNOUNCE_PER_TICK {
                notifier::announce(app, p);
            }
            self.fired_count.fetch_add(1, Ordering::Relaxed);
        }

        // 超出上限的部分合并成一条摘要，信息不丢但不刷屏
        if out.len() > MAX_ANNOUNCE_PER_TICK {
            let rest = out.len() - MAX_ANNOUNCE_PER_TICK;
            let digest = ReminderPayload {
                key: format!("digest:{}", now_ms / 86_400_000),
                level: "info".into(),
                title: format!("另有 {} 条提醒", rest),
                body: "打开 BrickDeck 的「提醒」页可查看完整列表。".into(),
            };
            let _ = app.emit("reminder", &digest);
            notifier::announce(app, &digest);
        }
        self.tick_count.fetch_add(1, Ordering::Relaxed);
        *self.last_tick.lock().unwrap_or_else(|e| e.into_inner()) = Some(Instant::now());
    }
}

/// 启动后台调度线程。
///
/// ★ `scheduler` 是 Arc<Scheduler>：本函数把它 move 进后台线程用于 tick，
///   同时调用方（lib.rs setup）应 `app.manage(scheduler.clone())` 让
///   `scheduler_status` 命令能读到同一份状态。
pub fn start_scheduler(app: AppHandle, scheduler: Arc<Scheduler>) {
    std::thread::spawn(move || {
        // 启动后立即评估一次，之后每 TICK_SECS 秒一次
        loop {
            scheduler.tick(&app, now_ms());
            std::thread::sleep(Duration::from_secs(TICK_SECS));
        }
    });
}

/// 一次完整评估：三类条件分别求值，命中且未去重的追加进 out
fn run_once(
    conn: &Connection,
    now_ms: i64,
    fired: &mut HashMap<String, i64>,
    out: &mut Vec<ReminderPayload>,
) {
    let _ = cycle_deadlines(conn, now_ms, fired, out);
    let _ = stale_reminders(conn, now_ms, fired, out);
    let _ = event_reminders(conn, now_ms, fired, out);
    // ★ P4（v4.103.0）：自动清理到点就跑一次安全项（日志/启动日志/导出/快照/内存缓存）。
    //   失败静默，绝不影响提醒主流程；只清 risk=safe 项，绝不碰 careful 项（孤儿/公告原文）。
    match crate::core::cache::autoclean_run_if_due(conn, &crate::core::cache::dirs()) {
        Ok(true) => eprintln!("[scheduler] 自动清理已运行（仅安全项）"),
        Ok(false) => {}
        // ★ v4.151.0：清理失败写进日志（排期未推进，下个周期自动重试）；
        //   绝不因清理失败阻断提醒主流程。
        Err(e) => eprintln!("[scheduler] 自动清理失败（排期未推进，将重试）: {}", e),
    }
}

// ── 条件 1：周期重置临近 ──────────────────────────────
fn cycle_deadlines(
    conn: &Connection,
    now_ms: i64,
    fired: &mut HashMap<String, i64>,
    out: &mut Vec<ReminderPayload>,
) -> rusqlite::Result<()> {
    let now_dt = match chrono::Local.timestamp_millis_opt(now_ms).single() {
        Some(d) => d,
        None => return Ok(()),
    };
    let now_secs = now_ms / 1000;

    let mut gstmt = conn.prepare("SELECT id, name_cn FROM games ORDER BY id")?;
    let games = gstmt.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))?;
    for g in games {
        let (gid, gname) = g?;
        let mut stmt = conn.prepare(
            "SELECT uuid, cycle, reset_time, reset_weekday, reset_day, enabled
             FROM cycle_reset_rules WHERE game_id=?1 ORDER BY id",
        )?;
        let rows = stmt.query_map([gid], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, Option<String>>(2)?,
                r.get::<_, Option<i64>>(3)?,
                r.get::<_, Option<i64>>(4)?,
                r.get::<_, i64>(5)?,
            ))
        })?;
        for row in rows {
            // ★ v4.75.0：uuid 进元组 —— 同周期可有多条规则（周一+周四都重置的周本），
            //   去重键只按 game+cycle 会让第二条被第一条吞掉（用户收不到提醒），
            //   必须按规则行粒度去重。
            let (uuid, cycle_s, time, weekday, day, enabled) = row?;
            // ★ 与 cycle_reset::countdowns 一致：未启用 / 未配置时间 → 不产生
            if enabled == 0 || time.is_none() {
                continue;
            }
            let cycle = match Cycle::from_str(&cycle_s) {
                Some(c) => c,
                None => continue,
            };
            let missing = match cycle {
                Cycle::Weekly => weekday.is_none(),
                Cycle::Monthly => day.is_none(),
                Cycle::Daily => false,
            };
            if missing {
                continue;
            }
            // ★ 复用 core/cycle_reset 的"下次重置"算法（注入 now 便于测试）
            let t = time.as_deref().unwrap_or("");
            let next = match next_reset_at_ms(cycle, t, weekday, day, now_dt) {
                Some(n) => n,
                None => continue,
            };
            let delta = next - now_ms;
            if delta < 0 || delta > CYCLE_WINDOW_MS {
                continue;
            }
            // ★ v4.75.0：键里带 uuid（规则行 id）—— 同周期多条规则各自独立去重。
            //   ⚠️ 别改回 game+cycle：那正是多规则下「只有一条提醒能响」的根因。
            let key = format!("cycle:{}:{}:{}", gid, cycle_s, uuid);
            if !should_fire(fired, &key, now_secs) {
                continue;
            }
            // ★ v4.75.0：文案带具体重置点（如「每周四 06:00」）—— 同周期多条时
            //   不说清是哪一条，用户看到「每周周期即将重置」也不知道该做哪件事。
            let body = format!(
                "「{}」的{}将在 {} 重置",
                gname,
                describe_rule(cycle, t, weekday, day),
                humanize_delta(delta)
            );
            out.push(ReminderPayload {
                key: key.clone(),
                level: "warn".into(),
                title: "周期重置临近".into(),
                body,
            });
            mark_fired(fired, &key, now_secs);
        }
    }
    Ok(())
}

// ── 条件 2：数据过期（复用 core/staleness 的扫描结果）──────────────
fn stale_reminders(
    conn: &Connection,
    now_ms: i64,
    fired: &mut HashMap<String, i64>,
    out: &mut Vec<ReminderPayload>,
) -> rusqlite::Result<()> {
    let res = match staleness::scan(conn, None) {
        Ok(r) => r,
        Err(_) => return Ok(()),
    };
    let now_secs = now_ms / 1000;
    for it in &res.items {
        if it.level == "fresh" {
            continue;
        }
        let key = format!("stale:{}:{}", it.target_type, it.target_id);
        if !should_fire(fired, &key, now_secs) {
            continue;
        }
        let body = format!("「{}」（{}）需要核实", it.title, it.label);
        out.push(ReminderPayload {
            key: key.clone(),
            level: "warn".into(),
            title: "数据过期".into(),
            body,
        });
        mark_fired(fired, &key, now_secs);
    }
    Ok(())
}

// ── 条件 3：game_events 待提醒 ─────────────────────────
//   remind_json 形如 [{"offset_min":30},{"offset_min":10}]，表示"开始前 N 分钟提醒"。
//   当 now 落在 [remind_at, start_at] 窗口内、且本 key 24h 内没发过，就提醒一次。
fn event_reminders(
    conn: &Connection,
    now_ms: i64,
    fired: &mut HashMap<String, i64>,
    out: &mut Vec<ReminderPayload>,
) -> rusqlite::Result<()> {
    let mut stmt = conn.prepare(
        "SELECT id, name, start_at, remind_json FROM game_events
         WHERE start_at IS NOT NULL AND remind_json IS NOT NULL
           AND remind_json <> '' AND start_at > ?1",
    )?;
    let rows = stmt.query_map([now_ms], |r| {
        Ok((
            r.get::<_, i64>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, i64>(2)?,
            r.get::<_, String>(3)?,
        ))
    })?;
    let now_secs = now_ms / 1000;
    for row in rows {
        let (id, name, start_at, rj) = row?;
        let arr: Vec<serde_json::Value> = serde_json::from_str(&rj).unwrap_or_default();
        let mut hit = false;
        for v in &arr {
            let off = v.get("offset_min").and_then(|x| x.as_i64()).unwrap_or(0);
            if off < 0 {
                continue;
            }
            let remind_at = start_at - off * 60_000;
            // now 已进入"该提醒"的时间窗（且事件尚未开始）
            if remind_at <= now_ms && now_ms <= start_at {
                hit = true;
                break;
            }
        }
        if !hit {
            continue;
        }
        let key = format!("event:{}", id);
        if !should_fire(fired, &key, now_secs) {
            continue;
        }
        out.push(ReminderPayload {
            key: key.clone(),
            level: "info".into(),
            title: name.clone(),
            body: "即将开始，注意关注".into(),
        });
        mark_fired(fired, &key, now_secs);
    }
    Ok(())
}

// ── 去重辅助 ──────────────────────────────────────────
fn should_fire(fired: &HashMap<String, i64>, key: &str, now_secs: i64) -> bool {
    match fired.get(key) {
        Some(&last) => (now_secs - last) >= DEBOUNCE_SECS,
        None => true,
    }
}

fn mark_fired(fired: &mut HashMap<String, i64>, key: &str, now_secs: i64) {
    fired.insert(key.to_string(), now_secs);
}

/// 从 settings 表读回去重记录（v4.39.0：跨重启去重）
///
/// 读不到 / 解析不出就退回空表 —— 大不了重弹一轮，绝不让一个"读偏好"的动作报错。
fn load_fired(conn: &Connection) -> HashMap<String, i64> {
    conn.query_row(
        "SELECT value FROM settings WHERE key=?1",
        [FIRED_KEY],
        |r| r.get::<_, String>(0),
    )
    .ok()
    .and_then(|s| serde_json::from_str::<HashMap<String, i64>>(&s).ok())
    .unwrap_or_default()
}

/// 把去重记录写回 settings（失败静默：丢了去重记录顶多重弹一次，不该影响主流程）
fn save_fired(conn: &Connection, fired: &HashMap<String, i64>) {
    let v = match serde_json::to_string(fired) {
        Ok(v) => v,
        Err(_) => return,
    };
    let _ = conn.execute(
        "INSERT INTO settings (key, value, updated_at) VALUES (?1,?2,?3)
         ON CONFLICT(key) DO UPDATE SET value=excluded.value, updated_at=excluded.updated_at",
        rusqlite::params![FIRED_KEY, v, now_ms()],
    );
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
    use chrono::TimeZone;
    use rusqlite::Connection;
    use std::collections::HashMap;

    /// 内存库 + 跑完整迁移，得到与真实运行一致的表结构
    fn open() -> Connection {
        let c = Connection::open_in_memory().unwrap();
        crate::data::migrate::run(&c).unwrap();
        c
    }

    fn add_game(c: &Connection, id: i64, code: &str, name: &str) {
        c.execute(
            "INSERT INTO games (id, uuid, code, name_cn, created_at, updated_at)
             VALUES (?1,?2,?3,?4,?5,?5)",
            rusqlite::params![id, format!("g-{}-{}", code, id), code, name, 0],
        )
        .unwrap();
    }

    fn add_cycle(
        c: &Connection,
        gid: i64,
        uuid: &str,
        cycle: &str,
        time: &str,
        weekday: Option<i64>,
        day: Option<i64>,
    ) {
        c.execute(
            "INSERT INTO cycle_reset_rules
              (uuid, game_id, cycle, reset_time, reset_weekday, reset_day, confidence, enabled, created_at, updated_at)
             VALUES (?1,?2,?3,?4,?5,?6,'unconfirmed',1,0,0)",
            rusqlite::params![uuid, gid, cycle, time, weekday, day],
        )
        .unwrap();
    }

    /// 固定时刻：2024-01-01 12:00:00 本地（周一）
    fn fixed_now() -> i64 {
        chrono::Local
            .with_ymd_and_hms(2024, 1, 1, 12, 0, 0)
            .unwrap()
            .timestamp_millis()
    }

    #[test]
    fn 周期内24小时内触发提醒() {
        let c = open();
        add_game(&c, 9001, "t1", "测试游戏");
        // 每日 14:00：now=12:00 → 2h 后重置，落在 24h 窗口内
        add_cycle(&c, 9001, "cr-9001-daily", "daily", "14:00", None, None);
        let mut fired: HashMap<String, i64> = HashMap::new();
        let mut out: Vec<ReminderPayload> = Vec::new();
        cycle_deadlines(&c, fixed_now(), &mut fired, &mut out).unwrap();
        assert!(
            out.iter()
                .any(|p| p.key == "cycle:9001:daily:cr-9001-daily"),
            "应产生周期重置提醒，实际: {:?}",
            out
        );
        let p = out
            .iter()
            .find(|p| p.key == "cycle:9001:daily:cr-9001-daily")
            .unwrap();
        assert_eq!(p.level, "warn");
        assert_eq!(p.title, "周期重置临近");
    }

    #[test]
    fn 周期内24小时去重不重复触发() {
        let c = open();
        add_game(&c, 9001, "t1", "测试游戏");
        add_cycle(&c, 9001, "cr-9001-daily", "daily", "14:00", None, None);
        let mut fired: HashMap<String, i64> = HashMap::new();
        let mut out1: Vec<ReminderPayload> = Vec::new();
        cycle_deadlines(&c, fixed_now(), &mut fired, &mut out1).unwrap();
        assert!(out1
            .iter()
            .any(|p| p.key == "cycle:9001:daily:cr-9001-daily"));
        // 同一次 now 再评估：已被记录，24h 内不应重复
        let mut out2: Vec<ReminderPayload> = Vec::new();
        cycle_deadlines(&c, fixed_now(), &mut fired, &mut out2).unwrap();
        assert!(
            !out2
                .iter()
                .any(|p| p.key == "cycle:9001:daily:cr-9001-daily"),
            "24h 内同一 key 不应重复触发"
        );
    }

    #[test]
    fn 周期远于24小时不触发() {
        let c = open();
        add_game(&c, 9002, "t2", "周更游戏");
        // 2024-01-01 是周一；每周日(7) 06:00 → 约 6 天后，远超 24h
        add_cycle(&c, 9002, "cr-9002-weekly", "weekly", "06:00", Some(7), None);
        let mut fired: HashMap<String, i64> = HashMap::new();
        let mut out: Vec<ReminderPayload> = Vec::new();
        cycle_deadlines(&c, fixed_now(), &mut fired, &mut out).unwrap();
        assert!(
            !out.iter()
                .any(|p| p.key == "cycle:9002:weekly:cr-9002-weekly"),
            "6 天后的周期不应触发提醒，实际: {:?}",
            out
        );
    }

    // ── v4.75.0：同周期多条规则，提醒不许互相吞 ─────────────────────
    //
    // ★ 真实形态：DNF 式周本周一/二/四/六都重置。旧实现的去重键是
    //   `game+cycle`（不含规则行），同周期第二条直接撞键 → 只有一条提醒能响，
    //   用户按周四配的规则永远收不到提醒（配置了等于没配）。

    #[test]
    fn 同周期多条规则各自独立触发提醒() {
        let c = open();
        add_game(&c, 9003, "multi", "多重置游戏");
        // 2024-01-01 是周一 12:00。周一 14:00 → 2h 后（窗口内）；
        // 周四 06:00 → 周三/周四…取 2024-01-04（周四）06:00 ≈ 2.75 天后（窗口外）。
        // 想要两条都在 24h 窗口内，用「每日 14:00 + 每日 18:00」更直接：
        add_cycle(&c, 9003, "cr-9003-daily-a", "daily", "14:00", None, None);
        add_cycle(&c, 9003, "cr-9003-daily-b", "daily", "18:00", None, None);
        let mut fired: HashMap<String, i64> = HashMap::new();
        let mut out: Vec<ReminderPayload> = Vec::new();
        cycle_deadlines(&c, fixed_now(), &mut fired, &mut out).unwrap();
        let a = out
            .iter()
            .find(|p| p.key == "cycle:9003:daily:cr-9003-daily-a");
        let b = out
            .iter()
            .find(|p| p.key == "cycle:9003:daily:cr-9003-daily-b");
        assert!(a.is_some(), "第一条每日规则必须触发，实际: {:?}", out);
        assert!(
            b.is_some(),
            "同周期第二条规则也必须触发（旧实现会被第一条吞掉），实际: {:?}",
            out
        );
        // 文案必须带具体重置点 —— 不说清是哪一条，用户不知道该做哪件事
        assert!(
            a.unwrap().body.contains("每日 14:00"),
            "提醒文案必须含具体重置点，实际: {}",
            a.unwrap().body
        );
        assert!(b.unwrap().body.contains("每日 18:00"));
    }

    #[test]
    fn 同周期多条规则去重互不影响() {
        let c = open();
        add_game(&c, 9003, "multi", "多重置游戏");
        add_cycle(&c, 9003, "cr-9003-daily-a", "daily", "14:00", None, None);
        add_cycle(&c, 9003, "cr-9003-daily-b", "daily", "18:00", None, None);
        let mut fired: HashMap<String, i64> = HashMap::new();
        let mut out1: Vec<ReminderPayload> = Vec::new();
        cycle_deadlines(&c, fixed_now(), &mut fired, &mut out1).unwrap();
        // ⚠️ open() 会跑 seed，库里还有其他游戏的规则 —— 只数本游戏 9003 的键，
        //   否则 seed 数据一改这条测试就红（它测的是去重粒度，不是全局条数）。
        let mine1: Vec<&ReminderPayload> = out1
            .iter()
            .filter(|p| p.key.starts_with("cycle:9003:"))
            .collect();
        assert_eq!(mine1.len(), 2, "首轮本游戏两条都应触发");
        let mut out2: Vec<ReminderPayload> = Vec::new();
        cycle_deadlines(&c, fixed_now(), &mut fired, &mut out2).unwrap();
        let mine2: Vec<&ReminderPayload> = out2
            .iter()
            .filter(|p| p.key.starts_with("cycle:9003:"))
            .collect();
        assert!(mine2.is_empty(), "两条都记入 fired 后都不应重复");
    }

    // ── v4.39.0：去重记录跨重启持久化（原先只在内存，重启即清零 → 重弹一遍）──

    #[test]
    fn 去重记录能存取往返() {
        let c = open();
        // 库里本来没有这一行
        assert!(load_fired(&c).is_empty());

        let mut fired: HashMap<String, i64> = HashMap::new();
        fired.insert("cycle:1:daily".into(), 1_700_000_000);
        fired.insert("stale:money".into(), 1_700_000_100);
        save_fired(&c, &fired);

        let back = load_fired(&c);
        assert_eq!(back.len(), 2);
        assert_eq!(back.get("cycle:1:daily"), Some(&1_700_000_000));
        assert_eq!(back.get("stale:money"), Some(&1_700_000_100));

        // 再写一次应覆盖（upsert），不报 UNIQUE 冲突
        let mut fired2: HashMap<String, i64> = HashMap::new();
        fired2.insert("cycle:1:daily".into(), 1_800_000_000);
        save_fired(&c, &fired2);
        let back2 = load_fired(&c);
        assert_eq!(back2.len(), 1, "应覆盖而不是追加");
        assert_eq!(back2.get("cycle:1:daily"), Some(&1_800_000_000));
    }

    #[test]
    fn 去重记录坏掉时退回空表而不是炸掉() {
        let c = open();
        c.execute(
            "INSERT INTO settings (key,value,updated_at) VALUES (?1,?2,0)",
            rusqlite::params![FIRED_KEY, "{这不是合法JSON"],
        )
        .unwrap();
        assert!(
            load_fired(&c).is_empty(),
            "解析不出就该退回空表（顶多重弹一轮），不能 panic"
        );
    }
}
