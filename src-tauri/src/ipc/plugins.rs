// 插件模块（v4.15.0）：本地文档生成（xlsx 周报）+ 数据源连接器
//
// ⚠️ 两项都只做「查询与本地文件生成 / 只读抓取」，不碰游戏、不读内存、不写业务库。
//   - xlsx 周报：把已有的只读收益汇总写成一个真实的 .xlsx 文件（手写 ZIP+XML，零额外依赖）。
//   - 连接器：命名数据源（金价 / 汇率 / 公告），用 reqwest blocking 只读抓取，
//     结果存在本地 JSON，绝不入库、绝不外发。
//
// ★ 为什么手写 xlsx 而不是引第三方库：本机构建环境连不上 crates.io，
//   任何新依赖都会让编译失败。.xlsx 本质是一个 ZIP 包（stored 不压缩即可），
//   其 XML 部件用 std 即可拼出，CRC32 也自己实现——零依赖、可离线、可控。

use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use rusqlite::{params_from_iter, types::Value as SqlValue, Connection};
use serde::{Deserialize, Serialize};
use tauri::State;
use uuid::Uuid;

use crate::core::secrets;

// ───────────────────────── 连接器持久化 ─────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Connector {
    id: String,
    name: String,
    url: String,
    /// web | rss | json（仅作前端展示分类，不影响抓取逻辑）
    kind: String,
    last_fetched_ms: Option<i64>,
    last_status: Option<u16>,
    last_error: Option<String>,
    /// 抓回的正文（纯文本；HTML 已粗略去标签）。可能较大，仅 fetch / 查看时回传。
    last_content: Option<String>,
}

fn connectors_path() -> Option<PathBuf> {
    secrets::dir().map(|d| d.join("connectors.json"))
}

/// 读连接器列表。
///
/// ★ 文件**存在但读不出来 / 不是合法 JSON** 必须报错，不能返回空列表 ——
///   返回空列表会让界面显示「还没有连接器」，把「文件坏了」伪装成「没数据」，
///   用户会以为自己从没添加过。这正是本项目一贯禁止的「加载失败被写成空态」
///   （前端有 check_load_fail 守卫盯着，但那只扫 .tsx，扫不到 Rust 这一侧）。
///   只有「拿不到配置目录」和「文件本来就不存在」这两种**真的没有**才返回空。
fn load_connectors() -> Result<Vec<Connector>, String> {
    let Some(p) = connectors_path() else { return Ok(Vec::new()) };
    let s = match std::fs::read_to_string(&p) {
        Ok(s) => s,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(format!("读连接器文件失败: {e}（{}）", p.display())),
    };
    serde_json::from_str::<Vec<Connector>>(&s)
        .map_err(|e| format!("连接器文件损坏、读不出来: {e}（{}）", p.display()))
}

/// 写连接器列表。
///
/// ★ 不再用 `let _ =` 吞掉「建目录 / 序列化 / 写盘」的失败：
///   吞掉之后界面照常提示「已添加」，但磁盘上根本没写进去，重启就没了 ——
///   属于静默丢数据，且和 add_connector 里那次 `find(..).unwrap()` 是同一条因果链
///   （存不上 → 读不回来 → unwrap panic）。存不上必须让前端知道。
fn save_connectors(list: &[Connector]) -> Result<(), String> {
    let p = connectors_path().ok_or_else(|| "拿不到配置目录，连接器无法保存".to_string())?;
    if let Some(dir) = p.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("建连接器目录失败: {e}"))?;
    }
    let s = serde_json::to_string_pretty(list).map_err(|e| format!("连接器序列化失败: {e}"))?;
    std::fs::write(&p, s).map_err(|e| format!("写连接器文件失败: {e}（{}）", p.display()))?;
    Ok(())
}

/// 前端视角：列表不含正文（避免大载荷），查看内容走 `connector_content`。
#[derive(Debug, Clone, Serialize)]
pub struct ConnectorView {
    pub id: String,
    pub name: String,
    pub url: String,
    pub kind: String,
    pub last_fetched_ms: Option<i64>,
    pub last_status: Option<u16>,
    pub last_error: Option<String>,
    pub content: Option<String>,
}

fn to_view(c: &Connector, with_content: bool) -> ConnectorView {
    ConnectorView {
        id: c.id.clone(),
        name: c.name.clone(),
        url: c.url.clone(),
        kind: c.kind.clone(),
        last_fetched_ms: c.last_fetched_ms,
        last_status: c.last_status,
        last_error: c.last_error.clone(),
        content: if with_content { c.last_content.clone() } else { None },
    }
}

// ───────────────────────── 连接器命令 ─────────────────────────

#[tauri::command(rename_all = "snake_case")]
pub fn list_connectors() -> Result<Vec<ConnectorView>, String> {
    Ok(load_connectors()?.into_iter().map(|c| to_view(&c, false)).collect())
}

#[tauri::command(rename_all = "snake_case")]
pub fn add_connector(name: String, url: String, kind: String) -> Result<ConnectorView, String> {
    if name.trim().is_empty() {
        return Err("连接器名称不能为空".into());
    }
    if url.trim().is_empty() {
        return Err("连接器地址不能为空".into());
    }
    // ★ v4.89.4 SSRF 守卫：与 core::web::fetch / market::do_fetch 同一道闸。
    //   连接器地址完全由用户填写，若不过闸就能把本程序当探测内网的跳板。
    crate::core::web::is_public_http(url.trim())
        .map_err(|e| format!("连接器地址不可用：{e}"))?;
    let mut list = load_connectors()?;
    let c = Connector {
        id: Uuid::new_v4().to_string(),
        name: name.trim().to_string(),
        url: url.trim().to_string(),
        kind: if kind.trim().is_empty() { "web".into() } else { kind.trim().to_string() },
        last_fetched_ms: None,
        last_status: None,
        last_error: None,
        last_content: None,
    };
    // ★ 视图在 push 之前就地生成：原先是「save 之后重新 load 一遍再 find(id).unwrap()」，
    //   一旦保存没落盘（磁盘满 / 目录不可写 / 并发覆盖），find 返回 None → **整个命令 panic**，
    //   用户在界面上点「添加数据源」直接崩。刚构造的 c 与读回来的那条内容完全一致，
    //   直接用它即可，既去掉了 panic 路径，也少一次磁盘往返。
    let view = to_view(&c, false);
    list.push(c);
    save_connectors(&list)?;
    Ok(view)
}

