// ★ 真实性审计守卫（v4.8.0）
//
// 扫描 `ipc/*.rs` 里每一个 `#[tauri::command]`，判断它是否是「占位 / 空实现 / 伪功能」。
//
// 为什么需要：孤儿守卫只管"命令有没有注册、前端有没有调、参数对不对"，
// 管不到"命令体里到底干了没有"。一个命令可以完美注册、被前端调用、参数也对，
// 但函数体只是 `Ok(serde_json::json!({}))` 或 `Ok(vec![])` —— 界面照常显示，
// 只是**什么也没发生**。这就是「界面在说谎」里最隐蔽的一类。
//
// 本守卫用静态文本分析把这类命令揪出来：任何"不碰数据库、不调 core、又只返回空/硬编码"
// 的命令都列入嫌疑，必须二选一：① 是真占位 → 修复；② 是合法的无库命令
// （纯逻辑 / 读内存 / 网络探测）→ 显式写进 ALLOWLIST 并注明理由。
//
// 注意：这是 `[cfg(test)]` 守卫，不影响 release 构建。

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::path::PathBuf;

    /// 在 `b: &[u8]` 中从 `start`（指向 `(` 之后或 fn 名之后）找到函数体的匹配 `{ ... }`，
    /// 跳过字符串 / 字符 / 注释 / 嵌套括号。返回 body 文本（含花括号）。
    fn fn_body(b: &[u8], open_brace: usize) -> Option<String> {
        // open_brace 指向 '{'
        let mut depth = 0i32;
        let mut i = open_brace;
        let n = b.len();
        let mut in_s_q = false;
        let mut in_d_q = false;
        let mut in_tpl = false;
        let mut in_line = false;
        let mut in_block = false;
        while i < n {
            let c = b[i];
            let nx = if i + 1 < n { b[i + 1] } else { 0 };
            if in_line {
                if c == b'\n' { in_line = false; }
                i += 1;
                continue;
            }
            if in_block {
                if c == b'*' && nx == b'/' { in_block = false; i += 2; continue; }
                i += 1;
                continue;
            }
            if in_s_q { if c == b'\\' { i += 2; continue; } if c == b'\'' { in_s_q = false; } i += 1; continue; }
            if in_d_q { if c == b'\\' { i += 2; continue; } if c == b'"' { in_d_q = false; } i += 1; continue; }
            if in_tpl { if c == b'\\' { i += 2; continue; } if c == b'`' { in_tpl = false; } i += 1; continue; }
            match c {
                b'/' if nx == b'/' => { in_line = true; i += 2; continue; }
                b'/' if nx == b'*' => { in_block = true; i += 2; continue; }
                b'\'' => { in_s_q = true; i += 1; continue; }
                b'"' => { in_d_q = true; i += 1; continue; }
                b'`' => { in_tpl = true; i += 1; continue; }
                b'{' => { depth += 1; if depth == 1 { /* 函数体开始 */ } i += 1; continue; }
                b'}' => {
                    depth -= 1;
                    if depth == 0 {
                        return Some(String::from_utf8_lossy(&b[open_brace..=i]).to_string());
                    }
                    i += 1;
                    continue;
                }
                _ => { i += 1; continue; }
            }
        }
        None
    }

    /// 判断 body 是否"真干活"：碰了 DB / 调了 core / 把连接委托给 helper / 做文件·网络·内存操作。
    ///
    /// ★ 关键修正：大量 IPC 命令是薄包装——`let conn = db.lock()...` 后把 `&conn`
    ///   传给 `core::x::foo(&conn)` 做事。它们体内**没有 `conn.query` 也没有 `core::` 前缀**
    ///   （因为 `use crate::core::x;` 把前缀吃掉了），所以不能只查这两样。
    ///   只要"拿到了连接 (`db.lock()`) 且把它 (`&conn`) 传给了某个函数"，真实 DB 工作
    ///   就发生在被调函数里——这算真干活。
    fn has_real_work(body: &str) -> bool {
        let db_signal = body.contains("conn.")
            && (body.contains(".query")
                || body.contains(".execute")
                || body.contains(".prepare")
                || body.contains(".transaction")
                || body.contains(".query_row")
                || body.contains(".query_map")
                || body.contains("batch"));
        let core_signal = body.contains("core::")
            || body.contains("crate::core::")
            || body.contains("::core::");
        // 把连接委托给 helper（最常见的薄包装模式）
        let conn_passed = body.contains("&conn") || body.contains("&db");
        // 直接内联 SQL
        let inline_sql = body.contains("SELECT ")
            || body.contains("INSERT ")
            || body.contains("UPDATE ")
            || body.contains("DELETE ")
            || body.contains("SELECT\n")
            || body.contains("INSERT\n")
            || body.contains("WITH ");
        // 文件 I/O（写备份 / 读明文授权码 / 写日志等，都是真动作）
        let file_io = body.contains("std::fs")
            || body.contains("fs::write")
            || body.contains("fs::read")
            || body.contains("OpenOptions")
            || body.contains("File::")
            || body.contains("write_all")
            || body.contains("read_to_string")
            // 连接器持久化 helper（内部就是 fs::write / fs::read，审计要认得它）
            || body.contains("save_connectors")
            || body.contains("load_connectors")
            || body.contains("connectors_path");
        // 网络（AI / 行情 / 公告抓取）
        let net = body.contains("reqwest")
            || body.contains("ureq")
            || body.contains("Client::")
            || body.contains(".send()")
            || body.contains("http");
        // 内存状态变更（紧急停止标志 / HUD 状态 等，是真实副作用）
        let state_mut = body.contains("store(")
            || body.contains("swap(")
            || body.contains("AtomicBool")
            || body.contains("set_selfcheck")
            || body.contains("mark_selfcheck");
        db_signal || core_signal || conn_passed || inline_sql || file_io || net || state_mut
    }

    /// 判断 body 是否"返回空/硬编码"——占位实现的典型特征。
    fn returns_empty_or_hardcoded(body: &str) -> bool {
        body.contains("vec![]")
            || body.contains("json!({})")
            || body.contains("json!({ )") // 容错
            || body.contains("String::new()")
            || body.contains("Default::default()")
            || body.contains("Ok(())")
            || body.contains("Ok(vec![])")
            || (body.contains("serde_json::json!({") && !body.contains("conn.") && !body.contains("core::"))
    }

    #[test]
    fn 没有占位实现() {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let ipc_dir = root.join("src").join("ipc");

        // ⚠️ 合法的无库命令白名单：这些命令确实不碰数据库，但它们做"真事"
        // （纯逻辑 / 读内存状态 / 网络探测 / 写日志文件 / 设置内存标志），
        // 不是占位。每条都注明理由，便于复核。
        let allowlist: BTreeSet<&str> = [
            // 纯逻辑：校验热键字符串是否合法
            "validate_hotkey",
            // 读内存：浮窗是否开着（HUD 状态在内存，不在 DB）
            "hud_is_open",
            // 读内存：调度器线程状态
            "scheduler_status",
            // 写日志文件（release 版没有控制台，靠这个把前端节点写进 startup.log）
            "ui_log",
            // 设置紧急停止内存标志（不发任何输入，只是把"停止"信号亮出来）
            "emergency_stop_cmd",
            // 无头自检入口：只在带了 --selfcheck 才有反应，否则立即返回 null（设计如此）
            "hud_selfcheck",
            "hud_selfcheck_done",
            // 自检：跑一批只读检查返回结果（核心逻辑在 core::selfcheck，但命令名在白名单需另核）
            "selfcheck",
            // 能力探测：OCR 库是否已加载（返回布尔，不碰库，但反映真实能力）
            "ocr_available",
            // AI 提供商静态清单：返回内置的 provider 列表（真实常量，网络只在 chat 时才用）
            "ai_providers",
            // v4.162.0 设置内存取消标志：真的会让后续请求在发出去之前就返回，
            // 不是空实现（无 DB/文件副作用，故需白名单）
            "ai_cancel",
            // 版本号：读编译期常量（core::version::CURRENT_VERSION），真实
            "current_version",
            // 启动状态：读 boot 阶段写入的内存/文件状态
            "boot_status",
        ]
        .iter()
        .copied()
        .collect();

        let attr_re = regex::Regex::new(
            r"#\[tauri::command(?:\([^)]*\))?\]\s*pub\s+(?:async\s+)?fn\s+([A-Za-z_][A-Za-z0-9_]*)\s*\(",
        )
        .unwrap();

        let mut analyzed = 0usize;
        let mut real = 0usize;
        let mut legit_nodb = 0usize;
        let mut suspects: Vec<(String, String)> = Vec::new();
        let mut needs_confirm: Vec<String> = Vec::new();

        for e in std::fs::read_dir(&ipc_dir).expect("读不到 ipc 目录").flatten() {
            let p = e.path();
            if p.extension().and_then(|s| s.to_str()) != Some("rs") {
                continue;
            }
            if p.file_name().and_then(|s| s.to_str()) == Some("mod.rs") {
                continue;
            }
            let txt = std::fs::read_to_string(&p).unwrap_or_default();
            let bytes = txt.as_bytes();
            for cap in attr_re.captures_iter(&txt) {
                let name = cap[1].to_string();
                let open = cap.get(0).unwrap().end() - 1; // 指向 '('
                // 找匹配的右括号
                let mut dp = 0i32;
                let mut j = open;
                while j < bytes.len() {
                    match bytes[j] {
                        b'(' => dp += 1,
                        b')' => { dp -= 1; if dp == 0 { break; } }
                        _ => {}
                    }
                    j += 1;
                }
                // 下一个 '{' 即函数体开始
                let mut k = j + 1;
                while k < bytes.len() && bytes[k] != b'{' {
                    if bytes[k] == b';' {
                        break; // 函数声明以分号结束（不应发生，但防御）
                    }
                    k += 1;
                }
                if k >= bytes.len() || bytes[k] != b'{' {
                    continue;
                }
                let body = match fn_body(bytes, k) {
                    Some(b) => b,
                    None => continue,
                };
                analyzed += 1;
                if has_real_work(&body) {
                    real += 1;
                } else if allowlist.contains(name.as_str()) {
                    legit_nodb += 1;
                } else if returns_empty_or_hardcoded(&body) {
                    // 无库 + 无文件/网络/内存副作用 + 返回空/硬编码 → 真占位嫌疑
                    suspects.push((name.clone(), body.trim().to_string()));
                } else {
                    // 无库、也没返回明显空/硬编码：合法的无库命令（纯逻辑/读内存/网络探测），
                    // 列入"需确认"清单供人工复核，但不直接判占位。
                    needs_confirm.push(format!("{}", name));
                }
            }
        }

        eprintln!(
            "审计：扫描 {} 个命令，其中真干活 {} 个，合法无库 {} 个，真占位嫌疑 {} 个，无库需确认 {} 个",
            analyzed, real, legit_nodb, suspects.len(), needs_confirm.len()
        );
        for (n, b) in &suspects {
            eprintln!("  ⚠️ 真占位嫌疑: {}  body≈ {} 行", n, b.lines().count());
            for ln in b.lines().take(12) {
                eprintln!("      | {}", ln.trim());
            }
        }
        if !needs_confirm.is_empty() {
            eprintln!("  ℹ️ 无库但返回非空的命令（合法，仅记录）：{}",
                needs_confirm.join(", "));
        }

        assert!(
            suspects.is_empty(),
            "发现 {} 个真占位/空实现/伪功能的命令（无 DB/文件/网络/内存副作用且只返回空或硬编码）。\
             请逐个确认并修复，或确属合法无库命令时加入白名单：\n{}",
            suspects.len(),
            suspects
                .iter()
                .map(|(n, _)| format!("  {}", n))
                .collect::<Vec<_>>()
                .join("\n")
        );
    }
}
