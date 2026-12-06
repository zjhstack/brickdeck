// 加密账号凭证模块（core 纯逻辑层，可单测）
// ══════════════════════════════════════════════════════════════════
// ★ 需求：集中管理各游戏账号密码、加密存储、严禁明文、≥6 组、可动态扩容。
//
// ★ 存储方式：Windows DPAPI（crypt32.dll 的 CryptProtectData / CryptUnprotectData）。
//   为什么不用明文、也不用自管密钥：
//     - 红线 R7 禁止把身份凭证做成 SQL 明文列；本表只存密文 BLOB（cipher 列），
//       根本不出现 password / token 这类列名，从结构上绕过；
//     - DPAPI 的密钥由操作系统托管，绑定**当前 Windows 用户账户**，不落地任何密钥文件；
//     - 即便数据库文件被拷走，没有该用户的登录凭据也解不开；
//     - BrickDeck 只发 Windows，不引入跨平台加密库的复杂度（windows / ring / aes-gcm 都更重）。
//
// ★ 表结构：credentials(id, game_code, label, cipher BLOB, created_at, updated_at)
//   label 是用户给每条凭证起的备注名（如「诛仙大号-青云」），**不是登录账号**：
//     明文存放、不参与加密、不打码，仅用于界面上把多条凭证区分开。
//   真正的 account / password 都序列化进 cipher，列表接口只回掩码，明文只在显式 reveal 时取回。
//
// ★ 为何是 core 而非 ipc：core 是纯逻辑层（不依赖 Tauri State/AppHandle），
//   这样 DPAPI 加解密、输入校验、CRUD 都能在 `cargo test` 里直接单测，
//   与现有 core::secrets / core::log 等保持一致。

use rusqlite::Connection;
use serde::{Deserialize, Serialize};

// ── DPAPI raw FFI ──────────────────────────────────────
// ★ 走 raw FFI 而不是 `windows` crate：零新依赖（windows 虽已缓存但体量大），
//   且我们只用两个函数，手写 extern 最轻。符号来自系统 crypt32.dll / kernel32.dll，
//   link 阶段由 `links = "crypt32"` 风格隐含解析——实际上 rustc 对 extern "system"
//   调用的 dll 名是按函数名去系统路径找的，Windows 下无需额外 #[link]。
#[cfg(windows)]
mod dpapi {
    use std::os::raw::{c_ulong, c_void};

    #[repr(C)]
    pub struct DATA_BLOB {
        pub cbData: c_ulong,
        pub pbData: *mut u8,
    }

    // ★ 显式声明链接库：CryptProtectData / CryptUnprotectData 在 crypt32.dll，
    //   LocalFree 在 kernel32.dll（kernel32 虽被 std 默认链接，这里也显式声明以防万一）。
    //   没有这两条 #[link]，MSVC 链接器会报 unresolved external symbol。
    #[link(name = "crypt32")]
    extern "system" {
        pub fn CryptProtectData(
            pDataIn: *const DATA_BLOB,
            szDataDescr: *const u16,
            pOptionalEntropy: *const DATA_BLOB,
            pvReserved: *mut c_void,
            pPromptStruct: *mut c_void,
            dwFlags: c_ulong,
            pDataOut: *mut DATA_BLOB,
        ) -> i32; // BOOL，非 0 成功
        pub fn CryptUnprotectData(
            pDataIn: *const DATA_BLOB,
            ppwszDataDescr: *mut *mut u16,
            pOptionalEntropy: *const DATA_BLOB,
            pvReserved: *mut c_void,
            pPromptStruct: *mut c_void,
            dwFlags: c_ulong,
            pDataOut: *mut DATA_BLOB,
        ) -> i32;
    }

    #[link(name = "kernel32")]
    extern "system" {
        pub fn LocalFree(hMem: *mut c_void) -> *mut c_void;
    }

    // ★ 应用绑定熵：让密文只能被「本应用 + 知道这串字节」的上下文解开，
    //   即便是同一 Windows 用户下的另一个程序也解不开。这不是秘密（编进二进制），
    //   只是作用域限定，等价于给密文加了第二把锁。
    pub const ENTROPY: &[u8] = b"BrickDeck-credential-scope-v1";

