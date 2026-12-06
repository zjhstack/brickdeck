// 联网抓取 IPC（v4.21.0 联网 RAG 的"联网"半边）
//
// ⚠️ 只读：只对这些网址发不带凭据的 GET，取回网页文本。
//   本机/内网地址一律拒绝（SSRF 防护见 core::web）。
//   结果只含网页正文，绝不含本应用任何密钥/授权码。

use crate::core::web;

/// 批量抓取若干网址的正文（供 AI 当联网资料）。
///
/// ★ 参数键（Tauri v2 默认 camelCase）：urls。
///   上限由 core::web::MAX_PAGES 决定（去重后最多 4 页）；
///   非法/内网地址不会发请求，直接以 ok=false + 原因返回，界面如实展示。
#[tauri::command]
pub async fn web_fetch(urls: Vec<String>) -> Result<Vec<web::WebPage>, String> {
    tauri::async_runtime::spawn_blocking(move || web::fetch_many(&urls, web::MAX_PAGES))
        .await
        .map_err(|e| format!("联网抓取线程异常: {}", e))
}

#[cfg(test)]
mod tests {
    use crate::core::web;

    #[test]
    fn 上限常量为正且与界面提示一致() {
        assert_eq!(web::MAX_PAGES, 4);
        assert!(web::MAX_PAGES > 0);
    }

    #[test]
    fn 拒绝内网地址时不发请求只返回原因() {
        let pages = web::fetch_many(&["http://127.0.0.1:3000/v1".to_string()], web::MAX_PAGES);
        assert_eq!(pages.len(), 1);
        assert!(!pages[0].ok);
        assert!(!pages[0].error.is_empty());
    }
}
