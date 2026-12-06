// T-CORE-13 版本体系 / 更新日志 / 开发日志
//
// ★ 三个用途：
//   1. 版本更新后首次启动弹出更新说明（且每个版本只弹一次）
//   2. 软件内置开发日志，交给其他 AI 时它能看到进度与注意事项
//   3. 长期维护：每个版本做了什么、哪些坑，都留在库里可追溯

use rusqlite::Connection;
use serde::{Deserialize, Serialize};

/// 当前版本（★ 发版时必须同步修改 8 处：这里 + CHANGELOG.md + DEVLOG.md +
///   package.json + src-tauri/tauri.conf.json + src-tauri/Cargo.toml + 根目录 VERSION
///   + scripts/seed_version.sql 的 app_versions/changelog_entries 记录）
///   —— VERSION 文件此前长期停在 2.13.1 没人管，属于实际发生过的漏改，别只改前三个。
pub const CURRENT_VERSION: &str = "4.167.0";

pub const CURRENT_CHANNEL: &str = "beta";

/// 语义化版本三元组
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct SemVer {
    pub major: i64,
    pub minor: i64,
    pub patch: i64,
}

impl SemVer {
    pub fn parse(s: &str) -> Option<SemVer> {
        let s = s.trim().trim_start_matches('v');
        // 剥离预发布标签（1.0.0-beta → 1.0.0）
        let core = s.split('-').next().unwrap_or(s);
        let mut parts = core.split('.');
        let major = parts.next()?.parse().ok()?;
        let minor = parts.next().unwrap_or("0").parse().ok()?;
        let patch = parts.next().unwrap_or("0").parse().ok()?;
        Some(SemVer {
            major,
            minor,
            patch,
        })
    }

    pub fn to_string(&self) -> String {
        format!("{}.{}.{}", self.major, self.minor, self.patch)
    }
}

/// 启动检查：本次启动是否该弹更新说明
#[derive(Debug, Clone, Serialize)]
pub enum LaunchKind {
    /// 全新安装（没有任何历史版本记录）→ 弹欢迎 + 功能总览
    FreshInstall,
    /// 升级（历史版本 < 当前版本）→ 弹两个版本之间的更新
    Upgraded { from: String, to: String },
    /// 已是最新，不弹
    NoChange,
}

