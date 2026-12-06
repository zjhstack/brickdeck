// Phase 0 IPC：暴露调度器状态（只读，绝无操作类命令）
//
// ★ 只提供一个查询命令 scheduler_status，返回下次评估倒计时与累计触发数。
//   提醒的"发射"完全由后台线程自动完成，前端无需、也不应主动触发。

use std::sync::Arc;

use tauri::State;

use crate::core::scheduler::{self, Scheduler, SchedulerStatus};

#[tauri::command]
pub fn scheduler_status(s: State<'_, Arc<Scheduler>>) -> Result<SchedulerStatus, String> {
    Ok(scheduler::Scheduler::status(&s))
}
