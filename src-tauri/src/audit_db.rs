// ★ 实证测试（v4.8.0）：在「真实数据库副本」上实际跑一遍关键链路，
//   确认交付的功能不是占位、不是空实现、不是伪功能，而是真能读写真实数据。
//
// 触发方式（默认忽略，不阻塞六道门；带真实库副本时显式跑）：
//   cp "$LOCALAPPDATA/com.brickdeck.app/brickdeck.db" /tmp/bd_copy.db
//   BRICKDECK_REAL_DB=/tmp/bd_copy.db cargo test --lib 实机 -- --nocapture
//
// ★ 只读副本：绝不直接碰用户的活库；测试前先把活库拷一份，env 指向副本。

#[cfg(test)]
mod tests {
    use rusqlite::Connection;

    /// 打开一份**本用例私有的**真实库副本。
    ///
    /// ★ 为什么必须自己再拷一份（v4.12.3 修）：
    ///   `cargo test --lib 实机` 会**并行**跑本用例与 migrate.rs 的
    ///   `实机真实库副本可升级且不丢数据`；后者对同一路径做 `std::fs::copy`
    ///   （Windows 下走 `CopyFileExW`，不共享写），而本用例正持着同一个文件写，
    ///   于是 SQLite 直接报 `attempt to write a readonly database`
    ///   （**不是每次必现**：实测同一命令两次，一次红一次绿 —— 典型竞态）。
    ///   自己拷到 temp 之后两条用例各写各的，竞态消失。
    ///   顺带也更符合本文件开头写的「只读副本」原则：连用户给的路径都不写。
    fn open_real_copy() -> Option<Connection> {
        let p = std::env::var("BRICKDECK_REAL_DB").ok()?;
        let src = std::path::PathBuf::from(&p);
        if !src.exists() {
            eprintln!("[实机] BRICKDECK_REAL_DB 指向的文件不存在: {}", p);
            return None;
        }
        let tmp = std::env::temp_dir().join(format!(
            "brickdeck-audit-{}-{}.db",
            std::process::id(),
            chrono::Utc::now().timestamp_millis()
        ));
        if let Err(e) = std::fs::copy(&src, &tmp) {
            eprintln!("[实机] 复制真实库副本失败: {}", e);
            return None;
        }
        // 连 -wal / -shm 一起拷，否则未落盘的事务会丢（与 migrate 侧同口径）
        for ext in ["-wal", "-shm"] {
            let from = std::path::PathBuf::from(format!("{}{}", src.display(), ext));
            if from.exists() {
                let _ = std::fs::copy(
                    &from,
                    std::path::PathBuf::from(format!("{}{}", tmp.display(), ext)),
                );
            }
        }
        match Connection::open(&tmp) {
            Ok(c) => Some(c),
            Err(e) => {
                eprintln!("[实机] 打开副本失败: {}", e);
                None
            }
        }
    }

    fn local_today() -> String {
        // 与 core 里 completions_today 的口径一致：本地日期 yyyy-mm-dd
        let secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        // 简化：用 UTC 日期即可（仅用于 today 维度，不要求严格本地）
        let d = chrono::DateTime::from_timestamp(secs, 0)
            .map(|t| t.format("%Y-%m-%d").to_string())
            .unwrap_or_else(|| "2026-09-25".into());
        d
    }

