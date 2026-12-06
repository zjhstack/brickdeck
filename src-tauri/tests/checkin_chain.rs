//! 打卡链路实测（**默认跳过**，需显式给出库文件路径）
//!
//! 背景（2026-10-19 用户报障）：「打卡点了没反应」。
//! 真库实证：id=444（template 2642 百花劫煞·周常）停在 is_draft=1，
//! 而同一路径的 id=443（template 59）确认成功 —— 说明 record_completion
//! 跑通了、卡在 confirm 这一步（前端 confirm 无 try/catch，失败即静默）。
//!
//! 这个文件把前端的**确切调用序列**在真库副本上重放：
//!   preview_fill → record_completion → confirm_completion
//! 分别覆盖 outputs 为空（用户没手填）与非空两种情况，看哪一步返回 Err。
//!
//! 用法：
//!   cp "$LOCALAPPDATA/com.brickdeck.app/brickdeck.db" /tmp/real.db
//!   BRICKDECK_REAL_DB=/tmp/real.db cargo test --test checkin_chain -- --nocapture

use brickdeck_lib::core::auto_fill;
use brickdeck_lib::core::completion::{self, ConfirmRequest, OutputItem};
use rusqlite::Connection;

const REAL_DB: &str = "BRICKDECK_REAL_DB";

fn open_real_copy() -> Option<Connection> {
    let p = std::env::var(REAL_DB).ok()?;
    // 调用方已把真库复制到该路径；这里直接打开副本（与 real_db_upgrade.rs 同一约定）
    let conn = Connection::open(&p).expect("打不开真实库副本");
    conn.execute_batch("PRAGMA journal_mode=WAL; PRAGMA foreign_keys=ON;")
        .unwrap();
    Some(conn)
}

macro_rules! skip_if_no_real_db {
    () => {
        if std::env::var(REAL_DB).is_err() {
            eprintln!("跳过：未设置 {}（本测试只在开发者本机跑）", REAL_DB);
            return;
        }
    };
}

/// 用户在 14:48 那次操作的现场参数（从真库 id=444 反推）
const TEMPLATE_ID: i64 = 2642; // 百花劫煞 · 周常
const ACCOUNT_ID: i64 = 5; // 1002 · 青云区
const CHARACTER_ID: i64 = 15; // 梦幻-1号（character_id 15）
const CYCLE: &str = "weekly";

