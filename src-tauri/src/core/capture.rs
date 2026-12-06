// T-DETECT-01 只读截屏与完成状态模板匹配
//
// ⚠️ 本模块只做"看"，绝不"碰"：
//   - 截屏走 GDI `BitBlt`（微软公开 API），抓的是桌面合成后的画面，
//     不读任何游戏进程内存、不做注入、不挂钩子、不向任何窗口发输入。
//   - 所有 Windows API 走 `extern "system"` 纯 FFI + 系统库链接（user32/gdi32），
//     不引入任何具备游戏操作能力的 crate。
//   - 识别结果仅用于在 BrickDeck 自己的打卡矩阵里勾选完成（见 ipc/capture.rs），
//     绝不回传给游戏。
//
// 红线自检（scripts/redline_check.cjs）：本模块严禁调用任何会向窗口投递键鼠的系统 API，
//   严禁使用线程或全局钩子，严禁引入输入模拟类 crate；所有命令只允许"只读截屏 + 本软件账本内勾选"。

use serde::Serialize;
use std::os::raw::{c_int, c_void};
use std::sync::Mutex;

// ---- 最小 Win32 类型（避免引入 windows crate）----
type HWND = *mut c_void;
type HDC = *mut c_void;
type HBITMAP = *mut c_void;
type HGDIOBJ = *mut c_void;

#[repr(C)]
#[derive(Clone, Copy)]
struct BITMAPINFOHEADER {
    bi_size: u32,
    bi_width: i32,
    bi_height: i32,
    bi_planes: i16,
    bi_bit_count: i16,
    bi_compression: u32,
    bi_size_image: u32,
    bi_x_pels_per_meter: i32,
    bi_y_pels_per_meter: i32,
    bi_clr_used: u32,
    bi_clr_important: u32,
}

#[link(name = "user32")]
extern "system" {
    fn GetWindowTextW(hwnd: HWND, lp_string: *mut u16, n_max_count: i32) -> i32;
    fn GetWindowTextLengthW(hwnd: HWND) -> i32;
    fn IsWindowVisible(hwnd: HWND) -> i32;
    fn IsIconic(hwnd: HWND) -> i32;
    fn EnumWindows(lp_enum_func: extern "system" fn(hwnd: HWND, lparam: isize) -> i32, lparam: isize) -> i32;
    fn GetSystemMetrics(n_index: c_int) -> c_int;
}

#[link(name = "gdi32")]
extern "system" {
    fn GetDC(hwnd: HWND) -> HDC;
    fn ReleaseDC(hwnd: HWND, hdc: HDC) -> i32;
    fn CreateCompatibleDC(hdc: HDC) -> HDC;
    fn CreateCompatibleBitmap(hdc: HDC, cx: i32, cy: i32) -> HBITMAP;
    fn SelectObject(hdc: HDC, h: HGDIOBJ) -> HGDIOBJ;
    fn BitBlt(
        hdc_dst: HDC,
        x: c_int,
        y: c_int,
        cx: c_int,
        cy: c_int,
        hdc_src: HDC,
        sx: c_int,
        sy: c_int,
        rop: u32,
    ) -> i32;
    fn GetDIBits(
        hdc: HDC,
        hbmp: HBITMAP,
        start: u32,
        c_lines: u32,
        lpv_bits: *mut c_void,
        lpbmi: *mut BITMAPINFOHEADER,
        usage: u32,
    ) -> i32;
    fn DeleteDC(hdc: HDC) -> i32;
    fn DeleteObject(h: HGDIOBJ) -> i32;
}

const SRCCOPY: u32 = 0x00CC0020;
const DIB_RGB_COLORS: u32 = 0;

/// 一帧 RGB 像素（行优先，每个像素 3 字节 B,G,R）
#[derive(Clone)]
pub struct Frame {
    pub w: usize,
    pub h: usize,
    pub rgb: Vec<u8>,
}