    #[test]
    fn 实机_关键链路在真实数据上跑通() {
        let Some(conn) = open_real_copy() else {
            eprintln!("[实机] 未设置 BRICKDECK_REAL_DB，跳过实证（不影响六道门）");
            return;
        };
        eprintln!("[实机] 已加载真实库副本，开始实证……");

        // ── 0) 真实库本身有数据（功能有真实渲染对象，不是空壳）──
        let games: i64 = conn
            .query_row("SELECT COUNT(*) FROM games", [], |r| r.get(0))
            .unwrap();
        let accounts: i64 = conn
            .query_row("SELECT COUNT(*) FROM accounts", [], |r| r.get(0))
            .unwrap();
        let chars: i64 = conn
            .query_row("SELECT COUNT(*) FROM characters", [], |r| r.get(0))
            .unwrap();
        let completions: i64 = conn
            .query_row("SELECT COUNT(*) FROM task_completions", [], |r| r.get(0))
            .unwrap();
        let templates: i64 = conn
            .query_row("SELECT COUNT(*) FROM task_templates", [], |r| r.get(0))
            .unwrap();
        eprintln!(
            "[实机] 真实库：games={} accounts={} characters={} task_completions={} task_templates={}",
            games, accounts, chars, completions, templates
        );
        assert!(games >= 7, "真实库 games 应 >=7（七款内置游戏）");
        assert!(accounts > 0, "真实库 accounts 应为正");
        assert!(chars > 0, "真实库 characters 应为正");
        assert!(templates > 0, "真实库 task_templates 应为正");

        // ── 1) v4.7.0 修复：内置技能必须落库（此前真库 skills=0 → 界面在说谎）──
        let before: i64 = conn
            .query_row("SELECT COUNT(*) FROM skills", [], |r| r.get(0))
            .unwrap();
        eprintln!("[实机] skills 落库前 = {}", before);
        let n_builtin = crate::core::skill::ensure_builtin(&conn).unwrap();
        let after: i64 = conn
            .query_row("SELECT COUNT(*) FROM skills", [], |r| r.get(0))
            .unwrap();
        eprintln!("[实机] ensure_builtin 写入 {} 条，skills 现 = {}", n_builtin, after);
        assert!(after >= 10, "内置技能应 >=10 条，实际 {}", after);
        // ★ v4.12.3 修：原断言是 `after > before`（「落库后必须比落库前多」）。
        //   它只在「真库还没有内置技能」这个**历史状态**下成立。真库现在早已是
        //   升级后的状态（skills 本来就有 10 条），于是断言恒假 —— 把「已经修好了」
        //   误报成「修复失效」，让实机用例在健康库上必红。
        //   改成**与起始状态无关**的强断言：ensure_builtin 跑完后，内置清单里的
        //   每一条都必须在表里真实存在（这才是不管起始状态都该成立的契约）。
        let builtin = crate::core::skill::builtin_skills();
        assert!(!builtin.is_empty(), "内置技能清单不该为空");
        for def in &builtin {
            let hit: i64 = conn
                .query_row(
                    "SELECT COUNT(*) FROM skills WHERE skill_id=?1",
                    [&def.id],
                    |r| r.get(0),
                )
                .unwrap();
            assert_eq!(
                hit, 1,
                "内置技能「{}」({}) 跑完 ensure_builtin 仍不在表里 —— v4.7.0 那个 bug 复发了？",
                def.name, def.id
            );
        }
        eprintln!(
            "[实机] 内置技能 {} 条全部在表内（落库前 {} → 现 {} 条）",
            builtin.len(), before, after
        );
        // 幂等：再跑一次不应翻倍
        crate::core::skill::ensure_builtin(&conn).unwrap();
        let after2: i64 = conn
            .query_row("SELECT COUNT(*) FROM skills", [], |r| r.get(0))
            .unwrap();
        assert_eq!(after2, after, "ensure_builtin 必须幂等，不应重复插");

        // ── 2) v4.7.0 建议闭环：规则命中必须真的写进 ai_suggestions（此前真库 0 行）──
        let today = local_today();
        // 先看看真实数据会让多少条规则命中
        let all = crate::core::skill::effective_skills(&conn).unwrap();
        let hits = crate::core::skill::run_all(&conn, &all, &today);
        eprintln!("[实机] 真实数据下命中规则 {} 条：{:?}", hits.len(), hits.iter().map(|h| &h.name).collect::<Vec<_>>());
        // exchange_rates 真实为 0 → no_rate_sample 规则必命中（info）
        let rate_samples: i64 = conn
            .query_row("SELECT COUNT(*) FROM exchange_rates", [], |r| r.get(0))
            .unwrap();
        eprintln!("[实机] exchange_rates = {}（为 0 则 no_rate_sample 必命中）", rate_samples);

        let n_sug = crate::core::skill::sync_suggestions(&conn, &today).unwrap();
        let pending: i64 = conn
            .query_row("SELECT COUNT(*) FROM ai_suggestions WHERE status='pending'", [], |r| r.get(0))
            .unwrap();
        eprintln!("[实机] sync_suggestions 新增 {} 条，pending 共 {}", n_sug, pending);
        // ★ v4.12.3 修：原来断言「本次 sync 必须**新增** >=1 条」。这只在
        //   「真库从没同步过建议」的历史状态下成立 —— 真库现在早就有 pending 行
        //   （上次启动同步过），而 sync_suggestions 本身是**幂等**的 → n_sug 恒为 0，
        //   断言恒假，把「已经修好了」误报成「没生效」。
        //   要守的契约不是「每次都要新增」，而是「规则命中的结论必须真的落进
        //   ai_suggestions」—— 这一条不管起始状态如何都该成立。
        assert!(
            !hits.is_empty(),
            "真实数据下应至少有一条规则命中（exchange_rates=0 时 no_rate_sample 必中）"
        );
        assert!(
            pending >= 1,
            "规则命中了 {} 条，ai_suggestions 却一条 pending 都没有 —— v4.7.0 那个 bug 复发了？",
            hits.len()
        );
        assert!(pending >= n_sug as i64, "pending 建议数不应少于本次新增");
        // 幂等：再同步不应堆重复
        let n_sug2 = crate::core::skill::sync_suggestions(&conn, &today).unwrap();
        let pending2: i64 = conn
            .query_row("SELECT COUNT(*) FROM ai_suggestions WHERE status='pending'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(pending2, pending, "sync_suggestions 必须幂等，不应堆重复");
        let _ = n_sug2;

        // 建议可列举、可采纳（只改状态、不自动执行）
        let rows = crate::core::skill::list_suggestions(&conn).unwrap();
        assert!(!rows.is_empty(), "应能列出建议");
        let first_id = rows[0].id;
        crate::core::skill::resolve_suggestion(&conn, first_id, "accepted").unwrap();
        let st: String = conn
            .query_row("SELECT status FROM ai_suggestions WHERE id=?1", [first_id], |r| r.get(0))
            .unwrap();
        assert_eq!(st, "accepted", "采纳后状态应为 accepted");

        // ── 3) v4.6.0 风险总览：7 类风险 + 真实证据 ──
        let gid: i64 = conn
            .query_row("SELECT id FROM games ORDER BY id LIMIT 1", [], |r| r.get(0))
            .unwrap();
        let risk = crate::core::risk::risk_assessment(&conn, gid).unwrap();
        eprintln!(
            "[实机] 风险总览：{} 项，最高级别 {}，总结={}",
            risk.items.len(),
            risk.max_level,
            risk.summary
        );
        assert!(risk.items.len() >= 7, "风险项应 >=7（G01..G07）");
        for code in ["G01", "G02", "G03", "G04", "G05", "G06", "G07"] {
            assert!(risk.items.iter().any(|i| i.code == code), "缺少风险 {}", code);
        }
        for it in &risk.items {
            assert!(!it.evidence.is_empty(), "风险 {} 必须有证据文本", it.code);
            assert!(!it.text.is_empty(), "风险 {} 必须有说明文本", it.code);
        }

        // ── 4) v4.6.0 数据完整性 + 模板近空引导 ──
        let integ = crate::core::integrity::data_integrity(&conn).unwrap();
        eprintln!("[实机] 数据完整性：{} 项检查（ok={} warn={} fail={}）", integ.checks.len(), integ.ok, integ.warn, integ.fail);
        assert!(!integ.checks.is_empty(), "数据完整性应返回检查项");
        let gaps = crate::core::integrity::template_gaps(&conn).unwrap();
        eprintln!("[实机] 模板近空引导：{} 个游戏需关注", gaps.len());
        // template_gaps 可能为空（若每款游戏模板都>=5），但必须不报错且为 Vec
        let _ = gaps;

        eprintln!("[实机] ✅ 关键链路在真实数据上全部跑通：技能落库 {} 条、建议 {} 条、风险 {} 项、完整性 {} 项",
            after, pending, risk.items.len(), integ.checks.len());
    }

    /// ★ v4.60.3：把 `ensure_builtin` 的落库契约从「仅真实库副本」扩展到「内存迁移库」，
    ///   让 CI 常态也能跑（原 `实机` 用例需 BRICKDECK_REAL_DB，CI 覆盖不到）。
    ///   这条契约**不依赖用户练号数据的真实性**：内置技能清单是代码固定的，
    ///   `ensure_builtin` 必须把它们真实写进 `skills` 表且幂等。
    ///   直接守住 v4.7.0 那个「skills=0 → 界面在说谎」的坑，不再只在真实库上回头查。
    #[test]
    fn 记忆体库_ensure_builtin落库契约成立() {
        let conn = Connection::open_in_memory().unwrap();
        crate::data::migrate::run(&conn).unwrap();

        let before: i64 = conn
            .query_row("SELECT COUNT(*) FROM skills", [], |r| r.get(0))
            .unwrap();
        let n = crate::core::skill::ensure_builtin(&conn).unwrap();
        let after: i64 = conn
            .query_row("SELECT COUNT(*) FROM skills", [], |r| r.get(0))
            .unwrap();
        assert!(after >= 10, "内置技能应 >=10 条，实际 {}", after);
        let builtin = crate::core::skill::builtin_skills();
        for def in &builtin {
            let hit: i64 = conn
                .query_row(
                    "SELECT COUNT(*) FROM skills WHERE skill_id=?1",
                    [&def.id],
                    |r| r.get(0),
                )
                .unwrap();
            assert_eq!(
                hit, 1,
                "内置技能「{}」({}) 跑完 ensure_builtin 仍不在表里 —— v4.7.0 那个 bug 复发了？",
                def.name, def.id
            );
        }
        // 幂等：再跑一次不应翻倍
        crate::core::skill::ensure_builtin(&conn).unwrap();
        let after2: i64 = conn
            .query_row("SELECT COUNT(*) FROM skills", [], |r| r.get(0))
            .unwrap();
        assert_eq!(after2, after, "ensure_builtin 必须幂等，不应重复插");
        let _ = before;
        eprintln!("[记忆体] ensure_builtin 写入 {} 条，skills 现 {} 条（幂等校验通过）", n, after);
    }
}
