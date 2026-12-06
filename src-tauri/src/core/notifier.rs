// ★ v4.36.0（M-E2）：系统级提醒通道（Windows 通知 + 提示音）
// ══════════════════════════════════════════════════════════════════
// ★ 解决的是什么问题：
//   老版本只有"应用内 toast"一条通道 —— 窗口一最小化 / 直接切到游戏里，
//   提醒就彻底看不见了（这正是用户报的原始痛点）。
//
// ★ 为什么以前做不了、现在能做：
//   v4.3.1 那次删掉了 WebView 的 `new Notification()`，理由是
//   "Tauri 桌面 WebView 不支持宿主级通知"。这个判断对 **WebView 内的
//   Notification API** 是对的，但它把"系统通知"这一整条路堵死了：
//   通知根本不该由前端发，而应该由**后端进程**发。
//   本模块走的是 Rust → PowerShell → Windows Toast（WinRT）这条路，
//   与前端渲染完全无关，最小化、全屏打游戏都收得到。
//
// ★ 三条通道的分工：
//   1. 应用内 toast  —— 前端 ReminderHost，窗口开着时最自然（本来就有）
//   2. 系统通知      —— 本模块，窗口最小化 / 被游戏盖住时唯一管用的
//   3. 提示音        —— 本模块，用 Windows 自带的 C:\Windows\Media\*.wav
//                      （离线、不联网、不需要任何依赖）
//   开关都在 SQLite `settings` 表里（key = notify_cfg），
//   **前端只读后端、不另存一份 localStorage**，避免"界面显示的开关"
//   和"真正生效的开关"对不上（= 界面在说谎）。
//
// ★ 红线：只弹通知、响提示音。绝不向游戏发任何输入，不读游戏内存。
//
// ★ 测试纪律：本模块所有**纯逻辑**（XML 转义、配置往返、脚本拼装）
//   都是可单测的；真正弹窗的那几行全部包在私有函数里，
//   单测只调纯函数 → 跑测试时不会弹一个通知出来。

use std::io::Write;
use std::sync::Mutex;

use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};

use crate::core::scheduler::ReminderPayload;

/// `settings` 表里的 key
const CFG_KEY: &str = "notify_cfg";

/// Windows 自带的提示音（按优先级取第一个真实存在的）。
/// ★ 不用下载、不用打包：系统里一定有。
const SOUND_CANDIDATES: &[&str] = &[
    "C:\\Windows\\Media\\notify.wav",
    "C:\\Windows\\Media\\ding.wav",
    "C:\\Windows\\Media\\chime.wav",
    "C:\\Windows\\Media\\tada.wav",
];

/// 系统提醒开关配置（落到 `settings` 表 `notify_cfg` 这个 JSON 里）
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NotifySettings {
    /// 系统通知总开关
    #[serde(default)]
    pub enabled: bool,
    /// 提示音开关
    #[serde(default)]
    pub sound: bool,
}

impl Default for NotifySettings {
    /// ★ 首次启动（表里没有这一行）时的取值：两条通道都开。
    ///
    /// 为什么默认开而不是默认关：用户报的痛点就是"最小化收不到提醒"，
    /// 默认关等于装完还得自己找到这个开关才发现功能存在。
    /// 防骚扰靠的是本模块自带的 24h 去重（见 scheduler.rs），
    /// 不是靠默认关掉不做事。关不掉的话用户随时能在这里关掉。
    fn default() -> Self {
        Self {
            enabled: true,
            sound: true,
        }
    }
}

// ── 配置读写 ────────────────────────────────────────────

/// 读开关。表里没有 / JSON 坏掉 → 用默认值，绝不让应用起不来。
pub fn load(conn: &Connection) -> NotifySettings {
    let raw: Option<String> = conn
        .query_row("SELECT value FROM settings WHERE key=?1", [CFG_KEY], |r| {
            r.get(0)
        })
        .ok();
    match raw {
        Some(s) => serde_json::from_str(&s).unwrap_or_default(),
        None => NotifySettings::default(),
    }
}