impl Frame {
    pub fn gray(&self) -> Vec<f32> {
        // 亮度加权灰度，Y = 0.299R + 0.587G + 0.114B
        let mut out = Vec::with_capacity(self.w * self.h);
        let p = self.rgb.as_slice();
        let mut i = 0;
        while i + 2 < p.len() {
            let b = p[i] as f32;
            let g = p[i + 1] as f32;
            let r = p[i + 2] as f32;
            out.push(0.299 * r + 0.587 * g + 0.114 * b);
            i += 3;
        }
        out
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct WindowInfo {
    pub hwnd: i64,
    pub title: String,
}

// EnumWindows 回调把可见窗口标题收集进 Box<Vec<WindowInfo>>
extern "system" fn enum_cb(hwnd: HWND, lparam: isize) -> i32 {
    let visible = unsafe { IsWindowVisible(hwnd) != 0 && IsIconic(hwnd) == 0 };
    if visible {
        unsafe {
            let len = GetWindowTextLengthW(hwnd);
            if len > 0 {
                let mut buf = vec![0u16; (len + 1) as usize];
                GetWindowTextW(hwnd, buf.as_mut_ptr(), len + 1);
                let title = String::from_utf16_lossy(&buf[..len as usize]);
                if !title.trim().is_empty() {
                    let list = &mut *(lparam as *mut Vec<WindowInfo>);
                    list.push(WindowInfo {
                        hwnd: hwnd as isize as i64,
                        title,
                    });
                }
            }
        }
    }
    1
}

/// 列举当前所有可见（非最小化）窗口标题。只读查询，不打开任何进程。
pub fn list_windows() -> Vec<WindowInfo> {
    let mut list: Vec<WindowInfo> = Vec::new();
    unsafe {
        EnumWindows(enum_cb, &mut list as *mut Vec<WindowInfo> as isize);
    }
    list
}

/// 按标题模糊匹配取第一个窗口句柄（用于定位游戏窗口）
pub fn find_window(substr: &str) -> Option<HWND> {
    let needle = substr.to_lowercase();
    for w in list_windows() {
        if w.title.to_lowercase().contains(&needle) {
            return Some(w.hwnd as HWND);
        }
    }
    None
}

/// 抓取一块屏幕区域（逻辑像素，相对主显示器左上角）。
/// x/y/w/h 为 0 时表示抓整屏。返回 RGB 帧，失败返回 Err。
pub fn capture_region(x: i32, y: i32, w: i32, h: i32) -> Result<Frame, String> {
    unsafe {
        let desk = GetDC(std::ptr::null_mut());
        if desk.is_null() {
            return Err("GetDC(桌面) 失败".into());
        }
        // 整屏尺寸
        let (sw, sh) = (GetSystemMetrics(0) as i32, GetSystemMetrics(1) as i32);
        let (cx, cy) = if w <= 0 || h <= 0 {
            (sw, sh)
        } else {
            (
                w.min(sw - x.max(0)),
                h.min(sh - y.max(0)),
            )
        };
        if cx <= 0 || cy <= 0 {
            ReleaseDC(std::ptr::null_mut(), desk);
            return Err("区域尺寸非法".into());
        }
        let mem = CreateCompatibleDC(desk);
        let bmp = CreateCompatibleBitmap(desk, cx, cy);
        let old = SelectObject(mem, bmp as HGDIOBJ);
        let ok = BitBlt(mem, 0, 0, cx, cy, desk, x, y, SRCCOPY);
        ReleaseDC(std::ptr::null_mut(), desk);
        if ok == 0 {
            DeleteObject(bmp as HGDIOBJ);
            DeleteDC(mem);
            return Err("BitBlt 失败（游戏全屏独占模式可能抓不到，请用无边框/窗口模式）".into());
        }
        let mut rgb = vec![0u8; (cx as usize) * (cy as usize) * 4];
        let mut bmi: BITMAPINFOHEADER = std::mem::zeroed();
        bmi.bi_size = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
        bmi.bi_width = cx;
        bmi.bi_height = -cy; // 负值 = top-down
        bmi.bi_planes = 1;
        bmi.bi_bit_count = 32;
        bmi.bi_compression = 0;
        let lines = GetDIBits(
            mem,
            bmp,
            0,
            cy as u32,
            rgb.as_mut_ptr() as *mut c_void,
            &mut bmi,
            DIB_RGB_COLORS,
        );
        SelectObject(mem, old);
        DeleteObject(bmp as HGDIOBJ);
        DeleteDC(mem);
        if lines == 0 {
            return Err("GetDIBits 失败".into());
        }
        // BGRA(4) -> RGB(3)
        let mut out = Vec::with_capacity((cx as usize) * (cy as usize) * 3);
        let mut i = 0;
        let stride = cx as usize * 4;
        for row in 0..cy as usize {
            let base = row * stride;
            for col in 0..cx as usize {
                let p = base + col * 4;
                out.push(rgb[p]); // B
                out.push(rgb[p + 1]); // G
                out.push(rgb[p + 2]); // R
            }
            i += 1;
        }
        let _ = i;
        Ok(Frame {
            w: cx as usize,
            h: cy as usize,
            rgb: out,
        })
    }
}

/// 把 RGB 帧编码为 BMP base64（零依赖，前端用 <img src="data:image/bmp;base64,..."> 直接显示）
pub fn to_bmp_base64(frame: &Frame) -> String {
    let w = frame.w as i32;
    let h = frame.h as i32;
    let stride = (w * 3 + 3) & !3; // 4 字节对齐
    let px = (stride * h) as usize;
    let filesize = 54 + px;
    let mut buf = Vec::with_capacity(filesize);
    // BITMAPFILEHEADER
    buf.extend_from_slice(&[0x42, 0x4D]); // "BM"
    buf.extend_from_slice(&(filesize as u32).to_le_bytes());
    buf.extend_from_slice(&[0u8; 4]); // reserved
    buf.extend_from_slice(&54u32.to_le_bytes()); // bfOffBits
    // BITMAPINFOHEADER
    buf.extend_from_slice(&40u32.to_le_bytes()); // biSize
    buf.extend_from_slice(&(w as u32).to_le_bytes());
    buf.extend_from_slice(&(h as u32).to_le_bytes());
    buf.extend_from_slice(&1u16.to_le_bytes()); // planes
    buf.extend_from_slice(&24u16.to_le_bytes()); // bpp
    buf.extend_from_slice(&0u32.to_le_bytes()); // compression
    buf.extend_from_slice(&(px as u32).to_le_bytes()); // size image
    buf.extend_from_slice(&0u32.to_le_bytes());
    buf.extend_from_slice(&0u32.to_le_bytes());
    buf.extend_from_slice(&0u32.to_le_bytes());
    buf.extend_from_slice(&0u32.to_le_bytes());
        // 像素行（bottom-up：从最后一行往前写）
        let row_bytes = (w as usize) * 3;
        let pad = (stride as usize) - row_bytes;
        for row in (0..h as usize).rev() {
            let base = row * row_bytes;
            buf.extend_from_slice(&frame.rgb[base..base + row_bytes]);
            for _ in 0..pad {
                buf.push(0);
            }
        }
    format!("data:image/bmp;base64,{}", b64_encode(&buf))
}

/// 手写标准 base64（零依赖，仅用于缩略图，量很小）
fn b64_encode(input: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity((input.len() + 2) / 3 * 4);
    let mut i = 0;
    while i + 2 < input.len() {
        let n = ((input[i] as u32) << 16) | ((input[i + 1] as u32) << 8) | (input[i + 2] as u32);
        out.push(T[((n >> 18) & 63) as usize] as char);
        out.push(T[((n >> 12) & 63) as usize] as char);
        out.push(T[((n >> 6) & 63) as usize] as char);
        out.push(T[(n & 63) as usize] as char);
        i += 3;
    }
    let rem = input.len() - i;
    if rem == 1 {
        let n = (input[i] as u32) << 16;
        out.push(T[((n >> 18) & 63) as usize] as char);
        out.push(T[((n >> 12) & 63) as usize] as char);
        out.push('=');
        out.push('=');
    } else if rem == 2 {
        let n = ((input[i] as u32) << 16) | ((input[i + 1] as u32) << 8);
        out.push(T[((n >> 18) & 63) as usize] as char);
        out.push(T[((n >> 12) & 63) as usize] as char);
        out.push(T[((n >> 6) & 63) as usize] as char);
        out.push('=');
    }
    out
}

/// 归一化互相关（NCC）：衡量小图与大图同尺寸区域的相似度，1.0 = 完全一致。
/// 两图必须同尺寸。返回 0..1。
pub fn ncc(a: &[f32], b: &[f32]) -> f64 {
    if a.len() != b.len() || a.is_empty() {
        return 0.0;
    }
    let n = a.len() as f64;
    let ma: f64 = a.iter().map(|v| *v as f64).sum::<f64>() / n;
    let mb: f64 = b.iter().map(|v| *v as f64).sum::<f64>() / n;
    let mut num = 0.0;
    let mut da = 0.0;
    let mut db = 0.0;
    for i in 0..a.len() {
        let x = a[i] as f64 - ma;
        let y = b[i] as f64 - mb;
        num += x * y;
        da += x * x;
        db += y * y;
    }
    if da == 0.0 || db == 0.0 {
        return 0.0;
    }
    (num / (da.sqrt() * db.sqrt())).clamp(-1.0, 1.0).max(0.0)
}

/// OCR 引擎可用性（预留接口，R5 红线：零 AI 降级路径）。
/// 当前不捆绑任何 OCR 模型，返回 false；UI 据此显示"OCR 未启用（可选增强）"。
pub fn ocr_available() -> bool {
    false
}

// 串行化截屏调用，避免并发抓屏导致 GDI 对象冲突
static CAP_LOCK: Mutex<()> = Mutex::new(());

/// 线程安全地抓取区域（内部加锁）
pub fn capture_region_locked(x: i32, y: i32, w: i32, h: i32) -> Result<Frame, String> {
    let _g = CAP_LOCK.lock().map_err(|_| "截屏锁已被污染".to_string())?;
    capture_region(x, y, w, h)
}

use rusqlite::Connection;
use uuid::Uuid;

use crate::core::earnings::{self, BatchRequest, BatchTarget};
use crate::core::completion::cycle_key_for;
use crate::core::checklist::now_ms;

/// 区域视图（前端列表用）
#[derive(Debug, Clone, Serialize)]
pub struct RegionView {
    pub id: i64,
    pub uuid: String,
    pub game_id: i64,
    pub template_id: i64,
    pub cycle: String,
    pub name: String,
    pub window_title: String,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub threshold: f64,
    pub template_w: i32,
    pub template_h: i32,
    pub created_at: i64,
}

/// 单次检测结果（前端实时展示 + 留证）
#[derive(Debug, Clone, Serialize)]
pub struct DetectionResult {
    pub region_id: i64,
    pub matched: bool,
    pub score: f64,
    pub method: String,
    pub bmp_base64: String,
    pub w: i32,
    pub h: i32,
}

#[derive(Debug, Clone, Serialize)]
pub struct AutoCompleteSummary {
    pub regions_checked: i64,
    pub templates_matched: i64,
    pub targets_written: i64,
    pub targets_skipped: i64,
    pub details: Vec<serde_json::Value>,
    /// ★ v4.4.0：本次实际写入的清单（带可读名称），供界面列出「本次勾了哪些」并提供一键撤销。
    pub written: Vec<WrittenEntry>,
    /// 本次写入共用的周期键：撤销时显式回传，杜绝写撤之间跨重置点导致键漂移「撤不掉」。
    pub cycle_key: String,
}

/// ★ v4.4.0：自动检测本次写入的一条记录（带可读名称，用于界面展示与撤销入口）。
#[derive(Debug, Clone, serde::Serialize)]
pub struct WrittenEntry {
    pub template_id: i64,
    pub account_id: i64,
    pub character_id: Option<i64>,
    pub cycle_key: String,
    pub template_name: String,
    pub account_name: String,
    pub character_name: Option<String>,
}

/// 保存一个检测区域：先抓该区域生成"已完成"视觉指纹（灰度）再入库
pub fn save_region(
    conn: &Connection,
    game_id: i64,
    template_id: i64,
    cycle: &str,
    name: &str,
    window_title: &str,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    threshold: f64,
) -> Result<i64, String> {
    // ★ v4.137.0：阈值原先直接入库，detect 里又用 `score >= threshold` 判定。
    //   NaN 让比较永远为假（永远检不出，用户以为识别坏了）；
    //   ≤0 让任意画面恒命中（误打卡 / 假收益）。坐标与宽高非法值还会在 GDI 截屏里失控。
    //   这里在截屏之前就拦，坏参数根本不产生任何副作用。
    if !threshold.is_finite() || !(0.0..=1.0).contains(&threshold) {
        return Err("相似度阈值必须在 0 ~ 1 之间（不确定就填 0.85）".into());
    }
    if w <= 0 || h <= 0 {
        return Err("检测区域宽高必须大于 0".into());
    }
    let frame = capture_region_locked(x, y, w, h)?;
    let gray = frame.gray();
    let gray_csv = gray
        .iter()
        .map(|v| v.round() as i64)
        .map(|v| v.to_string())
        .collect::<Vec<_>>()
        .join(",");
    let ts = now_ms();
    conn.execute(
        "INSERT INTO task_regions (uuid, game_id, template_id, cycle, name, window_title,
            x, y, w, h, template_gray, template_w, template_h, threshold, created_at, updated_at)
         VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16)",
        rusqlite::params![
            Uuid::new_v4().to_string(),
            game_id,
            template_id,
            cycle,
            name,
            window_title,
            x,
            y,
            w,
            h,
            gray_csv,
            frame.w as i32,
            frame.h as i32,
            threshold,
            ts,
            ts
        ],
    )
    .map_err(|e| e.to_string())?;
    Ok(conn.last_insert_rowid())
}