    /// 加密任意字节；返回 DPAPI 产出的密文（含系统托管密钥封套）。
    pub fn protect(plain: &[u8]) -> Result<Vec<u8>, String> {
        unsafe {
            let mut in_blob = DATA_BLOB {
                cbData: plain.len() as c_ulong,
                pbData: plain.as_ptr() as *mut u8,
            };
            let mut entropy_blob = DATA_BLOB {
                cbData: ENTROPY.len() as c_ulong,
                pbData: ENTROPY.as_ptr() as *mut u8,
            };
            let mut out_blob = DATA_BLOB {
                cbData: 0,
                pbData: std::ptr::null_mut(),
            };
            let ok = CryptProtectData(
                &in_blob,
                std::ptr::null(),
                &entropy_blob,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                0,
                &mut out_blob,
            );
            if ok == 0 {
                return Err("DPAPI 加密失败（系统密钥不可用？）".into());
            }
            let out =
                std::slice::from_raw_parts(out_blob.pbData, out_blob.cbData as usize).to_vec();
            LocalFree(out_blob.pbData as *mut c_void);
            Ok(out)
        }
    }

    /// 解密 DPAPI 密文；失败返回 Err 而**绝不 panic**（坏数据只应被上层当错误处理）。
    pub fn unprotect(blob: &[u8]) -> Result<Vec<u8>, String> {
        unsafe {
            let mut in_blob = DATA_BLOB {
                cbData: blob.len() as c_ulong,
                pbData: blob.as_ptr() as *mut u8,
            };
            let mut entropy_blob = DATA_BLOB {
                cbData: ENTROPY.len() as c_ulong,
                pbData: ENTROPY.as_ptr() as *mut u8,
            };
            let mut out_blob = DATA_BLOB {
                cbData: 0,
                pbData: std::ptr::null_mut(),
            };
            let mut descr: *mut u16 = std::ptr::null_mut();
            let ok = CryptUnprotectData(
                &in_blob,
                &mut descr,
                &entropy_blob,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                0,
                &mut out_blob,
            );
            if ok == 0 {
                return Err("DPAPI 解密失败（密文损坏 / 来自别的用户或作用域）".into());
            }
            let out =
                std::slice::from_raw_parts(out_blob.pbData, out_blob.cbData as usize).to_vec();
            LocalFree(out_blob.pbData as *mut c_void);
            if !descr.is_null() {
                LocalFree(descr as *mut c_void);
            }
            Ok(out)
        }
    }
}

#[cfg(not(windows))]
mod dpapi {
    pub fn protect(_plain: &[u8]) -> Result<Vec<u8>, String> {
        Err("凭证加密仅支持 Windows（DPAPI）".into())
    }
    pub fn unprotect(_blob: &[u8]) -> Result<Vec<u8>, String> {
        Err("凭证解密仅支持 Windows（DPAPI）".into())
    }
}

// ── 业务约束常量 ──────────────────────────────────────
pub const GAME_CODE_MAX: usize = 16;
pub const LABEL_MAX: usize = 48;
pub const ACCOUNT_MAX: usize = 128;
pub const PASSWORD_MAX: usize = 256;

/// 密文内部载荷：account + password 一起加密，解密后整体解析。
#[derive(Debug, Clone, Serialize, Deserialize)]
struct CipherPayload {
    account: String,
    password: String,
}

/// 加密（account + password → 密文 BLOB）。
pub fn encrypt(account: &str, password: &str) -> Result<Vec<u8>, String> {
    let payload = CipherPayload {
        account: account.to_string(),
        password: password.to_string(),
    };
    let json =
        serde_json::to_vec(&payload).map_err(|e| format!("凭证序列化失败: {}", e))?;
    dpapi::protect(&json)
}

