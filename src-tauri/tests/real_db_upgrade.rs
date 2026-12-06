//! 真实库升级实测（**默认跳过**，需显式给出库文件路径）
//!
//! 为什么要有这个文件：
//!   `cargo test --lib` 里的迁移测试用的都是**内存库 + 自己 INSERT 造的老库现场**。
//!   它们能证明「逻辑对」，但证明不了「**真实用户那个 962KB 的库** 升级后也对」——
//!   真实库里有用户自己录入的账号、角色、打卡记录、汇率、成本项，
//!   库的形状（哪些表有数据、哪些 template_id 被引用）是测试造不出来的。
//!
//! 为什么默认跳过：
//!   库路径是本机专属的（`%LOCALAPPDATA%\com.brickdeck.app\brickdeck.db`），
//!   写死在测试里会让 CI 与别人的机器上必然失败。所以用环境变量显式触发。
//!
//! ★ **这个测试只读一个副本，绝不碰你的真实库。**
//!   调用方先把真实库复制出来，再把这个副本的路径传进来。
//!   这样做是为了：真实库可能正被正在运行的 BrickDeck 占用（WAL 锁），
//!   而且迁移是**不可逆**的 —— 拿副本做验收实测，真实库的迁移时机留给用户自己决定。
//!
//! 用法：
//!   cp "$LOCALAPPDATA/com.brickdeck.app/brickdeck.db" /tmp/real.db
//!   BRICKDECK_REAL_DB=/tmp/real.db cargo test --test real_db_upgrade -- --nocapture
//!
//! 通过标准（v4.0.0 的验收清单 + v4.1.0 的 ⑧⑨⑩ + v4.2.0 的 ⑪⑫，逐条断言，不靠肉眼看日志）：
//!   ① 迁移链推进到 **28**（schema 0027 + data 0028）
//!   ② 类别式副本模板**全部归档**（`archived_at IS NOT NULL`）
//!   ③ 副本 × 难度的新条目**全部在库**，且是 active
//!   ④ 噩梦本**未归档**（只改名 + 归 `dungeon_legacy`）
//!   ⑤ 配额池只有 **1 条**，`weekly_cap = 10`，且**引用它的限制项不自带上限**
//!   ⑥ 旧模板上的打卡记录**已转移**到同族新条目（数量守恒，不凭空消失）
//!   ⑦ 活跃模板的分类都在白名单内
//!
//! v4.1.0 追加（都针对「代码改对了，但真实库跑不通」这类问题）：
//!   ⑧ 真实库里 `player_observations` 的列形状 —— 必须有 `item_code`、**不得**有 `item_key`
//!      （v4.1.0 修的那个 P0 就是代码查了真实库里不存在的 `o.item_key`）
//!   ⑨ 拿真实库副本**真的跑一次** `outlier::check()`（只读）—— 必须返回 Ok
//!      纯函数测试全绿完全不能证明这条 SQL 在真实 schema 上能跑
//!   ⑩ `account_health_daily` 的 quota 两列**必须可为 NULL** ——
//!      v4.1.0 修的「留空 = 不改动」语义**依赖**这一点；一旦有人把它们改成 NOT NULL，
//!      修复会静默失效（COALESCE 又变成恒取 0）
//!
//! v4.2.0 追加（针对「口径与真实数据」）：
//!   ⑪ ROI 在真实库上必须**含全部账号**（行数 = 该游戏账号总数），
//!      且 `在用 + 非在用 == 行数`、`总额 == 逐行相加`。
//!      这条必须在真实库上验：是否有非在用账号取决于你的真实数据，
//!      内存库里构造的数据可能正好全是 active，口径就永远测不到。
//!   ⑫ `list_events(None)` 必须返回**全部游戏**的事件 ——
//!      SQL 里的 `(?1 IS NULL OR game_id = ?1)` 漏掉前半句会返回 0 条，属于静默降级。

use brickdeck_lib::core::outlier::{self, CheckRequest};
use rusqlite::Connection;