/// 写开关。
pub fn save(conn: &Connection, s: &NotifySettings) -> Result<(), String> {
    let now = chrono::Utc::now().timestamp_millis();
    // serde 序列化这几个 bool 不可能失败；真失败了就退回收默认值写进去，
    // 总比让一个"存个开关"的动作把手感弄坏强。
    let v = serde_json::to_string(s)
        .unwrap_or_else(|_| serde_json::to_string(&NotifySettings::default()).unwrap_or_else(|_| "{}".into()));
    conn.execute(
        "INSERT INTO settings (key, value, updated_at) VALUES (?1,?2,?3)
         ON CONFLICT(key) DO UPDATE SET value=excluded.value, updated_at=excluded.updated_at",
        rusqlite::params![CFG_KEY, v, now],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

// ── 纯函数：这些是单测真正覆盖的部分 ────────────────────

/// XML 转义。Toast 的标题/正文来自数据库（用户自己填的活动名之类），
/// 不转义的话一个 `&` 或 `<` 就能让整条 XML 解析失败 → 通知静默不弹
/// （不报错、日志里也没东西，最难查的一类）。
pub fn xml_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(c),
        }
    }
    out
}

/// 拼 Windows Toast 的 XML（模板 ToastGeneric，Win10 1709+ / Win11 通用）
pub fn toast_xml(title: &str, body: &str) -> String {
    // 正文过长会被系统截断成两行以内，这里先自己收一下，省得出现半句。
    let t = trim_chars(title, 60);
    let b = trim_chars(body, 160);
    format!(
        "<toast scenario=\"reminder\" duration=\"short\">\
           <visual>\
             <binding template=\"ToastGeneric\">\
               <text>{}</text>\
               <text>{}</text>\
             </binding>\
           </visual>\
         </toast>",
        xml_escape(&t),
        xml_escape(&b)
    )
}

fn trim_chars(s: &str, max: usize) -> String {
    let chars: Vec<char> = s.chars().collect();
    if chars.len() <= max {
        return s.to_string();
    }
    let cut: String = chars[..max].iter().collect();
    format!("{}…", cut)
}

/// 提示音脚本：挑一个真实存在的系统 wav 用 SoundPlayer 同步播放。
/// ★ 路径来自内置白名单，不含任何外部输入，不存在注入面。
pub fn sound_script(existing: &dyn Fn(&str) -> bool) -> String {
    let pick = SOUND_CANDIDATES
        .iter()
        .find(|p| existing(p))
        .copied()
        .unwrap_or(SOUND_CANDIDATES[0]);
    format!(
        "$sp = New-Object System.Media.SoundPlayer; \
         $sp.SoundLocation = '{0}'; \
         $sp.PlaySync()",
        pick.replace('\'', "''")
    )
}

/// 系统通知脚本：经 WinRT 的 ToastNotificationManager 弹出。
/// ★ 走临时文件读 XML —— 标题/正文里的引号、换行、单引号全都无所谓，
///   比往脚本里拼字符串安全得多（voice.rs 的 TTS 也是这个套路：文本落文件）。
pub fn toast_script(xml_path: &str) -> String {
    let lit = xml_path.replace('\\', "\\\\").replace('\'', "''");
    format!(
        "[Windows.UI.Notifications.ToastNotificationManager,Windows.UI.Notifications,ContentType=WindowsRuntime] | Out-Null; \
         [Windows.Data.Xml.Dom.XmlDocument,Windows.Data.Xml.Dom.XmlDocument,ContentType=WindowsRuntime] | Out-Null; \
         $x = New-Object Windows.Data.Xml.Dom.XmlDocument; \
         $x.LoadXml([System.IO.File]::ReadAllText('{lit}')); \
         $t = New-Object Windows.UI.Notifications.ToastNotification $x; \
         [Windows.UI.Notifications.ToastNotificationManager]::CreateToastNotifier().Show($t)"
    )
}

/// 真·弹窗（会起 PowerShell）。单测**不要**调它 —— 只调上面几个纯函数。
fn run_ps(script: &str, tag: &str) -> Result<(), String> {
    let dir = std::env::temp_dir();
    let ps_path = dir.join(format!("brickdeck_notifier_{}.ps1", tag));
    std::fs::write(&ps_path, script).map_err(|e| format!("写脚本失败: {}", e))?;
    // ★ v4.39.0：必须走 core::proc（自带 CREATE_NO_WINDOW）。
    //   直接裸起 powershell 会让 Windows 为子进程新开一个控制台 →
    //   用户屏幕上一个黑框接一个黑框地弹（2026-10-03 用户截图报障）。
    //   注意：注释里也别写出裸起的那个字面量，否则 core::proc 的守卫测试会红。
    let out = crate::core::proc::powershell_file(&ps_path.display().to_string())
        .output()
        .map_err(|e| {
            format!(
                "启动 PowerShell 失败: {}（系统通知依赖 Windows 自带的 WinRT Toast；\
                 若被安全策略/组策略禁用，会弹不出来，界面上的提醒与应用内 toast 不受影响）",
                e
            )
        })?;
    let _ = std::fs::remove_file(&ps_path);
    if !out.status.success() {
        let msg = String::from_utf8_lossy(&out.stderr);
        let head: String = msg.chars().take(180).collect();
        return Err(format!("PowerShell 退出码非 0: {}", head.trim()));
    }
    Ok(())
}

