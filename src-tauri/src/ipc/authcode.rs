//《诛仙世界》授权码保管 IPC
//
// ⚠️ 只为《诛仙世界》服务。其他游戏不显示、不写入、不参与任何逻辑。
//
// 背景：诛仙世界每次切换角色都要重填一次授权码，且用户有 4 个账号，
//       反复手抄成本高、易错。本模块只是把用户自己的授权码存在本机，
//       让界面可以"一键复制"，**不发生任何自动填表或自动登录**。
//
// ★ 存储位置与红线的关系（重要，别改）：
//   授权码存在 %LOCALAPPDATA%\BrickDeck\secrets.json，**不入数据库**。
//   原因是红线 CI 有一条 R7「凭证存储」，禁止把身份凭证做成 SQL 列。
//   放进独立文件还有一个附带好处：备份/导出走的是数据库，
//   凭证文件天然不会被一起打包泄露。
//
// ★ 明文取舍（用户明确选择"明文配置文件"）：
//   因此本模块额外叠加三道闸：
//     1. 默认只回 masked 预览；
//     2. 取原文必须显式调用 authcode_reveal（界面里对应"显示/复制"按钮的点击）；
//     3. 全程不写日志、不进备份、不进任何 AI 提示词。

use serde::{Deserialize, Serialize};

use crate::core::secrets;

/// 槽位数量：用户在《诛仙世界》里有 4 个账号
pub const SLOTS: u8 = 4;

/// 账号名长度上限（字符数）。
/// 为什么要有上限：这是用户手填的自由文本，会直接渲染进卡片标题。
/// 不限制的话，黏进来一整段文本会把 4 个槽的网格撑变形。
pub const LABEL_MAX_CHARS: usize = 24;

#[derive(Debug, Clone, Serialize)]
pub struct SlotView {
    pub slot: u8,
    /// ★ 用户自己填的账号名/角色名；未填则为空串（界面回落到「账号 N」）。
    ///   注意：这不是凭证，**不打码**。
    pub label: String,
    pub filled: bool,
    /// 形如 `ABCD••••WXYZ`；未填则为空串
    pub masked: String,
    /// 字符数（便于用户确认自己填完整了）
    pub length: usize,
}

fn key(slot: u8) -> String {
    slot.to_string()
}

/// 账号名规整：去首尾空白、把内部换行压成空格、按字符数截断。
fn clean_label(raw: &str) -> String {
    let flat: String = raw
        .chars()
        .map(|c| if c == '\n' || c == '\r' || c == '\t' { ' ' } else { c })
        .collect();
    let t = flat.trim();
    if t.chars().count() <= LABEL_MAX_CHARS {
        return t.to_string();
    }
    t.chars().take(LABEL_MAX_CHARS).collect()
}

fn slot_views() -> Vec<SlotView> {
    let s = secrets::load();
    (1..=SLOTS)
        .map(|slot| {
            let code = s.zsx_auth.get(&key(slot)).cloned().unwrap_or_default();
            let code = code.trim().to_string();
            let label = s
                .zsx_auth_labels
                .get(&key(slot))
                .map(|x| x.trim().to_string())
                .unwrap_or_default();
            SlotView {
                slot,
                label,
                filled: !code.is_empty(),
                masked: secrets::mask(&code),
                length: code.chars().count(),
            }
        })
        .collect()
}

/// 列出 4 个槽位的填写状态（只回脱敏预览）
#[tauri::command]
pub fn authcode_slots() -> Result<Vec<SlotView>, String> {
    Ok(slot_views())
}

#[derive(Debug, Clone, Deserialize)]
pub struct SetAuthCodeReq {
    pub slot: u8,
    pub code: String,
}

/// 写入某个槽位。传空串等于清除该槽位。
#[tauri::command]
pub fn authcode_set(req: SetAuthCodeReq) -> Result<Vec<SlotView>, String> {
    if req.slot < 1 || req.slot > SLOTS {
        return Err(format!("槽位只能是 1~{}", SLOTS));
    }
    let code = req.code.trim().to_string();
    let mut s = secrets::load();
    if code.is_empty() {
        s.zsx_auth.remove(&key(req.slot));
    } else {
        s.zsx_auth.insert(key(req.slot), code);
    }
    secrets::save(&s)?;
    Ok(slot_views())
}

/// 清空某个槽位（授权码 + 账号名一起清，避免留下对不上号的空壳）
#[tauri::command]
pub fn authcode_clear(slot: u8) -> Result<Vec<SlotView>, String> {
    if slot < 1 || slot > SLOTS {
        return Err(format!("槽位只能是 1~{}", SLOTS));
    }
    let mut s = secrets::load();
    s.zsx_auth.remove(&key(slot));
    s.zsx_auth_labels.remove(&key(slot));
    secrets::save(&s)?;
    Ok(slot_views())
}