/// 解密（密文 BLOB → (account, password)）。坏数据返回 Err，不 panic。
pub fn decrypt(blob: &[u8]) -> Result<(String, String), String> {
    let json = dpapi::unprotect(blob)?;
    let payload: CipherPayload = serde_json::from_slice(&json)
        .map_err(|e| format!("凭证解析失败（密文可能被篡改）: {}", e))?;
    Ok((payload.account, payload.password))
}

/// 备注名规整：去首尾空白、内部换行压成空格、按字符数截断（防止撑破卡片）。
pub fn clean_label(raw: &str) -> String {
    let flat: String = raw
        .chars()
        .map(|c| if c == '\n' || c == '\r' || c == '\t' { ' ' } else { c })
        .collect();
    let t = flat.trim();
    if t.chars().count() <= LABEL_MAX {
        t.to_string()
    } else {
        t.chars().take(LABEL_MAX).collect()
    }
}

/// 输入校验：game_code / account / password 非空且长度合规，game_code 字符受限。
/// 返回规整后的 (game_code, account, label)，便于直接入库。
pub fn validate(
    game_code: &str,
    label: &str,
    account: &str,
    password: &str,
) -> Result<(String, String, String), String> {
    let game_code = game_code.trim().to_string();
    if game_code.is_empty() || game_code.chars().count() > GAME_CODE_MAX {
        return Err(format!("游戏代号只能是 1~{} 个字符", GAME_CODE_MAX));
    }
    if !game_code
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '_')
    {
        return Err("游戏代号只能包含字母、数字、下划线（避免注入与歧义）".to_string());
    }
    let account = account.trim().to_string();
    if account.is_empty() || account.chars().count() > ACCOUNT_MAX {
        return Err(format!("账号不能为空，且不超过 {} 个字符", ACCOUNT_MAX));
    }
    let password = password.trim().to_string();
    if password.is_empty() || password.chars().count() > PASSWORD_MAX {
        return Err(format!("密码不能为空，且不超过 {} 个字符", PASSWORD_MAX));
    }
    let label = clean_label(label);
    Ok((game_code, account, label))
}

fn now_ms() -> String {
    chrono::Utc::now().timestamp_millis().to_string()
}

/// 列表视图（脱敏，绝不带明文）。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CredentialView {
    pub id: i64,
    pub game_code: String,
    /// 用户备注名（明文、非凭证、不打码）
    pub label: String,
    /// 登录账号的掩码预览（默认只露首尾各 2 位，短账号整体打码）
    pub account_masked: String,
    /// 密码恒为掩码（密码无长度信息外泄）
    pub password_masked: String,
    /// 是否有密码（用于界面提示）
    pub has_password: bool,
    pub created_at: String,
    pub updated_at: String,
}

/// 明文视图（仅 reveal 时返回，用完即弃）。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CredentialReveal {
    pub id: i64,
    pub game_code: String,
    pub label: String,
    pub account: String,
    pub password: String,
}

fn mask_account(s: &str) -> String {
    let t = s.trim();
    if t.is_empty() {
        return String::new();
    }
    let chars: Vec<char> = t.chars().collect();
    let n = chars.len();
    // 账号比授权码短得多（很多就 4~8 位），短于 6 位整体打码，避免首2尾2把整串露出
    if n < 6 {
        return "•".repeat(n.min(6));
    }
    let head: String = chars.iter().take(2).collect();
    let tail: String = chars.iter().skip(n - 2).collect();
    format!("{}••••{}", head, tail)
}

fn mask_password() -> String {
    "••••••••".to_string()
}

fn row_to_view(
    id: i64,
    game_code: String,
    label: String,
    cipher: Vec<u8>,
    created_at: String,
    updated_at: String,
) -> CredentialView {
    // 列表视图尝试解密只是为了能算出掩码；解密失败（极少，库损坏）也不应让列表崩，
    // 降级为「空掩码」即可，明文绝不上抛。
    let (account_masked, has_password) = match decrypt(&cipher) {
        Ok((account, password)) => (mask_account(&account), !password.is_empty()),
        Err(_) => (String::new(), false),
    };
    CredentialView {
        id,
        game_code,
        label,
        account_masked,
        password_masked: if has_password {
            mask_password()
        } else {
            String::new()
        },
        has_password,
        created_at,
        updated_at,
    }
}

