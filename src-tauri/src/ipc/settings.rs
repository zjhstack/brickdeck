// ★ v4.98.0 IPC：设置持久化 / 路径展示 / 开机自启 / 版本比对
//
// 四个看似不相干的入口放在同一个文件里，是因为它们共用同一件事：
// **「这个应用关于它自己的那些状态」** —— 配置存在哪、装在哪、开不开机自启、现在是什么版本。
// 界面上的「设置」页一次要把这四样全读出来，拆成四个文件只是增加跳转成本。
//
// ⚠️ 全部命令都只做「读写本应用自己的配置」，不碰任何游戏数据、不发任何网络请求。

use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use std::sync::Mutex;
use tauri::State;

use crate::core::autostart::AutostartState;
use crate::core::paths::AppPaths;
use crate::core::settings::{self, SettingRow};

type Db = Mutex<Connection>;

// ══════════════════════════════════════════════════════════════
// 一、设置读写（`settings` 表）
// ══════════════════════════════════════════════════════════════

#[tauri::command]
pub fn settings_get(db: State<Db>, key: String) -> Result<Option<String>, String> {
    let conn = db.lock().map_err(|e| format!("数据库正被占用，请稍后再试: {}", e))?;
    settings::get(&conn, &key)
}

#[tauri::command]
pub fn settings_set(db: State<Db>, key: String, value: String) -> Result<(), String> {
    let conn = db.lock().map_err(|e| format!("数据库正被占用，请稍后再试: {}", e))?;
    settings::set(&conn, &key, &value)
}

/// 列举设置行。prefix 传空串 / 不传 = 全量。
#[tauri::command]
pub fn settings_list(db: State<Db>, prefix: Option<String>) -> Result<Vec<SettingRow>, String> {
    let conn = db.lock().map_err(|e| format!("数据库正被占用，请稍后再试: {}", e))?;
    settings::list(&conn, prefix.as_deref())
}

/// 按前缀删除设置（界面「恢复默认」用），返回删除条数。
///
/// ⚠️ 空前缀会被后端拒绝 —— 那等于清空整张 settings 表，不是"恢复默认"是事故。
#[tauri::command]
pub fn settings_reset(db: State<Db>, prefix: String) -> Result<usize, String> {
    let conn = db.lock().map_err(|e| format!("数据库正被占用，请稍后再试: {}", e))?;
    settings::reset(&conn, &prefix)
}

// ══════════════════════════════════════════════════════════════
// 二、路径展示
// ══════════════════════════════════════════════════════════════

/// 应用实际使用的目录（界面「存储位置」用；不查库，纯路径解析）
#[tauri::command]
pub fn app_paths() -> Result<AppPaths, String> {
    // 不需要数据库：路径只取决于 LOCALAPPDATA，跟库开没开无关。
    Ok(crate::core::paths::app_paths())
}

// ══════════════════════════════════════════════════════════════
// 三、开机自启
// ══════════════════════════════════════════════════════════════

#[tauri::command]
pub fn autostart_get() -> Result<AutostartState, String> {
    crate::core::autostart::get()
}

#[tauri::command]
pub fn autostart_set(enabled: bool) -> Result<(), String> {
    crate::core::autostart::set(enabled)
}

// ══════════════════════════════════════════════════════════════
// 四、检查更新（★ 只读本地，绝不联网）
// ══════════════════════════════════════════════════════════════

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateInfo {
    /// 当前程序版本（编译期常量 core::version::CURRENT_VERSION）
    pub current: String,
    /// 本地库里登记过的最新版本；库里没有版本记录时为 None
    pub latest_known: Option<String>,
    /// 本地登记的最新版本是否比当前程序新
    pub has_newer: bool,
    /// 说明（界面直接显示，不许写"已检查到最新版本"这种联网口吻）
    pub note: String,
    /// 最新那条版本的更新说明（app_versions.summary）
    pub release_note: Option<String>,
}

/// 取 app_versions 里版本号最大的那一条。
///
/// ★ 必须按 major/minor/patch **三列数值**排序，绝不能按版本字符串排序：
///   字符串比较会得出 "4.10.0" < "4.9.0"（'1' < '9'）—— 一个真实的排序错误，
///   表现为"明明发了 4.10.0，更新页却说 4.9.0 是最新版"。
///   有一条测试专门钉死这个结论。
fn latest_known_version(conn: &Connection) -> (Option<String>, Option<String>) {
    let r = conn.query_row(
        "SELECT version, summary FROM app_versions
         ORDER BY major DESC, minor DESC, patch DESC, released_at DESC
         LIMIT 1",
        [],
        |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
    );
    match r {
        Ok((v, s)) => (Some(v), Some(s)),
        Err(_) => (None, None), // 表里没记录（新库/迁移没跑完）→ 如实报"不知道"
    }
}