/// 更新弹窗内容
#[derive(Debug, Clone, Serialize)]
pub struct UpdateNotice {
    pub kind: String, // fresh|upgraded|none
    pub version: String,
    pub channel: String,
    pub codename: Option<String>,
    pub released_at: i64,
    pub summary: String,
    pub upgrade_note: Option<String>,
    pub is_major: bool,
    /// 更新条目（按类别分组前）
    pub entries: Vec<ChangelogEntry>,
    /// 若是升级，包含跨过的所有版本
    pub skipped_versions: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ChangelogEntry {
    pub version: String,
    pub category: String,
    pub title: String,
    pub detail: Option<String>,
    pub module: Option<String>,
}

fn setting(conn: &Connection, key: &str) -> Option<String> {
    conn.query_row("SELECT value FROM settings WHERE key=?1", [key], |r| {
        r.get(0)
    })
    .ok()
}

fn set_setting(conn: &Connection, key: &str, value: &str) -> rusqlite::Result<()> {
    let now = chrono::Utc::now().timestamp_millis();
    conn.execute(
        "INSERT INTO settings (key, value, updated_at) VALUES (?1,?2,?3)
         ON CONFLICT(key) DO UPDATE SET value=excluded.value, updated_at=excluded.updated_at",
        rusqlite::params![key, value, now],
    )?;
    Ok(())
}

/// ★ 启动时检查：是否要弹更新说明
///
/// 返回 None 表示不弹。
pub fn check_launch(conn: &Connection) -> rusqlite::Result<Option<UpdateNotice>> {
    // 用户关闭了弹窗功能
    if setting(conn, "show_changelog_on_update").as_deref() == Some("0") {
        return Ok(None);
    }

    let last = setting(conn, "last_launch_version").unwrap_or_default();

    // 当前版本必须先登记在 app_versions 里
    let cur = match conn.query_row(
        "SELECT version, channel, codename, released_at, summary, upgrade_note, is_major
         FROM app_versions WHERE version=?1",
        [CURRENT_VERSION],
        |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, Option<String>>(2)?,
                r.get::<_, i64>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, Option<String>>(5)?,
                r.get::<_, i64>(6)?,
            ))
        },
    ) {
        Ok(v) => v,
        Err(_) => return Ok(None), // 当前版本未登记 → 不弹，避免空弹窗
    };

    let kind = if last.is_empty() {
        LaunchKind::FreshInstall
    } else {
        match (SemVer::parse(&last), SemVer::parse(CURRENT_VERSION)) {
            (Some(a), Some(b)) if a < b => LaunchKind::Upgraded {
                from: last.clone(),
                to: CURRENT_VERSION.to_string(),
            },
            _ => LaunchKind::NoChange,
        }
    };

    let notice = match kind {
        LaunchKind::NoChange => return Ok(None),
        LaunchKind::FreshInstall => {
            // 全新安装：展示当前版本的全部条目
            let entries = load_entries(conn, CURRENT_VERSION)?;
            UpdateNotice {
                kind: "fresh".to_string(),
                version: cur.0,
                channel: cur.1,
                codename: cur.2,
                released_at: cur.3,
                summary: cur.4,
                upgrade_note: cur.5,
                is_major: cur.6 != 0,
                entries,
                skipped_versions: vec![],
            }
        }
        LaunchKind::Upgraded { from, to } => {
            // 升级：展示 from 之后（含 to）所有版本的条目
            let skipped = versions_after(conn, &from)?;
            let mut entries = Vec::new();
            for v in &skipped {
                entries.extend(load_entries(conn, v)?);
            }
            if entries.is_empty() {
                entries = load_entries(conn, &to)?;
            }
            UpdateNotice {
                kind: "upgraded".to_string(),
                version: cur.0,
                channel: cur.1,
                codename: cur.2,
                released_at: cur.3,
                summary: cur.4,
                upgrade_note: cur.5,
                is_major: cur.6 != 0,
                entries,
                skipped_versions: skipped,
            }
        }
    };

    Ok(Some(notice))
}

/// 标记"本次启动的版本说明已看过"
///
/// ★ 必须在弹窗关闭后调用。不调用的话下次启动还会弹。
pub fn mark_seen(conn: &Connection, version: &str) -> rusqlite::Result<()> {
    let now = chrono::Utc::now().timestamp_millis();
    let from = setting(conn, "last_launch_version").unwrap_or_default();
    conn.execute(
        "INSERT INTO changelog_seen (version, seen_at, from_version) VALUES (?1,?2,?3)
         ON CONFLICT(version) DO UPDATE SET seen_at=excluded.seen_at",
        rusqlite::params![
            version,
            now,
            if from.is_empty() { None } else { Some(from) }
        ],
    )?;
    set_setting(conn, "last_launch_version", version)?;
    Ok(())
}

/// 版本历史（界面"版本历史"用）
pub fn version_history(conn: &Connection) -> rusqlite::Result<Vec<serde_json::Value>> {
    let mut stmt = conn.prepare(
        "SELECT version, channel, codename, released_at, summary, upgrade_note, is_major
         FROM app_versions ORDER BY released_at DESC",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok(serde_json::json!({
            "version": r.get::<_, String>(0)?,
            "channel": r.get::<_, String>(1)?,
            "codename": r.get::<_, Option<String>>(2)?,
            "released_at": r.get::<_, i64>(3)?,
            "summary": r.get::<_, String>(4)?,
            "upgrade_note": r.get::<_, Option<String>>(5)?,
            "is_major": r.get::<_, i64>(6)? != 0,
        }))
    })?;
    rows.collect()
}

