// v3 Phase1 残余：路线计算器
// 图模型（route_nodes + route_edges）+ Dijkstra 最短路径。纯本地数据，用户维护。
//
// ★ v4.85.0 P1-4：地点（地图节点）全部来自用户，程序不再代填。
//   此前由 `scripts/seed_route.sql` 在迁移里给**每一款游戏**静默灌一份
//   「主城 / 日常点①② / 搬砖点 / 仓库」示例环线 —— 那是**编造的地图名**，
//   既违反「数值可溯源」红线，也让面板的「还没有配置节点」空态永远不出现。
//   现在：示例环线改为用户显式点击才生成（load_demo，uuid 打 demo- 前缀），
//   且可一键清除（clear_demo）；真实拓扑走 import_graph（按节点名导入）。
use rusqlite::OptionalExtension;
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use std::collections::{BTreeMap, BinaryHeap, HashSet};

#[derive(Debug, Clone, Serialize)]
pub struct RouteNodeView {
    pub id: i64,
    pub name: String,
    pub note: Option<String>,
    /// 是否为本程序生成的**示例占位**节点（非真实地图数据）。
    /// 判定依据是 uuid 前缀：示例节点一律带 `demo-node-`（v4.85.0 起）
    /// 或 `rn-`（v4.85.0 之前由 seed_route.sql 灌入的老示例）。
    /// 用户自己录入的节点 uuid 是随机 v4，永远不会命中。
    pub is_demo: bool,
}
#[derive(Debug, Clone, Serialize)]
pub struct RouteEdgeView {
    pub id: i64,
    pub from_id: i64,
    pub to_id: i64,
    pub cost: f64,
    pub note: Option<String>,
}
#[derive(Debug, Clone, Serialize)]
pub struct RouteGraph {
    pub nodes: Vec<RouteNodeView>,
    pub edges: Vec<RouteEdgeView>,
}
#[derive(Debug, Clone, Serialize)]
pub struct RouteResult {
    pub found: bool,
    pub path: Vec<i64>,
    pub cost: f64,
    pub names: Vec<String>,
}

pub fn route_graph(conn: &Connection, game_id: i64) -> Result<RouteGraph, String> {
    let mut ns = conn
        .prepare("SELECT id, uuid, name, note FROM route_nodes WHERE game_id=?1 ORDER BY name")
        .map_err(|e| e.to_string())?;
    let nodes: Vec<RouteNodeView> = ns
        .query_map(rusqlite::params![game_id], |r| {
            let uuid: String = r.get(1)?;
            Ok(RouteNodeView {
                id: r.get(0)?,
                name: r.get(2)?,
                note: r.get(3)?,
                is_demo: is_demo_uuid(&uuid),
            })
        })
        .map_err(|e| e.to_string())?
        .filter_map(Result::ok)
        .collect();

    let mut es = conn
        .prepare("SELECT id, from_id, to_id, cost, note FROM route_edges WHERE game_id=?1 ORDER BY id")
        .map_err(|e| e.to_string())?;
    let edges: Vec<RouteEdgeView> = es
        .query_map(rusqlite::params![game_id], |r| {
            Ok(RouteEdgeView {
                id: r.get(0)?,
                from_id: r.get(1)?,
                to_id: r.get(2)?,
                cost: r.get(3)?,
                note: r.get(4)?,
            })
        })
        .map_err(|e| e.to_string())?
        .filter_map(Result::ok)
        .collect();

    Ok(RouteGraph { nodes, edges })
}

pub fn add_route_node(conn: &Connection, game_id: i64, name: &str, note: Option<&str>) -> Result<i64, String> {
    // ★ v4.85.0 补齐：与 import_graph 同口径（空名 / 重名都拦）。
    //   此前逐个添加能建出「两个同名地点」，而导入器会拒——两条录入通道口径不一致，
    //   结果就是图上出现两个分不清的节点，算出来的路径名字会重复。
    let name = name.trim();
    if name.is_empty() {
        return Err("地点名不能为空".into());
    }
    if node_id_by_name(conn, game_id, name)?.is_some() {
        return Err(format!("已经有一个叫「{}」的地点了", name));
    }
    let uid = uuid::Uuid::new_v4().to_string();
    conn.execute(
        "INSERT INTO route_nodes(uuid, game_id, name, note, created_at) VALUES(?1,?2,?3,?4,?5)",
        rusqlite::params![uid, game_id, name, note, chrono::Local::now().timestamp_millis()],
    )
    .map_err(|e| e.to_string())?;
    Ok(conn.last_insert_rowid())
}

