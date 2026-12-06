// T-UI-26 IPC：开工就绪度（★ v4.49.4）
//
// 只读查询，不写任何东西。
//
// ★ 为什么要有这个命令：
//   `Prefs.gameId` 的默认值是 2，而真库里 id=2（DNF）是「6 个账号、0 个角色」——
//   打卡矩阵的一行就是一个角色，所以它落地的那页**一个格子都没有**，且不报错。
//   前端没有能力判这件事（它不知道角色数），于是需要一个把事实算出来的接口。
//
// ★ 「挑哪一款」的策略放在 `core::readiness::pick_workable`（纯函数、有单测），
//   这里只负责把事实原样搬出去 —— 判断与传输分开，判断才可测。
//
// ★ 返回值必须带上**两款游戏**（当前 + 建议）：
//   只回一个 id 的话，前端说不出"为什么换"，而"悄悄换了游戏"本身就是另一种界面在说谎。

use rusqlite::Connection;
use std::sync::Mutex;
use tauri::State;

use crate::core::readiness::{self, GameReadiness};
use serde::Serialize;

type Db = Mutex<Connection>;

/// 启动该选哪一款游戏的**完整答复**
#[derive(Debug, Clone, Serialize)]
pub struct StartupPick {
    /// 建议使用的游戏 id。`None` = 一款都开工不了（此时前端保持原样并如实说明）。
    pub game_id: Option<i64>,
    /// 是否建议**换掉**当前选择（false = 你现在选的就能用，别动）
    pub switched: bool,
    /// 当前选中的那款（不存在时为 None）
    pub current: Option<GameReadiness>,
    /// 建议换去的那款（仅 `switched=true` 时有值）
    pub suggested: Option<GameReadiness>,
}

#[tauri::command]
pub fn pick_startup_game(
    db: State<Db>,
    cycle: String,
    current: Option<i64>,
) -> Result<StartupPick, String> {
    let conn = db.lock().map_err(|e| e.to_string())?;
    let list = readiness::scan(&conn, &cycle)?;
    let cur = current
        .and_then(|id| list.iter().find(|r| r.game_id == id).cloned());
    let picked = readiness::pick_workable(&list, current);
    let switched = match (current, picked) {
        // 用户没存偏好：这是"选一个默认值"，不是"改掉用户的东西"
        (None, Some(_)) => false,
        (Some(c), Some(p)) => c != p,
        (_, None) => false,
    };
    let suggested = if switched {
        picked.and_then(|id| list.into_iter().find(|r| r.game_id == id))
    } else {
        None
    };
    Ok(StartupPick {
        game_id: picked,
        switched,
        current: cur,
        suggested,
    })
}