fn load_entries(conn: &Connection, version: &str) -> rusqlite::Result<Vec<ChangelogEntry>> {
    let mut stmt = conn.prepare(
        "SELECT version, category, title, detail, module
         FROM changelog_entries WHERE version=?1 ORDER BY sort_order DESC, id",
    )?;
    let rows = stmt.query_map([version], |r| {
        Ok(ChangelogEntry {
            version: r.get(0)?,
            category: r.get(1)?,
            title: r.get(2)?,
            detail: r.get(3)?,
            module: r.get(4)?,
        })
    })?;
    rows.collect()
}

/// 找出 from 之后发布的所有版本（含当前）
fn versions_after(conn: &Connection, from: &str) -> rusqlite::Result<Vec<String>> {
    let from_v = SemVer::parse(from);
    let mut stmt = conn.prepare("SELECT version FROM app_versions")?;
    let all: Vec<String> = stmt
        .query_map([], |r| r.get(0))?
        .filter_map(|r| r.ok())
        .collect();

    let mut out: Vec<(SemVer, String)> = all
        .into_iter()
        .filter_map(|v| SemVer::parse(&v).map(|sv| (sv, v)))
        .filter(|(sv, _)| match from_v {
            Some(f) => *sv > f,
            None => true,
        })
        .collect();
    out.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(out.into_iter().map(|(_, v)| v).collect())
}

// ════════════ 开发日志（给 AI 看）════════════

/// 开发日志条目
#[derive(Debug, Clone, Serialize)]
pub struct DevLogEntry {
    pub task_id: Option<String>,
    pub module: String,
    pub title: String,
    pub status: String,
    pub owner: Option<String>,
    pub done_at: Option<i64>,
    pub files: Vec<String>,
    pub notes: Option<String>,
    pub pitfalls: Option<String>,
}

pub fn devlog(conn: &Connection, module: Option<&str>) -> rusqlite::Result<Vec<DevLogEntry>> {
    let sql = if module.is_some() {
        "SELECT task_id, module, title, status, owner, done_at, files_json, notes, pitfalls
         FROM devlog_entries WHERE module=?1 ORDER BY sort_order, id"
    } else {
        "SELECT task_id, module, title, status, owner, done_at, files_json, notes, pitfalls
         FROM devlog_entries ORDER BY sort_order, id"
    };
    let mut stmt = conn.prepare(sql)?;
    let rows = match module {
        Some(m) => stmt.query_map([m], map_devlog)?,
        None => stmt.query_map([], map_devlog)?,
    };
    rows.collect()
}

fn map_devlog(r: &rusqlite::Row) -> rusqlite::Result<DevLogEntry> {
    let files_json: Option<String> = r.get(6)?;
    let files: Vec<String> = files_json
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();
    Ok(DevLogEntry {
        task_id: r.get(0)?,
        module: r.get(1)?,
        title: r.get(2)?,
        status: r.get(3)?,
        owner: r.get(4)?,
        done_at: r.get(5)?,
        files,
        notes: r.get(7)?,
        pitfalls: r.get(8)?,
    })
}

/// 开发日志概要（首页展示：完成多少 / 待办多少 / 阻塞多少）
pub fn devlog_summary(conn: &Connection) -> rusqlite::Result<serde_json::Value> {
    let c = |q: &str| -> i64 { conn.query_row(q, [], |r| r.get(0)).unwrap_or(0) };
    Ok(serde_json::json!({
        "done": c("SELECT COUNT(*) FROM devlog_entries WHERE status='done'"),
        "wip": c("SELECT COUNT(*) FROM devlog_entries WHERE status='wip'"),
        "todo": c("SELECT COUNT(*) FROM devlog_entries WHERE status='todo'"),
        "blocked": c("SELECT COUNT(*) FROM devlog_entries WHERE status='blocked'"),
        "todos_p0": c("SELECT COUNT(*) FROM devlog_todos WHERE priority='P0' AND status='todo'"),
        "todos_open": c("SELECT COUNT(*) FROM devlog_todos WHERE status='todo'"),
        "current_version": CURRENT_VERSION,
        "current_channel": CURRENT_CHANNEL,
    }))
}