pub fn add_route_edge(
    conn: &Connection,
    game_id: i64,
    from_id: i64,
    to_id: i64,
    cost: f64,
    note: Option<&str>,
) -> Result<(), String> {
    // ★ v4.137.0：原来把 NaN / 0 / 负数静默改成 1，与 update_route_edge、
    //   import_sheet「明确拒绝」的口径不一致，用户填错也不知道。统一成同一句报错，
    //   并放在最前面 —— 参数非法时不必再查库、更不该写库。
    if !cost.is_finite() || cost <= 0.0 {
        return Err("代价必须是正数（不确定就填 1）".into());
    }
    if from_id == to_id {
        return Err("起点与终点不能相同".into());
    }
    // ★ v4.85.0 补齐：与 import_graph 同口径——无向图里 A→B 和 B→A 是同一条连接。
    //   重边在 Dijkstra 里永远是小的那条胜出，大的那条是纯垃圾数据，不如直接拦住。
    if edge_exists(conn, game_id, from_id, to_id)? {
        return Err("这两个地点之间已经连过了（要改代价就先删掉这条再连）".into());
    }
    let uid = uuid::Uuid::new_v4().to_string();
    conn.execute(
        "INSERT INTO route_edges(uuid, game_id, from_id, to_id, cost, note, created_at) VALUES(?1,?2,?3,?4,?5,?6,?7)",
        rusqlite::params![uid, game_id, from_id, to_id, cost, note, chrono::Local::now().timestamp_millis()],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

pub fn del_route_node(conn: &Connection, id: i64) -> Result<(), String> {
    conn.execute("DELETE FROM route_nodes WHERE id=?1", rusqlite::params![id])
        .map_err(|e| e.to_string())?;
    Ok(())
}
pub fn del_route_edge(conn: &Connection, id: i64) -> Result<(), String> {
    conn.execute("DELETE FROM route_edges WHERE id=?1", rusqlite::params![id])
        .map_err(|e| e.to_string())?;
    Ok(())
}

/// 重命名地点 / 改备注。与 add_route_node 同口径：空名拦、与**其它**节点重名拦
///（排除自身），否则图上会出现两个同名节点，算出来的路径名重复。
pub fn update_route_node(conn: &Connection, id: i64, name: &str, note: Option<&str>) -> Result<(), String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("地点名不能为空".into());
    }
    let game_id: i64 = conn
        .query_row("SELECT game_id FROM route_nodes WHERE id=?1", [id], |r| r.get(0))
        .optional()
        .map_err(|e| e.to_string())?
        .ok_or_else(|| format!("地点不存在（id={id}）"))?;
    if let Some(other) = node_id_by_name(conn, game_id, name)? {
        if other != id {
            return Err(format!("已经有一个叫「{}」的地点了", name));
        }
    }
    conn.execute(
        "UPDATE route_nodes SET name=?1, note=?2 WHERE id=?3",
        rusqlite::params![name, note, id],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

/// 改一条连接的代价 / 备注。cost 必须是正有限数（与导入器同口径，
/// 0 / 负 / NaN 一律拦，不静默改成 1）。
pub fn update_route_edge(conn: &Connection, id: i64, cost: f64, note: Option<&str>) -> Result<(), String> {
    if !cost.is_finite() || cost <= 0.0 {
        return Err("代价必须是正数（不确定就填 1）".into());
    }
    let changed = conn
        .execute(
            "UPDATE route_edges SET cost=?1, note=?2 WHERE id=?3",
            rusqlite::params![cost, note, id],
        )
        .map_err(|e| e.to_string())?;
    if changed == 0 {
        return Err(format!("连接不存在（id={id}）"));
    }
    Ok(())
}

// ── v4.85.0 P1-4：地点表 / 边表导入器 ────────────────────────────────
// 口径严格照 docs/P1-4_maplines.md：
//   · 邻接用**节点名**表达，落库时由导入器按 (game_id, name) 解析成 node_id；
//   · 边表里的名字若在节点表里找不到，**整批报错**（原文：「否则导入会报错（不静默丢弃）」）；
//   · cost 可留白 → 按 1 计，Dijkstra 退化为无权最短路。
// 🔴 导入器**不生成任何节点名**：名字一律来自用户（表单 / CSV / JSON）。

/// 节点表一行（`route_nodes`）。字段名与前端 / CSV 表头一致，一律 snake_case。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct RouteNodeInput {
    /// 游戏 code（P1-4 节点表第一列）。留空 = 归到当前游戏。
    /// 🔴 认不出的 code 一律报错，绝不猜一个相近的、也绝不静默丢掉这一行。
    pub game_code: Option<String>,
    pub name: String,
    pub note: Option<String>,
}
/// 边表一行（`route_edges`）。端点写**节点名**，不是 id。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct RouteEdgeInput {
    /// 同上。留空 = 归到当前游戏。
    pub game_code: Option<String>,
    pub from_node: String,
    pub to_node: String,
    /// 留白（None）→ 按 1 计。
    pub cost: Option<f64>,
    pub note: Option<String>,
}
#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "snake_case")]
pub struct RouteImportResult {
    pub nodes_added: usize,
    /// 名字已在库里、直接复用的节点数（不重复建）
    pub nodes_existing: usize,
    pub edges_added: usize,
    /// 已在库里的重复边（无向，双向视为同一条），跳过未插
    pub edges_skipped: usize,
    /// 本次实际落到几款游戏上（跨游戏导入时 >1）
    pub games: usize,
}

/// 导出的整张表（地点表 + 边表）。结构与导入输入完全一致，
/// 所以**导出的文件可以直接再导回来**（格式自洽，不用另写一套）。
#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "snake_case")]
pub struct RouteSheet {
    pub game_code: String,
    pub nodes: Vec<RouteNodeInput>,
    pub edges: Vec<RouteEdgeInput>,
}

/// 图的自检统计（v4.85.0 扩展）。用来如实告诉用户「你这张图哪里还不通」。
#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "snake_case")]
pub struct RouteStats {
    pub nodes: usize,
    pub edges: usize,
    /// 度为 0 的地点名：还没连任何线，**必然算不出路线**
    pub isolated: Vec<String>,
    /// 连通分量数。>1 = 图被切成互不相通的几块，跨块算不出路线
    pub components: usize,
}

/// 示例环线：节点名。🔴 这些是**占位名，不是任何游戏的真实地图数据**。
const DEMO_NODES: [&str; 5] = ["主城", "日常点①", "日常点②", "搬砖点", "仓库"];
/// 示例环线：边（节点下标从 1 起，代价）。链式 2+2+2+2=8 比直达 9 短，用来演示最短路。
const DEMO_EDGES: [(usize, usize, f64); 6] = [
    (1, 5, 9.0), // 主城→仓库（直达，代价高）
    (1, 2, 2.0),
    (2, 3, 2.0),
    (3, 4, 2.0),
    (4, 5, 2.0),
    (1, 4, 7.0), // 主城→搬砖点（备选）
];
const DEMO_NOTE: &str = "示例（仅演示，非真实地图数据，可一键清除）";

/// 是否为本程序生成的示例占位行（依据 uuid 前缀，见 `RouteNodeView::is_demo`）。
fn is_demo_uuid(uuid: &str) -> bool {
    uuid.starts_with("demo-node-") || uuid.starts_with("rn-")
}
fn node_id_by_name(conn: &Connection, game_id: i64, name: &str) -> Result<Option<i64>, String> {
    conn.query_row(
        "SELECT id FROM route_nodes WHERE game_id=?1 AND name=?2",
        rusqlite::params![game_id, name],
        |r| r.get::<_, i64>(0),
    )
    .optional()
    .map_err(|e| e.to_string())
}

/// 按游戏 code 查 id。🔴 查不到就返回 None，由调用方报错——不猜、不退回默认游戏。
fn game_id_by_code(conn: &Connection, code: &str) -> Result<Option<i64>, String> {
    conn.query_row("SELECT id FROM games WHERE code=?1", rusqlite::params![code], |r| {
        r.get::<_, i64>(0)
    })
    .optional()
    .map_err(|e| e.to_string())
}

fn game_code_by_id(conn: &Connection, game_id: i64) -> Result<Option<String>, String> {
    conn.query_row("SELECT code FROM games WHERE id=?1", rusqlite::params![game_id], |r| {
        r.get::<_, String>(0)
    })
    .optional()
    .map_err(|e| e.to_string())
}

fn edge_exists(conn: &Connection, game_id: i64, a: i64, b: i64) -> Result<bool, String> {
    // 图为无向：`a→b` 与 `b→a` 视作同一条连接
    let n: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM route_edges WHERE game_id=?1
               AND ((from_id=?2 AND to_id=?3) OR (from_id=?3 AND to_id=?2))",
            rusqlite::params![game_id, a, b],
            |r| r.get(0),
        )
        .map_err(|e| e.to_string())?;
    Ok(n > 0)
}

