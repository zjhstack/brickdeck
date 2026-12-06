// ★ v4.137.0：全站统一输入校验（此前各面板各写一套，口径互相矛盾）
//
// 为什么要有这一层：`QuickAdd` 用 parseFloat 把 'abc' 变成 NaN 直接写库、
// `DetectPanel` 让 0 宽高进抓屏、`BackupPanel` 把纯空格目录当成有效路径。
// 本模块只做纯校验：不发命令、不改数据、不吞错误；非法输入一律拦下并说清是哪一格。

export type Check<T> = { ok: true; value: T } | { ok: false; reason: string };

/** 空白串（含全角空格等 Unicode 空白）一律视为「没填」。 */
export const isBlank = (s: string | null | undefined): boolean =>
  !s || s.trim().length === 0;

/** 有限数 + 闭区间。NaN / Infinity / '12abc' / 越界全拒绝，绝不静默回落。 */
export function finiteIn(raw: string, min: number, max: number, label: string): Check<number> {
  const s = (raw ?? '').trim();
  if (!s) return { ok: false, reason: `${label}不能为空` };
  const n = Number(s);
  if (!Number.isFinite(n)) return { ok: false, reason: `${label}必须是数字（收到「${s}」）` };
  if (n < min || n > max) return { ok: false, reason: `${label}必须在 ${min} ~ ${max} 之间` };
  return { ok: true, value: n };
}

/** 整数 + 闭区间，复用 finiteIn 的同一套口径。 */
export function intIn(raw: string, min: number, max: number, label: string): Check<number> {
  const r = finiteIn(raw, min, max, label);
  if (!r.ok) return r;
  if (!Number.isInteger(r.value)) return { ok: false, reason: `${label}必须是整数` };
  return r;
}

/** 资源 id / 文件名片段：只允许 ASCII 字母数字 _ -，杜绝 `..` 与路径分隔符穿越。 */
export function safeId(id: string, maxLen = 128): Check<string> {
  const s = (id ?? '').trim();
  if (!s) return { ok: false, reason: '标识不能为空' };
  if (s.length > maxLen) return { ok: false, reason: `标识过长（最多 ${maxLen} 字符）` };
  if (!/^[A-Za-z0-9_-]+$/.test(s)) {
    return { ok: false, reason: '标识只能含字母、数字、下划线与连字符' };
  }
  return { ok: true, value: s };
}

/** 只接受能解析的 http/https 地址。 */
export function httpUrl(raw: string): Check<string> {
  const s = (raw ?? '').trim();
  if (!/^https?:\/\//i.test(s)) return { ok: false, reason: '只支持 http/https 网络地址' };
  try { new URL(s); } catch { return { ok: false, reason: '地址格式不正确' }; }
  return { ok: true, value: s };
}

/** 枚举白名单：非法值必须报错，不许静默走 else 分支。 */
export function oneOf<T extends string>(v: string, allowed: readonly T[], label: string): Check<T> {
  if (!allowed.includes(v as T)) {
    return { ok: false, reason: `${label}只支持 ${allowed.join(' / ')}（收到「${v}」）` };
  }
  return { ok: true, value: v as T };
}