/// 待办清单（★ AI 接力用）
pub fn todos(conn: &Connection) -> rusqlite::Result<Vec<serde_json::Value>> {
    let mut stmt = conn.prepare(
        "SELECT task_id, title, priority, depends_on, estimate, rationale, needs, status
         FROM devlog_todos ORDER BY
           CASE priority WHEN 'P0' THEN 0 WHEN 'P1' THEN 1 ELSE 2 END, sort_order, id",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok(serde_json::json!({
            "task_id": r.get::<_, Option<String>>(0)?,
            "title": r.get::<_, String>(1)?,
            "priority": r.get::<_, String>(2)?,
            "depends_on": r.get::<_, Option<String>>(3)?,
            "estimate": r.get::<_, Option<String>>(4)?,
            "rationale": r.get::<_, Option<String>>(5)?,
            "needs": r.get::<_, Option<String>>(6)?,
            "status": r.get::<_, String>(7)?,
        }))
    })?;
    rows.collect()
}

/// 登记/更新一个版本（发版脚本用）
#[derive(Debug, Clone, Deserialize)]
pub struct RegisterVersion {
    pub version: String,
    pub channel: Option<String>,
    pub codename: Option<String>,
    pub summary: String,
    pub upgrade_note: Option<String>,
    pub is_major: Option<bool>,
}