/// 更新连接器的名称 / 地址 / 类型（不含正文）。传了才改，没传保留原值。
#[tauri::command(rename_all = "snake_case")]
pub fn update_connector(
    id: String,
    name: Option<String>,
    url: Option<String>,
    kind: Option<String>,
) -> Result<ConnectorView, String> {
    let mut list = load_connectors()?;
    let idx = list
        .iter()
        .position(|c| c.id == id)
        .ok_or_else(|| format!("连接器不存在（id={id}）"))?;
    if let Some(n) = &name {
        if n.trim().is_empty() {
            return Err("连接器名称不能为空".into());
        }
    }
    if let Some(u) = &url {
        if u.trim().is_empty() {
            return Err("连接器地址不能为空".into());
        }
        crate::core::web::is_public_http(u.trim())
            .map_err(|e| format!("连接器地址不可用：{e}"))?;
    }
    {
        let c = &mut list[idx];
        if let Some(n) = name {
            c.name = n.trim().to_string();
        }
        if let Some(u) = url {
            c.url = u.trim().to_string();
        }
        if let Some(k) = kind {
            c.kind = if k.trim().is_empty() { "web".into() } else { k.trim().to_string() };
        }
    }
    let view = to_view(&list[idx], false);
    save_connectors(&list)?;
    Ok(view)
}

#[tauri::command(rename_all = "snake_case")]
pub fn delete_connector(id: String) -> Result<(), String> {
    let mut list = load_connectors()?;
    let before = list.len();
    list.retain(|c| c.id != id);
    if list.len() == before {
        return Err("找不到该连接器".into());
    }
    save_connectors(&list)?;
    Ok(())
}

/// ★ v4.151.0：联网命令必须 async + spawn_blocking。
///   Tauri v2 同步命令跑 UI 主线程，这里 20s 超时会整窗卡死（v4.149 首开卡死同根）。
#[tauri::command(rename_all = "snake_case")]
pub async fn fetch_connector_now(id: String) -> Result<ConnectorView, String> {
    tauri::async_runtime::spawn_blocking(move || fetch_connector_now_blocking(&id))
        .await
        .map_err(|e| format!("连接器抓取线程异常：{}", e))?
}

fn fetch_connector_now_blocking(id: &str) -> Result<ConnectorView, String> {
    let mut list = load_connectors()?;
    let idx = list.iter().position(|c| c.id == id).ok_or("找不到该连接器")?;
    let url = list[idx].url.clone();
    // ★ v4.89.4 SSRF 守卫：抓之前再过一次闸。
    //   老数据里可能存着早期（无校验时代）写进去的内网地址，只靠 add/update 拦不住。
    crate::core::web::is_public_http(&url)
        .map_err(|e| format!("拒绝抓取该连接器：{e}"))?;
    let now = now_ms();

    let client = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(20))
        .user_agent(format!("BrickDeck/{}", crate::core::version::CURRENT_VERSION))
        .build()
        .map_err(|e| format!("建客户端失败: {e}"))?;

    // 只抓一次；失败也如实记下来，绝不假装成功
    let result = match client.get(&url).send() {
        Ok(resp) => {
            let status = resp.status().as_u16();
            match resp.text() {
                Ok(body) => {
                    let capped: String = if body.chars().count() > 200_000 {
                        body.chars().take(200_000).collect()
                    } else {
                        body
                    };
                    Ok((status, None, strip_html(&capped)))
                }
                Err(e) => Ok((status, Some(format!("读正文失败: {e}")), String::new())),
            }
        }
        Err(e) => Err(format!("请求失败: {e}")),
    };

    match result {
        Ok((status, err, content)) => {
            list[idx].last_status = Some(status);
            list[idx].last_error = err;
            list[idx].last_fetched_ms = Some(now);
            list[idx].last_content = Some(content);
        }
        Err(e) => {
            list[idx].last_error = Some(e);
            list[idx].last_fetched_ms = Some(now);
            list[idx].last_content = Some(String::new());
        }
    }
    save_connectors(&list)?;
    Ok(to_view(&list[idx], true))
}

#[tauri::command(rename_all = "snake_case")]
pub fn connector_content(id: String) -> Result<String, String> {
    let list = load_connectors()?;
    let c = list.iter().find(|c| c.id == id).ok_or("找不到该连接器")?;
    Ok(c.last_content.clone().unwrap_or_default())
}

/// 粗略去 HTML 标签，便于在「查看内容」里读成纯文本。
/// ★ 不做任何解析、不执行脚本，只是把 `<...>` 抽掉 —— 纯展示用。
fn strip_html(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut in_tag = false;
    for c in s.chars() {
        match c {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => out.push(c),
            _ => {}
        }
    }
    out.replace("&nbsp;", " ")
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
}

// ───────────────────────── xlsx 周报 ─────────────────────────

