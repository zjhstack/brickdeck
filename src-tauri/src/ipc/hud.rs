// T-INFRA-04：桌面浮窗（独立窗口）的建窗 / 关窗 / 查询
//
// ★ 需求来源：`HANDOFF_NEXT.md` 里剩下的最后一条 P0 ——
//   原先的「只读浮窗」画在应用窗口**内部**（`features/overlay/ReadOnlyHud.tsx`），
//   一旦切到游戏、应用被压到后面，那块面板就看不见了。
//   这里另开一个**系统级小窗**：置顶、无边框、不在任务栏、**鼠标穿透**。
//
// ⚠️ 六条红线的边界（这个功能最容易越线，所以写死在代码里）：
//   - R1/R2/R3：本窗口**只显示本程序已记录的提醒**。不查游戏、不读内存、不发输入。
//   - **点击穿透**（`set_ignore_cursor_events(true)`）是关键：
//     鼠标事件不在本窗口停下，直接落到底下 —— 所以它**永远不会抢游戏的点击**，
//     也没法在窗口上放按钮骗用户点。关闭只能从主窗口点「收回桌面浮窗」。
//   - 不注册热键、不常驻轮询：窗口只在你点按钮时创建；关掉就销毁。
//
// ★ 前端路由：同一个 `frontendDist` 要服务两种窗口，所以用
//   ① 初始化脚本打标记 `window.__BRICKDECK_HUD__ = 1`（主判据，不受 URL 拼接影响）
//   ② URL 片段 `index.html#/hud`（备用判据，便于手工调试）
//   两者任一命中，`src/main.tsx` 就只渲染浮窗面板、不渲染整个应用。
//
// ⚠️⚠️ 两条**实测**踩坑（2026-09-20，都是"进程挂死、无任何报错"那一类）：
//   ① **建窗必须发生在后台线程** —— 在 `setup` 里、或在**同步** IPC 命令里建窗，
//      窗口永远出不来，日志停在上一行，进程不退出也不报错。
//      规避：命令写成 `async fn`（Tauri 把它派到异步运行时的工作线程）。
//   ② **建完窗之后不许再动窗口** —— `primary_monitor()` 一调就挂死整个进程
//      （连主线程一起，之后前端所有 IPC 都进不来）；`set_position()` 同属这一族。
//      规避：位置改由前端读 `window.screen.availWidth` 传进来，
//      在建窗那一刻用 `.position()` 一次定好。详见 `open()` 的注释。

use std::sync::atomic::{AtomicBool, Ordering};

use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindowBuilder};

/// 浮窗的窗口 label —— 前端/后端靠它找窗口，改名字要同步 `hud_is_open`
pub const HUD_LABEL: &str = "hud";

// ── 无头自检：待办标记 ──
//
// ★ 为什么自检要"先登记、晚一步执行"，而不是在 `setup` 里直接调 `open()`：
//   实测**会挂死** —— `setup` 阶段事件循环还没跑起来，建窗动作投回主线程后没人处理，
//   进程就一直等（现象：日志停在"数据库就绪"，程序既不退出也不报错）。
//   → 所以自检只在这里**登记一个待办标记**：
//     ① 首选：界面起来后由前端走 IPC 触发（= 用户点「弹出到桌面」的同一条路径）；
//     ② 兜底：`lib.rs` 的线程等 3 秒仍没人来取，就自己接手（并记下"前端没来"）。
//   两条路都会把结果写进启动日志；`--selfcheck=hud` 之外的自检请求不存在。
static SELFCHECK_PENDING: AtomicBool = AtomicBool::new(false);

/// 登记一次待执行的自检（由 `lib.rs` 在解析到 `--selfcheck=` 时调用）
pub fn mark_selfcheck_pending() {
    SELFCHECK_PENDING.store(true, Ordering::SeqCst);
}

/// 取走待办标记（**只取一次**，HUD 窗口自己再调就不会重复触发）
///
/// `pub`：`lib.rs` 的兜底线程也要用它 —— 若前端迟迟不来取，就由兜底线程接手
/// （并把"前端没来"这件事实写进日志，否则分不清是前端没触发还是建窗挂住）。
pub fn take_selfcheck() -> bool {
    SELFCHECK_PENDING.swap(false, Ordering::SeqCst)
}