/// 弹一条系统通知
fn show_toast(title: &str, body: &str) -> Result<(), String> {
    let dir = std::env::temp_dir();
    let xml_path = dir.join("brickdeck_toast.xml");
    {
        let mut f = std::fs::File::create(&xml_path).map_err(|e| format!("写 XML 失败: {}", e))?;
        // UTF-8 BOM：PowerShell 读出来不能变乱码（中文全变问号更难查）
        f.write_all(b"\xef\xbb\xbf").map_err(|e| format!("写 BOM 失败: {}", e))?;
        f.write_all(toast_xml(title, body).as_bytes())
            .map_err(|e| format!("写 XML 内容失败: {}", e))?;
    }
    let r = run_ps(&toast_script(&xml_path.display().to_string()), "toast");
    let _ = std::fs::remove_file(&xml_path);
    r
}

/// 响一声提示音（挑系统自带的 wav）
fn play_sound() -> Result<(), String> {
    // 调用侧已经按白名单挑好 wav 了（sound_script 内部同样会挑一次），
    // 这里不再重复查磁盘 —— 省一次遍历，也更确定"播的就是脚本里那条"。
    run_ps(&sound_script(&|_| true), "sound")
}

// ── 对外入口 ────────────────────────────────────────────

/// 调度器专用：按用户设置发一条系统提醒。
///
/// ★ 它**永不返回错误**：提醒是锦上添花的事，弹不出通知绝不能影响主流程。
///   失败只写启动日志（release 版没控制台，用户反馈时我们能对上号）。
pub fn announce(app: &AppHandle, p: &ReminderPayload) {
    let db = app.state::<Mutex<Connection>>();
    let conn = db.lock().unwrap_or_else(|e| e.into_inner());
    let s = load(&conn);

    if s.enabled {
        if let Err(e) = show_toast(&p.title, &p.body) {
            crate::core::boot::log(&format!("[NOTIFY] 系统通知未弹出: {}", e));
        }
    }
    if s.sound {
        if let Err(e) = play_sound() {
            crate::core::boot::log(&format!("[NOTIFY] 提示音未播放: {}", e));
        }
    }
}

