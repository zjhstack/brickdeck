// T-CORE-14 结构化日志（v4.5.0）
//
// ★ 为什么新增这一层（此前真实存在的缺口）：
//   之前业务层（core/*）没有任何结构化日志 —— 出错只靠返回 Err(String)，
//   调用链上的「进了哪个函数 / 入参是什么 / 影响几行 / 花了多久」全靠猜。
//   前端也只有 console + 注释式纪律（"出错要 toast，别静默"）。
//   用户明确要求的「完善的错误处理与日志机制」正是要补这里。
//
// 设计约束（与现有架构保持一致，不引入新依赖 / 新框架）：
//   - core 是纯逻辑层，不依赖 Tauri State/AppHandle（保持可单测）。
//     所以日志目标**内置**为应用数据目录下的日志文件，不靠注入。
//   - 路径：Windows → %LOCALAPPDATA%\com.brickdeck.app\logs；
//     其他平台 → $HOME/.local/share/com.brickdeck.app\logs。
//     可用环境变量 BRICKDECK_LOG_DIR 覆盖（测试用，也是部署时指定目录的唯一入口）。
//   - 每条日志是一行 JSON：{ts, level, module, action, msg, ...kv}。
//   - **绝不**因日志 IO 失败影响业务：任何错误都静默吞掉（best-effort）。
//   - 级别过滤：环境变量 BRICKDECK_LOG_LEVEL（debug/info/warn/error，默认 info）。
//   - 与现有 core::boot::log（仅启动期、写 startup.log）互补，不冲突、不重复。

use std::sync::atomic::{AtomicU8, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    Debug = 0,
    Info = 1,
    Warn = 2,
    Error = 3,
}

impl Level {
    pub fn as_str(self) -> &'static str {
        match self {
            Level::Debug => "DEBUG",
            Level::Info => "INFO",
            Level::Warn => "WARN",
            Level::Error => "ERROR",
        }
    }
}

fn level_from_str(s: &str) -> Level {
    match s.to_ascii_lowercase().as_str() {
        "debug" => Level::Debug,
        "info" => Level::Info,
        "warn" | "warning" => Level::Warn,
        "error" => Level::Error,
        _ => Level::Info,
    }
}

static MIN_LEVEL: AtomicU8 = AtomicU8::new(Level::Info as u8);

/// 运行时调最低级别（一般不改；默认走环境变量 BRICKDECK_LOG_LEVEL）
pub fn set_min_level(l: Level) {
    MIN_LEVEL.store(l as u8, Ordering::Relaxed);
}

fn min_level() -> Level {
    // 每次都先读环境变量（便于部署时改），再读原子变量兜底
    if let Ok(v) = std::env::var("BRICKDECK_LOG_LEVEL") {
        let l = level_from_str(v.trim());
        MIN_LEVEL.store(l as u8, Ordering::Relaxed);
    }
    // transmute 安全：u8 取值域就是 Level 的四个枚举值（0..=3）
    unsafe { std::mem::transmute(MIN_LEVEL.load(Ordering::Relaxed)) }
}

/// ★ pub 是给 core::paths::logs() / core::cache 用的（缓存扫描必须清**真正写日志的那个**目录）。
///   里面认 BRICKDECK_LOG_DIR 覆盖，调用方不要自己再拼一份。
pub fn log_dir() -> Option<std::path::PathBuf> {
    if let Ok(d) = std::env::var("BRICKDECK_LOG_DIR") {
        let d = d.trim();
        if !d.is_empty() {
            return Some(std::path::PathBuf::from(d));
        }
    }
    #[cfg(windows)]
    {
        std::env::var("LOCALAPPDATA")
            .ok()
            .map(|p| std::path::PathBuf::from(p).join("com.brickdeck.app").join("logs"))
    }
    #[cfg(not(windows))]
    {
        std::env::var("HOME").ok().map(|h| {
            std::path::PathBuf::from(h)
                .join(".local/share")
                .join("com.brickdeck.app")
                .join("logs")
        })
    }
}