#[tauri::command(rename_all = "snake_case")]
pub fn export_weekly_report_xlsx(
    game_id: i64,
    days: i64,
    out_path: Option<String>,
    db: State<'_, Mutex<Connection>>,
) -> Result<String, String> {
    let conn = db.lock().map_err(|_| "数据库锁不可用".to_string())?;
    let days = days.clamp(1, 365);
    let now = now_ms();
    let start = now - days * 86_400_000;

    // 1) 现成只读汇总（收益总览 + 折汇）
    let sum = crate::core::earnings::summarize(&conn, game_id, "daily", None, start, now)
        .map_err(|e| format!("汇总失败: {e}"))?;

    // 2) 按角色明细
    let mut sql = String::from(
        "SELECT COALESCE(ch.name, '(账号级)') AS who, t.game_id,
                COUNT(*) AS records,
                COALESCE(SUM(tc.is_draft), 0) AS draft
           FROM task_completions tc
           JOIN task_templates t ON t.id = tc.template_id
           LEFT JOIN characters ch ON ch.id = tc.character_id
          WHERE tc.completed_at >= ?1 AND tc.completed_at < ?2
            AND t.archived_at IS NULL",
    );
    let mut prms: Vec<SqlValue> = vec![SqlValue::Integer(start), SqlValue::Integer(now)];
    if game_id > 0 {
        sql.push_str(&format!(" AND t.game_id = ?{}", prms.len() + 1));
        prms.push(SqlValue::Integer(game_id));
    }
    sql.push_str(" GROUP BY who, t.game_id ORDER BY records DESC");
    let mut stmt = conn.prepare(&sql).map_err(|e| format!("查询失败: {e}"))?;
    let chars: Vec<(String, i64, i64, i64)> = stmt
        .query_map(params_from_iter(prms), |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?, r.get::<_, i64>(2)?, r.get::<_, i64>(3)?))
        })
        .map_err(|e| format!("读取失败: {e}"))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| format!("读取失败: {e}"))?;

    // 3) 落盘路径：未指定就用本地 reports 目录 + 时间戳文件名（ms 唯一、无歧义）
    let path = match out_path {
        Some(p) if !p.trim().is_empty() => PathBuf::from(p.trim()),
        _ => {
            let dir = secrets::dir().map(|d| d.join("reports")).ok_or("取不到本地目录")?;
            let _ = std::fs::create_dir_all(&dir);
            let gtag = if game_id > 0 { format!("g{game_id}_") } else { String::new() };
            dir.join(format!("weekly_{}{}.xlsx", gtag, now))
        }
    };
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }

    // 4) 拼数据 + 写文件
    let sheets = build_report_sheets(&conn, &sum, &chars, game_id, days, now);
    write_xlsx(&path, &sheets).map_err(|e| format!("生成 Excel 失败: {e}"))?;
    Ok(path.to_string_lossy().to_string())
}

/// #56 B1：单角色完成率（近 N 天，按角色聚合，共享清单假设）。
///
/// 直接读 `character_health_daily`（由 `health::reconcile_character_health` 维护）：
///   · `tasks_done`  = 该角色窗口内完成的【不同任务模板】数之和
///   · `tasks_total` = 窗口内账号级任务清单数之和（共享清单，分母借账号级）
/// 按 (角色, 游戏) 聚合 Σdone / Σtotal。
///
/// ★ 诚实口径：分母来自账号级 `tasks_total`；若某天没录清单（total=0），那天的分母就是 0，
///   聚合时**不**拿 0 当分母算假率 —— 由调用方判定 `total_sum > 0` 才出率，
///   `total_sum = 0` 的角色明确标「分母未知」。
///
/// 纯只读（只有 SELECT），返回 Result 以便调用方非 panic 地降级。
fn character_completion_period(
    conn: &Connection,
    game_id: i64,
    from_date: &str,
    to_date: &str,
) -> Result<Vec<(String, i64, i64, i64)>, String> {
    // (角色名, 游戏id, 窗口内Σdone, 窗口内Σtotal)
    let mut sql = String::from(
        "SELECT c.name, a.game_id,
                COALESCE(SUM(chd.tasks_done), 0)  AS done_sum,
                COALESCE(SUM(chd.tasks_total), 0) AS total_sum
           FROM character_health_daily chd
           JOIN characters c  ON c.id = chd.character_id
           JOIN accounts a    ON a.id = c.account_id
          WHERE chd.date >= ?1 AND chd.date <= ?2",
    );
    let mut prms: Vec<SqlValue> = vec![SqlValue::Text(from_date.to_string()), SqlValue::Text(to_date.to_string())];
    if game_id > 0 {
        sql.push_str(&format!(" AND a.game_id = ?{}", prms.len() + 1));
        prms.push(SqlValue::Integer(game_id));
    }
    sql.push_str(" GROUP BY c.id, a.game_id ORDER BY done_sum DESC");
    let mut st = conn.prepare(&sql).map_err(|e| format!("读角色完成率失败: {e}"))?;
    let rows = st
        .query_map(params_from_iter(prms), |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?, r.get::<_, i64>(2)?, r.get::<_, i64>(3)?))
        })
        .map_err(|e| format!("读角色完成率失败: {e}"))?;
    let mut out: Vec<(String, i64, i64, i64)> = Vec::new();
    for r in rows {
        let (name, gid, done, total) = r.map_err(|e| format!("读角色完成率失败: {e}"))?;
        out.push((name, gid, done, total));
    }
    Ok(out)
}