/// 按**节点名**整批导入地点表 + 边表（单一游戏）。
///
/// 校验不通过时**一行都不落**（整批拒绝），不会落半截图。
/// 整批落在一个事务里：中途出错整体回滚。
pub fn import_graph(
    conn: &Connection,
    game_id: i64,
    nodes: &[RouteNodeInput],
    edges: &[RouteEdgeInput],
) -> Result<RouteImportResult, String> {
    let tx = conn.unchecked_transaction().map_err(|e| e.to_string())?;
    let mut res = import_group(&tx, game_id, nodes, edges)?;
    res.games = 1;
    tx.commit().map_err(|e| e.to_string())?;
    Ok(res)
}

/// 按 P1-4 的**两张原始表**导入（`game_code` 在第一列），可一次覆盖多款游戏。
///
/// 与 `import_graph` 的关系：本函数是外层，负责按 `game_code` 分行分组、开总事务，
/// 每组再交给 `import_group` —— 所以**单一游戏的行为与 `import_graph` 完全一致**，
/// 加了 game_code 列只是多了「一次导多款」的能力，不引入第二种口径。
///
/// 🔴 认不出的 `game_code` 报错（点名是哪个 code），绝不猜、也绝不静默丢行。
pub fn import_sheet(
    conn: &Connection,
    default_game_id: i64,
    nodes: &[RouteNodeInput],
    edges: &[RouteEdgeInput],
) -> Result<RouteImportResult, String> {
    // ── ① 先把所有 game_code 解析成 game_id（解析失败 → 一行都不落）──────
    let mut errors: Vec<String> = Vec::new();
    let resolve = |code: &Option<String>, who: &str| -> Result<i64, String> {
        match code.as_deref().map(|s| s.trim()).filter(|s| !s.is_empty()) {
            None => Ok(default_game_id),
            Some(c) => game_id_by_code(conn, c)
                .and_then(|v| v.ok_or_else(|| format!("{}：认不出游戏 code「{}」", who, c))),
        }
    };
    let mut node_gid: Vec<i64> = Vec::new();
    for (i, n) in nodes.iter().enumerate() {
        match resolve(&n.game_code, &format!("节点表第 {} 行", i + 1)) {
            Ok(g) => node_gid.push(g),
            Err(e) => errors.push(e),
        }
    }
    let mut edge_gid: Vec<i64> = Vec::new();
    for (i, e) in edges.iter().enumerate() {
        match resolve(&e.game_code, &format!("边表第 {} 行", i + 1)) {
            Ok(g) => edge_gid.push(g),
            Err(e) => errors.push(e),
        }
    }
    if !errors.is_empty() {
        let shown: Vec<String> = errors.iter().take(8).cloned().collect();
        let more = if errors.len() > 8 {
            format!("…等共 {} 处", errors.len())
        } else {
            String::new()
        };
        return Err(format!("导入未执行（{} 处问题）：{}{}", errors.len(), shown.join("；"), more));
    }

    // ── ② 按游戏分组，逐组导入；总事务保证「要么全成，要么全退」──────────
    let mut games: Vec<i64> = Vec::new();
    for g in node_gid.iter().chain(edge_gid.iter()) {
        if !games.contains(g) {
            games.push(*g);
        }
    }
    let tx = conn.unchecked_transaction().map_err(|e| e.to_string())?;
    let mut total = RouteImportResult::default();
    for g in &games {
        let ns: Vec<RouteNodeInput> = nodes
            .iter()
            .zip(node_gid.iter())
            .filter(|(_, gid)| *gid == g)
            .map(|(n, _)| n.clone())
            .collect();
        let es: Vec<RouteEdgeInput> = edges
            .iter()
            .zip(edge_gid.iter())
            .filter(|(_, gid)| *gid == g)
            .map(|(e, _)| e.clone())
            .collect();
        let r = import_group(&tx, *g, &ns, &es)?;
        total.nodes_added += r.nodes_added;
        total.nodes_existing += r.nodes_existing;
        total.edges_added += r.edges_added;
        total.edges_skipped += r.edges_skipped;
    }
    total.games = games.len();
    tx.commit().map_err(|e| e.to_string())?;
    Ok(total)
}

