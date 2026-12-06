// 「现在能不能开工」—— 一款游戏在当前周期下，打卡页到底有没有能点的东西
//
// ★ 为什么需要这个模块（v4.49.4）
//
// 真库取证：`games 14 / accounts 25 / characters 39 / task_templates 99`，
// 而 `task_completions` **0 行**。整整一个 LinkedList 的结构都搭好了，第一笔数据却一直进不来。
//
// 顺线追下去发现第一道坎：**软件没有 hang 住，也没有报错，它只是把人放在了一个空的页面上。**
//
// | 事实 | 位置 |
// |---|---|
// | `Prefs.gameId` 的默认值是 **2** | `src/design/prefs.ts` |
// | id=2 是 **DNF**，而真库里 DNF **6 个账号、0 个角色** | 真库只读探针 |
// | `App.tsx` 从 localStorage 取完 `gameId` 就**再没有任何兜底** | `src/App.tsx` |
// | 打卡矩阵 `rows` 来自 `characters` —— 0 个角色就是 0 行 | `core/checklist.rs` |
//
// ⇒ 新装（或清过偏好）的用户一打开打卡页，**既没有角色、也得不到任何提示**，
//   因为它没想到自己需要在页面加载前先回答一个无人问过的问题：
//   **「这款游戏现在到底能不能打卡？」**
//
// ★ 口径纪律（照抄前先读）
// 1. **`workable` 必须由真实计数算出，不许写死**。写死就是 §8.9 假绿。
// 2. **只给 bool 不给原因 = §8.23「一个数区分不了两种状态」** ——
//    「没有角色」和「没有任务」在界面上都是一片空白，但用户该做的事完全不同。
// 3. **计数口径必须与 `checklist.rs` 同源**：这里数出来的数和矩阵里画出来的数
//    必须是同一条 SQL 语义，否则又是一处两处真源。
// 4. **周期必须参与判定**：站错周期也是"这一页没东西"，本周期有 0 条模板就不能算可开工。
//
// ★ 为什么放在 Rust 而不是前端：这是**事实判定**，不是显示偏好。
//   放在前端的话，`checklist.rs` 改口径时界面不会跟着变 —— 又一处两处真源。

use rusqlite::Connection;
use serde::Serialize;

/// 一款游戏在某一周期下的「开工就绪度」
#[derive(Debug, Clone, Serialize)]
pub struct GameReadiness {
    pub game_id: i64,
    pub code: String,
    pub name_cn: String,
    /// 该游戏下的账号数（账号级任务按账号完成，所以这是另一条通路的主语）
    pub accounts: i64,
    /// 该游戏下的角色数 —— **打卡矩阵的一行就是一个角色**
    pub characters: i64,
    /// 本周期、未归档、完成粒度为「角色」的模板数（= 打卡矩阵的列数）
    pub matrix_templates: i64,
    /// 本周期、未归档、完成粒度为「账号」的模板数
    pub account_templates: i64,
    /// ★ 「这一页现在有没有能点的东西」的事实判定。两条通路成立其一即可：
    ///   ① 有角色 **且** 有本周期的角色级任务（矩阵会出现行）
    ///   ② 有账号 **且** 有本周期的账号级任务（账号级区块会出现行）
    ///   两条都不成立 ⇒ 打开这一页一个格子都没有，而用户不知道为什么。
    pub workable: bool,
    /// 不可开工时**差在哪一样**（可开工时为 `None`）。
    /// ★ 只有 bool 不够 —— 想在空页面上有下一步，就得说得出来缺的是什么。
    pub blocked_reason: Option<String>,
}

/// 合法周期的检查复用 `checklist.rs` 的那一份 —— 拼错必须明确报错。
/// 自己再抄一遍文案，两边迟早漂移，届时用户看到的报错取决于他先撞上哪个入口。
fn ensure_cycle(cycle: &str) -> Result<(), String> {
    if crate::core::checklist::is_valid_cycle(cycle) {
        Ok(())
    } else {
        Err(crate::core::checklist::cycle_err(cycle))
    }
}