const CATEGORY_WHITELIST: &[&str] = &[
    "dungeon_normal",
    "dungeon_hard5",
    "dungeon_dynamic",
    "dungeon_raid",
    "dungeon_legacy",
    "guild",
    "daily_life",
    "field",
    "season",
    "other",
];

/// `PRAGMA table_info` 的列名清单（按声明顺序）
fn table_columns(c: &Connection, table: &str) -> Vec<String> {
    let sql = format!("PRAGMA table_info({})", table);
    let mut stmt = c.prepare(&sql).expect("PRAGMA table_info 失败");
    let rows = stmt
        .query_map([], |r| r.get::<_, String>(1))
        .expect("读取列名失败");
    rows.filter_map(|r| r.ok()).collect()
}

/// `PRAGMA table_info` 里的 notnull 标志（0 = 可为 NULL）
fn column_notnull(c: &Connection, table: &str, column: &str) -> i64 {
    let sql = format!("PRAGMA table_info({})", table);
    let mut stmt = c.prepare(&sql).expect("PRAGMA table_info 失败");
    let rows = stmt
        .query_map([], |r| {
            Ok((r.get::<_, String>(1)?, r.get::<_, i64>(3)?))
        })
        .expect("读取列名失败");
    for r in rows.flatten() {
        if r.0 == column {
            return r.1;
        }
    }
    panic!("{}.{} 不存在", table, column);
}

fn one_i64(c: &Connection, sql: &str) -> i64 {
    c.query_row(sql, [], |r| r.get(0)).unwrap_or(-1)
}