/// 单组导入的**内核**：整批校验 → 落库。**不开事务**（由调用方决定事务边界）。
fn import_group(
    conn: &Connection,
    game_id: i64,
    nodes: &[RouteNodeInput],
    edges: &[RouteEdgeInput],
) -> Result<RouteImportResult, String> {
    // ── ① 整批校验（先校验后落库，任一条非法 → 整批拒绝）──────────────
    let mut errors: Vec<String> = Vec::new();
    let mut uniq: HashSet<String> = HashSet::new();
    let mut clean_nodes: Vec<(String, Option<String>)> = Vec::new();

    for (i, n) in nodes.iter().enumerate() {
        let name = n.name.trim().to_string();
        if name.is_empty() {
            errors.push(format!("节点表第 {} 行：node_name 为空", i + 1));
            continue;
        }
        if !uniq.insert(name.clone()) {
            errors.push(format!("节点表第 {} 行：节点名「{}」在本批里重复", i + 1, name));
            continue;
        }
        clean_nodes.push((name, n.note.clone()));
    }

    let mut clean_edges: Vec<(String, String, f64, Option<String>)> = Vec::new();
    for (i, e) in edges.iter().enumerate() {
        let f = e.from_node.trim().to_string();
        let t = e.to_node.trim().to_string();
        if f.is_empty() || t.is_empty() {
            errors.push(format!("边表第 {} 行：from_node / to_node 有空值", i + 1));
            continue;
        }
        if f == t {
            errors.push(format!("边表第 {} 行：起点与终点都是「{}」", i + 1, f));
            continue;
        }
        // ★ P1-4 原文要求：端点必须在节点表里（本次导入的 或 库里已有的），否则报错
        for nm in [&f, &t] {
            if !uniq.contains(nm) && node_id_by_name(conn, game_id, nm)?.is_none() {
                errors.push(format!("边表第 {} 行：「{}」不在节点表里", i + 1, nm));
            }
        }
        // cost 口径：留白 → 1（无权最短路）；写了但 ≤0 / 非有限数 → 报错，不静默改数
        let cost = match e.cost {
            None => 1.0,
            Some(c) if c.is_finite() && c > 0.0 => c,
            Some(c) => {
                errors.push(format!(
                    "边表第 {} 行：cost={} 不是正数（不确定就留空，留空按 1 计）",
                    i + 1, c
                ));
                1.0
            }
        };
        clean_edges.push((f, t, cost, e.note.clone()));
    }

    if !errors.is_empty() {
        let shown: Vec<String> = errors.iter().take(8).cloned().collect();
        let more = if errors.len() > 8 {
            format!("…等共 {} 处", errors.len())
        } else {
            String::new()
        };
        return Err(format!("导入未执行（{} 处问题）：{}{}", errors.len(), shown.join("；"), more));
    }

    // ── ② 落库（事务由调用方持有：中途出错整体回滚，不留半截图）────────
    let now = chrono::Local::now().timestamp_millis();
    let mut res = RouteImportResult::default();
    let mut id_of: BTreeMap<String, i64> = BTreeMap::new();

    for (name, note) in &clean_nodes {
        if let Some(id) = node_id_by_name(conn, game_id, name)? {
            id_of.insert(name.clone(), id);
            res.nodes_existing += 1;
            continue;
        }
        let uid = uuid::Uuid::new_v4().to_string();
        conn.execute(
            "INSERT INTO route_nodes(uuid, game_id, name, note, created_at) VALUES(?1,?2,?3,?4,?5)",
            rusqlite::params![uid, game_id, name, note, now],
        )
        .map_err(|e| e.to_string())?;
        id_of.insert(name.clone(), conn.last_insert_rowid());
        res.nodes_added += 1;
    }

    for (f, t, cost, note) in &clean_edges {
        // 校验阶段已保证两端可解析；这里取不到说明并发改了库，如实报错
        let fid = match id_of.get(f).copied() {
            Some(v) => v,
            None => node_id_by_name(conn, game_id, f)?
                .ok_or_else(|| format!("「{}」已不在库中，导入中止", f))?,
        };
        let tid = match id_of.get(t).copied() {
            Some(v) => v,
            None => node_id_by_name(conn, game_id, t)?
                .ok_or_else(|| format!("「{}」已不在库中，导入中止", t))?,
        };
        if edge_exists(conn, game_id, fid, tid)? {
            res.edges_skipped += 1;
            continue;
        }
        let uid = uuid::Uuid::new_v4().to_string();
        conn.execute(
            "INSERT INTO route_edges(uuid, game_id, from_id, to_id, cost, note, created_at)
             VALUES(?1,?2,?3,?4,?5,?6,?7)",
            rusqlite::params![uid, game_id, fid, tid, cost, note, now],
        )
        .map_err(|e| e.to_string())?;
        res.edges_added += 1;
    }

    Ok(res)
}

/// 导出当前游戏的**整张表**（地点表 + 边表）。
///
/// ★ 为什么要有它：导入是「写进去」，导出是「拿得回来」。只做导入不做导出，
///   用户录了半天拓扑却没法备份，一键清示例时心里也没底。
///   结构与导入输入**完全一致**（含 game_code），所以导出的文件可以直接再导回来。
pub fn export_sheet(conn: &Connection, game_id: i64) -> Result<RouteSheet, String> {
    let code = game_code_by_id(conn, game_id)?
        .ok_or_else(|| format!("找不到 id={} 对应的游戏", game_id))?;
    let g = route_graph(conn, game_id)?;
    let name_of: BTreeMap<i64, String> = g.nodes.iter().map(|n| (n.id, n.name.clone())).collect();

    let nodes = g
        .nodes
        .iter()
        .map(|n| RouteNodeInput {
            game_code: Some(code.clone()),
            name: n.name.clone(),
            note: n.note.clone(),
        })
        .collect();
    let edges = g
        .edges
        .iter()
        .map(|e| RouteEdgeInput {
            game_code: Some(code.clone()),
            from_node: name_of.get(&e.from_id).cloned().unwrap_or_else(|| format!("({},未知)", e.from_id)),
            to_node: name_of.get(&e.to_id).cloned().unwrap_or_else(|| format!("({},未知)", e.to_id)),
            // 如实导出：当初留白按 1 存的，这里就是 1，不假装它是一份实测耗时
            cost: Some(e.cost),
            note: e.note.clone(),
        })
        .collect();

    Ok(RouteSheet { game_code: code, nodes, edges })
}

/// 图自检：孤立地点 + 连通分量。
///
/// ★ 为什么要有它：用户按自己的记忆录完图，最容易出的错就是**漏连某条线**，
///   表现是「点了计算却说算不出来」，但不知道断在哪。与其等他来问，
///   不如直接把「这几个点还没连线」「图被切成几块」摆出来。
///   全是本地图论计算，不涉及任何游戏数据。
pub fn route_stats(conn: &Connection, game_id: i64) -> Result<RouteStats, String> {
    let g = route_graph(conn, game_id)?;
    let mut deg: BTreeMap<i64, usize> = BTreeMap::new();
    for n in &g.nodes {
        deg.insert(n.id, 0);
    }
    let mut adj: BTreeMap<i64, Vec<i64>> = BTreeMap::new();
    for e in &g.edges {
        *deg.entry(e.from_id).or_insert(0) += 1;
        *deg.entry(e.to_id).or_insert(0) += 1;
        adj.entry(e.from_id).or_default().push(e.to_id);
        adj.entry(e.to_id).or_default().push(e.from_id);
    }

    let isolated: Vec<String> = g
        .nodes
        .iter()
        .filter(|n| deg.get(&n.id).copied().unwrap_or(0) == 0)
        .map(|n| n.name.clone())
        .collect();

    // 连通分量：BFS，未访问过的节点各开一块
    let mut seen: HashSet<i64> = HashSet::new();
    let mut components = 0usize;
    for n in &g.nodes {
        if seen.contains(&n.id) {
            continue;
        }
        components += 1;
        let mut stack = vec![n.id];
        seen.insert(n.id);
        while let Some(cur) = stack.pop() {
            for nx in adj.get(&cur).map(|v| v.as_slice()).unwrap_or(&[]) {
                if seen.insert(*nx) {
                    stack.push(*nx);
                }
            }
        }
    }

    Ok(RouteStats {
        nodes: g.nodes.len(),
        edges: g.edges.len(),
        isolated,
        components,
    })
}