/// 用「自纪元天数」当文件名片段：跨时区也不会一天裂成两个文件
fn day_stamp() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    format!("{}", secs / 86400)
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// 把一条日志写到**指定目录**（不读环境变量、不碰任何全局状态）。
///
/// ★ v4.22.0 抽出来是为了**可测**。
///   改之前「目录解析 + 级别过滤 + 落盘」全塞在 `log()` 里，测试只能靠
///   `std::env::set_var("BRICKDECK_LOG_DIR" / "BRICKDECK_LOG_LEVEL")` 来驱动 ——
///   而环境变量是**进程全局**的，`cargo test` 又是多线程并行跑：
///   另一个模块的测试只要在那一刻调一次 `log::info()`，就会读到这两个变量，
///   两边互相踩。实测 `cargo test --lib` 连跑 5 次红 1 次（约 1/5），
///   而它挂掉的正是发版门禁的第 8 道 —— 一道会随机把你拦下来的门禁，
///   比没有门禁更坏（人会学会忽略它）。
///   传参之后测试完全不依赖进程状态，flaky 从根上消失。
///
/// 生产路径（`log()`）仍然照旧读环境变量，行为一字未变。
fn write_to(
    dir: &std::path::Path,
    min: Level,
    level: Level,
    module: &str,
    action: &str,
    msg: &str,
    kv: &[(&str, String)],
) {
    if level < min {
        return;
    }
    // 目录建不出也静默
    let _ = std::fs::create_dir_all(dir);
    let path = dir.join(format!("brickdeck-{}.log", day_stamp()));

    let mut obj = serde_json::Map::new();
    obj.insert("ts".into(), serde_json::Value::Number(now_ms().into()));
    obj.insert("level".into(), serde_json::Value::String(level.as_str().into()));
    obj.insert("module".into(), serde_json::Value::String(module.into()));
    obj.insert("action".into(), serde_json::Value::String(action.into()));
    obj.insert("msg".into(), serde_json::Value::String(msg.into()));
    for (k, v) in kv {
        obj.insert((*k).into(), serde_json::Value::String(v.clone()));
    }
    let line = match serde_json::to_string(&serde_json::Value::Object(obj)) {
        Ok(s) => s,
        Err(_) => return,
    };

    use std::io::Write;
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&path) {
        let _ = f.write_all(line.as_bytes());
        let _ = f.write_all(b"\n");
    }
}

/// 写一条结构化日志。best-effort：任何失败都静默返回，绝不向上抛。
pub fn log(module: &str, level: Level, action: &str, msg: &str, kv: &[(&str, String)]) {
    let min = min_level();
    if level < min {
        return;
    }
    let dir = match log_dir() {
        Some(d) => d,
        None => return,
    };
    write_to(&dir, min, level, module, action, msg, kv);
}

// ── 便捷构造 ──────────────────────────────────────
pub fn debug(module: &str, action: &str, msg: &str) {
    log(module, Level::Debug, action, msg, &[]);
}
pub fn info(module: &str, action: &str, msg: &str) {
    log(module, Level::Info, action, msg, &[]);
}
pub fn warn(module: &str, action: &str, msg: &str) {
    log(module, Level::Warn, action, msg, &[]);
}
pub fn error(module: &str, action: &str, msg: &str) {
    log(module, Level::Error, action, msg, &[]);
}
pub fn info_kv(module: &str, action: &str, msg: &str, kv: &[(&str, String)]) {
    log(module, Level::Info, action, msg, kv);
}
pub fn error_kv(module: &str, action: &str, msg: &str, kv: &[(&str, String)]) {
    log(module, Level::Error, action, msg, kv);
}

#[cfg(test)]
mod tests {
    use super::*;