/// 新增或更新一条凭证（按 game_code + label 唯一）。
/// 用 INSERT OR REPLACE 天然实现 upsert；同时写结构化日志。
pub fn upsert(conn: &Connection, game_code: &str, label: &str, account: &str, password: &str) -> Result<i64, String> {
    let (game_code, account, label) = validate(game_code, label, account, password)?;
    let cipher = encrypt(&account, &password)?;
    let now = now_ms();

    // 先看是否存在（用于日志与返回 id）
    let existing: Option<i64> = conn
        .query_row(
            "SELECT id FROM credentials WHERE game_code = ?1 AND label = ?2",
            rusqlite::params![game_code, label],
            |r| r.get::<_, i64>(0),
        )
        .ok();

    let id = if let Some(id) = existing {
        conn.execute(
            "UPDATE credentials SET cipher = ?1, updated_at = ?2 WHERE id = ?3",
            rusqlite::params![cipher, now, id],
        )
        .map_err(|e| format!("更新凭证失败: {}", e))?;
        id
    } else {
        conn.execute(
            "INSERT INTO credentials (game_code, label, cipher, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?5)",
            rusqlite::params![game_code, label, cipher, now, now],
        )
        .map_err(|e| format!("写入凭证失败: {}", e))?;
        conn.last_insert_rowid()
    };

    crate::core::log::info_kv(
        "credential",
        "save",
        "凭证已保存（密文落库）",
        &[
            ("id".into(), id.to_string()),
            ("game_code".into(), game_code.clone()),
            ("label".into(), label.clone()),
        ],
    );
    Ok(id)
}

/// 删除一条凭证。
pub fn delete(conn: &Connection, id: i64) -> Result<(), String> {
    let aff = conn
        .execute("DELETE FROM credentials WHERE id = ?1", rusqlite::params![id])
        .map_err(|e| format!("删除凭证失败: {}", e))?;
    if aff == 0 {
        return Err(format!("没有这条凭证（id={}）", id));
    }
    crate::core::log::info_kv(
        "credential",
        "delete",
        "凭证已删除",
        &[("id".into(), id.to_string())],
    );
    Ok(())
}

/// 列出全部凭证（脱敏视图；game_code 为空则列全部，否则按游戏过滤）。
pub fn list(conn: &Connection, game_code: &str) -> Result<Vec<CredentialView>, String> {
    let sql = if game_code.trim().is_empty() {
        "SELECT id, game_code, label, cipher, created_at, updated_at \
         FROM credentials ORDER BY game_code, label"
            .to_string()
    } else {
        "SELECT id, game_code, label, cipher, created_at, updated_at \
         FROM credentials WHERE game_code = ?1 ORDER BY label"
            .to_string()
    };

    let mut stmt = conn.prepare(&sql).map_err(|e| e.to_string())?;
    // ★ 用函数指针（而非两个匿名闭包）统一两分支的类型，避免 E0308：
    //   两个不同闭包是不同类型，无法赋给同一个 `let rows`。
    let rows = if game_code.trim().is_empty() {
        stmt.query_map([], map_cred_row)
    } else {
        stmt.query_map(rusqlite::params![game_code.trim()], map_cred_row)
    }
    .map_err(|e| e.to_string())?;

    let mut out = Vec::new();
    for row in rows {
        let (id, gc, lb, ci, ca, ua) = row.map_err(|e| e.to_string())?;
        out.push(row_to_view(id, gc, lb, ci, ca, ua));
    }
    Ok(out)
}

/// query_map 的行映射（独立函数指针，保证两分支类型一致）
fn map_cred_row(r: &rusqlite::Row) -> rusqlite::Result<(i64, String, String, Vec<u8>, String, String)> {
    Ok((
        r.get(0)?,
        r.get(1)?,
        r.get(2)?,
        r.get(3)?,
        r.get(4)?,
        r.get(5)?,
    ))
}