/// 列出某游戏的检测区域
pub fn list_regions(conn: &Connection, game_id: i64) -> Result<Vec<RegionView>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT id, uuid, game_id, template_id, cycle, name, window_title,
                    x, y, w, h, threshold, template_w, template_h, created_at
             FROM task_regions WHERE game_id=?1 ORDER BY created_at DESC",
        )
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([game_id], |r| {
            Ok(RegionView {
                id: r.get(0)?,
                uuid: r.get(1)?,
                game_id: r.get(2)?,
                template_id: r.get(3)?,
                cycle: r.get(4)?,
                name: r.get(5)?,
                window_title: r.get(6)?,
                x: r.get(7)?,
                y: r.get(8)?,
                w: r.get(9)?,
                h: r.get(10)?,
                threshold: r.get(11)?,
                template_w: r.get(12)?,
                template_h: r.get(13)?,
                created_at: r.get(14)?,
            })
        })
        .map_err(|e| e.to_string())?;
    rows.collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string())
}

/// 删除检测区域
pub fn delete_region(conn: &Connection, id: i64) -> Result<(), String> {
    conn.execute("DELETE FROM task_regions WHERE id=?1", [id])
        .map_err(|e| e.to_string())?;
    Ok(())
}

/// 检测单个区域：抓屏 → 与模板指纹 NCC → 写 detection_logs → 返回结果
pub fn detect_region(conn: &Connection, region_id: i64) -> Result<DetectionResult, String> {
    let row = conn
        .query_row(
            "SELECT x, y, w, h, template_gray, template_w, template_h, threshold
             FROM task_regions WHERE id=?1",
            [region_id],
            |r| {
                Ok((
                    r.get::<_, i32>(0)?,
                    r.get::<_, i32>(1)?,
                    r.get::<_, i32>(2)?,
                    r.get::<_, i32>(3)?,
                    r.get::<_, String>(4)?,
                    r.get::<_, i32>(5)?,
                    r.get::<_, i32>(6)?,
                    r.get::<_, f64>(7)?,
                ))
            },
        )
        .map_err(|e| format!("区域 {} 不存在: {}", region_id, e))?;
    let (x, y, w, h, tpl_csv, tw, th, threshold) = row;
    let tpl: Vec<f32> = tpl_csv
        .split(',')
        .filter_map(|s| s.trim().parse::<f32>().ok())
        .collect();
    if (tw as usize) * (th as usize) != tpl.len() {
        return Err("模板指纹尺寸不匹配，请重新框选保存".into());
    }
    let frame = capture_region_locked(x, y, w, h)?;
    let gray = frame.gray();
    let score = ncc(&gray, &tpl);
    let matched = score >= threshold;
    let bmp = to_bmp_base64(&frame);
    let ts = now_ms();
    let uuid = Uuid::new_v4().to_string();
    conn.execute(
        "INSERT INTO detection_logs (uuid, region_id, detected_at, matched, score, method, thumb_w, thumb_h, thumb_bmp)
         VALUES (?1,?2,?3,?4,?5,'template',?6,?7,?8)",
        rusqlite::params![
            uuid,
            region_id,
            ts,
            if matched { 1i64 } else { 0i64 },
            score,
            frame.w as i32,
            frame.h as i32,
            bmp
        ],
    )
    .map_err(|e| e.to_string())?;
    Ok(DetectionResult {
        region_id,
        matched,
        score,
        method: "template".into(),
        bmp_base64: bmp,
        w: frame.w as i32,
        h: frame.h as i32,
    })
}

