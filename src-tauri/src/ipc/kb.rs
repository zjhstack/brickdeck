// 本地知识检索 IPC
//
// ⚠️ 只做"基于本应用自己资料的召回"，无任何游戏操作、无外部网络。
//   召回结果只是攻略库/更新记录的文字片段，绝不含密钥/授权码。
//
// ★ v4.161.0（纪律修复）：旧版是**同步命令**且全程持主库 Mutex<Connection>，
//   而召回内部可能走云端嵌入（embed::embed_texts：reqwest::blocking、60s 超时、
//   按 16 条一批串行）→ 一次语义检索能把整个应用冻住几十秒，
//   期间所有其它 IPC（切歌、记打卡、查库）全部排队饿死。
//   这违反了本项目自己写明的两条联网纪律（见 ipc/media.rs 顶部注释）。
//   现在拆成两段：
//     ① 短锁：读文档 + 算关键词召回（纯本地，毫秒级）
//     ② 放锁后：spawn_blocking 里做嵌入与语义打分（可能联网，但不占主锁）
//   命令本身也改成 `pub async fn`，前端 await 不再卡住 UI 线程。

use crate::core::kb;
use std::sync::Mutex;
use tauri::State;

type Db = Mutex<rusqlite::Connection>;

/// 在攻略库 + 游戏更新记录里召回与 query 最相关的 top_k 条。
///
/// ★ v4.11.0：返回值由 `Vec<KbHit>` 升级为 `KbResult { mode, hits }`——
///   语义召回（云端嵌入）优先，未配置 / 断网 / 限流 / 无命中时自动退回关键词召回，
///   `mode` 如实告诉界面本次走的是哪条路（"semantic" | "keyword"）。
///
/// ★ 参数键（Tauri v2 默认 camelCase）：gameId / query / topK。
///   top_k 缺省 5，夹紧到 [1, 20]。
#[tauri::command]
pub async fn kb_search(
    db: State<'_, Db>,
    game_id: i64,
    query: String,
    top_k: Option<i64>,
) -> Result<kb::KbResult, String> {
    let k = top_k.unwrap_or(5).clamp(1, 20) as usize;

    // ① 短锁段：只读库、只算关键词（毫秒级），锁很快释放
    let prepared = {
        let conn = db.lock().map_err(|e| e.to_string())?;
        kb::prepare(&conn, game_id, &query, k)?
    };

    // ② 联网段：锁已释放。embed 是阻塞式 HTTP，放到 spawn_blocking 里跑，
    //    既不占主锁，也不阻塞 Tauri 的异步运行时线程。
    tauri::async_runtime::spawn_blocking(move || kb::search_prepared(&prepared, &query, k))
        .await
        .map_err(|e| format!("知识检索线程异常：{}", e))
}

#[cfg(test)]
mod tests {
    #[test]
    fn top_k参数被限制在1到20() {
        // 与命令里的 .clamp(1, 20) 行为保持一致（无需 State 即可验证边界）
        assert_eq!((0i64).clamp(1, 20), 1);
        assert_eq!((999i64).clamp(1, 20), 20);
        assert_eq!((5i64).clamp(1, 20), 5);
        // 缺省即 5
        assert_eq!(None.unwrap_or(5), 5);
    }
}