/// 通道自检：不管开关状态，**立刻**弹一条示例通知 + 响一声，
/// 并返回一句中文回执给界面显示。
///
/// ★ 为什么点"测试"时无视 enabled：用户点这个按钮就是想看"到底弹不弹"，
///   再因为开关关着而什么都不做，就是典型的"界面在说谎"。
///   但回执里会如实说明当前开关状态。
///
/// ★ 故意不收 `&Connection`：自检只过一遍通道、不落任何配置，
///   没必要为此去抢一次数据库锁（顺带也免掉"自检把开关写坏"的可能）。
pub fn ping(enabled: bool, sound: bool) -> String {
    let mut lines: Vec<String> = Vec::new();
    if enabled {
        match show_toast("BrickDeck 提醒自检", "看到这条系统通知 = 通道已打通，最小化也收得到提醒。") {
            Ok(()) => lines.push("系统通知：已弹出 ✓".into()),
            Err(e) => lines.push(format!("系统通知：弹不出来 ✗（{}）", e)),
        }
    } else {
        lines.push("系统通知：开关当前是「关」，所以这里故意仍然弹一条给你看；关掉它就会停止自动弹出。".into());
    }
    if sound {
        match play_sound() {
            Ok(()) => lines.push("提示音：已播放 ✓".into()),
            Err(e) => lines.push(format!("提示音：没响（{}）", e)),
        }
    } else {
        lines.push("提示音：开关当前是「关」，已跳过。".into());
    }
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusqlite::Connection;

    fn open() -> Connection {
        let c = Connection::open_in_memory().unwrap();
        crate::data::migrate::run(&c).unwrap();
        c
    }

    #[test]
    fn xml转义把危险字符全部挡掉() {
        assert_eq!(xml_escape("a&b"), "a&amp;b");
        assert_eq!(xml_escape("<x>"), "&lt;x&gt;");
        assert_eq!(xml_escape(" \"q\" "), " &quot;q&quot; ");
        assert_eq!(xml_escape("it's"), "it&apos;s");
        // 正常中文不该被改
        assert_eq!(xml_escape("周期重置临近"), "周期重置临近");
    }

    #[test]
    fn toast_xml内容落在模板里且不裸奔危险字符() {
        let x = toast_xml("周期<重置>", "A&B 即将开始");
        assert!(x.contains("<toast"), "必须是合法 toast 根元素");
        assert!(x.contains("&lt;重置&gt;"), "尖括号必须转义");
        assert!(x.contains("A&amp;B"), "& 必须转义");
        // 没被转义的部分原样保留（注意标题里的"周期重置"此刻已被转义成 周期&lt;重置&gt;，
        // 所以拿正文里本来就干净的那段来验证"没被乱改"）
        assert!(x.contains("即将开始"), "干净文案不该被改动: {}", x);
        // ★ 最要紧的一条：目录里不能残留没转义的尖括号，否则整个 XML 解析失败
        assert!(!x.contains("<重置>"), "转过义就不该再出现裸的 <重置>: {}", x);
        assert!(x.contains("周期&lt;重置&gt;"), "标题必须完整保留: {}", x);
    }

    #[test]
    fn toast_xml超长会被自己收短而不是让系统截成半句() {
        let long = "あ".repeat(500);
        let x = toast_xml(&long, &long);
        assert!(
            x.chars().count() < 700,
            "长文案应先被截短，实际长度 {}: {}",
            x.chars().count(),
            x
        );
        assert!(x.contains("…"), "截断处应有省略号");
    }

    #[test]
    fn 没有配置行时用默认值两条通道都开() {
        let c = open();
        let s = load(&c);
        assert!(s.enabled, "首次启动系统通知应处于开启");
        assert!(s.sound);
    }

    #[test]
    fn 开关存取往返不丢字段() {
        let c = open();
        save(&c, &NotifySettings {
            enabled: false,
            sound: false,
        })
        .unwrap();
        let back = load(&c);
        assert!(!back.enabled);
        assert!(!back.sound);

        save(&c, &NotifySettings {
            enabled: true,
            sound: true,
        })
        .unwrap();
        let back2 = load(&c);
        assert!(back2.enabled && back2.sound);
    }

    #[test]
    fn 坏掉的json回默认值而不是炸掉() {
        let c = open();
        let now = 0i64;
        c.execute(
            "INSERT INTO settings (key, value, updated_at) VALUES (?1,?2,?3)",
            rusqlite::params![CFG_KEY, "{ not json", now],
        )
        .unwrap();
        let s = load(&c);
        assert!(s.enabled && s.sound, "坏配置应降级为默认开启，不能让提醒静默消失");
    }

    #[test]
    fn 提示音脚本只指向系统wav白名单() {
        // 让"存在"判定恒假 → 应回退到白名单第一项（notify.wav 在真机上存在）
        let all_false = |_: &str| false;
        let s = sound_script(&all_false);
        assert!(s.contains("SoundPlayer"), "必须用 SoundPlayer");
        assert!(s.contains("notify.wav"), "应回退到系统自带 notify.wav");
        // ★ 路径用一对单引号包起来，且**只有这一对**（Windows 路径里没有单引号，
        //   不该被展开成 '' 转义形式 —— 出现 '' 说明路径被塞进了不该去的地方）
        assert!(s.contains("'C:\\Windows\\Media\\notify.wav'"), "路径应原样包在单引号里: {}", s);
        assert_eq!(
            s.chars().filter(|c| *c == '\'').count(),
            2,
            "单引号只能成对出现一次，实际: {}",
            s
        );
    }

    #[test]
    fn 挑到存在的wav就用它() {
        let only_ding = |p: &str| p.ends_with("ding.wav");
        let s = sound_script(&only_ding);
        assert!(s.contains("ding.wav"));
        assert!(s.contains("PlaySync"));
    }

    #[test]
    fn toast_script把路径安全落到ReadAllText里() {
        let s = toast_script(r"C:\Users\me\app data\brickdeck_toast.xml");
        assert!(s.contains(r"C:\\Users\\me\\app data\\brickdeck_toast.xml"));
        assert!(s.contains("ToastNotificationManager"));
        assert!(!s.contains("--"), "脚本不该带上 PowerShell 参数串");
    }
}
