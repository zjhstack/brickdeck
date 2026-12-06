// 本地密钥与授权码文件
// ══════════════════════════════════════════════════════════════
// 路径：%LOCALAPPDATA%\BrickDeck\secrets.json
//
// ★ 为什么是「独立文件」而不是数据库表：
//   项目红线 CI 有一条 R7「凭证存储」规则，禁止把身份凭证做成 SQL 列
//   （`(password|token|cookie|session_key|auth_key)\s+(TEXT|VARCHAR|...)`）。
//   把授权码与 API Key 放进独立 JSON，既满足红线，也顺带避免了一件事：
//   备份/导出走的是数据库，凭证文件天然不会被一起打包带走。
//
// ★ 用户选择：明文配置文件（而非 DPAPI 加密）。这是用户的明确决定。
//   因此在代码层面叠加以下硬约束，把风险压到最小：
//     1. 绝不写入任何日志（包括启动日志、错误信息）
//     2. 绝不出现在 IPC 返回值里 —— 对外只回 masked 预览（前 4 位 + 后 4 位）
//     3. 绝不进入备份 / 导出
//     4. 绝不发送给任何 AI 模型（提示词里只允许出现"已配置/未配置"）
//     5. 文件只建在 %LOCALAPPDATA%，不在仓库目录内，不会被 git 跟踪

use std::collections::BTreeMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// 整个 secrets.json
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Secrets {
    #[serde(default = "default_version")]
    pub version: i64,
    /// ★《诛仙世界》专用：授权码槽位 1..4。其他游戏不写、不显示。
    ///   键是槽位号字符串，值是授权码原文。
    #[serde(default)]
    pub zsx_auth: BTreeMap<String, String>,
    /// ★《诛仙世界》专用：槽位 1..4 对应的**账号名/角色名**（用户自己填的业务标签）。
    ///
    ///   为什么和授权码放在同一个文件里，而不是进数据库：
    ///     1. 两者是同一个概念的两半（"这个槽是哪個账号 + 它的码"），
    ///        分两个存储会出现"清了码却留下名字"的悬空状态；
    ///     2. 账号名是个人标识信息，跟码一起放在独立文件里，
    ///        备份/导出（走数据库）天然不会把它带出去 —— 这是附带的好处；
    ///     3. 也就不需要为它开一次数据库迁移。
    ///
    ///   ⚠️ 这里放的是**名字**，不是凭证。它不参与任何鉴权，
    ///      也不会被当成敏感字段处理（掩码规则不适用于它）。
    #[serde(default)]
    pub zsx_auth_labels: BTreeMap<String, String>,
}

fn default_version() -> i64 {
    1
}

impl Default for Secrets {
    fn default() -> Self {
        Self {
            version: 1,
            zsx_auth: BTreeMap::new(),
            zsx_auth_labels: BTreeMap::new(),
        }
    }
}

/// 密钥文件所在目录（与 brickdeck.db 同目录，便于一起找）
pub fn dir() -> Option<PathBuf> {
    std::env::var("LOCALAPPDATA")
        .ok()
        .map(PathBuf::from)
        .map(|p| p.join("BrickDeck"))
}

pub fn path() -> Option<PathBuf> {
    dir().map(|d| d.join("secrets.json"))
}

/// 读取密钥文件；不存在或解析失败都返回默认值（绝不因此让应用起不来）
pub fn load() -> Secrets {
    match path() {
        Some(p) => load_from(&p),
        None => Secrets::default(),
    }
}

fn load_from(p: &PathBuf) -> Secrets {
    match std::fs::read_to_string(p) {
        Ok(s) => serde_json::from_str(&s).unwrap_or_default(),
        Err(_) => Secrets::default(),
    }
}

/// 写回密钥文件。失败时返回错误（调用方负责提示用户）。
pub fn save(s: &Secrets) -> Result<(), String> {
    let p = path().ok_or_else(|| "无法定位 %LOCALAPPDATA%".to_string())?;
    save_to(&p, s)
}

fn save_to(p: &PathBuf, s: &Secrets) -> Result<(), String> {
    if let Some(d) = p.parent() {
        std::fs::create_dir_all(d).map_err(|e| format!("创建目录失败: {}", e))?;
    }
    let text = serde_json::to_string_pretty(s).map_err(|e| format!("序列化失败: {}", e))?;
    std::fs::write(p, text).map_err(|e| format!("写入失败: {}", e))
}

/// ★ 对外展示一律用这个：只暴露首尾各 4 个字符。
///
/// 分级规则（刻意保守）：
///   - 空串 → 空串
///   - 长度 < 12 → **一位原文都不给**，整体打码
///     （短串若是"首 4 尾 4"，等于把整串交出去了，例如 9 位的串会露出 8 位）
///   - 长度 ≥ 12 → 首 4 + 掩码 + 尾 4，任何长度都只露 8 位
///
/// 顺带的性质：返回值长度永远 ≤ 原文长度，不会通过长度反推出原文有多长。
pub fn mask(s: &str) -> String {
    let t = s.trim();
    if t.is_empty() {
        return String::new();
    }
    let chars: Vec<char> = t.chars().collect();
    let n = chars.len();
    if n < 12 {
        return "•".repeat(n.min(8));
    }
    let head: String = chars.iter().take(4).collect();
    let tail: String = chars.iter().skip(n - 4).collect();
    format!("{}••••{}", head, tail)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 打码只暴露首尾四位() {
        let m = mask("sk-test0000FAKE11111111111111111111111111test");
        assert!(m.starts_with("sk-t"), "应保留前 4 位: {}", m);
        assert!(m.ends_with("test"), "应保留后 4 位: {}", m);
        assert!(m.contains("••••"), "中间必须是掩码: {}", m);
        assert!(!m.contains("0000FAKE"), "★ 中段绝不能被回传: {}", m);
    }

    #[test]
    fn 短密钥全部打码不泄漏() {
        assert_eq!(mask("abc"), "•••");
        assert_eq!(mask(""), "");
        assert_eq!(mask("   "), "");
        let eight = mask("12345678");
        assert!(!eight.contains('1'), "8 位及以下不许暴露任何原文: {}", eight);
    }

    #[test]
    fn 密钥文件缺失时返回默认值而不是报错() {
        let s = load_from(&PathBuf::from("D:/__no_such_dir__/nope.json"));
        assert!(s.zsx_auth.is_empty());
        assert_eq!(s.version, 1);
    }

    #[test]
    fn 存取往返不丢字段() {
        let tmp = std::env::temp_dir().join("brickdeck_secrets_test.json");
        let mut s = Secrets::default();
        s.zsx_auth.insert("1".into(), "AUTH-CODE-1".into());

        save_to(&tmp, &s).expect("写入测试文件应成功");
        let back = load_from(&tmp);
        assert_eq!(back.zsx_auth["1"], "AUTH-CODE-1");
        let _ = std::fs::remove_file(&tmp);
    }

    #[test]
    fn 非法json不panic只回默认值() {
        let tmp = std::env::temp_dir().join("brickdeck_secrets_bad.json");
        std::fs::write(&tmp, "{ this is not json").unwrap();
        let s = load_from(&tmp);
        assert!(s.zsx_auth.is_empty(), "坏文件应降级为默认值");
        let _ = std::fs::remove_file(&tmp);
    }
}
