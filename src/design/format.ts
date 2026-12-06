// ★ v4.137.0：全站体积格式统一
//
// 此前 BackupPanel / BundlePanel / CacheCleanPanel 各有一套 fmtSize：
// 同一个 3.2 MB 一会儿显示「3.2 MB」、一会儿「3.20 MB」；超过 1 GB
// 一会儿「1.00 GB」、一会儿「1024.0 MB」。数字与单位空格也不统一。
// 本函数是唯一口径；三个面板保留原函数名，函数体改为一行委托（加性改动）。

const UNITS = ['B', 'KB', 'MB', 'GB', 'TB'] as const;

/** 非有限数 / 负数一律按 0 B 处理，不抛错也不显示 NaN。 */
export function formatBytes(input: number): string {
  const n = typeof input === 'number' && Number.isFinite(input) ? Math.max(0, input) : 0;
  let v = n;
  let i = 0;
  while (v >= 1024 && i < UNITS.length - 1) {
    v /= 1024;
    i += 1;
  }
  const digits = i === 0 ? 0 : i <= 2 ? 1 : 2;
  return `${v.toFixed(digits)} ${UNITS[i]}`;
}