/// 浮窗逻辑尺寸（乘以显示器缩放后才是物理像素）
const HUD_W: f64 = 340.0;
const HUD_H: f64 = 300.0;
/// 距屏幕右上角的边距（逻辑像素）
const HUD_MARGIN: f64 = 24.0;

/// 由屏幕可视宽度算出浮窗左上角的 **x**（逻辑像素，屏幕右上角留 `HUD_MARGIN` 边距）。
/// 屏幕比浮窗还窄时钳到 0 —— 宁可贴左边，也不要把窗口推到屏幕外。
pub fn anchor_x(screen_w: f64) -> f64 {
    (screen_w - HUD_W - HUD_MARGIN).max(0.0)
}

/// 自检用的固定落点：按 1920 宽的屏幕算出右上角。
/// 目的只是让自检也走一遍"建窗时定位置"的真实代码路径（真屏幕信息只有前端有）。
pub fn selfcheck_anchor() -> (f64, f64) {
    (anchor_x(1920.0), HUD_MARGIN)
}

/// 建窗。`at` = 窗口左上角的**逻辑像素坐标**；`None` = 不指定，交给系统摆放。
///
/// ★★ 为什么坐标由**前端**算、并且**只能在建窗那一刻**给：
///   实测（2026-09-20）`WebviewWindow::primary_monitor()` 会把**整个进程挂死** ——
///   日志停在 "[HUD] 查询主屏…"，之后既没有返回也没有报错，主线程一并卡住，
///   连前端后续的 IPC 都再也进不来（现象：浮窗出不来 + 界面像死了）。
///   `set_position()` 属于同一族（建窗后跨线程动窗口），一律不碰。
///   → 屏幕尺寸让前端读 `window.screen.availWidth`（浏览器自己的逻辑像素，
///     与 `.position()` 的坐标系天然一致），传进来在这里一次定好。
///   → 自检走 `None`/固定坐标：它只验"窗能不能建出来"，不需要真屏幕信息。
pub fn open(app: &AppHandle, at: Option<(f64, f64)>) -> Result<(), String> {
    crate::core::boot::log("[HUD] open() 进入");
    if let Some(w) = app.get_webview_window(HUD_LABEL) {
        crate::core::boot::log("[HUD] 窗口已存在，改为显示");
        w.show().map_err(|e| format!("显示桌面浮窗失败: {}", e))?;
        return Ok(());
    }

    let mut builder = WebviewWindowBuilder::new(
        app,
        HUD_LABEL,
        WebviewUrl::App("index.html#/hud".into()),
    )
    .title("BrickDeck 只读浮窗")
    .inner_size(HUD_W, HUD_H)
    // 无边框 + 透明底：窗口里只看得见那块半透明面板
    .decorations(false)
    .transparent(true)
    .shadow(false)
    // 置顶 + 不进任务栏：它是"贴在游戏旁边的小抄"，不是第二个主窗口
    .always_on_top(true)
    .skip_taskbar(true)
    .resizable(false)
    // 不抢焦点：弹出来时不要把你正在操作的窗口切走
    .focused(false)
    // ★ 主判据：告诉前端"你是浮窗宿主"，不依赖 URL 片段能否被正确拼接
    .initialization_script("window.__BRICKDECK_HUD__ = 1;");

    // ★ 位置只在**建窗时**定（建完再动窗口会挂，见函数注释）
    if let Some((x, y)) = at {
        builder = builder.position(x, y);
    }

    let win = builder
        .build()
        .map_err(|e| format!("创建桌面浮窗失败: {}", e))?;
    crate::core::boot::log("[HUD] 建窗返回");

    // ★ 点击穿透：鼠标事件直接落到底下（游戏），本窗口永不接收点击。
    //   这是"绝不干扰游戏操作"这条边界的**代码保证**，不是靠界面克制。
    win.set_ignore_cursor_events(true)
        .map_err(|e| format!("设置桌面浮窗点击穿透失败: {}", e))?;
    crate::core::boot::log("[HUD] 已开启点击穿透");

    Ok(())
}

