//! 起外部进程的统一入口（v4.39.0 定稿）
//!
//! ★★ 铁律：**GUI 程序起子进程必须带 `CREATE_NO_WINDOW`。**
//!
//! 本项目是 Windows **GUI 子系统**程序（本身没有控制台）。这种进程起 `powershell.exe` 时，
//! Windows 会为子进程**新分配一个控制台** → 用户屏幕上直接冒出一个黑色终端窗口
//! （标题形如 `C:\WINDOWS\System32\WindowsPowerShell\v1.0\powershell.exe`）。
//!
//! **为什么 v4.36.0 加了通知却没发现**（这次是用户截图报上来的）：
//!   - 语音（`core/voice.rs`，v4.35.0）是**用户点一下才触发**，弹一下不显眼、跑完就退；
//!   - 系统提醒（`core/notifier.rs`，v4.36.0）是**调度器启动即评估 + 每 300 秒一次**，
//!     一次 tick 可能命中几十条提醒，而每条提醒要起**两次** powershell（通知一次、提示音一次）
//!     → 黑框一个接一个地弹，看起来就是「这软件一直在弹窗」。
//!
//! 所以：**凡新增"起外部命令"的代码，一律走本模块，不要再直接 `Command::new`。**
//! 本模块自带守卫测试，直接裸写会被 `cargo test` 拦下。

use std::process::Command;

/// Windows 进程创建标志：不为子进程分配控制台窗口（`CREATE_NO_WINDOW`）
pub const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// 给一个 `Command` 加上「绝不弹窗口」标志（非 Windows 平台为空操作）
pub fn no_window(cmd: &mut Command) -> &mut Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

/// 起一个**不弹控制台**的 PowerShell 去执行指定脚本文件。
///
/// 内置 `-NoProfile -NonInteractive -ExecutionPolicy Bypass`：
/// 不加载用户 profile（快、且不受用户配置干扰）、不交互（避免挂住）、绕过执行策略。
pub fn powershell_file(script_path: &str) -> Command {
    let mut cmd = Command::new("powershell");
    cmd.args([
        "-NoProfile",
        "-NonInteractive",
        "-ExecutionPolicy",
        "Bypass",
        "-File",
        script_path,
    ]);
    no_window(&mut cmd);
    cmd
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn powershell_file内置了必要参数() {
        let c = powershell_file(r"C:\temp\x.ps1");
        let args: Vec<String> = c
            .get_args()
            .map(|s| s.to_string_lossy().into_owned())
            .collect();
        for need in ["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-File"] {
            assert!(args.iter().any(|a| a == need), "缺少参数 {}", need);
        }
        assert_eq!(args.last().map(|s| s.as_str()), Some(r"C:\temp\x.ps1"));
    }

    /// ★ 防回归守卫：不许再出现**裸起 powershell** 的写法。
    ///
    /// 这类写法在 GUI 程序里必然带出一个黑框控制台窗口（用户 2026-10-03 截图报障）。
    /// 走 `core::proc::powershell_file` 才会带上 `CREATE_NO_WINDOW`。
    /// 新增起进程的模块时，把文件名加进下面这张表。
    #[test]
    fn 不许再出现裸起powershell的写法() {
        // ★ v4.167.0：voice.rs（TTS/Whisper）随 AI 板块删除，只剩 notifier.rs。
        let sources: [(&str, &str); 1] = [
            ("notifier.rs", include_str!("notifier.rs")),
        ];
        for (name, src) in sources {
            assert!(
                !src.contains(r#"Command::new("powershell")"#),
                "{} 里出现裸的 Command::new(\"powershell\") —— GUI 程序起它必然弹出黑框控制台，\
                 请改用 core::proc::powershell_file / core::proc::no_window",
                name
            );
        }
    }
}