#[test]
fn 真实库副本升级实测() {
    let path = match std::env::var("BRICKDECK_REAL_DB") {
        Ok(p) if !p.trim().is_empty() => p,
        _ => {
            eprintln!("⏭  跳过：未设置 BRICKDECK_REAL_DB（本测试只在真实库副本上跑）");
            return;
        }
    };

    let conn = Connection::open(&path).expect("打不开真实库副本");
    conn.busy_timeout(std::time::Duration::from_secs(5)).unwrap();

    // ── 升级前的现场（迁移**不可逆**，所以先把"升级前"记下来，升级后好在报告里对照）
    let before_ver = one_i64(&conn, "SELECT COALESCE(MAX(version),0) FROM schema_migrations");
    let before_tpl = one_i64(&conn, "SELECT COUNT(*) FROM task_templates");
    let before_act = one_i64(
        &conn,
        "SELECT COUNT(*) FROM task_templates WHERE archived_at IS NULL",
    );
    let before_done = one_i64(&conn, "SELECT COUNT(*) FROM task_completions");
    eprintln!(
        "升级前：schema v{} ｜ 模板 {} 条（活跃 {}）｜ 打卡记录 {} 条",
        before_ver, before_tpl, before_act, before_done
    );

    // ── 跑真实迁移（走的就是软件启动时那条路径）
    brickdeck_lib::data::migrate::run(&conn).expect("迁移失败");
    // ★ 再跑一次：迁移必须**幂等**（用户每次启动都会跑）
    brickdeck_lib::data::migrate::run(&conn).expect("第二次迁移失败（不幂等）");

    let after_ver = one_i64(&conn, "SELECT COALESCE(MAX(version),0) FROM schema_migrations");

    // ① 迁移链到 28
    assert!(
        after_ver >= 28,
        "① 迁移链应推进到 >= 28，实际 {}",
        after_ver
    );

    // ② 类别式副本模板全部归档
    for code in [
        "zsx_d_putong",
        "zsx_w_5ren",
        "zsx_w_dongtai",
        "zsx_w_raid",
    ] {
        let archived: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM task_templates
                  WHERE task_code=?1 AND archived_at IS NOT NULL",
                [code],
                |r| r.get(0),
            )
            .unwrap_or(0);
        let exists: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM task_templates WHERE task_code=?1",
                [code],
                |r| r.get(0),
            )
            .unwrap_or(0);
        if exists == 0 {
            // 全新库不会有这些旧模板 —— 那不是缺陷
            eprintln!("② {} 在库中不存在（新库），跳过归档断言", code);
            continue;
        }
        assert_eq!(archived, 1, "② 旧模板 {} 应被归档", code);
    }

    // ③ 副本 × 难度的新条目全部在库且活跃
    for code in [
        "zsx_d_5n_huanyue",
        "zsx_d_5n_zhanhen",
        "zsx_d_5n_huta",
        "zsx_d_5n_xueling",
        "zsx_d_5n_fanjing",
        "zsx_w_5r_huanyue",
        "zsx_w_5r_zhanhen",
        "zsx_w_5r_huta",
        "zsx_w_5r_xueling",
        "zsx_w_5r_fanjing",
        "zsx_w_dt_lingzun",
        "zsx_w_dt_youque",
        "zsx_w_raid_lingzun10",
        "zsx_w_raid_youque10",
        "zsx_w_raid_youjie",
    ] {
        let n: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM task_templates
                  WHERE task_code=?1 AND archived_at IS NULL",
                [code],
                |r| r.get(0),
            )
            .unwrap_or(0);
        assert_eq!(n, 1, "③ 新条目 {} 应在库且活跃", code);
    }

    // ④ 噩梦本不归档、只改名并归入已停用栏
    let (nm, archived, cat): (String, Option<i64>, Option<String>) = conn
        .query_row(
            "SELECT name, archived_at, category FROM task_templates
              WHERE task_code='zsx_w_5nightmare'",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .expect("④ 噩梦本应在库");
    assert!(archived.is_none(), "④ 噩梦本**不得归档**（归档会静默改变收益口径）");
    assert_eq!(cat.as_deref(), Some("dungeon_legacy"), "④ 噩梦本应归入已停用栏");
    assert!(nm.contains("已不开放"), "④ 噩梦本应被标注为已不开放，实际：{}", nm);

    // ⑤ 配额池：只有一个，上限 10，且引用它的限制项不自带上限
    let pools = one_i64(&conn, "SELECT COUNT(*) FROM quota_pools WHERE code='zsx_silver_bag_1w'");
    assert_eq!(pools, 1, "⑤ 配额池 zsx_silver_bag_1w 应存在且只有一条");
    let cap = one_i64(
        &conn,
        "SELECT weekly_cap FROM quota_pools WHERE code='zsx_silver_bag_1w'",
    );
    assert_eq!(cap, 10, "⑤ 池上限应为 10");
    let reset = one_i64(
        &conn,
        "SELECT CASE WHEN reset_weekday IS NULL THEN -1 ELSE reset_weekday END
           FROM quota_pools WHERE code='zsx_silver_bag_1w'",
    );
    assert_eq!(reset, -1, "⑤ 重置星期官方未明说 → 必须留 NULL，不得硬编码");

    // ⑤-b 引用池的模板**不得自带数值上限**（池上限只能有一处）
    //     用 serde_json 解析而不是字符串 contains —— 字符串匹配会因为空格/字段顺序
    //     静默失效，那正是这类"守卫自己坏了却没人发现"的典型。
    let (pm_codes, pm_limits): (Vec<String>, Vec<String>) = {
        let mut st = conn
            .prepare(
                "SELECT task_code, COALESCE(limits_json,'[]') FROM task_templates
                  WHERE quota_pool_code='zsx_silver_bag_1w'",
            )
            .unwrap();
        let rows = st
            .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
            .unwrap();
        rows.filter_map(|r| r.ok()).unzip()
    };
    for (code, raw) in pm_codes.iter().zip(pm_limits.iter()) {
        let items: Vec<serde_json::Value> = serde_json::from_str(raw).unwrap_or_default();
        for it in items.iter() {
            let refs_pool = it
                .get("quota_pool")
                .and_then(|v| v.as_str())
                .map(|s| s == "zsx_silver_bag_1w")
                .unwrap_or(false);
            if refs_pool {
                assert!(
                    it.get("max").map(|m| m.is_null()).unwrap_or(true),
                    "⑤ {} 引用共享池却自带上限：{}",
                    code,
                    it
                );
            }
        }
    }
    // 每个池成员都必须**真的引用**了池（写了 quota_pool_code 但 limits 里没引用 = 只声明不生效）
    for (code, raw) in pm_codes.iter().zip(pm_limits.iter()) {
        let items: Vec<serde_json::Value> = serde_json::from_str(raw).unwrap_or_default();
        assert!(
            items.iter().any(|it| it
                .get("quota_pool")
                .and_then(|v| v.as_str())
                .map(|s| s == "zsx_silver_bag_1w")
                .unwrap_or(false)),
            "⑤ {} 写了 quota_pool_code 但 limits_json 里没引用该池",
            code
        );
    }

    let pool_members = one_i64(
        &conn,
        "SELECT COUNT(*) FROM task_templates WHERE quota_pool_code='zsx_silver_bag_1w'",
    );
    assert!(pool_members >= 10, "⑤ 池成员应 >= 10（普通 5 + 困难 5 + 动态 2），实际 {}", pool_members);

    // ⑥ 打卡记录守恒 + 本轮迁移涉及的那 4 条旧模板上**不再挂记录**
    let after_done = one_i64(&conn, "SELECT COUNT(*) FROM task_completions");
    assert_eq!(
        after_done, before_done,
        "⑥ 打卡记录总数应守恒（转移是 UPDATE 不是 DELETE）"
    );
    // ★ 断言只针对**本轮迁移的这 4 条**，而不是"所有归档模板"——
    //   用户可能自己手动归档过某些模板且那上面还有记录，那是**他的选择**，
    //   写宽了会变成假失败（守卫误报比漏报更伤）。
    let stranded: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM task_completions tc
               JOIN task_templates t ON t.id = tc.template_id
              WHERE t.task_code IN
                    ('zsx_d_putong','zsx_w_5ren','zsx_w_dongtai','zsx_w_raid')",
            [],
            |r| r.get(0),
        )
        .unwrap_or(0);
    assert_eq!(
        stranded, 0,
        "⑥ 旧模板上不允许还挂着打卡记录（earnings 的 SQL 带 archived_at IS NULL，会静默漏算）"
    );

    // ⑦ 活跃模板的分类白名单
    let bad: Vec<String> = {
        let mut st = conn
            .prepare(
                "SELECT task_code, category FROM task_templates
                  WHERE archived_at IS NULL AND category IS NOT NULL",
            )
            .unwrap();
        let rows = st
            .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
            .unwrap();
        rows.filter_map(|r| r.ok())
            .filter(|(_, c)| !CATEGORY_WHITELIST.contains(&c.as_str()))
            .map(|(t, c)| format!("{} → {}", t, c))
            .collect()
    };
    assert!(bad.is_empty(), "⑦ 未知分类（会静默掉进「未分类」）：{:?}", bad);

    // ══════════════════════════════════════════════════════════════
    // ⑧ v4.1.0：真实库的列形状（直接守卫那个 P0）
    // ══════════════════════════════════════════════════════════════
    let obs_cols = table_columns(&conn, "player_observations");
    assert!(
        obs_cols.iter().any(|c| c == "item_code"),
        "⑧ player_observations 必须有 item_code 列，实际列：{:?}",
        obs_cols
    );
    assert!(
        !obs_cols.iter().any(|c| c == "item_key"),
        "⑧ player_observations **不得**有 item_key 列 ——          如果有一天真加了，请同步检查 core/outlier.rs::history() 到底该查哪一列。实际列：{:?}",
        obs_cols
    );
    let outlier_cols = table_columns(&conn, "outliers");
    assert!(
        outlier_cols.iter().any(|c| c == "item_key"),
        "⑧ outliers 才是有 item_key 的那张表，实际列：{:?}",
        outlier_cols
    );

    // ══════════════════════════════════════════════════════════════
    // ⑨ v4.1.0：拿真实库副本真的跑一次修复后的 SQL（只读，不写任何行）
    // ══════════════════════════════════════════════════════════════
    let any_game = one_i64(&conn, "SELECT id FROM games ORDER BY id LIMIT 1");
    assert!(any_game > 0, "⑨ 真实库里连一个 games 行都没有？");
    // 用一个**必定不存在**的 item_key：查不到样本会走「样本不足」分支，
    // 这条路径既证明了 SQL 能执行，又不会读到/写出任何真实业务数据。
    let chk = outlier::check(
        &conn,
        CheckRequest {
            game_id: any_game,
            item_key: "__v410_probe_不存在的道具__".into(),
            value: 1,
        },
    );
    match chk {
        Ok(v) => {
            assert_eq!(v.hist_count, 0, "⑨ 探针道具不该有历史样本");
            assert!(v.skipped_due_to_samples, "⑨ 无样本时必须跳过检测");
            assert!(v.min_samples > 0, "⑨ 门槛应来自 outlier_rules");
            eprintln!("⑨ outlier::check 在真实库上跑通（门槛 {} 条样本）", v.min_samples);
        }
        Err(e) => panic!(
            "⑨ outlier::check 在**真实库**上失败：{e}\n             —— v4.1.0 之前这里会报 no such column: o.item_key。             如果你又看到同类错误，说明 history() 的列名与迁移里的真实列名不一致。"
        ),
    }

    // ══════════════════════════════════════════════════════════════
    // ⑩ v4.1.0：quota 两列必须可为 NULL（「留空 = 不改动」依赖它）
    // ══════════════════════════════════════════════════════════════
    for col in ["quota_used", "quota_limit"] {
        let notnull = column_notnull(&conn, "account_health_daily", col);
        assert_eq!(
            notnull, 0,
            "⑩ account_health_daily.{} 必须可为 NULL ——              v4.1.0 的「留空 = 不改动」是靠 COALESCE(参数, 老值) 实现的；             该列一旦变 NOT NULL，参数就只能传 0，语义会静默退化成「每次都清零」。",
            col
        );
    }
    for col in ["active_minutes", "tasks_done", "tasks_total", "revenue_cents"] {
        assert_eq!(
            column_notnull(&conn, "account_health_daily", col),
            1,
            "⑩ {} 是 NOT NULL DEFAULT 0 —— 正因为如此，写入时必须传 NULL（而不是 0）             才能让 UPDATE 分支的 COALESCE 保住旧值。",
            col
        );
    }

    // ══════════════════════════════════════════════════════════════
    // ⑪ v4.2.0：ROI 的口径必须在**真实库**上成立 ——
    //    金额/时长类不过滤 status，且披露字段能对上总额。
    //    为什么必须在真实库上验：断言里的"是否有非在用账号"取决于你的真实数据，
    //    内存库里的构造数据可能正好全都是 active，于是这条口径永远测不到。
    // ══════════════════════════════════════════════════════════════
    {
        // 优先用诛仙世界；该库没有时退到任意第一个游戏，保证这条在任何库上都能跑
        let gid: i64 = one_i64(
            &conn,
            "SELECT COALESCE((SELECT id FROM games WHERE code='zsx'),
                             (SELECT MIN(id) FROM games), 0)",
        );
        assert!(gid > 0, "⑪ 真实库里连一个 games 行都没有？");

        let rep = brickdeck_lib::core::roi::roi_report(&conn, gid, "all")
            .expect("⑪ roi_report 在真实库上必须能跑通（v4.2.0 改了 SQL，只读）");

        // 行数 == 该游戏下**全部**账号数（不再按 status 过滤）
        let all_acc = one_i64(
            &conn,
            &format!("SELECT COUNT(*) FROM accounts WHERE game_id = {gid}"),
        );
        assert_eq!(
            rep.rows.len() as i64,
            all_acc,
            "⑪ ROI 的行数必须等于该游戏下的**全部**账号数（{}）——             只返回 active 说明 `AND a.status='active'` 又回来了",
            all_acc
        );

        // 披露字段可加：在用 + 非在用 == 行数
        assert_eq!(
            rep.active_accounts + rep.non_active_accounts,
            rep.rows.len() as i64,
            "⑪ 在用 + 非在用 必须等于总行数（口径披露不能自相矛盾）"
        );

        // 总额 == 逐行相加（行集与汇总不许各算各的）
        let sum_rows: i64 = rep.rows.iter().map(|r| r.income_cents).sum();
        assert_eq!(sum_rows, rep.total_income, "⑪ total_income 必须等于逐行相加");

        // 非在用那部分不得超过总额（分解要落在总额之内）
        assert!(
            rep.non_active_income <= rep.total_income && rep.non_active_income >= 0,
            "⑪ 非在用收益 {} 落在总额 {} 之外 —— 分解算错了",
            rep.non_active_income,
            rep.total_income
        );

        eprintln!(
            "⑪ ROI 在真实库上跑通：{} 个账号（在用 {} / 非在用 {}）｜ 总额 {} 分",
            rep.rows.len(),
            rep.active_accounts,
            rep.non_active_accounts,
            rep.total_income
        );
    }

    // ══════════════════════════════════════════════════════════════
    // ⑫ v4.2.0：`list_events(None)` = 全部游戏，在**真实 schema** 上必须成立。
    //    SQL 里的 `(?1 IS NULL OR game_id = ?1)` 一旦漏掉前半句，
    //    传 null 会返回 0 条 —— 这是静默降级，界面上只是"没有原始记录"。
    // ══════════════════════════════════════════════════════════════
    {
        let all = brickdeck_lib::core::events::list_events(&conn, None)
            .expect("⑫ list_events(None) 在真实库上必须能跑通");
        let total_events = one_i64(&conn, "SELECT COUNT(*) FROM game_events");
        assert_eq!(
            all.len() as i64,
            total_events.min(200),
            "⑫ 传 None 应返回全部事件（真实库共 {} 条，上限 200）——             返回 0 条说明 SQL 里的 `?1 IS NULL OR` 丢了",
            total_events
        );

        let gid: i64 = one_i64(&conn, "SELECT COALESCE(MIN(id), 0) FROM games");
        if gid > 0 {
            let one = brickdeck_lib::core::events::list_events(&conn, Some(gid))
                .expect("⑫ list_events(Some(_)) 也必须能跑通");
            assert!(
                one.len() <= all.len(),
                "⑫ 单游戏的条数（{}）不该超过全部游戏（{}）",
                one.len(),
                all.len()
            );
        }
        eprintln!("⑫ list_events 全量口径在真实库上跑通：{} 条", all.len());
    }

    let after_tpl = one_i64(&conn, "SELECT COUNT(*) FROM task_templates");
    let after_act = one_i64(
        &conn,
        "SELECT COUNT(*) FROM task_templates WHERE archived_at IS NULL",
    );
    let zsx_daily = one_i64(
        &conn,
        "SELECT COUNT(*) FROM task_templates WHERE game_id=(SELECT id FROM games WHERE code='zsx')
           AND cycle='daily' AND archived_at IS NULL",
    );
    let zsx_weekly = one_i64(
        &conn,
        "SELECT COUNT(*) FROM task_templates WHERE game_id=(SELECT id FROM games WHERE code='zsx')
           AND cycle='weekly' AND archived_at IS NULL",
    );

    eprintln!(
        "升级后：schema v{} ｜ 模板 {} 条（活跃 {}）｜ 打卡记录 {} 条",
        after_ver, after_tpl, after_act, after_done
    );
    eprintln!(
        "诛仙活跃：每日 {} 条 ｜ 每周 {} 条 ｜ 池成员 {} 条（上限 {}）",
        zsx_daily, zsx_weekly, pool_members, cap
    );
    eprintln!("✅ ① ~ ⑦ 全部通过（v4.0.0 验收清单）");
    eprintln!("✅ ⑧ ~ ⑩ 全部通过（v4.1.0 追加：列形状 / 真实 schema 跑通 / quota 可空）");
    eprintln!("✅ ⑪ ~ ⑫ 全部通过（v4.2.0 追加：ROI 含全部账号 / list_events 全量口径）");
}