#[tauri::command]
pub fn update_check(db: State<Db>) -> Result<UpdateInfo, String> {
    let conn = db.lock().map_err(|e| format!("数据库正被占用，请稍后再试: {}", e))?;
    let current = crate::core::version::CURRENT_VERSION.to_string();
    let (latest, summary) = latest_known_version(&conn);

    // ★ 用 SemVer 三元组比大小，不用字符串比
    let has_newer = match (&latest, crate::core::version::SemVer::parse(&current)) {
        (Some(l), Some(cur)) => crate::core::version::SemVer::parse(l)
            .map(|lv| lv > cur)
            .unwrap_or(false),
        _ => false,
    };

    let note = match &latest {
        None => "本版本只做本地版本比对，未配置联网更新服务器；本地库里还没有任何版本记录，无法判断是否有更新".to_string(),
        Some(l) => format!(
            "本版本只做本地版本比对，未配置联网更新服务器 —— 不会发起任何网络请求。\
             当前程序 {}，本地登记的最新版本 {}。",
            current, l
        ),
    };

    Ok(UpdateInfo {
        current,
        latest_known: latest,
        has_newer,
        note,
        release_note: summary,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mem() -> Connection {
        let c = Connection::open_in_memory().unwrap();
        crate::data::migrate::run(&c).unwrap();
        c
    }

    #[test]
    fn 最新版本按数值排序而不是字符串排序() {
        let c = mem();
        // ★ 钉死那个真实会错的结论：字符串比较 "4.10.0" < "4.9.0"（错）
        assert!(
            "4.10.0" < "4.9.0",
            "字符串比较确实会把 4.10.0 排在 4.9.0 前面（错），所以必须按数值排"
        );
        // ★ 清空种子再自己造版本：本测试钉的是「排序逻辑」，不是种子内容。
        //   种子里将来会有 4.99 / 4.100 这类更大的版本，留着它跑就会变成
        //   「断言随发版而变」—— 发一次版红一次，那是假守卫。
        //   （历史背景：种子 4.90.0~4.98.0 的 major 列曾被写成 10，已由
        //     scripts/seed_version.sql 改正 + 迁移 0054 回填老库；
        //     种子内容本身另有 `版本表三段数值必须与版本串一致` 守着。）
        c.execute("DELETE FROM app_versions", []).unwrap();
        for (v, mj, mn, p) in [("4.9.0", 4, 9, 0), ("4.10.0", 4, 10, 0), ("4.100.0", 4, 100, 0)] {
            c.execute(
                "INSERT OR REPLACE INTO app_versions (version,major,minor,patch,channel,summary,released_at,is_major,created_at) \
                 VALUES (?1,?2,?3,?4,'beta','说明',1,0,1)",
                rusqlite::params![v, mj, mn, p],
            )
            .unwrap();
        }
        let (latest, _) = latest_known_version(&c);
        assert_eq!(
            latest.unwrap(),
            "4.100.0",
            "必须按 major/minor/patch 数值取最大，字符串排序会错成 4.9.0"
        );

        // 只留 4.9 与 4.10：数值上 4.10 更新，字符串上 4.9 更大 —— 正是那一处要守的分歧
        c.execute("DELETE FROM app_versions WHERE version='4.100.0'", []).unwrap();
        assert_eq!(latest_known_version(&c).0.unwrap(), "4.10.0");
    }

    #[test]
    fn 版本比对不走网络且如实说明() {
        let c = mem();
        let cur = crate::core::version::CURRENT_VERSION.to_string();
        let (latest, summary) = latest_known_version(&c);
        assert!(latest.is_some(), "seed 里有版本记录");
        // 库里最新的应当就是当前版本（seed_version.sql 保证），所以 has_newer=false
        let has_newer = crate::core::version::SemVer::parse(latest.as_ref().unwrap()).unwrap()
            > crate::core::version::SemVer::parse(&cur).unwrap();
        assert!(!has_newer, "当前版本 {} 不该比库里最新 {} 旧", cur, latest.unwrap());
        assert!(summary.is_some(), "release_note 取 summary，不该为空");
    }

    #[test]
    fn 空版本表时不编造最新版本() {
        // 用一个没有 seed 的裸库模拟"表里没记录"
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch(
            "CREATE TABLE app_versions (version TEXT, major INTEGER, minor INTEGER, patch INTEGER, summary TEXT, released_at INTEGER);",
        )
        .unwrap();
        let (latest, summary) = latest_known_version(&c);
        assert_eq!(latest, None, "查不到就必须如实报 None，不能编一个版本号出来");
        assert_eq!(summary, None);
    }

    #[test]
    fn 设置命令层往返读写() {
        let c = mem();
        // 命令层是薄包装，测的是同一条 core 路径（为测 IPC 去造 Tauri State 不值得）
        settings::set(&c, "unit.a", "1").unwrap();
        assert_eq!(settings::get(&c, "unit.a").unwrap(), Some("1".into()));
        let rows = settings::list(&c, Some("unit.")).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].key, "unit.a");
        assert_eq!(settings::reset(&c, "unit.").unwrap(), 1);
    }

    #[test]
    fn 路径命令不查库也能返回且字段不编造() {
        let p = crate::core::paths::app_paths();
        // 取不到就必须是空串（绝不拿 "." 或临时目录顶替）
        if p.data_root.is_empty() {
            assert!(p.db.is_empty() && p.video.is_empty());
        } else {
            assert!(p.db.ends_with("brickdeck.db"), "实际 {}", p.db);
            assert!(p.video.ends_with("video"), "实际 {}", p.video);
            assert!(p.music.ends_with("music"), "实际 {}", p.music);
            assert!(p.gallery.ends_with("gallery"), "实际 {}", p.gallery);
            assert!(p.backups.ends_with("backups"), "实际 {}", p.backups);
        }
    }
}