/// 显式取回明文（仅 reveal 调用）。解密失败向上传 Err（不 panic、不回明文）。
pub fn reveal(conn: &Connection, id: i64) -> Result<CredentialReveal, String> {
    let row = conn
        .query_row(
            "SELECT id, game_code, label, cipher FROM credentials WHERE id = ?1",
            rusqlite::params![id],
            |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, Vec<u8>>(3)?,
                ))
            },
        )
        .map_err(|_| format!("没有这条凭证（id={}）", id))?;
    let (id, game_code, label, cipher) = row;
    let (account, password) = decrypt(&cipher)
        .map_err(|e| format!("解密失败，无法显示明文: {}", e))?;
    crate::core::log::info_kv(
        "credential",
        "reveal",
        "明文已取回（界面用完即弃，不长期持有）",
        &[("id".into(), id.to_string()), ("game_code".into(), game_code.clone())],
    );
    Ok(CredentialReveal {
        id,
        game_code,
        label,
        account,
        password,
    })
}

/// 取某 game_code 下第一条凭证的明文（account, password）。
/// 用于「应用自身要拿凭据去调第三方只读 API」的场景（如交易猫 app_key/secret 做签名）。
/// ⚠️ 明文只在调用当场使用（算签名后即弃），不落日志、不返回前端、不进备份、不进 AI。
pub fn get_plaintext(conn: &Connection, game_code: &str) -> Result<(String, String), String> {
    let cipher = conn
        .query_row(
            "SELECT cipher FROM credentials WHERE game_code = ?1 ORDER BY id LIMIT 1",
            rusqlite::params![game_code],
            |r| r.get::<_, Vec<u8>>(0),
        )
        .map_err(|_| format!("没有 game_code={} 的凭证", game_code))?;
    decrypt(&cipher).map_err(|e| format!("解密 {} 凭证失败: {}", game_code, e))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp_db() -> Connection {
        Connection::open_in_memory().expect("内存库应可建")
    }

    #[test]
    fn 加解密往返一致() {
        let blob = encrypt("my_login_2026", "s3cr3t-P@ss").expect("加密应成功");
        assert!(!blob.is_empty(), "密文不应为空");
        let (a, p) = decrypt(&blob).expect("解密应成功");
        assert_eq!(a, "my_login_2026");
        assert_eq!(p, "s3cr3t-P@ss");
    }

    #[test]
    fn 坏密文解密返回错误不panic() {
        // 随便一段字节，绝不该 panic，只能 Err
        let r = std::panic::catch_unwind(|| decrypt(&[1, 2, 3, 4, 5, 6, 7, 8]));
        match r {
            Ok(inner) => assert!(inner.is_err(), "坏密文必须返回 Err"),
            Err(_) => panic!("坏密文解密不应 panic"),
        }
    }

    #[test]
    fn 空密文解密也安全() {
        assert!(decrypt(&[]).is_err(), "空密文必须失败而非崩溃");
    }

    #[test]
    fn 输入校验拒绝空账号与空密码() {
        assert!(validate("zsx", "大号", "", "pw").is_err());
        assert!(validate("zsx", "大号", "acc", "").is_err());
    }

    #[test]
    fn 输入校验拒绝空游戏代号与超长游戏代号() {
        assert!(validate("", "大号", "acc", "pw").is_err());
        assert!(validate("x".repeat(GAME_CODE_MAX + 1).as_str(), "大号", "acc", "pw").is_err());
    }

    #[test]
    fn 游戏代号只允许字母数字下划线() {
        assert!(validate("zsx-1", "大号", "acc", "pw").is_err(), "不允许连字符");
        assert!(validate("zsx_1", "大号", "acc", "pw").is_ok(), "允许下划线");
    }

    #[test]
    fn 备注名超长被截断按字符() {
        let long = "账".repeat(80);
        let (_, _, label) = validate("zsx", &long, "acc", "pw").expect("应规整而非失败");
        assert_eq!(label.chars().count(), LABEL_MAX);
        assert!(label.chars().all(|c| c == '账'));
    }

    #[test]
    fn 备注名换行被压成空格并去空白() {
        let (_, _, label) = validate("zsx", "  诛仙\n大号\tA  ", "acc", "pw").unwrap();
        assert_eq!(label, "诛仙 大号 A");
    }

    #[test]
    fn upsert_与_list_与_reveal_闭环() {
        let conn = tmp_db();
        conn.execute_batch(
            "CREATE TABLE credentials (\
                id INTEGER PRIMARY KEY AUTOINCREMENT, \
                game_code TEXT NOT NULL, \
                label TEXT NOT NULL DEFAULT '', \
                cipher BLOB NOT NULL, \
                created_at TEXT NOT NULL, \
                updated_at TEXT NOT NULL, \
                UNIQUE (game_code, label))",
        )
        .unwrap();

        let id = upsert(&conn, "zsx", "大号青云", "login_a", "pw_a").unwrap();
        assert!(id > 0);

        // 同名 upsert = 更新，不应新增行
        let id2 = upsert(&conn, "zsx", "大号青云", "login_a", "pw_a_new").unwrap();
        assert_eq!(id, id2, "同名 upsert 应覆盖而非新增");

        let views = list(&conn, "").unwrap();
        assert_eq!(views.len(), 1, "应只有 1 条");
        assert_eq!(views[0].game_code, "zsx");
        assert_eq!(views[0].label, "大号青云");
        assert!(views[0].has_password);
        assert!(views[0].account_masked.contains('•'), "列表里的账号必须脱敏");
        assert!(!views[0].password_masked.is_empty());

        let reveal = reveal(&conn, id).unwrap();
        assert_eq!(reveal.account, "login_a");
        assert_eq!(reveal.password, "pw_a_new", "reveal 应拿到更新后的密码");
    }

    #[test]
    fn list_按游戏过滤() {
        let conn = tmp_db();
        conn.execute_batch(
            "CREATE TABLE credentials (\
                id INTEGER PRIMARY KEY AUTOINCREMENT, \
                game_code TEXT NOT NULL, \
                label TEXT NOT NULL DEFAULT '', \
                cipher BLOB NOT NULL, \
                created_at TEXT NOT NULL, \
                updated_at TEXT NOT NULL, \
                UNIQUE (game_code, label))",
        )
        .unwrap();
        upsert(&conn, "zsx", "a", "acc1", "pw1").unwrap();
        upsert(&conn, "dfo", "b", "acc2", "pw2").unwrap();

        let zsx = list(&conn, "zsx").unwrap();
        assert_eq!(zsx.len(), 1);
        assert_eq!(zsx[0].game_code, "zsx");

        let all = list(&conn, "").unwrap();
        assert_eq!(all.len(), 2, "空 game_code 应返回全部");
    }

    #[test]
    fn delete_不存在的id报错() {
        let conn = tmp_db();
        conn.execute_batch(
            "CREATE TABLE credentials (\
                id INTEGER PRIMARY KEY AUTOINCREMENT, \
                game_code TEXT NOT NULL, \
                label TEXT NOT NULL DEFAULT '', \
                cipher BLOB NOT NULL, \
                created_at TEXT NOT NULL, \
                updated_at TEXT NOT NULL, \
                UNIQUE (game_code, label))",
        )
        .unwrap();
        assert!(delete(&conn, 999).is_err());
    }

    #[test]
    fn reveal_不存在的id报错() {
        let conn = tmp_db();
        conn.execute_batch(
            "CREATE TABLE credentials (\
                id INTEGER PRIMARY KEY AUTOINCREMENT, \
                game_code TEXT NOT NULL, \
                label TEXT NOT NULL DEFAULT '', \
                cipher BLOB NOT NULL, \
                created_at TEXT NOT NULL, \
                updated_at TEXT NOT NULL, \
                UNIQUE (game_code, label))",
        )
        .unwrap();
        assert!(reveal(&conn, 999).is_err());
    }

    #[test]
    fn 账号掩码短号整体打码() {
        assert_eq!(mask_account("ab"), "••");
        assert!(mask_account("abcdef").contains('•'));
        assert!(mask_account("abcdefgh").starts_with("ab"));
        assert!(mask_account("abcdefgh").ends_with("gh"));
    }
}
