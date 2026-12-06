//! 单实例保护（v4.17.0 · P0-2）
//!
//! ★ 为什么自己写：`tauri-plugin-single-instance` 在本机**拿不到** ——
//!   `Cargo.lock` 与 `~/.cargo/registry/cache` 里它的计数都是 0，离线环境加不进来。
//!   所以这里用纯 std 实现，**零新依赖**。
//!
//! ★ 为什么要做（不是"锦上添花"，是修一次真实事故）：
//!   `core/boot.rs` 的注释记录过：多开时第二个实例抢不到 SQLite 锁
//!   （旧代码 busy_timeout = 0，一遇锁立刻返回 "database is locked"），
//!   被误判成"数据库坏了" → 降级到内存库 → 弹红条
//!   「本次录入的数据不会被保存」，而同一时刻 startup.log 明明写着"✓ 数据库打开成功"。
//!   用户看到那句红条会以为数据要丢。busy_timeout + 退避重试只缓解了"打不开"，
//!   没解决"为什么会有两个实例"这个根因。
//!
//! ★ 实现手法：Windows **命名互斥体**（CreateMutexW），纯 std 手写 FFI。
//!   选它的理由：互斥体归内核所有，**进程一死（包括被强杀 / 崩溃）内核立刻释放**，
//!   不存在"陈旧锁"这回事 —— 下面的方案 B 就是栽在这上面。
//!
//! ★ 试过并放弃的方案 B（留着别再踩）：**锁文件 + 删文件探测存活**。
//!   设想是"主实例持有句柄 → 别人删不掉 → 删得掉说明主实例没了"。
//!   **实测不成立**：Rust 的 `OpenOptions` 在 Windows 上打开文件用的是
//!   `FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE`（含 DELETE），
//!   所以哪怕句柄还开着，`std::fs::remove_file` 照样成功 ——
//!   单测 `持有锁时第二个实例判为副实例` 直接红给你看。
//!   （cargo test 输出：`发现陈旧锁（持有者已退出），已清理并重试` → 又抢成了主实例。）
//!   备选的方案 C 是"心跳时间戳 + 超时判定"，也能work，但强杀后要干等满超时窗口
//!   才能重开（假阳性），体验不如互斥体。故最终选 A。
//!
//! ★ 副实例的处理原则：**不静默退出**。
//!   `ipc/version.rs` 里写着上一版"窗口一闪就没"的教训：出错时必须让用户看见。
//!   所以副实例照常启动，只是把状态报给界面（走 `boot_status`），由界面弹提示条。
//!
//! ⚠ 平台：仅 Windows（本项目唯一目标平台）。非 Windows 下退化为"永远是主实例"，
//!   即不做保护但绝不误判 —— 比把正常启动拦在外面安全。

use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};

/// true = 本次是主实例。默认 true：万一判定逻辑出问题，也不能把正常启动误判成副实例。
static IS_PRIMARY: AtomicBool = AtomicBool::new(true);

/// 主实例持有的互斥体句柄。**故意不关** —— 随进程结束由内核自动释放。
static HANDLE: AtomicIsize = AtomicIsize::new(0);

/// 互斥体名字。加 `Local\` 前缀限定在当前登录会话内（不会跨远程桌面会话误判）。
const MUTEX_NAME: &str = "Local\\BrickDeck_SingleInstance_v1";

const ERROR_ALREADY_EXISTS: u32 = 183;
const ERROR_ACCESS_DENIED: u32 = 5;

pub fn is_primary() -> bool {
    IS_PRIMARY.load(Ordering::Relaxed)
}

/// 供界面与 boot.rs 判断："这次是不是多开出来的第二个窗口"
pub fn is_secondary() -> bool {
    !is_primary()
}

/// 抢单实例锁。必须在开库之前调用（lib.rs 的 setup 里）。
pub fn acquire() {
    acquire_named(MUTEX_NAME);
}

/// 抢一把**指定名字**的单实例锁。
///
/// ★ 为什么要有它（v4.29.0）：生产路径永远用 `MUTEX_NAME`；单测则跑在**独立名字**上。
///   否则只要用户开着 BrickDeck（真实进程持有 `MUTEX_NAME`），
///   `cargo test --lib` 就必然有 4 条红 —— 那是**环境性假红**，不是逻辑错。
///   把名字参数化之后，测试仍然完整验证「首抢=主 / 再抢=副 / release 后可重抢」的逻辑，
///   只是不再和运行中的软件抢同一把锁。生产行为一字未改。
pub fn acquire_named(name: &str) {
    #[cfg(windows)]
    {
        acquire_windows(name);
    }
    #[cfg(not(windows))]
    {
        let _ = name;
        // 非 Windows：不做保护，但绝不能把正常启动判成副实例。
        IS_PRIMARY.store(true, Ordering::Relaxed);
        eprintln!("[instance] 非 Windows 平台，跳过单实例判定");
    }
}