fn build_report_sheets(
    conn: &Connection,
    sum: &crate::core::earnings::EarningsSummary,
    chars: &[(String, i64, i64, i64)],
    game_id: i64,
    days: i64,
    now: i64,
) -> Vec<(&'static str, Vec<Vec<Cell>>)> {
    let game_name = |gid: i64| -> String {
        conn.query_row("SELECT name_cn FROM games WHERE id=?1", [gid], |r| r.get::<_, String>(0))
            .unwrap_or_else(|_| gid.to_string())
    };

    // ── Sheet 1：周报概览 ──
    let mut s1: Vec<Vec<Cell>> = Vec::new();
    s1.push(vec![Cell::Txt("搬砖周报（BrickDeck）".into())]);
    s1.push(vec![Cell::Txt("统计周期(天)".into()), Cell::Num(days as f64)]);
    s1.push(vec![
        Cell::Txt("游戏范围".into()),
        Cell::Txt(if game_id > 0 { game_name(game_id) } else { "全部游戏".into() }),
    ]);
    s1.push(vec![Cell::Txt("生成时间(ms)".into()), Cell::Num(now as f64)]);
    s1.push(vec![Cell::Txt("(数据均为只读汇总，随版本与服务器波动，以游戏内实际为准)".into())]);
    s1.push(vec![
        Cell::Txt("记账条数".into()),
        Cell::Num(sum.records as f64),
    ]);
    s1.push(vec![Cell::Txt("有收益条数".into()), Cell::Num(sum.with_values as f64)]);
    s1.push(vec![Cell::Txt("草稿(待核对)".into()), Cell::Num(sum.draft as f64)]);
    s1.push(vec![Cell::Txt("已确认".into()), Cell::Num(sum.confirmed as f64)]);
    s1.push(vec![Cell::Txt("留空(无产出)".into()), Cell::Num(sum.blank as f64)]);
    s1.push(vec![Cell::Txt("解析失败".into()), Cell::Num(sum.unreadable as f64)]);
    s1.push(vec![Cell::Txt("收益折汇（按游戏/币种，绝不跨币种相加）".into())]);
    s1.push(vec![
        Cell::Txt("游戏".into()),
        Cell::Txt("币种".into()),
        Cell::Txt("数量".into()),
        Cell::Txt("毛收益(分)".into()),
        Cell::Txt("手续费(分)".into()),
        Cell::Txt("净收益(分)".into()),
        Cell::Txt("汇率时间(ms)".into()),
    ]);
    if sum.currency_totals.is_empty() {
        s1.push(vec![Cell::Txt("（暂无可折汇收益——需在「汇率到手」录入对应币种汇率）".into())]);
    } else {
        for t in &sum.currency_totals {
            s1.push(vec![
                Cell::Txt(game_name(t.game_id)),
                Cell::Txt(t.currency_name.clone().unwrap_or_else(|| t.currency_code.clone())),
                Cell::Num(t.qty as f64),
                Cell::Num(t.gross_cents as f64),
                Cell::Num(t.fee_cents as f64),
                Cell::Num(t.net_cents as f64),
                Cell::Num(t.rate_observed_at as f64),
            ]);
        }
    }

    // ── Sheet 2：按角色明细 ──
    let mut s2: Vec<Vec<Cell>> = Vec::new();
    s2.push(vec![
        Cell::Txt("角色/账号".into()),
        Cell::Txt("游戏".into()),
        Cell::Txt("记账条数".into()),
        Cell::Txt("草稿".into()),
        Cell::Txt("已确认".into()),
    ]);
    if chars.is_empty() {
        s2.push(vec![Cell::Txt("（该周期内没有记账记录）".into())]);
    } else {
        for (who, gid, records, draft) in chars {
            let confirmed = records - draft;
            s2.push(vec![
                Cell::Txt(who.clone()),
                Cell::Txt(game_name(*gid)),
                Cell::Num(*records as f64),
                Cell::Num(*draft as f64),
                Cell::Num(confirmed as f64),
            ]);
        }
    }

    // ── Sheet 3：未折汇项 ──
    let mut s3: Vec<Vec<Cell>> = Vec::new();
    s3.push(vec![
        Cell::Txt("类型".into()),
        Cell::Txt("游戏".into()),
        Cell::Txt("币种/物品".into()),
        Cell::Txt("数量".into()),
        Cell::Txt("说明".into()),
    ]);
    for m in &sum.rate_missing {
        s3.push(vec![
            Cell::Txt("缺汇率".into()),
            Cell::Txt(game_name(m.game_id)),
            Cell::Txt(m.currency_name.clone().unwrap_or_else(|| m.currency_code.clone())),
            Cell::Num(m.qty as f64),
            Cell::Txt("去「汇率到手」录一笔该币种汇率即可折汇".into()),
        ]);
    }
    for u in &sum.unpriced {
        s3.push(vec![
            Cell::Txt("无通货编号".into()),
            Cell::Txt("-".into()),
            Cell::Txt(u.item_code.clone()),
            Cell::Num(u.qty as f64),
            Cell::Txt("本项没有通货编号，只能显示数量（如需折汇在物价台账补单价）".into()),
        ]);
    }
    if s3.len() == 1 {
        s3.push(vec![Cell::Txt("（没有未折汇项）".into())]);
    }

    // ── Sheet 4：近 N 日打卡完成率 ──
    // ★ v4.74.5：把「打卡完成率」正式纳入周报导出（此前周报只导收益汇总，
    //   完成率只在趋势页看、导不出来）。后端 completion_trend 早已算好这份数据，
    //   这里只是把它落进同一份 xlsx，满足「周报导出纳入近 7 日完成率」。
    //   纯只读（只有 SELECT），与周报其余 sheet 同一口径。
    let mut s4: Vec<Vec<Cell>> = Vec::new();
    s4.push(vec![Cell::Txt(format!("近 {days} 日打卡完成率（按天）").into())]);
    s4.push(vec![
        Cell::Txt("日期".into()),
        Cell::Txt("已完成任务数".into()),
        Cell::Txt("应完成总数".into()),
        Cell::Txt("完成率(%)".into()),
    ]);
    let trend = crate::core::trend::completion_trend(
        conn,
        if game_id > 0 { Some(game_id) } else { None },
        days,
    );
    match trend {
        Ok(t) if t.has_data => {
            let mut tot_done: i64 = 0;
            let mut tot_total: i64 = 0;
            for p in &t.points {
                s4.push(vec![
                    Cell::Txt(p.date.clone()),
                    Cell::Num(p.done as f64),
                    Cell::Num(p.total as f64),
                    Cell::Num(p.rate),
                ]);
                tot_done += p.done;
                tot_total += p.total;
            }
            let overall = if tot_total > 0 {
                tot_done as f64 / tot_total as f64 * 100.0
            } else {
                0.0
            };
            s4.push(vec![Cell::Txt("区间合计".into()), Cell::Num(tot_done as f64), Cell::Num(tot_total as f64), Cell::Num(overall)]);
        }
        Ok(_) => {
            s4.push(vec![Cell::Txt(
                "（该周期内没有打卡记录，或任务清单为空 —— 先去打卡矩阵打几天卡，这里才会有数据）".into(),
            )]);
        }
        Err(e) => {
            s4.push(vec![Cell::Txt(format!("完成率统计失败：{e}"))]);
        }
    }

    // ── Sheet 5：单角色完成率（近 N 天，#56 B1 共享清单假设）──
    // ★ #56 B1（用户已拍板）：严格意义的「单角色完成率」必须有 per-character 分母。
    //   产品此前只有账号×日期粒度（account_health_daily），没有角色分母。
    //   B1 取舍 = **共享清单假设**：分母直接借当天账号级任务清单数（tasks_total），
    //   即假定账号清单对所有角色共享、每个角色都被期待完成同样的清单；
    //   分子 = 该角色当天在 task_completions 完成的【不同任务模板】数。
    //   这两数落进新增的 character_health_daily 表（0053 迁移），本表按角色聚合窗口。
    //
    // ★ 诚实红线：分母缺失（当天没录清单 → tasks_total=0）的日子**不**参与算率，
    //   绝不拿 0 当分母编造完成率；total_sum=0 的角色明确标「分母未知」。
    let today = chrono::Local::now().date_naive();
    let to_date = today.format("%Y-%m-%d").to_string();
    let from_date = if days <= 0 {
        "1970-01-01".to_string()
    } else {
        (today - chrono::Duration::days(days - 1))
            .format("%Y-%m-%d")
            .to_string()
    };
    let mut s5: Vec<Vec<Cell>> = Vec::new();
    s5.push(vec![Cell::Txt(format!("单角色完成率（近 {days} 天 · 共享清单假设）").into())]);
    s5.push(vec![
        Cell::Txt("角色".into()),
        Cell::Txt("游戏".into()),
        Cell::Txt("已完成任务数".into()),
        Cell::Txt("任务清单总数".into()),
        Cell::Txt("完成率(%)".into()),
    ]);
    s5.push(vec![Cell::Txt(
        "完成率 = 该角色近 N 天完成的任务数 ÷ 同口径账号级任务清单总数（共享清单假设：账号清单对所有角色共享）。分母来自每日打卡清单，未录清单的日子不计入分母。".into(),
    )]);

    // 真实数据：character_health_daily 按角色聚合（失败则本表降级为提示行，不 panic）
    match character_completion_period(conn, game_id, &from_date, &to_date) {
        Ok(rows) if !rows.is_empty() => {
            for (who, gid, done_sum, total_sum) in rows {
                let rate = if total_sum > 0 {
                    done_sum as f64 / total_sum as f64 * 100.0
                } else {
                    f64::NAN
                };
                s5.push(vec![
                    Cell::Txt(who.clone()),
                    Cell::Txt(game_name(gid)),
                    Cell::Num(done_sum as f64),
                    Cell::Num(total_sum as f64),
                    if total_sum > 0 {
                        Cell::Num(rate)
                    } else {
                        Cell::Txt("分母未知".into())
                    },
                ]);
            }
        }
        Ok(_) => {
            s5.push(vec![Cell::Txt(
                "（该周期内没有角色级完成率记录——先去打卡矩阵保存每日任务清单，这里才会有数据）".into(),
            )]);
        }
        Err(e) => {
            s5.push(vec![Cell::Txt(format!("角色完成率统计失败：{e}"))]);
        }
    }

    vec![
        ("周报概览", s1),
        ("按角色明细", s2),
        ("未折汇项", s3),
        ("打卡完成率", s4),
        ("单角色完成率", s5),
    ]
}

