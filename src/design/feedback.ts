// v4.137.0 · 统一「失败反馈」与「安全下载」
//
// ★ 为什么补这个模块（对应本轮修订第二类：异常输入 / 边界 / 失败反馈）：
//   ① 同一个异常，在备份面板里是 `${e}`、在画廊里是 `e instanceof Error ? ...`、
//      在音乐里又是 `String(e)` —— 用户看到的报错详略不一，有的甚至是 `[object Object]`。
//   ② 四处「导出文件」都在 `a.click()` 后**同步** `URL.revokeObjectURL`：
//      WebView2 是异步接管 blob 下载的，URL 被提前撤销时文件根本不落盘，
//      界面却照样弹「导出成功」—— 典型的静默失败。音乐面板 v4.130.0 已单独修过，
//      这里把正确口径抽成全应用共用的一份，避免再出现第二处、第三处。
//
// ★ 刻意保持零依赖：不引入新库、不改任何技术选型，纯浏览器标准 API。

/** 把任意 IPC / JS 异常转成人能读的一句话；绝不返回 "[object Object]"。 */
export function errText(e: unknown): string {
  if (e === null || e === undefined) return '未知错误（没有返回原因）';
  if (typeof e === 'string') return e.trim() || '未知错误（原因为空）';
  if (e instanceof Error) return e.message || e.name;
  if (typeof e === 'object') {
    try {
      const s = JSON.stringify(e);
      if (s && s !== '{}' && s !== 'null') return s;
    } catch { /* 循环引用等：退回 String */ }
  }
  return String(e);
}

/**
 * 触发一次本地文件下载，并**延后**释放 ObjectURL。
 * 同步 revoke 会让 WebView2 在下载真正开始前失去 blob，表现为「提示成功但没有文件」。
 */
export function downloadBlob(blob: Blob, filename: string): void {
  const url = URL.createObjectURL(blob);
  const a = document.createElement('a');
  a.href = url;
  a.download = filename;
  document.body.appendChild(a);
  a.click();
  a.remove();
  window.setTimeout(() => URL.revokeObjectURL(url), 10_000);
}

/** 把「可重试的失败」说清楚，避免面板把加载失败伪装成「没有内容」。 */
export function failHint(scope: string, e: unknown, retry = '请稍后重试'): string {
  return `${scope}失败：${errText(e)}（${retry}）`;
}