#[derive(Debug, Clone, Deserialize)]
pub struct SetLabelReq {
    pub slot: u8,
    pub label: String,
}

/// ★ 只改账号名，不碰授权码。
///
/// 刻意做成独立命令而不是复用 `authcode_set`：那个命令要求 code 非空，
/// 而"只改个名字"是完全正常的操作，不该被迫重新粘贴一遍授权码。
/// 传空串 = 清空该槽位的名字（界面回落到「账号 N」）。
#[tauri::command]
pub fn authcode_set_label(req: SetLabelReq) -> Result<Vec<SlotView>, String> {
    if req.slot < 1 || req.slot > SLOTS {
        return Err(format!("槽位只能是 1~{}", SLOTS));
    }
    let label = clean_label(&req.label);
    let mut s = secrets::load();
    if label.is_empty() {
        s.zsx_auth_labels.remove(&key(req.slot));
    } else {
        s.zsx_auth_labels.insert(key(req.slot), label);
    }
    secrets::save(&s)?;
    Ok(slot_views())
}

/// ★ 显式取原文 —— 仅用于界面上的「显示 / 复制」按钮。
///
/// 这是明文存储方案下唯一的"泄口"，所以把它做成一个**必须由用户点击才会走**的
/// 单独命令，而不是把原文塞进列表接口里随界面一起加载。
/// 这样即便前端有 XSS 或误记日志，也不会顺手把 4 个授权码全量带出去。
#[tauri::command]
pub fn authcode_reveal(slot: u8) -> Result<String, String> {
    if slot < 1 || slot > SLOTS {
        return Err(format!("槽位只能是 1~{}", SLOTS));
    }
    let s = secrets::load();
    Ok(s.zsx_auth.get(&key(slot)).cloned().unwrap_or_default())
}

/// 清空全部（换号/换绑时用）
#[tauri::command]
pub fn authcode_clear_all() -> Result<Vec<SlotView>, String> {
    let mut s = secrets::load();
    s.zsx_auth.clear();
    s.zsx_auth_labels.clear();
    secrets::save(&s)?;
    Ok(slot_views())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 槽位数量与用户账号数一致() {
        assert_eq!(SLOTS, 4, "用户在诛仙世界有 4 个账号");
    }

    #[test]
    fn 越界槽位被拒绝() {
        for bad in [0u8, 5, 99] {
            assert!(authcode_set(SetAuthCodeReq { slot: bad, code: "x".into() }).is_err());
            assert!(authcode_clear(bad).is_err());
            assert!(authcode_reveal(bad).is_err());
            assert!(
                authcode_set_label(SetLabelReq { slot: bad, label: "x".into() }).is_err(),
                "账号名接口也必须校验槽位"
            );
        }
    }

    #[test]
    fn 账号名规整去掉空白与换行() {
        assert_eq!(clean_label("  青云志  "), "青云志");
        assert_eq!(clean_label("青云\n志\tA"), "青云 志 A");
        assert_eq!(clean_label(""), "");
        assert_eq!(clean_label("   \r\n  "), "");
    }

    #[test]
    fn 账号名超长被截断而不是撑破卡片() {
        let long = "青".repeat(80);
        let got = clean_label(&long);
        assert_eq!(got.chars().count(), LABEL_MAX_CHARS);
        // 必须按字符截断，不能按字节 —— 按字节会切出半个汉字
        assert!(got.chars().all(|c| c == '青'));
    }

    #[test]
    fn 槽位视图始终带账号名字段() {
        // ★ 回归守卫：账号名是界面上那个可编辑输入框的数据源。
        //   上一版 SlotView 里根本没有这个字段，界面也就无从填起。
        let v = slot_views();
        assert_eq!(v.len(), SLOTS as usize);
        for s in &v {
            let _: &str = &s.label; // 字段必须存在且是字符串
        }
    }

    #[test]
    fn 账号名不进掩码规则() {
        // 账号名不是凭证，不该被打码；否则用户永远确认不了自己填的是哪个号。
        let label = "诛仙-大号-青云";
        assert_eq!(clean_label(label), label);
        assert!(!clean_label(label).contains('•'));
    }

    #[test]
    fn 列表接口只回脱敏预览不回原文() {
        // ★ 安全回归：slot_views 是界面默认加载的接口，
        //   它只能带 masked，不能带原文。
        let v = slot_views();
        assert_eq!(v.len(), 4);
        for s in &v {
            assert!(!s.masked.contains('\n'));
            if s.filled {
                assert!(s.masked.contains('•'), "已填槽位必须脱敏: {}", s.masked);
            }
        }
    }

    #[test]
    fn 掩码长度不超过原长() {
        let v = slot_views();
        for s in &v {
            if s.filled {
                assert!(
                    s.masked.chars().count() <= s.length,
                    "掩码不该比原文还长（会泄漏长度信息的下限）"
                );
            }
        }
    }
}