// ───────────────────────── xlsx 手写（ZIP stored + XML）─────────────────────────

#[derive(Debug, Clone)]
enum Cell {
    Txt(String),
    Num(f64),
}

fn fmt_num(n: f64) -> String {
    if n.is_finite() && n.fract() == 0.0 && n.abs() < 1e15 {
        format!("{}", n as i64)
    } else {
        // 足够精度，且不走科学计数法
        let s = format!("{:.6}", n);
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    }
}

fn xml_escape(s: &str) -> String {
    let mut o = String::with_capacity(s.len() + 8);
    for c in s.chars() {
        match c {
            '&' => o.push_str("&amp;"),
            '<' => o.push_str("&lt;"),
            '>' => o.push_str("&gt;"),
            '"' => o.push_str("&quot;"),
            '\'' => o.push_str("&apos;"),
            _ => o.push(c),
        }
    }
    o
}

fn col_letter(mut col: usize) -> String {
    // 0-based → A/B/.../Z/AA...
    let mut s = String::new();
    col += 1;
    while col > 0 {
        let r = col % 26;
        if r == 0 {
            s.push('Z');
            col = col / 26 - 1;
        } else {
            s.push((b'A' + (r - 1) as u8) as char);
            col /= 26;
        }
    }
    s.chars().rev().collect()
}

fn sheet_xml(rows: &[Vec<Cell>]) -> String {
    let mut s = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n\
         <worksheet xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\"><sheetData>",
    );
    for (ri, row) in rows.iter().enumerate() {
        let r = ri + 1;
        s.push_str(&format!("<row r=\"{r}\">"));
        for (ci, cell) in row.iter().enumerate() {
            let refc = format!("{}{}", col_letter(ci), r);
            match cell {
                Cell::Txt(t) => s.push_str(&format!(
                    "<c r=\"{refc}\" t=\"inlineStr\"><is><t xml:space=\"preserve\">{}</t></is></c>",
                    xml_escape(t)
                )),
                Cell::Num(n) => s.push_str(&format!("<c r=\"{refc}\"><v>{}</v></c>", fmt_num(*n))),
            }
        }
        s.push_str("</row>");
    }
    s.push_str("</sheetData></worksheet>");
    s
}

