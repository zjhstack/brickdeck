// 开机自启（Windows：HKCU Run）
//
// ★ 实现方式：只用 std::process::Command 调系统自带的 reg.exe。
//   不引任何 Cargo 依赖（本机访问 crates.io 不稳定，且这点功能不值得引一个 crate），
//   也不写注册表 API 的 FFI —— reg.exe 每台 Windows 都有，行为稳定可预期。
//
// ══════════════════════════════════════════════════════════════
// 🔴🔴 绝对禁止碰的两个地方（写在这里是为了让后来的人一眼看见）🔴🔴
//
//   1. HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion\Winlogon
//      —— Windows 把「开机自动登录」的明文密码存在这一支下面
//        （DefaultUserName / DefaultPassword / AutoAdminLogon）。
//        改它、删它、甚至只是读一遍再写回去，都可能让用户开机自动登录失效，
//        还会把明文密码搅进我们的代码路径。**一步都不许靠近**。
//
//   2. HKLM 下的任何 Run 项 —— 需要管理员权限，且会给所有用户都装上自启。
//      本应用只写 **HKCU**（当前用户），不需要提权，也不会影响其他账号。
//
//   本文件里唯一的注册表路径就是下面的 RUN_KEY，改它之前先读上面两段。
//   有一条守卫测试会扫本文件源码，出现 "Winlogon" 直接红。
// ══════════════════════════════════════════════════════════════

use serde::{Deserialize, Serialize};

/// 当前用户的开机启动项（HKCU = 不需要管理员权限，只影响本账号）
pub const RUN_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";

/// 注册表里的值名
pub const VALUE_NAME: &str = "BrickDeck";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AutostartState {
    /// 注册表里有没有我们这一项
    pub enabled: bool,
    /// 注册表里登记的启动路径（没有就是空串，绝不拿当前 exe 路径冒充）
    pub path: String,
    /// 当前平台支持不支持（只有 Windows 支持）
    pub supported: bool,
    /// 人话说明：为什么不支持 / 登记的路径和当前程序不一致 等
    pub note: String,
}

/// 读当前开机自启状态。
///
/// ⚠️ 非 Windows 平台返回 supported=false，**不算错误** ——
///    "这个平台没有开机自启"是事实陈述，不是失败；界面据此隐藏开关即可。
pub fn get() -> Result<AutostartState, String> {
    #[cfg(windows)]
    {
        windows_get()
    }
    #[cfg(not(windows))]
    {
        Ok(AutostartState {
            enabled: false,
            path: String::new(),
            supported: false,
            note: "仅 Windows 支持开机自启（本平台不写注册表）".to_string(),
        })
    }
}

/// 打开 / 关闭开机自启。
///
/// ⚠️ 非 Windows 平台是**空操作**（不是报错）：界面上的开关本来就是隐藏的，
///    真调进来也只可能是脚本或误用，静默返回比抛一个用户看不懂的错更合适。
pub fn set(enabled: bool) -> Result<(), String> {
    #[cfg(not(windows))]
    {
        let _ = enabled;
        return Ok(());
    }
    #[cfg(windows)]
    {
        windows_set(enabled)
    }
}

// ── Windows 实现 ──────────────────────────────────────────────

#[cfg(windows)]
fn exe_path() -> Result<String, String> {
    std::env::current_exe()
        .map_err(|e| format!("取不到本程序路径，无法设置开机自启: {}", e))
        .map(|p| p.to_string_lossy().into_owned())
}

/// ★ 一律走 core::proc::no_window：本程序是 GUI 子系统进程，
///   裸起 reg.exe 会让系统在屏幕上闪一个控制台黑框（v4.39.0 踩过同一个坑）。
#[cfg(windows)]
fn reg(args: &[&str]) -> Result<std::process::Output, String> {
    let mut cmd = std::process::Command::new("reg");
    cmd.args(args); // 参数数组形式传参，不经 shell → 路径里带空格/分号也不会被当成命令
    crate::core::proc::no_window(&mut cmd);
    cmd.output()
        .map_err(|e| format!("调用 reg.exe 失败（系统注册表工具不可用？）: {}", e))
}