/// 载入**示例环线**（仅用于演示最短路径算法，🔴 非真实地图数据）。
///
/// 幂等：uuid 固定，重复点击不会重复插入。返回本次新增 / 已存在计数。
pub fn load_demo(conn: &Connection, game_id: i64) -> Result<RouteImportResult, String> {
    let tx = conn.unchecked_transaction().map_err(|e| e.to_string())?;
    let now = chrono::Local::now().timestamp_millis();
    let mut res = RouteImportResult::default();

    for (i, name) in DEMO_NODES.iter().enumerate() {
        let uid = format!("demo-node-{}-{}", game_id, i + 1);
        let n = tx
            .execute(
                "INSERT OR IGNORE INTO route_nodes(uuid, game_id, name, note, created_at)
                 VALUES(?1,?2,?3,?4,?5)",
                rusqlite::params![uid, game_id, name, DEMO_NOTE, now],
            )
            .map_err(|e| e.to_string())?;
        if n > 0 {
            res.nodes_added += 1;
        } else {
            res.nodes_existing += 1;
        }
    }

    for (f, t, c) in DEMO_EDGES.iter() {
        let uid = format!("demo-edge-{}-{}-{}", game_id, f, t);
        let fu = format!("demo-node-{}-{}", game_id, f);
        let tu = format!("demo-node-{}-{}", game_id, t);
        // 端点被用户删掉了 → 这条边静默跳过（示例数据不值得报错打断用户）
        let n = tx
            .execute(
                "INSERT OR IGNORE INTO route_edges(uuid, game_id, from_id, to_id, cost, note, created_at)
                 SELECT ?1, ?2,
                        (SELECT id FROM route_nodes WHERE uuid=?3),
                        (SELECT id FROM route_nodes WHERE uuid=?4),
                        ?5, ?6, ?7
                  WHERE EXISTS(SELECT 1 FROM route_nodes WHERE uuid=?3)
                    AND EXISTS(SELECT 1 FROM route_nodes WHERE uuid=?4)",
                rusqlite::params![uid, game_id, fu, tu, c, DEMO_NOTE, now],
            )
            .map_err(|e| e.to_string())?;
        if n > 0 {
            res.edges_added += 1;
        } else {
            res.edges_skipped += 1;
        }
    }

    tx.commit().map_err(|e| e.to_string())?;
    Ok(res)
}

/// 清除本程序生成的示例地点（及其连接）。返回清除的节点数。
///
/// 只删 uuid 带示例前缀的行（`demo-node-` / 老版 `rn-`），
/// 用户自己录入的节点 uuid 是随机 v4，**永远不会被误删**。
pub fn clear_demo(conn: &Connection, game_id: i64) -> Result<usize, String> {
    let tx = conn.unchecked_transaction().map_err(|e| e.to_string())?;
    // 先删边：端点节点删掉后，指向它的边会变成悬空引用
    tx.execute(
        "DELETE FROM route_edges WHERE game_id=?1 AND (
             uuid LIKE 'demo-edge-%' OR uuid LIKE 're-%'
          OR from_id IN (SELECT id FROM route_nodes WHERE game_id=?1
                          AND (uuid LIKE 'demo-node-%' OR uuid LIKE 'rn-%'))
          OR to_id   IN (SELECT id FROM route_nodes WHERE game_id=?1
                          AND (uuid LIKE 'demo-node-%' OR uuid LIKE 'rn-%'))
         )",
        rusqlite::params![game_id],
    )
    .map_err(|e| e.to_string())?;
    let n = tx
        .execute(
            "DELETE FROM route_nodes WHERE game_id=?1
               AND (uuid LIKE 'demo-node-%' OR uuid LIKE 'rn-%')",
            rusqlite::params![game_id],
        )
        .map_err(|e| e.to_string())?;
    tx.commit().map_err(|e| e.to_string())?;
    Ok(n)
}

#[derive(Clone, Copy)]
struct State {
    node: i64,
    cost: f64,
}
impl PartialEq for State {
    fn eq(&self, o: &Self) -> bool {
        self.node == o.node && self.cost == o.cost
    }
}
impl Eq for State {}
impl PartialOrd for State {
    fn partial_cmp(&self, o: &Self) -> Option<Ordering> {
        Some(self.cmp(o))
    }
}
impl Ord for State {
    fn cmp(&self, o: &Self) -> Ordering {
        // BinaryHeap 是最大堆，取反 cost 实现最小堆
        o.cost.partial_cmp(&self.cost).unwrap_or(Ordering::Equal)
    }
}