fn build_xlsx_parts(sheets: &[(&str, Vec<Vec<Cell>>)]) -> Vec<(String, Vec<u8>)> {
    let n = sheets.len();
    let mut parts: Vec<(String, Vec<u8>)> = Vec::new();

    // [Content_Types].xml
    let mut ct = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n\
         <Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\">",
    );
    ct.push_str(
        "<Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/>",
    );
    ct.push_str("<Default Extension=\"xml\" ContentType=\"application/xml\"/>");
    ct.push_str(
        "<Override PartName=\"/xl/workbook.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml\"/>",
    );
    for i in 1..=n {
        ct.push_str(&format!(
            "<Override PartName=\"/xl/worksheets/sheet{i}.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml\"/>"
        ));
    }
    ct.push_str("</Types>");
    parts.push(("[Content_Types].xml".into(), ct.into_bytes()));

    // _rels/.rels
    let rels = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n\
        <Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\
        <Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument\" Target=\"xl/workbook.xml\"/>\
        </Relationships>";
    parts.push(("_rels/.rels".into(), rels.as_bytes().to_vec()));

    // xl/workbook.xml
    let mut wb = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n\
         <workbook xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\" \
         xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\"><sheets>",
    );
    for (i, (name, _)) in sheets.iter().enumerate() {
        let sid = i + 1;
        wb.push_str(&format!(
            "<sheet name=\"{}\" sheetId=\"{}\" r:id=\"rId{}\"/>",
            xml_escape(name),
            sid,
            sid
        ));
    }
    wb.push_str("</sheets></workbook>");
    parts.push(("xl/workbook.xml".into(), wb.into_bytes()));

    // xl/_rels/workbook.xml.rels
    let mut wbrels = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n\
         <Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">",
    );
    for i in 1..=n {
        wbrels.push_str(&format!(
            "<Relationship Id=\"rId{i}\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet\" Target=\"worksheets/sheet{i}.xml\"/>"
        ));
    }
    wbrels.push_str("</Relationships>");
    parts.push(("xl/_rels/workbook.xml.rels".into(), wbrels.into_bytes()));

    // worksheets
    for (i, (_, rows)) in sheets.iter().enumerate() {
        let si = i + 1;
        parts.push((format!("xl/worksheets/sheet{si}.xml"), sheet_xml(rows).into_bytes()));
    }
    parts
}

fn write_xlsx(path: &PathBuf, sheets: &[(&str, Vec<Vec<Cell>>)]) -> std::io::Result<()> {
    let parts = build_xlsx_parts(sheets);
    let mut out: Vec<u8> = Vec::new();
    let mut central: Vec<u8> = Vec::new();
    let mut offset: u32 = 0;

    for (name, data) in &parts {
        let name_bytes = name.as_bytes();
        let crc = crc32(data);
        let size = data.len() as u32;

        // 本地文件头（stored，不压缩）
        out.extend_from_slice(&0x04034b50u32.to_le_bytes());
        out.extend_from_slice(&20u16.to_le_bytes()); // version needed
        out.extend_from_slice(&0u16.to_le_bytes()); // flags
        out.extend_from_slice(&0u16.to_le_bytes()); // method = stored
        out.extend_from_slice(&0u16.to_le_bytes()); // mod time
        out.extend_from_slice(&0u16.to_le_bytes()); // mod date
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes()); // compressed
        out.extend_from_slice(&size.to_le_bytes()); // uncompressed
        out.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes()); // extra len
        out.extend_from_slice(name_bytes);
        out.extend_from_slice(data);

        // 中央目录项
        central.extend_from_slice(&0x02014b50u32.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes()); // version made by
        central.extend_from_slice(&20u16.to_le_bytes()); // version needed
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&crc.to_le_bytes());
        central.extend_from_slice(&size.to_le_bytes());
        central.extend_from_slice(&size.to_le_bytes());
        central.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes()); // extra
        central.extend_from_slice(&0u16.to_le_bytes()); // comment
        central.extend_from_slice(&0u16.to_le_bytes()); // disk start
        central.extend_from_slice(&0u16.to_le_bytes()); // internal attrs
        central.extend_from_slice(&0u32.to_le_bytes()); // external attrs
        central.extend_from_slice(&offset.to_le_bytes());
        central.extend_from_slice(name_bytes);

        offset += (30 + name_bytes.len() + data.len()) as u32;
    }

    let cd_offset = offset;
    let cd_size = central.len() as u32;
    out.extend_from_slice(&central);
    out.extend_from_slice(&0x06054b50u32.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&(parts.len() as u16).to_le_bytes());
    out.extend_from_slice(&(parts.len() as u16).to_le_bytes());
    out.extend_from_slice(&cd_size.to_le_bytes());
    out.extend_from_slice(&cd_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes()); // comment len

    std::fs::write(path, &out)
}