#[cfg(windows)]
fn windows_get() -> Result<AutostartState, String> {
    let out = reg(&["query", RUN_KEY, "/v", VALUE_NAME])?;
    match out.status.code() {
        // reg.exe 约定：0 = 找到了；1 = 这一项不存在（正常状态，不是错误）
        Some(0) => {}
        Some(1) => {
            return Ok(AutostartState {
                enabled: false,
                path: String::new(),
                supported: true,
                note: "当前未开启开机自启".to_string(),
            })
        }
        other => {
            return Err(format!(
                "查询开机自启失败（reg.exe 退出码 {:?}）: {}",
                other,
                String::from_utf8_lossy(&out.stderr).trim()
            ))
        }
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let registered = parse_reg_value(&text).unwrap_or_default();
    let me = exe_path().unwrap_or_default();

    // ★ 登记的路径和当前程序不是同一个（换过安装位置 / 覆盖升级改了路径）：
    //   如实说明，否则界面显示"已开启"、开机起来的却是另一个位置的旧程序。
    let note = if registered.is_empty() {
        "已开启开机自启（注册表里的路径读不出来，可能是非 REG_SZ 类型）".to_string()
    } else if !me.is_empty() && !same_path(&registered, &me) {
        format!(
            "已开启，但注册表里登记的是「{}」，与当前运行的程序「{}」不是同一个位置 —— 建议关掉再开一次以刷新路径",
            registered, me
        )
    } else {
        "已开启开机自启".to_string()
    };

    Ok(AutostartState {
        enabled: true,
        path: registered,
        supported: true,
        note,
    }
    )
}

/// 从 `reg query` 的输出里取出 REG_SZ 的值。
///
/// ★ 抽成纯函数是为了可测：reg 的输出格式（"    值名    REG_SZ    数据"）
///   每个 Windows 版本都一样，用一段固定文本就能钉住解析逻辑，
///   不用在单测里真去动用户的注册表（那是本模块最不该做的事）。
fn parse_reg_value(out: &str) -> Option<String> {
    for line in out.lines() {
        let t = line.trim();
        if !t.contains(VALUE_NAME) {
            continue;
        }
        if let Some(idx) = t.find("REG_SZ") {
            let v = t[idx + "REG_SZ".len()..].trim();
            // reg.exe 会把 /d 里我们用引号包起来的路径原样带引号回显，剥掉外层引号
            return Some(unquote(v));
        }
    }
    None
}

fn unquote(s: &str) -> String {
    let t = s.trim();
    if t.len() >= 2 && t.starts_with('"') && t.ends_with('"') {
        t[1..t.len() - 1].to_string()
    } else {
        t.to_string()
    }
}

/// 路径比较：大小写与末尾分隔符不敏感（Windows 路径本就不区分大小写）
fn same_path(a: &str, b: &str) -> bool {
    let norm = |s: &str| s.trim().trim_end_matches(['\\', '/']).to_lowercase();
    !norm(a).is_empty() && norm(a) == norm(b)
}

#[cfg(windows)]
fn windows_set(enabled: bool) -> Result<(), String> {
    if !enabled {
        let out = reg(&["delete", RUN_KEY, "/v", VALUE_NAME, "/f"])?;
        // delete 对"本来就没有的项"也返回 1，那不算失败 —— 目标状态（没有这一项）已经达成
        match out.status.code() {
            Some(0) | Some(1) => Ok(()),
            other => Err(format!(
                "关闭开机自启失败（reg.exe 退出码 {:?}）: {}",
                other,
                String::from_utf8_lossy(&out.stderr).trim()
            )),
        }
    } else {
        let exe = exe_path()?;
        // ★ /d 的数据用引号包起来：安装路径（Program Files）几乎一定有空格，
        //   不包引号 reg.exe 会把后半段当成下一个参数。
        let data = format!("\"{}\"", exe);
        let out = reg(&["add", RUN_KEY, "/v", VALUE_NAME, "/t", "REG_SZ", "/d", &data, "/f"])?;
        match out.status.code() {
            Some(0) => Ok(()),
            other => Err(format!(
                "开启开机自启失败（reg.exe 退出码 {:?}）: {}",
                other,
                String::from_utf8_lossy(&out.stderr).trim()
            )),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// reg query 有这一项时的典型输出（值名 / 类型 / 数据 三列，前面有缩进）
    const SAMPLE_ON: &str = "\r\nHKEY_CURRENT_USER\\Software\\Microsoft\\Windows\\CurrentVersion\\Run\r\n    BrickDeck    REG_SZ    \"D:\\apps\\BrickDeck\\brickdeck.exe\"\r\n\r\n";
    /// 没有这一项时 reg 的输出（错误走 stderr，stdout 是这段）
    const SAMPLE_OFF: &str = "\r\nHKEY_CURRENT_USER\\Software\\Microsoft\\Windows\\CurrentVersion\\Run\r\n结束搜索: 找到 0 匹配。\r\n";

    #[test]
    fn 解析reg输出能取出登记的路径() {
        assert_eq!(
            parse_reg_value(SAMPLE_ON).unwrap(),
            r"D:\apps\BrickDeck\brickdeck.exe",
            "必须剥掉 reg 回显的外层引号"
        );
        assert_eq!(parse_reg_value(SAMPLE_OFF), None, "没有这一项时解析结果必须是 None");
        assert_eq!(parse_reg_value(""), None);
        // 不带引号的形式也要认
        assert_eq!(
            parse_reg_value("    BrickDeck    REG_SZ    C:\\a\\b.exe").unwrap(),
            r"C:\a\b.exe"
        );
        // 路径里带空格不能被截断
        assert_eq!(
            parse_reg_value("    BrickDeck    REG_SZ    C:\\Program Files\\BrickDeck\\app.exe").unwrap(),
            r"C:\Program Files\BrickDeck\app.exe"
        );
    }

    #[test]
    fn 路径比较忽略大小写与末尾分隔符() {
        assert!(same_path(r"C:\A\b.exe", r"c:\a\B.EXE"));
        assert!(same_path(r"D:\x\", r"D:\x"));
        assert!(!same_path(r"D:\x.exe", r"D:\y.exe"));
        assert!(!same_path("", ""), "空路径不算相同 —— 不许拿空串冒充匹配");
    }

    /// 🔴 守卫：本文件绝不允许出现 Winlogon 那一支的任何键。
    ///
    /// 那下面存着 Windows 开机自动登录的**明文密码**；碰一下就可能让用户开机登不进去。
    #[test]
    fn 绝不碰winlogon() {
        // ★ 只扫 `#[cfg(test)]` **之前**的部分（= 真正会编译进 release 的代码）。
        //   注释里反复提到这个键名（那正是警告本身），守卫自己的文案里也得提到它 ——
        //   把它们一起扫进来会让守卫永远红，于是人会把守卫删掉，比没有守卫更坏。
        let src = include_str!("autostart.rs");
        let prod = src.split("#[cfg(test)]").next().unwrap_or(src);
        // 再把注释行剔掉（本文件的头注释就是在警告这件事）
        let code: String = prod
            .lines()
            .filter(|l| !l.trim_start().starts_with("//"))
            .collect::<Vec<_>>()
            .join("\n");
        let needle = format!("Win{}", "logon");
        assert!(
            !code.contains(&needle) && !code.to_lowercase().contains("winlogon"),
            "★ 本文件的代码里出现了 Winlogon —— 那下面有用户的明文登录密码，一步都不许靠近"
        );
        assert_eq!(RUN_KEY, r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run");
        assert!(RUN_KEY.starts_with("HKCU"), "只写当前用户，不写 HKLM（HKLM 要提权且影响所有用户）");
    }

    #[test]
    #[cfg(not(windows))]
    fn 非windows平台如实报不支持且不报错() {
        let s = get().expect("查询开机自启不应返回错误（不支持是事实，不是失败）");
        assert!(!s.supported);
        assert!(!s.enabled, "不支持的平台不许谎报已开启");
        assert!(s.path.is_empty(), "不支持的平台不许编造路径");
        assert!(s.note.contains("Windows"), "note 要写明仅 Windows 支持: {}", s.note);
        // 关闭自启在非 Windows 上是空操作，不能因为平台不支持就报错
        set(false).expect("非 Windows 上关闭自启应静默成功");
    }

    /// Windows 上只做**只读**查询。
    ///
    /// ⚠️ 单测绝不能调 `set()`：那会真的改用户注册表里的开机启动项，
    ///    把人家开着的自启悄悄关掉 —— 正是本项目最忌讳的"替用户做决定"。
    #[test]
    #[cfg(windows)]
    fn windows上只做只读查询且结果稳定() {
        let a = get().expect("Windows 上查询开机自启不应报错");
        assert!(a.supported, "Windows 必须报支持: {}", a.note);
        let b = get().expect("第二次查询也应成功");
        assert_eq!(a.enabled, b.enabled, "连续两次读到的开关状态必须一致");
        assert_eq!(a.path, b.path, "连续两次读到的路径必须一致");
        assert!(!a.note.is_empty(), "note 不许为空 —— 界面要靠它说明状态");
    }

    #[test]
    fn 参数以数组形式传给reg不经shell() {
        // ★ 防注入：路径里的空格/分号/`&` 必须原样作为参数传给 reg.exe，
        //   绝不拼进一条命令行字符串（那样 "C:\a & del /f x" 会被解释成两条命令）。
        let mut cmd = std::process::Command::new("reg");
        cmd.args(["add", RUN_KEY, "/v", VALUE_NAME, "/d", r"C:\a & b;c.exe"]);
        let args: Vec<String> = cmd.get_args().map(|s| s.to_string_lossy().into_owned()).collect();
        assert_eq!(args[0], "add");
        assert_eq!(args[5], r"C:\a & b;c.exe", "带空格与分号的路径必须原样传递");
    }
}