/// 按给定周期算出每款游戏的开工就绪度。
///
/// 顺序按 `games.id` —— 与顶部切换器的顺序一致（也是种子里的顺序）。
/// `cycle` 拼错直接报错：查空集会让前端以为"没有游戏可开工"，那是最糟的假象。
pub fn scan(conn: &Connection, cycle: &str) -> Result<Vec<GameReadiness>, String> {
    ensure_cycle(cycle)?;
    let mut st = conn
        .prepare(
            "SELECT g.id, g.code, COALESCE(g.name_cn,''),
                    (SELECT COUNT(*) FROM accounts a WHERE a.game_id = g.id),
                    (SELECT COUNT(*) FROM characters ch
                            JOIN accounts a2 ON a2.id = ch.account_id
                           WHERE a2.game_id = g.id),
                    (SELECT COUNT(*) FROM task_templates t
                           WHERE t.game_id = g.id AND t.archived_at IS NULL
                             AND t.cycle = ?1 AND t.completion_scope = 'character'),
                    (SELECT COUNT(*) FROM task_templates t
                           WHERE t.game_id = g.id AND t.archived_at IS NULL
                             AND t.cycle = ?1 AND t.completion_scope = 'account')
               FROM games g
              ORDER BY g.id",
        )
        .map_err(|e| format!("开工就绪度查询失败：{e}"))?;
    let rows = st
        .query_map([cycle], |r| {
            let accounts: i64 = r.get(3)?;
            let characters: i64 = r.get(4)?;
            let matrix_templates: i64 = r.get(5)?;
            let account_templates: i64 = r.get(6)?;
            let via_matrix = characters > 0 && matrix_templates > 0;
            let via_account = accounts > 0 && account_templates > 0;
            let workable = via_matrix || via_account;
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                accounts,
                characters,
                matrix_templates,
                account_templates,
                workable,
            ))
        })
        .map_err(|e| format!("开工就绪度读取失败：{e}"))?;
    let mut out = Vec::new();
    for r in rows {
        let (game_id, code, name_cn, accounts, characters, matrix_templates, account_templates, workable) =
            r.map_err(|e| format!("开工就绪度读取失败：{e}"))?;
        let blocked_reason = if workable {
            None
        } else {
            Some(blocked_reason(
                &name_cn,
                accounts,
                characters,
                matrix_templates,
                account_templates,
            ))
        };
        out.push(GameReadiness {
            game_id,
            code,
            name_cn,
            accounts,
            characters,
            matrix_templates,
            account_templates,
            workable,
            blocked_reason,
        });
    }
    Ok(out)
}

/// 把「为什么这一页没东西」说成人能执行的下一步。
///
/// ★ 排序是有意义的：先说**缺的那一样**，不要一上来就说"请检查数据"。
fn blocked_reason(
    name_cn: &str,
    _accounts: i64,
    characters: i64,
    matrix_templates: i64,
    account_templates: i64,
) -> String {
    if characters == 0 && matrix_templates == 0 {
        format!(
            "「{name_cn}」在这一周期既没有角色、也没有任务模板 —— \
             这一页现在一个格子都画不出来"
        )
    } else if characters == 0 {
        format!(
            "「{name_cn}」有 {matrix_templates} 条本周期任务，但角色名录里 **0 个角色**：\
             打卡矩阵的一行就是一个角色，没有角色就没有行"
        )
    } else if matrix_templates == 0 && account_templates == 0 {
        format!(
            "「{name_cn}」有 {characters} 个角色，但这一周期没有任何未归档的任务模板"
        )
    } else {
        format!(
            "「{name_cn}」在这一周期只有账号级任务，而账号列表为空 —— 没有承担者"
        )
    }
}

