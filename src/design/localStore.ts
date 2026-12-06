// 本地键值持久化（localStorage 薄封装）
//
// ★ 为什么单独抽一个文件：
//   本仓库已经有两处各写各的 localStorage 读写（design/prefs.ts、MusicPlayerPanel），
//   每处都要重复 try/catch + JSON.parse + 版本校验的样板。抽出来之后
//   「读失败回落默认值」「写失败静默忽略」这两个策略只写一次。
//
// ★ 沿用 prefs.ts 定下的两条纪律：
//   1. **读取一律容错** —— localStorage 可能被禁用、被清空、残留旧版本的值，
//      任何异常都回落默认值，**绝不让本地存储导致应用打不开**。
//   2. **写失败静默** —— 存不下只是丢偏好/丢歌单，不影响主功能，
//      不弹错吓唬用户（真正的失败反馈由调用方按场景决定要不要提示）。

/**
 * 读取一个 JSON 值。
 *
 * @param key 存储键（带版本后缀，例如 `brickdeck.music.v1`）
 * @param def 读不到 / 解析失败 / 校验失败时的回落值
 * @param validate 把 unknown 收敛成 T；返回 null 表示「这份数据不认识，当没有」
 */
export function readLocal<T>(key: string, def: T, validate: (o: unknown) => T | null): T {
  try {
    const raw = localStorage.getItem(key);
    if (!raw) return def;
    const parsed: unknown = JSON.parse(raw);
    const v = validate(parsed);
    return v === null ? def : v;
  } catch {
    return def;
  }
}

/** 写入一个 JSON 值。写失败静默忽略（理由见文件头第 2 条）。 */
export function writeLocal(key: string, value: unknown): void {
  try {
    localStorage.setItem(key, JSON.stringify(value));
  } catch {
    // 配额满 / 隐私模式 / 被禁用 —— 都只是存不下，不是功能坏了
  }
}