/// 识别留证日志查询：按游戏返回最近若干次识别（缩略图 + 相似度 + 命中），供界面溯源复核。
#[derive(Debug, Clone, serde::Serialize)]
pub struct DetectionLogView {
    pub id: i64,
    pub region_id: i64,
    pub region_name: String,
    pub detected_at: i64,
    pub matched: bool,
    pub score: f64,
    pub method: String,
    pub thumb_bmp: String,
}

pub fn list_detection_logs(conn: &Connection, game_id: i64, limit: i64) -> Result<Vec<DetectionLogView>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT l.id, l.region_id, r.name, l.detected_at, l.matched, l.score, l.method, l.thumb_bmp
             FROM detection_logs l JOIN task_regions r ON r.id = l.region_id
             WHERE r.game_id = ?1 ORDER BY l.detected_at DESC LIMIT ?2",
        )
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map(rusqlite::params![game_id, limit], |r| {
            Ok(DetectionLogView {
                id: r.get(0)?,
                region_id: r.get(1)?,
                region_name: r.get(2)?,
                detected_at: r.get(3)?,
                matched: r.get::<_, i64>(4)? != 0,
                score: r.get(5)?,
                method: r.get(6)?,
                thumb_bmp: r.get(7)?,
            })
        })
        .map_err(|e| e.to_string())?;
    let out: Vec<DetectionLogView> = rows.filter_map(Result::ok).collect();
    Ok(out)
}