pub fn shortest_route(conn: &Connection, game_id: i64, from_id: i64, to_id: i64) -> Result<RouteResult, String> {
    let nodes: Vec<(i64, String)> = conn
        .prepare("SELECT id, name FROM route_nodes WHERE game_id=?1")
        .map_err(|e| e.to_string())?
        .query_map(rusqlite::params![game_id], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))
        .map_err(|e| e.to_string())?
        .filter_map(Result::ok)
        .collect();

    let edges: Vec<(i64, i64, f64)> = conn
        .prepare("SELECT from_id, to_id, cost FROM route_edges WHERE game_id=?1")
        .map_err(|e| e.to_string())?
        .query_map(rusqlite::params![game_id], |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?, r.get::<_, f64>(2)?))
        })
        .map_err(|e| e.to_string())?
        .filter_map(Result::ok)
        .collect();

    // 无向图：双向加边
    let mut adj: BTreeMap<i64, Vec<(i64, f64)>> = BTreeMap::new();
    for (f, t, c) in &edges {
        adj.entry(*f).or_default().push((*t, *c));
        adj.entry(*t).or_default().push((*f, *c));
    }

    let mut dist: BTreeMap<i64, f64> = BTreeMap::new();
    let mut prev: BTreeMap<i64, i64> = BTreeMap::new();
    let mut heap: BinaryHeap<State> = BinaryHeap::new();
    dist.insert(from_id, 0.0);
    heap.push(State { node: from_id, cost: 0.0 });

    while let Some(State { node, cost }) = heap.pop() {
        if let Some(&d) = dist.get(&node) {
            if cost > d {
                continue;
            }
        }
        if node == to_id {
            break;
        }
        if let Some(neigh) = adj.get(&node) {
            for (nxt, w) in neigh {
                let nd = cost + *w;
                if nd < dist.get(nxt).copied().unwrap_or(f64::INFINITY) {
                    dist.insert(*nxt, nd);
                    prev.insert(*nxt, node);
                    heap.push(State { node: *nxt, cost: nd });
                }
            }
        }
    }

    if !dist.contains_key(&to_id) {
        return Ok(RouteResult {
            found: false,
            path: vec![],
            cost: 0.0,
            names: vec![],
        });
    }
    let mut path = Vec::new();
    let mut cur = to_id;
    while cur != from_id {
        path.push(cur);
        // ★ 不再 unwrap：前驱表缺一环（数据被并发改动 / 图中出现未预期的边）时
        //   直接 panic 会把"算不出路线"变成"程序崩"。这里如实回报 found:false。
        match prev.get(&cur) {
            Some(p) => cur = *p,
            None => {
                return Ok(RouteResult {
                    found: false,
                    path: vec![],
                    cost: 0.0,
                    names: vec![],
                });
            }
        }
    }
    path.push(from_id);
    path.reverse();
    let names: Vec<String> = path
        .iter()
        .filter_map(|id| nodes.iter().find(|(nid, _)| *nid == *id).map(|(_, nm)| nm.clone()))
        .collect();
    // 同上：距离表里没有终点就如实说没找到，不 panic。
    let Some(cost) = dist.get(&to_id).copied() else {
        return Ok(RouteResult {
            found: false,
            path: vec![],
            cost: 0.0,
            names: vec![],
        });
    };
    Ok(RouteResult {
        found: true,
        path,
        cost,
        names,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fresh() -> (Connection, i64) {
        let c = Connection::open_in_memory().unwrap();
        crate::data::migrate::run(&c).unwrap();
        let gid: i64 = c
            .query_row("SELECT id FROM games WHERE code='zsx'", [], |r| r.get(0))
            .unwrap();
        (c, gid)
    }

    fn n_nodes(c: &Connection, gid: i64) -> i64 {
        c.query_row("SELECT COUNT(*) FROM route_nodes WHERE game_id=?1", rusqlite::params![gid], |r| r.get(0))
            .unwrap()
    }
    fn n_edges(c: &Connection, gid: i64) -> i64 {
        c.query_row("SELECT COUNT(*) FROM route_edges WHERE game_id=?1", rusqlite::params![gid], |r| r.get(0))
            .unwrap()
    }

    /// ★ v4.137.0：新增边的代价不能静默改成 1 —— 必须与改边 / 导入同口径。
    #[test]
    fn 新增边的代价非正数必须明确报错而不是静默改成一() {
        let (c, gid) = fresh();
        for bad in [0.0, -1.0, f64::NAN, f64::INFINITY] {
            let e = add_route_edge(&c, gid, 1, 2, bad, None).unwrap_err();
            assert!(e.contains("代价必须是正数"), "实际报错：{}", e);
        }
        assert_eq!(n_edges(&c, gid), 0, "非法代价不得写进边表");
    }
    fn id_of(c: &Connection, gid: i64, name: &str) -> i64 {
        c.query_row(
            "SELECT id FROM route_nodes WHERE game_id=?1 AND name=?2",
            rusqlite::params![gid, name],
            |r| r.get(0),
        )
        .unwrap()
    }

    /// ★ v4.85.0 红线：迁移**不再**给任何游戏静默灌示例地点。
    /// 这条守卫的是 P1-4 的核心——空态必须是真的空，程序不代填地图名。
    #[test]
    fn 迁移后不预置任何地图节点_空态是真的空() {
        let (c, gid) = fresh();
        assert_eq!(n_nodes(&c, gid), 0, "新库不该有任何预置节点");
        assert_eq!(n_edges(&c, gid), 0, "新库不该有任何预置连接");

        // 全部游戏都查一遍：不能有任何一款被偷偷灌了示例
        let total: i64 = c
            .query_row("SELECT COUNT(*) FROM route_nodes", [], |r| r.get(0))
            .unwrap();
        assert_eq!(total, 0, "任何一款游戏都不该被预置节点");

        let g = route_graph(&c, gid).unwrap();
        assert!(g.nodes.is_empty() && g.edges.is_empty());
    }

    #[test]
    fn import_graph_按名字解析端点并算出最短路() {
        let (c, gid) = fresh();
        let r = import_graph(
            &c,
            gid,
            &[
                RouteNodeInput { game_code: None, name: "河阳城".into(), note: None },
                RouteNodeInput { game_code: None, name: "青云山麓".into(), note: Some("日常点".into()) },
                RouteNodeInput { game_code: None, name: "死灵渊".into(), note: None },
            ],
            &[
                RouteEdgeInput { game_code: None, from_node: "河阳城".into(), to_node: "青云山麓".into(), cost: Some(2.0), note: None },
                RouteEdgeInput { game_code: None, from_node: "青云山麓".into(), to_node: "死灵渊".into(), cost: Some(2.0), note: None },
                RouteEdgeInput { game_code: None, from_node: "河阳城".into(), to_node: "死灵渊".into(), cost: Some(9.0), note: None },
            ],
        )
        .unwrap();
        assert_eq!(r.nodes_added, 3);
        assert_eq!(r.edges_added, 3);

        let res = shortest_route(&c, gid, id_of(&c, gid, "河阳城"), id_of(&c, gid, "死灵渊")).unwrap();
        assert!(res.found);
        assert_eq!(res.cost, 4.0, "应走 2+2=4，而非直达 9");
        assert_eq!(res.names, vec!["河阳城", "青云山麓", "死灵渊"]);
    }

    /// P1-4 原文：边表引用的名字不在节点表里 → **导入报错**，不静默丢弃。
    #[test]
    fn import_graph_边引用未知节点_整批拒绝且不落半截() {
        let (c, gid) = fresh();
        let err = import_graph(
            &c,
            gid,
            &[RouteNodeInput { game_code: None, name: "河阳城".into(), note: None }],
            &[RouteEdgeInput {
                game_code: None,
                from_node: "河阳城".into(),
                to_node: "根本不存在的点".into(),
                cost: None,
                note: None,
            }],
        )
        .unwrap_err();
        assert!(err.contains("不在节点表里"), "应点名是哪个名字缺失：{}", err);
        assert!(err.contains("根本不存在的点"));
        // 整批拒绝：连那条合法节点也没落
        assert_eq!(n_nodes(&c, gid), 0, "校验失败时一行都不该落");
    }

    #[test]
    fn import_graph_重复导入幂等且不会重复建节点() {
        let (c, gid) = fresh();
        let nodes = vec![
            RouteNodeInput { game_code: None, name: "A".into(), note: None },
            RouteNodeInput { game_code: None, name: "B".into(), note: None },
        ];
        let edges = vec![RouteEdgeInput {
            game_code: None,
            from_node: "A".into(),
            to_node: "B".into(),
            cost: Some(3.0),
            note: None,
        }];
        let r1 = import_graph(&c, gid, &nodes, &edges).unwrap();
        assert_eq!((r1.nodes_added, r1.edges_added), (2, 1));

        let r2 = import_graph(&c, gid, &nodes, &edges).unwrap();
        assert_eq!(r2.nodes_added, 0, "同名节点应复用，不重复建");
        assert_eq!(r2.nodes_existing, 2);
        assert_eq!(r2.edges_added, 0, "同一条连接应跳过");
        assert_eq!(r2.edges_skipped, 1);
        assert_eq!(n_nodes(&c, gid), 2);
        assert_eq!(n_edges(&c, gid), 1);

        // 无向：反向写同一条连接也算重复
        let r3 = import_graph(
            &c,
            gid,
            &nodes,
            &[RouteEdgeInput { game_code: None, from_node: "B".into(), to_node: "A".into(), cost: Some(3.0), note: None }],
        )
        .unwrap();
        assert_eq!(r3.edges_added, 0, "无向图里 A→B 与 B→A 是同一条");
        assert_eq!(n_edges(&c, gid), 1);
    }

    #[test]
    fn import_graph_cost留白按无权处理_非法cost报错() {
        let (c, gid) = fresh();
        let nodes = vec![
            RouteNodeInput { game_code: None, name: "A".into(), note: None },
            RouteNodeInput { game_code: None, name: "B".into(), note: None },
        ];
        // 留白 → 1.0
        import_graph(
            &c,
            gid,
            &nodes,
            &[RouteEdgeInput { game_code: None, from_node: "A".into(), to_node: "B".into(), cost: None, note: None }],
        )
        .unwrap();
        let w: f64 = c
            .query_row("SELECT cost FROM route_edges WHERE game_id=?1", rusqlite::params![gid], |r| r.get(0))
            .unwrap();
        assert_eq!(w, 1.0, "cost 留白应按 1 计（无权最短路）");

        // 写了 0 → 报错，不静默改成 1
        let e = import_graph(
            &c,
            gid,
            &nodes,
            &[RouteEdgeInput { game_code: None, from_node: "A".into(), to_node: "B".into(), cost: Some(0.0), note: None }],
        )
        .unwrap_err();
        assert!(e.contains("不是正数"), "cost=0 应被点名：{}", e);
    }

    #[test]
    fn import_graph_空节点名与重复节点名都报错() {
        let (c, gid) = fresh();
        let e = import_graph(&c, gid, &[RouteNodeInput { game_code: None, name: "  ".into(), note: None }], &[]).unwrap_err();
        assert!(e.contains("node_name 为空"));

        let e = import_graph(
            &c,
            gid,
            &[
                RouteNodeInput { game_code: None, name: "同名".into(), note: None },
                RouteNodeInput { game_code: None, name: "同名".into(), note: None },
            ],
            &[],
        )
        .unwrap_err();
        assert!(e.contains("重复"), "批内重名应报错：{}", e);
        assert_eq!(n_nodes(&c, gid), 0);
    }

    #[test]
    fn load_demo_示例环线幂等且可一键清除() {
        let (c, gid) = fresh();
        let r = load_demo(&c, gid).unwrap();
        assert_eq!(r.nodes_added, 5);
        assert_eq!(r.edges_added, 6);

        // 演示价值：链式 2+2+2+2=8 比直达 9 更短
        let res = shortest_route(&c, gid, id_of(&c, gid, "主城"), id_of(&c, gid, "仓库")).unwrap();
        assert!(res.found);
        assert_eq!(res.cost, 8.0, "最短应为链 2+2+2+2=8，而非直达 9");
        assert_eq!(res.names.len(), 5);

        // 幂等
        let r2 = load_demo(&c, gid).unwrap();
        assert_eq!(r2.nodes_added, 0);
        assert_eq!(n_nodes(&c, gid), 5);

        // 示例节点要能被识别出来（前端据此打「示例」标记）
        let g = route_graph(&c, gid).unwrap();
        assert!(g.nodes.iter().all(|n| n.is_demo), "示例节点应全部标 is_demo");

        // 一键清除：只清示例，不动用户数据
        import_graph(&c, gid, &[RouteNodeInput { game_code: None, name: "我自己的点".into(), note: None }], &[]).unwrap();
        let cleared = clear_demo(&c, gid).unwrap();
        assert_eq!(cleared, 5);
        assert_eq!(n_edges(&c, gid), 0, "示例边应随节点一起清掉");
        let left: Vec<String> = c
            .prepare("SELECT name FROM route_nodes WHERE game_id=?1")
            .unwrap()
            .query_map(rusqlite::params![gid], |r| r.get::<_, String>(0))
            .unwrap()
            .filter_map(Result::ok)
            .collect();
        assert_eq!(left, vec!["我自己的点".to_string()], "用户自己的节点不能被误删");
    }

    /// 老库里有 v4.85.0 之前 seed_route.sql 灌的 `rn-` 示例行 —— 清除命令要能认出来。
    #[test]
    fn clear_demo_认得老版示例种子的uuid前缀() {
        let (c, gid) = fresh();
        c.execute(
            "INSERT INTO route_nodes(uuid, game_id, name, note, created_at) VALUES('rn-zsx-1',?1,'主城','示例路线·可自由删改',0)",
            rusqlite::params![gid],
        )
        .unwrap();
        c.execute(
            "INSERT INTO route_nodes(uuid, game_id, name, note, created_at) VALUES('rn-zsx-2',?1,'仓库','示例路线·可自由删改',0)",
            rusqlite::params![gid],
        )
        .unwrap();
        let a: i64 = id_of(&c, gid, "主城");
        let b: i64 = id_of(&c, gid, "仓库");
        c.execute(
            "INSERT INTO route_edges(uuid, game_id, from_id, to_id, cost, note, created_at)
             VALUES('re-zsx-1-2',?1,?2,?3,9.0,'示例',0)",
            rusqlite::params![gid, a, b],
        )
        .unwrap();

        let cleared = clear_demo(&c, gid).unwrap();
        assert_eq!(cleared, 2, "老示例行（rn- 前缀）应被识别并清除");
        assert_eq!(n_edges(&c, gid), 0, "老示例边（re- 前缀）应一并清掉");
    }

    #[test]
    fn 空图算最短路_如实回报找不到而不崩() {
        let (c, gid) = fresh();
        // 库里一个节点都没有：既不能 panic，也不能谎称找到了
        let r = shortest_route(&c, gid, 1, 2).unwrap();
        assert!(!r.found);
        assert!(r.names.is_empty());
    }

    // ── v4.85.0 补齐项 ───────────────────────────────────────────────

    /// P1-4 的两张表第一列是 `game_code` —— 导入器必须认得，且能一次导多款。
    #[test]
    fn import_sheet_认得game_code列且可一次导多款() {
        let (c, zsx) = fresh();
        let dnf: i64 = c
            .query_row("SELECT id FROM games WHERE code='dnf'", [], |r| r.get(0))
            .unwrap();

        let r = import_sheet(
            &c,
            zsx, // 默认游戏：没写 game_code 的行归到这里
            &[
                RouteNodeInput { game_code: Some("zsx".into()), name: "河阳城".into(), note: None },
                RouteNodeInput { game_code: Some("zsx".into()), name: "青云山麓".into(), note: None },
                RouteNodeInput { game_code: Some("dnf".into()), name: "赫顿玛尔".into(), note: None },
                RouteNodeInput { game_code: None, name: "没写code的点".into(), note: None },
            ],
            &[
                RouteEdgeInput {
                    game_code: Some("zsx".into()),
                    from_node: "河阳城".into(),
                    to_node: "青云山麓".into(),
                    cost: Some(2.0),
                    note: None,
                },
                RouteEdgeInput {
                    game_code: Some("zsx".into()),
                    from_node: "河阳城".into(),
                    to_node: "没写code的点".into(), // 与默认游戏同组，应当解析得到
                    cost: None,
                    note: None,
                },
            ],
        )
        .unwrap();
        assert_eq!(r.games, 2, "应落到 zsx + dnf 两款上");
        assert_eq!(r.nodes_added, 4);
        assert_eq!(r.edges_added, 2);
        assert_eq!(n_nodes(&c, zsx), 3, "zsx: 河阳城 / 青云山麓 / 没写code的点");
        assert_eq!(n_nodes(&c, dnf), 1, "dnf: 赫顿玛尔");

        // 最短路只在同一款游戏内算，不会跨游戏串味
        let res = shortest_route(&c, zsx, id_of(&c, zsx, "河阳城"), id_of(&c, zsx, "青云山麓")).unwrap();
        assert!(res.found && res.cost == 2.0);
        let cross = shortest_route(&c, zsx, id_of(&c, zsx, "河阳城"), id_of(&c, dnf, "赫顿玛尔")).unwrap();
        assert!(!cross.found, "跨游戏不应连通");
    }

    /// 🔴 认不出的 game_code 要报错点名，绝不猜、绝不静默丢行。
    #[test]
    fn import_sheet_认不出的game_code整批拒绝() {
        let (c, gid) = fresh();
        let err = import_sheet(
            &c,
            gid,
            &[RouteNodeInput { game_code: Some("不存在的游戏".into()), name: "某地".into(), note: None }],
            &[],
        )
        .unwrap_err();
        assert!(err.contains("认不出游戏 code"), "应点名是哪个 code：{}", err);
        assert!(err.contains("不存在的游戏"));
        assert_eq!(n_nodes(&c, gid), 0, "一行都不该落");
    }

    /// 导出的文件必须能**原样再导回来**（结构自洽，不用另写一套格式）。
    #[test]
    fn export_sheet_导出的表能原样再导回来() {
        let (c, gid) = fresh();
        import_graph(
            &c,
            gid,
            &[
                RouteNodeInput { game_code: None, name: "A".into(), note: Some("备注".into()) },
                RouteNodeInput { game_code: None, name: "B".into(), note: None },
            ],
            &[RouteEdgeInput {
                game_code: None,
                from_node: "A".into(),
                to_node: "B".into(),
                cost: Some(2.5),
                note: None,
            }],
        )
        .unwrap();

        let sheet = export_sheet(&c, gid).unwrap();
        assert_eq!(sheet.game_code, "zsx");
        assert_eq!(sheet.nodes.len(), 2);
        assert_eq!(sheet.edges.len(), 1);
        assert_eq!(sheet.edges[0].from_node, "A");
        assert_eq!(sheet.edges[0].cost, Some(2.5), "cost 应如实导出，不假装/不归零");

        // 原样回导：因为已存在，应全部命中「复用 / 跳过」，不新增任何一行
        let back = import_sheet(&c, gid, &sheet.nodes, &sheet.edges).unwrap();
        assert_eq!(back.nodes_added, 0);
        assert_eq!(back.nodes_existing, 2);
        assert_eq!(back.edges_added, 0);
        assert_eq!(back.edges_skipped, 1);
        assert_eq!(n_nodes(&c, gid), 2);
        assert_eq!(n_edges(&c, gid), 1);
    }

    #[test]
    fn route_stats_孤立点与连通分量如实报() {
        let (c, gid) = fresh();
        // 空图：0 块，不是 1 块
        let s0 = route_stats(&c, gid).unwrap();
        assert_eq!((s0.nodes, s0.edges, s0.components), (0, 0, 0));

        import_graph(
            &c,
            gid,
            &[
                RouteNodeInput { game_code: None, name: "A".into(), note: None },
                RouteNodeInput { game_code: None, name: "B".into(), note: None },
                RouteNodeInput { game_code: None, name: "孤岛".into(), note: None },
            ],
            &[RouteEdgeInput {
                game_code: None,
                from_node: "A".into(),
                to_node: "B".into(),
                cost: None,
                note: None,
            }],
        )
        .unwrap();
        let s = route_stats(&c, gid).unwrap();
        assert_eq!(s.nodes, 3);
        assert_eq!(s.edges, 1);
        assert_eq!(s.isolated, vec!["孤岛".to_string()], "没连线的点要如实列出来");
        assert_eq!(s.components, 2, "A-B 一块 + 孤岛一块");

        // 把孤岛连上 → 变一整块
        add_route_edge(&c, gid, id_of(&c, gid, "B"), id_of(&c, gid, "孤岛"), 1.0, None).unwrap();
        let s2 = route_stats(&c, gid).unwrap();
        assert_eq!(s2.components, 1);
        assert!(s2.isolated.is_empty());
    }

    /// 逐个添加与批量导入必须同口径：空名 / 重名 / 重边都要拦。
    #[test]
    fn 逐个添加与批量导入同口径_重名重边都拦() {
        let (c, gid) = fresh();
        assert!(add_route_node(&c, gid, "  ", None).is_err(), "空名要拦");
        add_route_node(&c, gid, "A", None).unwrap();
        let e = add_route_node(&c, gid, "A", None).unwrap_err();
        assert!(e.contains("已经有一个叫"), "重名要拦：{}", e);

        add_route_node(&c, gid, "B", None).unwrap();
        let a = id_of(&c, gid, "A");
        let b = id_of(&c, gid, "B");
        add_route_edge(&c, gid, a, b, 2.0, None).unwrap();
        let e2 = add_route_edge(&c, gid, a, b, 5.0, None).unwrap_err();
        assert!(e2.contains("已经连过"), "重边要拦：{}", e2);
        let e3 = add_route_edge(&c, gid, b, a, 5.0, None).unwrap_err();
        assert!(e3.contains("已经连过"), "无向：反向也算重边：{}", e3);
        assert_eq!(n_edges(&c, gid), 1);
    }
}