#[test]
fn 打卡链路_2642_按前端确切序列重放() {
    skip_if_no_real_db!();
    let conn = open_real_copy().expect("副本");

    // ① preview_fill —— 前端拿待填项（IPC 层 resolve_all_rewards 的转发目标）
    let fills = auto_fill::resolve_all_rewards(&conn, TEMPLATE_ID, ACCOUNT_ID, Some(CHARACTER_ID))
        .expect("preview_fill 必须成功");
    println!("preview_fill 返回 {} 项", fills.len());
    assert!(!fills.is_empty(), "2642 有 7 个产出项，不该为空");

    // 清理该周期既有行（draft 与已确认都清），保证唯一索引不挡路
    let cleaned = conn
        .execute(
            "DELETE FROM task_completions WHERE template_id=?1 AND account_id=?2",
            rusqlite::params![TEMPLATE_ID, ACCOUNT_ID],
        )
        .unwrap();
    println!("清理既有 completion {} 条", cleaned);

    // ② record_completion —— 草稿态
    let uuid = completion::record_completion_draft(
        &conn,
        TEMPLATE_ID,
        ACCOUNT_ID,
        Some(CHARACTER_ID),
        CYCLE,
        &fills,
        Some(1),
    )
    .expect("record_completion_draft 必须成功");
    println!("draft uuid = {}", uuid);

    // ③-a confirm_completion：outputs 为空（用户一个都没手填）
    let fb_empty = completion::confirm_and_feedback(
        &conn,
        ConfirmRequest {
            template_id: TEMPLATE_ID,
            account_id: ACCOUNT_ID,
            character_id: Some(CHARACTER_ID),
            cycle: CYCLE.to_string(),
            duration_ms: None,
            outputs: vec![],
            note: None,
        },
    );
    match &fb_empty {
        Ok(fb) => println!(
            "③-a outputs=[] → Ok(new_samples={}, sample_total={})",
            fb.new_samples, fb.sample_total
        ),
        Err(e) => println!("③-a outputs=[] → Err({})", e),
    }
    fb_empty.expect("confirm_and_feedback(outputs=[]) 不该失败 —— 用户没手填也必须能确认");

    // 诊断：draft 落库的 cycle_key vs confirm 时重算的 cycle_key
    let stored_key: String = conn
        .query_row(
            "SELECT cycle_key FROM task_completions WHERE uuid=?1",
            [&uuid],
            |r| r.get(0),
        )
        .unwrap();
    let game_id: i64 = conn
        .query_row(
            "SELECT game_id FROM task_templates WHERE id=?1",
            [TEMPLATE_ID],
            |r| r.get(0),
        )
        .unwrap();
    let now_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as i64;
    let recomputed = completion::cycle_key_for(&conn, game_id, CYCLE, now_ms);
    println!(
        "cycle_key: 落库={:?} 重算={:?} 一致={}",
        stored_key,
        recomputed,
        stored_key == recomputed
    );
    // account_id / character_id 也打印出来核对
    let row: (i64, i64, Option<i64>) = conn
        .query_row(
            "SELECT template_id, account_id, character_id FROM task_completions WHERE uuid=?1",
            [&uuid],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .unwrap();
    println!("行上的 (template_id, account_id, character_id) = {:?}", row);

    let still_draft: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM task_completions WHERE uuid=?1 AND is_draft=1",
            [&uuid],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(still_draft, 0, "confirm 后 draft 必须被清掉");

    // ③-b confirm_completion：outputs 非空（用户手填了净垢花尘 500）
    // 先清掉 ③-a 留下的确认行，否则同周期唯一索引会挡住第二次 draft
    conn.execute(
        "DELETE FROM task_completions WHERE template_id=?1 AND account_id=?2 AND cycle_key=?3",
        rusqlite::params![TEMPLATE_ID, ACCOUNT_ID, &stored_key],
    )
    .unwrap();
    let uuid2 = completion::record_completion_draft(
        &conn,
        TEMPLATE_ID,
        ACCOUNT_ID,
        Some(CHARACTER_ID),
        CYCLE,
        &fills,
        Some(1),
    )
    .expect("第二次 draft");
    let fb_filled = completion::confirm_and_feedback(
        &conn,
        ConfirmRequest {
            template_id: TEMPLATE_ID,
            account_id: ACCOUNT_ID,
            character_id: Some(CHARACTER_ID),
            cycle: CYCLE.to_string(),
            duration_ms: None,
            outputs: vec![OutputItem {
                item_code: "bh_jghc".to_string(),
                qty: 500,
                unit: Some("item".to_string()),
            }],
            note: None,
        },
    );
    match &fb_filled {
        Ok(fb) => println!(
            "③-b outputs=[500] → Ok(new_samples={}, outliers={}, sample_total={})",
            fb.new_samples, fb.outliers, fb.sample_total
        ),
        Err(e) => println!("③-b outputs=[500] → Err({})", e),
    }
    fb_filled.expect("confirm_and_feedback(outputs 非空) 不该失败");
    let still_draft2: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM task_completions WHERE uuid=?1 AND is_draft=1",
            [&uuid2],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(still_draft2, 0, "第二次 confirm 后 draft 也必须被清掉");

    println!("✅ 2642 打卡链路两步都能确认");
}

/// ★ 决定性测试：前端 `confirm_completion` 的**确切 JSON payload** 能否被
///   `ConfirmRequest` 反序列化。前端 confirm 只传 5 个键，**不传**
///   `duration_ms` 与 `note`（CompletionDialog.tsx:386-388）。
///   serde 对 `Option<T>` 字段缺失时本应转 None；若实际报 missing field，
///   invoke 直接失败，而前端 confirm 无 try/catch → 「点了没反应」。
#[test]
fn confirm请求_前端确切payload可反序列化() {
    // 与 CompletionDialog.tsx confirm 里发出的对象逐字一致（camel 不存在，全 snake）
    let json = r#"{"template_id":2642,"account_id":5,"character_id":15,"cycle":"weekly","outputs":[]}"#;
    let req: ConfirmRequest = serde_json::from_str(json)
        .expect("ConfirmRequest 必须能从前端 payload 反序列化（缺 duration_ms/note）");
    assert_eq!(req.template_id, 2642);
    assert_eq!(req.account_id, 5);
    assert_eq!(req.character_id, Some(15));
    assert_eq!(req.cycle, "weekly");
    assert!(req.outputs.is_empty());
    assert!(req.duration_ms.is_none(), "缺字段应转 None");
    assert!(req.note.is_none(), "缺字段应转 None");

    // outputs 非空的形态（用户手填后）
    let json2 = r#"{"template_id":2642,"account_id":5,"character_id":15,"cycle":"weekly","outputs":[{"item_code":"bh_jghc","qty":500,"unit":"item"}]}"#;
    let req2: ConfirmRequest = serde_json::from_str(json2).expect("带 outputs 的 payload");
    assert_eq!(req2.outputs.len(), 1);
    assert_eq!(req2.outputs[0].qty, 500);

    // characterId 为 null 的形态（TaskBoard 不传角色时）
    let json3 = r#"{"template_id":2642,"account_id":5,"character_id":null,"cycle":"weekly","outputs":[]}"#;
    let req3: ConfirmRequest = serde_json::from_str(json3).expect("character_id=null 的 payload");
    assert_eq!(req3.character_id, None);

    println!("✅ 前端三种 payload 均可反序列化");
}

/// ★ 2026-10-19 用户录屏复现的第二个 bug：矩阵显示「幻月归心劫 0/3」，
///   而库里明明有 15 条 (template 49, character 1..15, cycle_key='2026-W42') 的记录。
///   这个测试在真库副本上跑一次 `build_checklist`，把**它实际算出的周期键**
///   和**它认为已完成的集合**打出来 —— 两者对不上就是根因。
#[test]
fn 矩阵显示与实际写入的周期键必须一致() {
    skip_if_no_real_db!();
    let conn = open_real_copy().expect("副本");

    // 库里已确认存在的周期键（从真库实证）
    let db_keys: Vec<String> = conn
        .prepare("SELECT DISTINCT cycle_key FROM task_completions ORDER BY cycle_key DESC")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .filter_map(|r| r.ok())
        .collect();
    println!("库内 cycle_key 清单: {:?}", db_keys);

    // 现在跑一次矩阵构建（game_id=1 诛仙世界，weekly）—— cycle_key 用真实算出的
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as i64;
    let key_now = completion::cycle_key_for(&conn, 1, "weekly", now);
    let cl = brickdeck_lib::core::checklist::build_checklist(&conn, 1, "weekly", &key_now)
        .expect("build_checklist 必须成功");
    println!("矩阵 cycle_key 字段 = {:?}", cl.cycle_key);
    println!("矩阵 headlines = {:?}", cl.headlines);
    for row in &cl.rows {
        let done_cols: Vec<(&str, i64)> = row
            .cells
            .iter()
            .zip(cl.headlines.iter())
            .filter(|(c, _)| c.done)
            .map(|(c, h)| (h.as_str(), c.runs))
            .collect();
        println!(
            "  角色 {} ({}) done_count={} 已完成列={:?}",
            row.character_name, row.character_id, row.done_count, done_cols
        );
    }

    // 直接问 Rust：此刻 weekly 应该算出什么键
    let key_day = completion::cycle_key_for(&conn, 1, "daily", now);
    println!("cycle_key_for(1, daily, now) = {:?}", key_day);

    // 若库内最新周键与当前算出的不一致，就是「写用一把键、读用另一把」
    let week_keys: Vec<&String> = db_keys.iter().filter(|k| k.starts_with("2026-W")).collect();
    println!("库内周键: {:?}，当前算出: {:?}", week_keys, key_now);
}
///   `FillResult[]`。这里用真库 draft 444 里**实际存过的** outputs_json
///   （= preview_fill 的序列化结果）做往返，证明回传不会在 serde 层炸掉。
#[test]
fn prefilled_真库实际形态可往返() {
    use brickdeck_lib::core::auto_fill::FillResult;
    // 这段 JSON 逐字来自真库 id=444 的 outputs_json（2026-10-19 14:48:20）
    let json = r#"[{"qty":500,"min_qty":500,"max_qty":500,"item_code":"净垢花尘","source":"template_estimate","confidence":"stale","sample_size":null,"badge":"估算 · 2026-10 · 已过期，建议按实际修正","unit":"item","currency":null},{"qty":null,"min_qty":null,"max_qty":null,"item_code":"仙辉灵珠袋","source":"manual","confidence":"unknown","sample_size":null,"badge":"暂无数据，请填写实际值","unit":null,"currency":null}]"#;
    let fills: Vec<FillResult> =
        serde_json::from_str(json).expect("preview_fill 的实际输出必须能反序列化回 Vec<FillResult>");
    assert_eq!(fills.len(), 2);
    assert_eq!(fills[0].item_code, "净垢花尘");
    assert_eq!(fills[0].qty, Some(500));
    assert_eq!(fills[1].qty, None);
    // 再序列化回 JSON（模拟前端 invoke 时的传递）
    let back = serde_json::to_string(&fills).expect("往返序列化");
    let again: Vec<FillResult> = serde_json::from_str(&back).expect("二次反序列化");
    assert_eq!(again.len(), 2);
    println!("✅ prefilled 真库形态往返无损");
}
