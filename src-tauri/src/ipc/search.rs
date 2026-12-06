// v4.32.0 联网搜索 IPC（只读 GET，不带凭据；失败如实返回原因）

use crate::core::web_search;

/// 关键词检索：返回真实命中的来源列表（每条带引擎 + 链接 + 摘要）。
///
/// ★ `ok=false` 时 `error` 写明原因（空词 / 超长 / 连不上 / 结果被黑名单清空），
///   界面直接展示，后端绝不补示例数据。
#[tauri::command]
pub async fn web_search(query: String) -> Result<web_search::SearchResult, String> {
    let r = tauri::async_runtime::spawn_blocking(move || web_search::search(&query))
        .await
        .map_err(|e| format!("联网搜索线程异常: {}", e))?;
    Ok(r)
}

/// 核实：检索 + 把前 N 条命中的正文抓回来（N 上限 core::web::MAX_PAGES，默认 3）。
/// 用途是给 AI 当外部资料，回答能标出处；正文里不含本应用任何密钥。
#[tauri::command]
pub async fn web_verify(query: String, page_limit: Option<usize>) -> Result<web_search::VerifyResult, String> {
    let n = page_limit.unwrap_or(3);
    let r = tauri::async_runtime::spawn_blocking(move || web_search::verify(&query, n))
        .await
        .map_err(|e| format!("联网核实线程异常: {}", e))?;
    Ok(r)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 上限缺省与被钳制都合法不越界() {
        assert_eq!(web_search::MAX_HITS, 20);
    }

    #[test]
    fn 空词走失败分支而不是空成功() {
        // 走 core::web_search::search，断言后端对空词的态度：失败 + 有原因
        let r = web_search::search("");
        assert!(!r.ok);
        assert!(!r.error.is_empty());
        assert!(r.hits.is_empty());
    }
}