/// 自动完成：遍历某游戏所有区域，检测命中的模板 → 在该游戏打卡矩阵批量勾选
///
/// ★ 这是"记账"，不是"判定"：判定依据是用户标定并确认过的屏幕指纹（模板匹配），
///   命中后才复用与手动勾选完全一致的批量记账路径（earnings::record_batch）。
///   绝不向游戏发任何输入。
pub fn auto_complete_game(
    conn: &mut Connection,
    game_id: i64,
    cycle: &str,
) -> Result<AutoCompleteSummary, String> {
    let regions = list_regions(conn, game_id)?;
    // ★ v4.3.0：自动完成与手动勾选必须写**同一个周期键**（同一条规则），否则两边互相看不见。
    let key = cycle_key_for(conn, game_id, cycle, now_ms());
    let mut templates_matched: std::collections::HashSet<(i64, String)> = std::collections::HashSet::new();
    let mut checked = 0i64;
    let mut details = Vec::new();
    for r in &regions {
        checked += 1;
        match detect_region(conn, r.id) {
            Ok(d) if d.matched => {
                templates_matched.insert((r.template_id, r.cycle.clone()));
                details.push(serde_json::json!({
                    "region": r.name,
                    "template_id": r.template_id,
                    "score": d.score,
                    "matched": true,
                }));
            }
            Ok(d) => {
                details.push(serde_json::json!({
                    "region": r.name,
                    "template_id": r.template_id,
                    "score": d.score,
                    "matched": false,
                }));
            }
            Err(e) => {
                details.push(serde_json::json!({ "region": r.name, "error": e }));
            }
        }
    }
    let mut written = 0i64;
    let mut skipped = 0i64;
    let mut written_targets: Vec<BatchTarget> = Vec::new();
    for (template_id, rc) in &templates_matched {
        let (w, s, t) = auto_complete_template(conn, game_id, *template_id, rc, &key)?;
        written += w;
        skipped += s;
        written_targets.extend(t);
    }
    // ★ v4.4.0：把实际写入的目标加上可读名称，供界面列出「本次勾了哪些」并一键撤销
    let written_entries = enrich_written(conn, game_id, &written_targets, &key)?;
    Ok(AutoCompleteSummary {
        regions_checked: checked,
        templates_matched: templates_matched.len() as i64,
        targets_written: written,
        targets_skipped: skipped,
        details,
        written: written_entries,
        cycle_key: key,
    })
}