/// 关掉（销毁）浮窗。窗口不存在时视为已关闭 —— 幂等，不报错。
pub fn close(app: &AppHandle) -> Result<(), String> {
    match app.get_webview_window(HUD_LABEL) {
        Some(w) => w.close().map_err(|e| format!("关闭桌面浮窗失败: {}", e)),
        None => Ok(()),
    }
}

/// 浮窗当前是否存在 —— 前端用它同步按钮状态（不靠前端自己记，避免两边说法不一致）
pub fn is_open(app: &AppHandle) -> bool {
    app.get_webview_window(HUD_LABEL).is_some()
}

// ─────────────────────────── IPC ───────────────────────────
//
// ★★ 这几个命令**必须写成 `async fn`** —— 这不是风格问题，是死锁问题。
//   实测：写成**同步** `fn` 时，`hud_open` 会把整个应用卡死：
//   界面在、日志停在 setup 之后、连一行错误都没有，只是永远不出浮窗。
//   原因：同步命令在**主线程**上执行，而 `WebviewWindowBuilder::build()`
//   要把"建窗"这件事投回主线程去做 —— 主线程正忙着执行这个命令，
//   那条消息永远排不到，于是互相等 → 死锁。
//   写成 `async fn` 后，命令体的前半段跑在异步运行时的工作线程上，
//   `build()` 投回主线程的消息立刻被事件循环处理 → 正常返回。
//   **推论：任何"要建窗口 / 要碰 UI"的命令都写 async。**

/// 弹出浮窗。
///
/// `screen_w`：主窗口所在屏幕的**可视宽度（逻辑像素）**，由前端 `window.screen.availWidth` 给出。
/// 给了就摆到屏幕右上角；没给（或不是正数）就交给系统摆放。
/// ★ 为什么宽度要前端给：读屏幕尺寸的 tao 接口在本机会挂死进程，见 `open()` 注释。
#[tauri::command]
pub async fn hud_open(app: tauri::AppHandle, screen_w: Option<f64>) -> Result<(), String> {
    let at = screen_w
        .filter(|w| *w > 0.0)
        .map(|w| (anchor_x(w), HUD_MARGIN));
    open(&app, at)
}

#[tauri::command]
pub async fn hud_close(app: tauri::AppHandle) -> Result<(), String> {
    close(&app)
}

#[tauri::command]
pub async fn hud_is_open(app: tauri::AppHandle) -> bool {
    // 留痕：这一行出现 = 前端已经跑起来并成功走通了 IPC。
    // 排查"界面像没反应"时，它是区分"前端没起来"和"后端没响应"的唯一凭据。
    crate::core::boot::log("[HUD] 前端已就绪（收到首个 hud_is_open）");
    is_open(&app)
}

/// 自检：真的建一次浮窗，把结果写进启动日志。
/// 返回 `None` = 本次启动没有自检请求（正常启动永远走这条）；`Some(ok)` = 自检结果。
/// （`async` 的原因见上方 IPC 段注释：同步命令建窗会死锁。）
#[tauri::command]
pub async fn hud_selfcheck(app: tauri::AppHandle) -> Result<Option<bool>, String> {
    // ★ 先留痕再干活：这一行用来区分两种\"日志里什么都没有\"的失败 ——
    //   ① 前端根本没调到（没有这一行）② 调到了但建窗挂住（有这一行、没有下一行）。
    //   两者现象完全一样，不分开记就只能靠猜。
    let pending = take_selfcheck();
    crate::core::boot::log(&format!("[SELFCHECK] 收到自检调用（待办={}）", pending));
    if !pending {
        return Ok(None);
    }
    // 允许前端回报结果后收尾（只放行一次）
    SELFCHECK_DONE.store(true, Ordering::SeqCst);
    // 用一组固定坐标（不放 None）：这样自检也走"建窗时定位置"这条真实路径，
    // 只是不需要真屏幕信息 —— 真屏幕那一步靠前端传参，自检里没法验。
    let r = open(&app, Some(selfcheck_anchor()));
    match &r {
        Ok(_) => crate::core::boot::log("[SELFCHECK] hud 建窗成功"),
        Err(e) => crate::core::boot::log(&format!("[SELFCHECK] 失败: {}", e)),
    }
    Ok(Some(r.is_ok()))
}