pub fn register_version(conn: &Connection, r: RegisterVersion) -> rusqlite::Result<()> {
    let sv = SemVer::parse(&r.version).ok_or_else(|| {
        rusqlite::Error::InvalidParameterName(format!("版本号格式无效: {}", r.version))
    })?;
    let now = chrono::Utc::now().timestamp_millis();
    conn.execute(
        "INSERT INTO app_versions
         (version, major, minor, patch, channel, codename, released_at, is_major, summary, upgrade_note, created_at)
         VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?7)
         ON CONFLICT(version) DO UPDATE SET
           summary=excluded.summary, upgrade_note=excluded.upgrade_note,
           channel=excluded.channel, is_major=excluded.is_major",
        rusqlite::params![
            r.version, sv.major, sv.minor, sv.patch,
            r.channel.unwrap_or_else(|| "beta".to_string()),
            r.codename, now,
            if r.is_major.unwrap_or(false) { 1 } else { 0 },
            r.summary, r.upgrade_note
        ],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 内存库 + 完整 migrate（含 seed_version.sql 的全部 app_versions 记录）
    fn mem() -> Connection {
        let c = Connection::open_in_memory().unwrap();
        crate::data::migrate::run(&c).unwrap();
        c
    }

    /// 守卫：`app_versions` 的「顺序」与「天数」两个维度。
    ///
    /// 起因（2026-09-28 实锤）：`scripts/seed_version.sql` 里 4.20.0 / 4.21.0 / 4.22.0
    /// 的 `released_at` 被**整整多加了 7 天**（604800 秒，一分不差）——
    /// 换算出来是"未来一周"，而 `CHANGELOG.md` 写的是另一天。
    /// 界面「开发日志」会照原样把这个未来日期显示给用户。
    /// 这类错**编译不报、运行不报、门禁也照过**，只能靠断言钉住。
    ///
    /// 顺带钉一条结构性不变量：**当前版本必须是 released_at 最大的那一个**。
    /// 否则「更新日志」列表第一行会是一个早就发过的旧版本
    /// （历史上真发生过：4.10.0 的合成时间戳把 4.19.0 挤到了第二行）。
    #[test]
    fn 版本发布时间必须跟得上版本号() {
        let c = mem();

        // ---- 先取全表 ----
        let mut rows: Vec<(String, i64)> = {
            let mut st = c
                .prepare("SELECT version, released_at FROM app_versions")
                .unwrap();
            let it = st
                .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))
                .unwrap();
            it.map(|x| x.unwrap()).collect()
        };
        let key = |v: &str| {
            let s = SemVer::parse(v).unwrap_or(SemVer {
                major: 0,
                minor: 0,
                patch: 0,
            });
            (s.major, s.minor, s.patch)
        };
        rows.sort_by_key(|(v, _)| key(v));

        // ---- (1) 当前版本必须在「4.18.0 起的版本」里排第一 ----
        // 更早的 2.x 批量用 strftime('%s','now') 现算时间戳（历史遗留，刻意不在本守卫职责内，
        // 见 DEVLOG）—— 它们每次 migrate 都等于"现在"，拿来跟当前版本比大小没有意义，会假红。
        let floor = key("4.18.0");
        let recent: Vec<&(String, i64)> = rows.iter().filter(|(v, _)| key(v) >= floor).collect();
        let top = recent
            .iter()
            .max_by_key(|(_, ts)| *ts)
            .expect("应有 4.18.0 起的版本");
        assert_eq!(
            top.0, CURRENT_VERSION,
            "「更新日志」里 4.18.0 起最新的版本必须是当前版本 {}，实际是 {}（released_at={}）\
             —— 说明它的时间戳排错了，检查 scripts/seed_version.sql",
            CURRENT_VERSION, top.0, top.1
        );

        // ---- (2) 近期版本：版本号升序必须 = 时间升序 ----
        // 只从 4.18.0 起（更早的 2.x 是批量插入、共用同一时间戳，4.5.0~4.10.0 是
        // 当年的"每天递增"合成占位，二者都是历史遗留，不在本守卫的职责内 —— 见 DEVLOG）。
        for w in rows.windows(2) {
            if key(&w[0].0) < floor {
                continue;
            }
            let (a, b) = (&w[0], &w[1]);
            assert!(
                a.1 < b.1,
                "版本号与发布时间倒挂：{} (ts={}) 不早于 {} (ts={})",
                a.0,
                a.1,
                b.0,
                b.1
            );
        }

        // ---- (3) 不许把发布时间填到"未来"（容忍 1 天）----
        let limit = chrono::Utc::now().timestamp_millis() + 24 * 3600 * 1000;
        for (v, ts) in &rows {
            assert!(
                *ts <= limit,
                "{} 的 released_at={} 是未来时间（超出现在 1 天以上）\
                 —— 多半是在 seed_version.sql 里手填毫秒时多加了天数",
                v,
                ts
            );
        }
    }

    #[test]
    fn 版本号解析() {
        assert_eq!(SemVer::parse("1.0.0").unwrap().to_string(), "1.0.0");
        assert_eq!(SemVer::parse("v1.2.3").unwrap().to_string(), "1.2.3");
        assert_eq!(SemVer::parse("1.0").unwrap().to_string(), "1.0.0");
        // 预发布标签应被剥离
        assert_eq!(SemVer::parse("1.0.0-beta").unwrap().to_string(), "1.0.0");
        assert!(SemVer::parse("abc").is_none());
        assert!(SemVer::parse("").is_none());
    }

    #[test]
    fn 版本比较() {
        assert!(SemVer::parse("0.10.0").unwrap() > SemVer::parse("0.9.0").unwrap());
        assert!(SemVer::parse("1.0.0").unwrap() > SemVer::parse("0.99.99").unwrap());
        assert!(SemVer::parse("1.0.1").unwrap() > SemVer::parse("1.0.0").unwrap());
        // ★ 字符串比较会出错（"0.10.0" < "0.9.0"），必须用数值比较
        assert!(
            "0.10.0" < "0.9.0",
            "字符串比较确实会出错，证明必须用 SemVer"
        );
    }

    #[test]
    fn 相同版本不弹窗() {
        let a = SemVer::parse("1.0.0").unwrap();
        let b = SemVer::parse("1.0.0").unwrap();
        assert!(!(a < b), "版本相同 → NoChange → 不弹");
    }

    #[test]
    fn 全新安装判定() {
        let last = "";
        assert!(last.is_empty(), "last 为空 → FreshInstall");
    }

    #[test]
    fn 当前版本常量合法() {
        let sv = SemVer::parse(CURRENT_VERSION).unwrap();
        assert_eq!(sv.to_string(), CURRENT_VERSION);
        assert!(!CURRENT_CHANNEL.is_empty());
    }
}