/// ★ 选游戏用的策略（**纯函数**，不碰数据库，好被测）。
///
/// - 用户当前选的那款**能开工** → 原样保留他的选择（不许为了"更合理"擅自换掉用户选的东西）；
/// - 否则挑第一款能开工的（按 `scan()` 给出的顺序，即 `games.id` 顺序）；
/// - 全都开工不了 → `None`，让前端保持原样并如实说明，**不许退回去挑 id=1**
///   （挑一个同样打不了卡的游戏，等于什么都没做且不告诉用户）。
pub fn pick_workable(list: &[GameReadiness], current: Option<i64>) -> Option<i64> {
    if let Some(cur) = current {
        if list.iter().any(|r| r.game_id == cur && r.workable) {
            return Some(cur);
        }
    }
    list.iter().find(|r| r.workable).map(|r| r.game_id)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mem() -> Connection {
        let c = Connection::open_in_memory().unwrap();
        crate::data::migrate::run(&c).expect("迁移失败");
        c
    }

    /// 造一款游戏：`accounts` 个账号、每个账号 `chars_per_account` 个角色、
    /// `matrix` 条本周期角色级模板、`acct` 条本周期账号级模板。
    ///
    /// ★ 注意：`migrate::run()` 已经 seed 了 14 款真实游戏（诛仙世界就有 18 个角色），
    ///   它们**大部分是可开工的**。所以凡是要测 `pick_workable` 的用例，
    ///   必须先用 `mine()` 把范围缩到本测试自己造的那几款，
    ///   否则"第一款可开工的"永远是种子里的 zsx，断言等于在测种子而不是在测策略。
    fn make_game(
        c: &Connection,
        code: &str,
        accounts: i64,
        chars_per_account: i64,
        matrix: i64,
        acct: i64,
    ) -> i64 {
        // ⚠️ 手写 INSERT 前先看清 NOT NULL：`games` 除了主键还要 uuid/code/created_at/updated_at，
        //    少一个就整段回滚（报错还看不出是种子/夹具写错）。
        let gid: i64 = c
            .query_row(
                "INSERT INTO games (uuid, code, name_cn, created_at, updated_at)
                 VALUES (?1, ?2, ?3, 0, 0) RETURNING id",
                rusqlite::params![format!("ut-4494-{code}"), code, format!("测试-{code}")],
                |r| r.get(0),
            )
            .unwrap();
        let mut aids = Vec::new();
        for i in 0..accounts {
            let aid: i64 = c
                .query_row(
                    "INSERT INTO accounts (uuid, game_id, label, status, created_at, updated_at)
                     VALUES (?1, ?2, ?3, 'active', 0, 0) RETURNING id",
                    rusqlite::params![format!("ut-a-{code}-{i}"), gid, format!("账号-{code}-{i}")],
                    |r| r.get(0),
                )
                .unwrap();
            for j in 0..chars_per_account {
                c.execute(
                    "INSERT INTO characters (uuid, account_id, name, created_at, updated_at)
                     VALUES (?1, ?2, ?3, 0, 0)",
                    rusqlite::params![
                        format!("ut-c-{code}-{i}-{j}"),
                        aid,
                        format!("角色-{code}-{i}-{j}")
                    ],
                )
                .unwrap();
            }
            aids.push(aid);
        }
        for k in 0..matrix {
            c.execute(
                "INSERT INTO task_templates
                   (uuid, game_id, task_code, name, cycle, is_official_task, version_locked,
                    completion_scope, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, 'daily', 0, 0, 'character', 0, 0)",
                rusqlite::params![
                    format!("ut-tt-m-{code}-{k}"),
                    gid,
                    format!("ut-m-{code}-{k}"),
                    format!("日常-{code}-{k}")
                ],
            )
            .unwrap();
        }
        for k in 0..acct {
            c.execute(
                "INSERT INTO task_templates
                   (uuid, game_id, task_code, name, cycle, is_official_task, version_locked,
                    completion_scope, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, 'daily', 0, 0, 'account', 0, 0)",
                rusqlite::params![
                    format!("ut-tt-x-{code}-{k}"),
                    gid,
                    format!("ut-x-{code}-{k}"),
                    format!("签到-{code}-{k}")
                ],
            )
            .unwrap();
        }
        gid
    }

    fn one(list: &[GameReadiness], gid: i64) -> GameReadiness {
        list.iter().find(|r| r.game_id == gid).unwrap().clone()
    }

    /// 只留下本测试自己造的游戏（名字以「测试-」开头），把种子里的 14 款排除掉。
    fn mine(list: &[GameReadiness]) -> Vec<GameReadiness> {
        list.iter()
            .filter(|r| r.name_cn.starts_with("测试-"))
            .cloned()
            .collect()
    }

    #[test]
    fn 有账号有任务但没有角色时不算可开工且要说清缺的是角色() {
        let c = mem();
        let gid = make_game(&c, "nochr", 6, 0, 3, 0);
        let list = scan(&c, "daily").unwrap();
        let r = one(&list, gid);
        assert_eq!(r.accounts, 6, "账号数必须是真的 6");
        assert_eq!(r.characters, 0, "角色数必须是真的 0");
        assert_eq!(r.matrix_templates, 3, "本周期模板数必须是真的 3");
        assert!(!r.workable, "0 个角色 = 矩阵 0 行，不许算可开工");
        let why = r.blocked_reason.unwrap_or_default();
        assert!(
            why.contains("角色"),
            "原因必须点明缺的是「角色」，用户才知道该去哪加：{why}"
        );
        // ★ 反向断言：不许把"缺角色"说成"缺任务" —— 说反会让用户白建一遍模板
        assert!(
            !why.contains("这一周期既没有角色、也没有任务模板"),
            "模板是有的（3 条），不许说成两样都缺：{why}"
        );
    }

    #[test]
    fn 有角色有本周期任务才算可开工() {
        let c = mem();
        let gid = make_game(&c, "ok", 2, 4, 3, 0);
        let list = scan(&c, "daily").unwrap();
        let r = one(&list, gid);
        assert!(r.workable, "2 个角色 × 3 条本周期任务 = 矩阵有内容");
        assert!(r.blocked_reason.is_none(), "可开工时不给原因");
        assert_eq!(r.characters, 8, "2 个账号 × 每个账号 4 个角色 = 8");
        assert_eq!(r.matrix_templates, 3);
    }

    #[test]
    fn 只有账号级任务时走账号通路也算可开工() {
        let c = mem();
        // 0 个角色、1 个账号、1 条账号级任务 → 矩阵仍为空，但账号级区块有东西可点
        let gid = make_game(&c, "acctonly", 1, 0, 0, 1);
        let list = scan(&c, "daily").unwrap();
        let r = one(&list, gid);
        assert!(r.workable, "有账号 + 有账号级任务 = 账号级区块可点");
    }

    #[test]
    fn 周期必须参与判定_站错周期不算可开工() {
        let c = mem();
        let gid = make_game(&c, "cyc", 2, 2, 3, 0);
        assert!(one(&scan(&c, "daily").unwrap(), gid).workable);
        let w = one(&scan(&c, "weekly").unwrap(), gid);
        assert!(
            !w.workable,
            "daily 的模板不该让 weekly 页算可开工 —— 站错周期也是没有东西点了"
        );
        assert_eq!(w.matrix_templates, 0);
    }

    #[test]
    fn 周期拼错必须报错而不是静默返回空() {
        let c = mem();
        let e = scan(&c, "dayly").unwrap_err();
        assert!(e.contains("dayly"), "报错要把拼错的值回给用户：{e}");
    }

    #[test]
    fn 归档过的模板不算数() {
        let c = mem();
        let gid = make_game(&c, "arch", 2, 2, 2, 0);
        assert!(one(&scan(&c, "daily").unwrap(), gid).workable);
        c.execute("UPDATE task_templates SET archived_at = 1 WHERE game_id = ?1", [gid])
            .unwrap();
        let r = one(&scan(&c, "daily").unwrap(), gid);
        assert_eq!(r.matrix_templates, 0, "归档了的模板不该出现在矩阵里");
        assert!(!r.workable);
    }

    #[test]
    fn 挑游戏时保留用户已经能用的选择() {
        let c = mem();
        let a = make_game(&c, "pick-a", 1, 1, 1, 0);
        let b = make_game(&c, "pick-b", 1, 1, 1, 0);
        let list = mine(&scan(&c, "daily").unwrap());
        // 用户选了 b（也能开工）→ 不许被换成排在前面的 a
        assert_eq!(pick_workable(&list, Some(b)), Some(b));
        assert!(one(&list, a).workable);
        assert_eq!(
            pick_workable(&list, Some(a)),
            Some(a),
            "a 也能开工，不该被换掉"
        );
    }

    #[test]
    fn 当前选的不能开工时换到第一款能开工的() {
        let c = mem();
        let bad = make_game(&c, "pick-bad", 3, 0, 3, 0);
        let good = make_game(&c, "pick-good", 1, 2, 2, 0);
        let list = mine(&scan(&c, "daily").unwrap());
        assert!(!one(&list, bad).workable);
        assert_eq!(pick_workable(&list, Some(bad)), Some(good));
        assert_eq!(pick_workable(&list, None), Some(good), "没存偏好时同样挑第一款");
    }

    #[test]
    fn 全都开工不了时返回None而不是挑第一个() {
        let c = mem();
        let a = make_game(&c, "dead-a", 0, 0, 2, 0);
        let b = make_game(&c, "dead-b", 0, 0, 0, 2);
        let list = mine(&scan(&c, "daily").unwrap());
        assert!(!one(&list, a).workable && !one(&list, b).workable);
        assert_eq!(
            pick_workable(&list, Some(a)),
            None,
            "没有一款能开工就必须如实返回 None —— 挑一个同样空的 = 没说"
        );
    }

    /// 真实库副本上的观察（带 `BRICKDECK_REAL_DB` 才跑）。
    /// ★ 只打印不断言：用户数据随时会变，把某款游戏写死进断言迟早自己变红。
    #[test]
    fn 实机_真库每款游戏的开工就绪度() {
        let Ok(src) = std::env::var("BRICKDECK_REAL_DB") else {
            return;
        };
        if !std::path::Path::new(&src).exists() {
            return;
        }
        let c = rusqlite::Connection::open_with_flags(
            &src,
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
        )
        .unwrap();
        let list = scan(&c, "daily").unwrap();
        let ok = list.iter().filter(|r| r.workable).count();
        eprintln!("[实机] 共 {} 款游戏，其中可开工 {} 款", list.len(), ok);
        for r in &list {
            eprintln!(
                "[实机] {:<8} 角色={:<3} 账号={:<3} 矩阵列={:<3} 账号级={:<3} 可开工={}",
                r.code, r.characters, r.accounts, r.matrix_templates, r.account_templates, r.workable
            );
        }
        if let Some(p) = pick_workable(&list, Some(2)) {
            eprintln!("[实机] 默认值 2 不可开工时会换成 id={p}");
        } else {
            eprintln!("[实机] 默认值 2 可开工，保持不变");
        }
    }
}