/// 把一批写入目标补全可读名称（任务名 / 账号名 / 角色名），便于界面展示与撤销入口。
fn enrich_written(
    conn: &Connection,
    game_id: i64,
    targets: &[BatchTarget],
    cycle_key: &str,
) -> Result<Vec<WrittenEntry>, String> {
    if targets.is_empty() {
        return Ok(Vec::new());
    }
    // 三张表各取一次名称映射（按游戏过滤，量很小）
    let tpl: std::collections::HashMap<i64, String> = {
        let mut stmt = conn
            .prepare("SELECT id, name FROM task_templates WHERE game_id=?1")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([game_id], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))
            .map_err(|e| e.to_string())?;
        rows.collect::<Result<_, _>>().map_err(|e| e.to_string())?
    };
    let acc: std::collections::HashMap<i64, String> = {
        let mut stmt = conn
            .prepare("SELECT id, label FROM accounts WHERE game_id=?1")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([game_id], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))
            .map_err(|e| e.to_string())?;
        rows.collect::<Result<_, _>>().map_err(|e| e.to_string())?
    };
    let chr: std::collections::HashMap<i64, String> = {
        let mut stmt = conn
            .prepare("SELECT id, name FROM characters WHERE game_id=?1")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([game_id], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))
            .map_err(|e| e.to_string())?;
        rows.collect::<Result<_, _>>().map_err(|e| e.to_string())?
    };
    let mut out = Vec::with_capacity(targets.len());
    for t in targets {
        out.push(WrittenEntry {
            template_id: t.template_id,
            account_id: t.account_id,
            character_id: t.character_id,
            cycle_key: cycle_key.to_string(),
            template_name: tpl.get(&t.template_id).cloned().unwrap_or_default(),
            account_name: acc.get(&t.account_id).cloned().unwrap_or_default(),
            character_name: t.character_id.and_then(|c| chr.get(&c).cloned()),
        });
    }
    Ok(out)
}