/// 正常退出时释放。即便没调到也没关系 —— 内核会在进程结束时回收。
pub fn release() {
    let h = HANDLE.swap(0, Ordering::Relaxed);
    if h != 0 {
        #[cfg(windows)]
        unsafe {
            CloseHandle(h as *mut core::ffi::c_void);
        }
        eprintln!("[instance] 已释放单实例锁");
    }
}

#[cfg(windows)]
fn acquire_windows(name: &str) {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;

    let name: Vec<u16> = OsStr::new(name)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();

    unsafe {
        // 先清掉上一次的错误码，避免把前面某个无关的 Win32 失败误读成"已存在"
        SetLastError(0);
        let h = CreateMutexW(std::ptr::null(), 0, name.as_ptr());
        if h.is_null() {
            // 拿不到句柄（极少见）→ 宁可当主实例，也绝不拦住正常启动
            IS_PRIMARY.store(true, Ordering::Relaxed);
            eprintln!("[instance] 创建互斥体失败，跳过单实例判定（不影响启动）");
            return;
        }

        let err = GetLastError();
        if err == ERROR_ALREADY_EXISTS || err == ERROR_ACCESS_DENIED {
            // 已经有一个实例持有它 —— 本次是副实例。
            // 这里必须 CloseHandle：这个句柄是我们这次调用新开的，
            // 不关会白白占一个句柄直到进程结束。
            CloseHandle(h);
            IS_PRIMARY.store(false, Ordering::Relaxed);
            eprintln!("[instance] 检测到另一个 BrickDeck 正在运行，本次为副实例");
            return;
        }

        // 主实例：句柄存着不关（关了锁就没了）。进程退出时内核自动释放。
        HANDLE.store(h as isize, Ordering::Relaxed);
        IS_PRIMARY.store(true, Ordering::Relaxed);
        eprintln!("[instance] 已获取单实例锁");
    }
}

#[cfg(windows)]
extern "system" {
    fn CreateMutexW(
        lpMutexAttributes: *const core::ffi::c_void,
        bInitialOwner: i32,
        lpName: *const u16,
    ) -> *mut core::ffi::c_void;
    fn CloseHandle(hObject: *mut core::ffi::c_void) -> i32;
    fn GetLastError() -> u32;
    fn SetLastError(dwErrCode: u32);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    /// ★ v4.29.0：这套测试共享进程级静态（IS_PRIMARY / HANDLE），必须**串行**执行；
    ///   同时跑在**独立互斥体名**上，避免与正在运行的真实 BrickDeck 抢 MUTEX_NAME。
    static SERIAL: Mutex<()> = Mutex::new(());
    const TEST_MUTEX: &str = "Local\\BrickDeck_TestInstance_v1";

    fn lock() -> std::sync::MutexGuard<'static, ()> {
        SERIAL.lock().unwrap_or_else(|e| e.into_inner())
    }

    #[test]
    fn 首次抢锁是主实例() {
        let _g = lock();
        acquire_named(TEST_MUTEX);
        assert!(is_primary(), "首次抢锁必须是主实例");
        release();
    }

    /// 同一个进程里连抢两次：第二次必须判为副实例
    /// （这正是方案 B「删文件探测」翻车的地方 —— 它会错误地又抢成主实例）
    #[test]
    fn 已持有时再抢判为副实例() {
        let _g = lock();
        acquire_named(TEST_MUTEX);
        assert!(is_primary(), "第一次应当是主实例");
        acquire_named(TEST_MUTEX);
        assert!(is_secondary(), "锁已被持有时必须判为副实例");
        release();
    }

    /// release 之后必须能重新抢到（模拟"关掉再开"）
    #[test]
    fn release后能重新抢到锁() {
        let _g = lock();
        acquire_named(TEST_MUTEX);
        release();
        acquire_named(TEST_MUTEX);
        assert!(is_primary(), "release 之后必须能重新成为主实例");
        release();
    }

    /// 默认状态必须是主实例 —— 判定逻辑万一失效，也不能拦住正常启动
    #[test]
    fn 判定失效时不得误伤正常启动() {
        let _g = lock();
        // 本文件里 IS_PRIMARY 初值就是 true，这里钉死这个约定
        assert!(
            !is_secondary(),
            "未做过任何判定时，绝不能把自己当成副实例（那会让界面凭空弹多开提示）"
        );
    }
}