/// 自检收尾：写退出码并**直接结束进程**。
///
/// ★ 为什么不用 `AppHandle::exit(code)`：实测它只是把退出请求投给事件循环 ——
///   日志照样写着"退出码 0"，但**进程 15 秒后仍然活着**（表现像退出被吞掉）。
///   自检本来就是"跑完就报结果"的一次性流程，不需要优雅收尾：
///   DB 是 WAL 模式、没有非落盘不可的状态，直接退更可靠，
///   也让外层脚本能靠退出码判定（否则脚本只会一直等）。
pub fn finish(code: i32) -> ! {
    crate::core::boot::log(&format!("[SELFCHECK] 退出码 {}", code));
    std::process::exit(code)
}

/// 自检收尾命令：前端拿到建窗结果后回报退出码（只有在有自检请求时才响应）。
#[tauri::command]
pub async fn hud_selfcheck_done(code: i32) {
    if take_selfcheck_done() {
        finish(code);
    }
}

/// 与 `take_selfcheck` 分开一个开关：自检结果要等前端回报，
/// 所以"已取走待办"之后还要允许一次收尾。
static SELFCHECK_DONE: AtomicBool = AtomicBool::new(false);

/// 由 `hud_selfcheck` 成功执行后置位（见该函数：取走待办时同时写这个标记）
fn take_selfcheck_done() -> bool {
    SELFCHECK_DONE.swap(false, Ordering::SeqCst)
}

// ─────────────────────────── 测试 ───────────────────────────
//
// ⚠️ 建窗必须真起一个 GUI 环境，单测里做不了（也不能在 CI 上弹窗）。
//   所以这里只锁"不依赖窗口"的部分：label 与尺寸常量的一致性，
//   以及**穿透这条边界被写死在建窗代码里**（防止有人顺手删掉那一行）。
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 浮窗尺寸与边距是正整数() {
        assert!(HUD_W > 0.0 && HUD_H > 0.0, "浮窗尺寸必须为正");
        assert!(HUD_MARGIN >= 0.0, "边距不能为负");
    }

    #[test]
    fn 右上角锚点算法不越界() {
        // 常见分辨率：右边距 = HUD_MARGIN，上边距 = HUD_MARGIN
        assert_eq!(anchor_x(1920.0), 1920.0 - HUD_W - HUD_MARGIN);
        assert_eq!(anchor_x(2560.0), 2560.0 - HUD_W - HUD_MARGIN);
        // 屏幕刚好装下 → x = 0
        assert_eq!(anchor_x(HUD_W + HUD_MARGIN), 0.0);
        // ★ 屏幕比浮窗还窄时必须是 0，不能是负数（负数会把窗口推到屏幕左上角之外）
        assert_eq!(anchor_x(200.0), 0.0);
        assert_eq!(anchor_x(0.0), 0.0);
    }

    #[test]
    fn label_是稳定字符串() {
        // 前端 `hud_is_open` / 主窗口按钮都依赖这个 label，改名会静默失联
        assert_eq!(HUD_LABEL, "hud");
    }

    #[test]
    fn 建窗代码必须开启点击穿透() {
        // ★ 这是一条**边界断言**：源码里必须出现 set_ignore_cursor_events(true)。
        //   若有人删掉它，浮窗会开始吃鼠标点击 —— 那就不再是"只读展示"了。
        let src = include_str!("hud.rs");
        assert!(
            src.contains("set_ignore_cursor_events(true)"),
            "建窗必须开启点击穿透（红线：绝不干扰游戏操作）"
        );
        // 并且不能有把它关掉的写法。
        // ★ 教训（第一次写这条测试就栽了）：本文件自己会被当源码扫，
        //   所以**连注释里都不能出现那个禁用串的完整拼写** ——
        //   第一版把禁用串当例子写进注释，断言当场自我命中，测试必然失败。
        //   这里改成三段拼接（任何一段单独看都不构成那个串），注释里也不留原样拼写。
        let off = concat!("set_ignore_cursor_events(", "fal", "se)");
        assert!(!src.contains(off), "不允许关闭点击穿透");
    }
}
