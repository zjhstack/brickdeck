//! 首次数据引导的 IPC 层（★ v4.51.0）
//!
//! 两条命令：
//!   - `quickstart_plan`     只读，算出「现在能记哪一条、为什么推荐它」
//!   - `quickstart_record`   写入，但**只写用户自己填的数**
//!
//! 判断全在 `core::quickstart`（可单测），这里只搬结果。

use rusqlite::Connection;
use std::sync::Mutex;
use tauri::State;

use crate::core::quickstart::{self, FirstRecord, FirstRecordResult, QuickStartPlan};

type Db = Mutex<Connection>;

/// 算出一次引导建议（只读，不写任何东西）。
#[tauri::command]
pub fn quickstart_plan(db: State<Db>, cycle: String) -> Result<QuickStartPlan, String> {
    let guard = db.lock().map_err(|e| format!("数据库连接锁失败：{e}"))?;
    quickstart::plan(&guard, &cycle)
}

/// 记下第一笔的返回（含**现算**的解锁清单）。
#[derive(serde::Serialize)]
pub struct RecordOutcome {
    #[serde(flatten)]
    pub base: FirstRecordResult,
    /// 只含「这次记完之后真的变可用」的域。
    /// ★ 现算的前后差集，不是写死的宣传语 —— 说多说少都不许。
    pub newly_unlocked: Vec<String>,
}

/// 记下第一笔。
///
/// ★ 落库前取一次「已就绪功能域」快照，落库后再取一次做差：
///   解锁清单必须是**现算的事实**，不能提前写死一句「恭喜点亮 N 项」。
#[tauri::command]
pub fn quickstart_record(db: State<Db>, req: FirstRecord) -> Result<RecordOutcome, String> {
    let guard = db.lock().map_err(|e| format!("数据库连接锁失败：{e}"))?;
    let before = quickstart::ready_domains(&guard);
    let base = quickstart::record_first(&guard, req)?;
    let after = quickstart::ready_domains(&guard);
    Ok(RecordOutcome {
        newly_unlocked: quickstart::unlocked_between(&before, &after),
        base,
    })
}