    // ★ v4.22.0：本模块的两个测试**不再改任何进程级环境变量**。
    //   改之前它们靠 `std::env::set_var("BRICKDECK_LOG_DIR"/"BRICKDECK_LOG_LEVEL")` 驱动，
    //   并靠一把模块级锁串行化 —— 但环境变量是**进程全局**的，锁只能管住本模块：
    //   并行跑的其它模块只要在同一时刻调一次 `log::info()`，就会读到（或读到一半的）
    //   这两个变量，两边互相踩。实测 `cargo test --lib` 连跑 5 次红 1 次，
    //   挂掉的正是发版门禁的第 8 道。
    //   现在改为直接调用 `write_to(dir, min, ...)`，测试与进程状态彻底解耦。

    /// 目录名带测试名，避免两个测试共用一个目录互相清空
    fn tmp_of(tag: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("brickdeck_log_{}_{}", tag, std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    /// 读出目录下**所有**日志文件的内容。
    ///
    /// ★ 为什么不拼 `brickdeck-{day_stamp()}.log` 这个具体文件名：
    ///   `day_stamp()` 用的是「自纪元**天数**」，写入与读取之间一旦跨过 UTC 零点
    ///   （在 CST 就是早上 08:00 那一刻）两者会算出不同的文件名，
    ///   测试就会以"文件是空的"这种方式偶发失败。扫目录比算文件名稳。
    fn read_all(dir: &std::path::Path) -> String {
        let mut out = String::new();
        if let Ok(rd) = std::fs::read_dir(dir) {
            for e in rd.flatten() {
                if let Ok(s) = std::fs::read_to_string(e.path()) {
                    out.push_str(&s);
                }
            }
        }
        out
    }

    #[test]
    fn 日志级别排序与名称正确() {
        assert!(Level::Debug < Level::Info);
        assert!(Level::Info < Level::Warn);
        assert!(Level::Warn < Level::Error);
        assert_eq!(Level::Info.as_str(), "INFO");
        assert_eq!(Level::Error.as_str(), "ERROR");
    }

    #[test]
    fn 写出的日志是一行合法json且含关键字段() {
        // 用独立临时目录，避免污染真实日志
        let tmp = tmp_of("json");

        let marker = format!("ut_{}", std::process::id());
        write_to(
            &tmp,
            Level::Debug,
            Level::Info,
            "test",
            "unit",
            &marker,
            &[("game_id".into(), "7".to_string()), ("rows".into(), "3".to_string())],
        );

        let content = read_all(&tmp);
        let line = content
            .lines()
            .find(|l| l.contains(&marker))
            .expect("日志文件里没找到本次写入的标记行");
        let v: serde_json::Value = serde_json::from_str(line).expect("日志行不是合法 JSON");
        assert_eq!(v["level"], "INFO");
        assert_eq!(v["module"], "test");
        assert_eq!(v["action"], "unit");
        assert_eq!(v["msg"], marker);
        assert_eq!(v["game_id"], "7");
        assert_eq!(v["rows"], "3");

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn 低于最低级别的日志不写文件() {
        let tmp = tmp_of("off");

        // ① 下限 Error，写一条 Debug → 什么都不该产生
        write_to(&tmp, Level::Error, Level::Debug, "test", "silent", "should_not_appear", &[]);
        assert!(
            !read_all(&tmp).contains("should_not_appear"),
            "低于最低级别的日志不应写出"
        );

        // ② 正对照：**同一下限**下写一条 Error → 必须落盘。
        //    ★ 这一半是 v4.22.0 补的。原来只有 ①，而 ① 的断言方式是
        //      `read_to_string(某个文件名).unwrap_or_default()` ——
        //      文件根本没被创建、目录不存在、路径拼错，得到的都是空串，
        //      断言照样通过。等于「不写文件」这个测试**在任何情况下都会绿**。
        //      加上正对照之后，它才真的在测"级别过滤"，而不是在测"我什么都没做"。
        write_to(&tmp, Level::Error, Level::Error, "test", "loud", "must_appear", &[]);
        assert!(
            read_all(&tmp).contains("must_appear"),
            "同一下限下 Error 级必须落盘 —— 没落盘说明失败原因不是级别，而是路径/权限/写出逻辑"
        );

        let _ = std::fs::remove_dir_all(&tmp);
    }
}