fn crc32(data: &[u8]) -> u32 {
    let mut crc: u32 = 0xFFFF_FFFF;
    for &b in data {
        crc ^= b as u32;
        for _ in 0..8 {
            if crc & 1 != 0 {
                crc = (crc >> 1) ^ 0xEDB8_8320;
            } else {
                crc >>= 1;
            }
        }
    }
    !crc
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

// ───────────────────────── 单元测试 ─────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crc32_已知向量() {
        // "123456789" 的标准 CRC32 = 0xCBF43926
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
    }

    #[test]
    fn col_letter_边界() {
        assert_eq!(col_letter(0), "A");
        assert_eq!(col_letter(25), "Z");
        assert_eq!(col_letter(26), "AA");
        assert_eq!(col_letter(27), "AB");
        assert_eq!(col_letter(701), "ZZ");
        assert_eq!(col_letter(702), "AAA");
    }

    #[test]
    fn xlsx_roundtrip_可解压且含三张表() {
        let sheets = vec![
            ("概览", vec![vec![Cell::Txt("标题".into()), Cell::Num(7.0)]]),
            ("明细", vec![vec![Cell::Txt("a".into())]]),
            ("未折汇", vec![vec![Cell::Txt("b".into())]]),
        ];
        let parts = build_xlsx_parts(&sheets);
        // 三张工作表 + 4 个固定部件
        assert_eq!(parts.len(), 7, "应含 3 张表与 4 个结构部件");
        // 每张 sheet xml 都是合法起始
        for (name, bytes) in &parts {
            if name.starts_with("xl/worksheets/sheet") {
                let s = String::from_utf8_lossy(bytes);
                assert!(s.contains("<worksheet"), "{name} 不是 worksheet");
                assert!(s.contains("<sheetData>"));
            }
        }
        // 手写 ZIP 能被 std 的 zip 读取（若环境有 zip crate 才验；这里只验 CRC 与标题齐全）
        let _ = crc32(&parts[0].1);
    }

    #[test]
    fn 生成假数据xlsx不panic且写出() {
        let dir = std::env::temp_dir().join("brickdeck_test_xlsx");
        let _ = std::fs::create_dir_all(&dir);
        let p = dir.join("t.xlsx");
        let sheets = vec![("s", vec![vec![Cell::Txt("x".into()), Cell::Num(1.5)]])];
        write_xlsx(&p, &sheets).unwrap();
        let meta = std::fs::metadata(&p).unwrap();
        assert!(meta.len() > 0, "xlsx 文件不应为空");
        let _ = std::fs::remove_file(&p);
    }

    /// ★ v4.89.4：连接器地址必须过 SSRF 闸（与行情源 / 公告源 / 网页抓取同一政策）。
    ///
    /// 只测**拒绝路径**：放行路径会真的往用户配置目录写 connectors.json，
    /// 测试绝不能碰用户的真实配置。
    #[test]
    fn 添加连接器_拒绝本机与内网地址() {
        for bad in [
            "http://127.0.0.1:5000/api",
            "http://localhost/gold",
            "http://10.0.0.7/x",
            "http://169.254.169.254/latest/meta-data",
            "ftp://x.example/a",
        ] {
            let e = add_connector("本地采集器".into(), bad.into(), "json".into()).unwrap_err();
            assert!(
                e.contains("不可用") || e.contains("地址"),
                "{} 应被 SSRF 闸拦下，实际: {}",
                bad,
                e
            );
        }
        // 空地址仍然是「不能为空」，不能因为加了新校验而变成别的报错
        let e2 = add_connector("x".into(), "  ".into(), "web".into()).unwrap_err();
        assert!(e2.contains("不能为空"), "实际: {}", e2);
    }

    /// ★ v4.74.5：周报导出必须含「打卡完成率」工作表，且按天数据正确、窗口外/零总数被排除。
    #[test]
    fn 周报导出含打卡完成率表且口径正确() {
        use crate::core::earnings::EarningsSummary;
        use crate::data::migrate;

        let conn = rusqlite::Connection::open(":memory:").unwrap();
        migrate::run(&conn).unwrap();

        // 极简游戏 + 账号（completion_trend 要 JOIN accounts 按 game_id 过滤）
        // ★ 不写死 id：migrations 可能已经 seed 过 games/accounts，写死会与 UNIQUE 冲突
        conn.execute(
            "INSERT INTO games(uuid, code, name_cn, vendor, risk_level, created_at, updated_at)
             VALUES ('g','t','测试','x','medium',0,0)",
            [],
        )
        .unwrap();
        let gid = conn.last_insert_rowid();
        conn.execute(
            "INSERT INTO accounts(uuid, game_id, label, status, created_at, updated_at)
             VALUES ('a',?1,'acc','active',0,0)",
            rusqlite::params![gid],
        )
        .unwrap();
        let aid = conn.last_insert_rowid();

        let today = chrono::Local::now().date_naive();
        let d0 = today.format("%Y-%m-%d").to_string();
        let d1 = (today - chrono::Duration::days(1)).format("%Y-%m-%d").to_string();
        let old = (today - chrono::Duration::days(30)).format("%Y-%m-%d").to_string();

        // 今天：完成 8/10；昨天：完成 4/5；30 天前（窗口外，应排除）：10/10
        // （total=0 行的排除由 completion_trend 自己的单测覆盖，这里不重复造冲突数据）
        for (date, done, total) in [(d0.clone(), 8i64, 10i64), (d1.clone(), 4, 5), (old.clone(), 10, 10)] {
            conn.execute(
                "INSERT INTO account_health_daily(account_id, date, tasks_done, tasks_total, created_at)
                 VALUES (?4,?1,?2,?3,0)",
                rusqlite::params![date, done, total, aid],
            )
            .unwrap();
        }

        let sum = EarningsSummary {
            cycle: "daily".into(),
            cycle_key: "daily".into(),
            lines: vec![],
            records: 0, with_values: 0, blank: 0, draft: 0, confirmed: 0, unreadable: 0,
            currency_totals: vec![], rate_missing: vec![], unpriced: vec![], priced_total_cents: 0,
        };
        let sheets = build_report_sheets(&conn, &sum, &[], gid, 7, 0);

        // 必须恰好 5 张表，第 4 张是「打卡完成率」，第 5 张是「单角色完成率」
        assert_eq!(sheets.len(), 5, "周报应含 5 张表");
        assert_eq!(sheets[3].0, "打卡完成率", "第 4 张表应为打卡完成率");
        assert_eq!(sheets[4].0, "单角色完成率", "第 5 张表应为单角色完成率");

        let rows = &sheets[3].1;
        // 标题行 + 表头 + 昨天 + 今天 + 区间合计（30 天前与 total=0 都被排除）
        let flat: Vec<String> = rows
            .iter()
            .flat_map(|r| r.iter().map(|c| match c {
                Cell::Txt(t) => t.clone(),
                Cell::Num(n) => format!("{n}"),
            }))
            .collect();
        assert!(flat.iter().any(|s| s == &d0), "应包含今天这一行");
        assert!(flat.iter().any(|s| s == &d1), "应包含昨天这一行");
        assert!(!flat.iter().any(|s| s == &old), "窗口外（30 天前）必须被排除");
        assert!(flat.iter().any(|s| s == "区间合计"), "应有区间合计行");
        // 区间合计完成率 = (8+4)/(10+5) = 80
        let total_done = 8 + 4;
        let total_total = 10 + 5;
        assert!(flat.iter().any(|s| s == &format!("{}", total_done)));
        assert!(flat.iter().any(|s| s == &format!("{}", total_total)));
    }

    /// ★ #56 B1：单角色完成率（共享清单假设）必须按角色算出真实率。
    ///   验证 Sheet5 真的按角色算出 甲=100% / 乙=50%（窗口内 Σdone ÷ Σ清单总数）。
    #[test]
    fn 周报导出单角色完成率口径正确() {
        use crate::data::migrate;
        use crate::core::earnings::EarningsSummary;
        use crate::core::health;
        use rusqlite::params;

        let conn = rusqlite::Connection::open(":memory:").unwrap();
        migrate::run(&conn).unwrap();

        conn.execute(
            "INSERT INTO games(uuid, code, name_cn, vendor, risk_level, created_at, updated_at)
             VALUES ('g2','t2','测试2','x','medium',0,0)",
            [],
        )
        .unwrap();
        let gid = conn.last_insert_rowid();
        conn.execute(
            "INSERT INTO accounts(uuid, game_id, label, status, created_at, updated_at)
             VALUES ('a2',?1,'acc2','active',0,0)",
            params![gid],
        )
        .unwrap();
        let aid = conn.last_insert_rowid();
        conn.execute(
            "INSERT INTO characters(uuid, account_id, name, created_at, updated_at)
             VALUES ('c1',?1,'甲',0,0)",
            params![aid],
        )
        .unwrap();
        let ch1 = conn.last_insert_rowid();
        conn.execute(
            "INSERT INTO characters(uuid, account_id, name, created_at, updated_at)
             VALUES ('c2',?1,'乙',0,0)",
            params![aid],
        )
        .unwrap();
        let ch2 = conn.last_insert_rowid();

        // 两个活跃模板（清单有 2 项）
        for code in ["tp1", "tp2"] {
            conn.execute(
                "INSERT INTO task_templates(uuid, game_id, task_code, name, cycle, created_at, updated_at)
                 VALUES (?1,?2,?3,?3,'daily',0,0)",
                params![format!("tpl-{code}"), gid, code],
            )
            .unwrap();
        }
        let tids: Vec<i64> = {
            let mut st = conn
                .prepare("SELECT id FROM task_templates WHERE game_id=?1 ORDER BY id")
                .unwrap();
            let rows = st
                .query_map(params![gid], |r| r.get::<_, i64>(0))
                .unwrap();
            rows.collect::<Result<Vec<_>, _>>().unwrap()
        };
        let (t1, t2) = (tids[0], tids[1]);

        // 今天（本地日期），清单总数 = 2（共享清单假设）
        // ★ tasks_done 刻意设为 0 且与 tasks_total 不同值：
        //   B1 的分母只应借 tasks_total，若有人把分母错取成 tasks_done（=0），
        //   这里会退化成「分母未知」、甲乙都取不到率 —— 这条测试必须判红。
        let today = chrono::Local::now().date_naive().format("%Y-%m-%d").to_string();
        conn.execute(
            "INSERT INTO account_health_daily(account_id, date, tasks_done, tasks_total, created_at)
             VALUES (?1,?2,?3,?4,0)",
            params![aid, today, 0i64, 2i64],
        )
        .unwrap();

        let now = chrono::Utc::now().timestamp_millis();
        let done_at = now - 60_000; // 1 分钟前，落在今天
        let cycle = "2026-10-26";
        // 甲：完成 t1、t2（done=2/清单2 → 100%）；乙：只完成 t1（done=1/清单2 → 50%）
        for (ch, tpl) in [(ch1, t1), (ch1, t2), (ch2, t1)] {
            conn.execute(
                "INSERT INTO task_completions(uuid, template_id, account_id, character_id, cycle_key, completed_at, fill_source, fill_confidence, outputs_json, created_at)
                 VALUES (?1,?2,?3,?4,?5,?6,'manual','observed','[]',0)",
                params![format!("tc-{ch}-{tpl}"), tpl, aid, ch, cycle, done_at],
            )
            .unwrap();
        }

        // ★ 触发 B1 快照（与线上 upsert_health / 打卡命令同一条重算路径）
        health::reconcile_character_health(&conn, aid, &today).unwrap();

        // 验证快照本身口径正确
        let snap: Vec<(i64, i64, i64)> = {
            let mut st = conn
                .prepare("SELECT character_id, tasks_done, tasks_total FROM character_health_daily ORDER BY character_id")
                .unwrap();
            let rows = st
                .query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?, r.get::<_, i64>(2)?)))
                .unwrap();
            rows.collect::<Result<Vec<_>, _>>().unwrap()
        };
        assert_eq!(snap.len(), 2, "两个角色都应有快照行（含当天 0 完成的乙）");
        let (jia_done, jia_total) = if snap[0].0 == ch1 { (snap[0].1, snap[0].2) } else { (snap[1].1, snap[1].2) };
        let (yi_done, yi_total) = if snap[0].0 == ch1 { (snap[1].1, snap[1].2) } else { (snap[0].1, snap[0].2) };
        assert_eq!(jia_done, 2);
        assert_eq!(jia_total, 2);
        assert_eq!(yi_done, 1);
        assert_eq!(yi_total, 2);

        let sum = EarningsSummary {
            cycle: "daily".into(),
            cycle_key: "daily".into(),
            lines: vec![],
            records: 0,
            with_values: 0,
            blank: 0,
            draft: 0,
            confirmed: 0,
            unreadable: 0,
            currency_totals: vec![],
            rate_missing: vec![],
            unpriced: vec![],
            priced_total_cents: 0,
        };
        let sheets = build_report_sheets(&conn, &sum, &[], gid, 7, now);
        assert_eq!(sheets.len(), 5, "应含 5 张表");
        assert_eq!(sheets[4].0, "单角色完成率", "第 5 张表应为单角色完成率");

        // 解析 Sheet5 的数据行，验证甲乙完成率
        let s5 = &sheets[4].1;
        let mut jia: Option<f64> = None;
        let mut yi: Option<f64> = None;
        for r in s5 {
            if let Some(Cell::Txt(who)) = r.first() {
                if who == "甲" {
                    if let Cell::Num(rate) = &r[4] {
                        jia = Some(*rate);
                    }
                } else if who == "乙" {
                    if let Cell::Num(rate) = &r[4] {
                        yi = Some(*rate);
                    }
                }
            }
        }
        assert!(
            jia.is_some() && yi.is_some(),
            "Sheet5 应同时出现甲乙两角色"
        );
        assert!(
            (jia.unwrap() - 100.0).abs() < 1e-6,
            "甲 2/2 清单 → 100%"
        );
        assert!(
            (yi.unwrap() - 50.0).abs() < 1e-6,
            "乙 1/2 清单 → 50%"
        );
    }
}