/// 对单个模板：找出该游戏下所有未完成的角色 → 批量记账，返回写入条数与实际写入目标
fn auto_complete_template(
    conn: &mut Connection,
    game_id: i64,
    template_id: i64,
    cycle: &str,
    cycle_key: &str,
) -> Result<(i64, i64, Vec<BatchTarget>), String> {
    let chars: Vec<(i64, i64)> = {
        let mut stmt = conn
            .prepare(
                "SELECT c.id, c.account_id FROM characters c
                 JOIN accounts a ON a.id = c.account_id
                 WHERE a.game_id=?1 AND c.archived_at IS NULL
                 ORDER BY c.account_id, c.id",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([game_id], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)))
            .map_err(|e| e.to_string())?;
        rows.collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string())?
    };
    let done: std::collections::HashSet<i64> = {
        let mut stmt = conn
            .prepare(
                "SELECT character_id FROM task_completions
                 WHERE template_id=?1 AND character_id IS NOT NULL AND cycle_key=?2",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map((template_id, cycle_key), |r| r.get::<_, i64>(0))
            .map_err(|e| e.to_string())?;
        rows.collect::<Result<std::collections::HashSet<_>, _>>()
            .map_err(|e| e.to_string())?
    };
    let targets: Vec<BatchTarget> = chars
        .iter()
        .filter(|(cid, _)| !done.contains(cid))
        .map(|(cid, aid)| BatchTarget {
            template_id,
            account_id: *aid,
            character_id: Some(*cid),
            // ★ v4.73.0：自动检测打到就是 1 次（它回答的是「打了没」，
            //   不是「打了几回」；多次数由用户在完成弹窗里显式录）。
            runs: None,
        })
        .collect();
    if targets.is_empty() {
        return Ok((0, 0, Vec::new()));
    }
    let req = BatchRequest {
        cycle: cycle.to_string(),
        targets,
        cycle_key: None,
    };
    let res = earnings::record_batch(conn, &req).map_err(|e| e.to_string())?;
    Ok((res.written as i64, (res.skipped + res.no_data) as i64, res.written_targets))
}

