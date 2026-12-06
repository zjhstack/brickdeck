// 启动防呆：别让用户"重启之后还是同一个坏界面"
//
// ★ 为什么需要它（v4.3.1 真实事故）：
//   项目把「上次所在的页签」存在 localStorage（`brickdeck.prefs.v1`），启动时原样恢复。
//   只要某个页签会崩，用户就会陷入：
//     启动 → 自动进那个页签 → 崩 → 重启 → 又进那个页签 → 又崩……
//   用户的原话是「关闭重启后仍直接进入同一异常界面」——**光修崩溃还不够，
//   必须让软件自己从"上次栽过的坑"里爬出来**。
//
// 两个机制互补，覆盖两类失败：
//   ① `lastCrash`：页签渲染抛错被 ErrorBoundary 接住 → 记住是哪个页签崩的；
//      下次启动**不再恢复**那个页签。适用于"页面自己崩了"。
//   ② `boot.ok`：启动时先写 `{at, ok:false}`，等界面真正挂载完再改写 `ok:true`。
//      下次启动若读到 `ok:false`，说明上次启动**连挂载都没走完**
//      （进程被杀 / WebView 卡死 / 原生弹窗冻结）→ 一律降级到总览页。
//      适用于"连 ErrorBoundary 都来不及触发"的情形。
//
// ⚠️ 这里**只碰界面状态**（localStorage），绝不碰数据库：
//   用户的账本、打卡记录不是"缓存"，任何时候都不该被自动清理。

const LS_PREFS = 'brickdeck.prefs.v1';
const LS_CRASH = 'brickdeck.lastCrash';
const LS_BOOT = 'brickdeck.boot';

/** 崩溃记录多久算"新鲜"。太老的不该继续影响启动（用户可能早就升级/修好了）。 */
const CRASH_TTL_MS = 7 * 24 * 60 * 60 * 1000;

export interface CrashRecord {
  tab: string;
  message: string;
  at: number;
}

export interface BootRecord {
  at: number;
  ok: boolean;
}

function readJson<T>(key: string): T | null {
  try {
    const raw = localStorage.getItem(key);
    if (!raw) return null;
    const o = JSON.parse(raw) as T;
    return o && typeof o === 'object' ? o : null;
  } catch {
    // 坏掉的记录不该挡住启动
    return null;
  }
}

function writeJson(key: string, v: unknown) {
  try {
    localStorage.setItem(key, JSON.stringify(v));
  } catch {
    /* 隐私模式/配额满：记不住就算了，不能因此挡住界面 */
  }
}

/** 记录一次页签崩溃（由 ErrorBoundary 调用） */
export function recordCrash(tab: string, err: unknown) {
  const message = err instanceof Error ? err.message : String(err);
  writeJson(LS_CRASH, { tab, message, at: Date.now() } satisfies CrashRecord);
}

export function readCrash(): CrashRecord | null {
  const c = readJson<CrashRecord>(LS_CRASH);
  if (!c || typeof c.tab !== 'string' || typeof c.at !== 'number') return null;
  if (Date.now() - c.at > CRASH_TTL_MS) return null;
  return c;
}

export function clearCrash() {
  try {
    localStorage.removeItem(LS_CRASH);
  } catch {
    /* 同上 */
  }
}

/** 每次启动先落一个"未完成"标记 */
export function markBootStart() {
  writeJson(LS_BOOT, { at: Date.now(), ok: false } satisfies BootRecord);
}

/** 界面挂载完成后调用 */
export function markBootOk() {
  const prev = readJson<BootRecord>(LS_BOOT);
  writeJson(LS_BOOT, { at: prev?.at ?? Date.now(), ok: true } satisfies BootRecord);
}

/**
 * 上一次启动是否**没能走到挂载完成**。
 * 用于判断"上次是不是卡死/被杀"，而不是"上次页签崩了"。
 */
export function lastBootFailed(): boolean {
  const b = readJson<BootRecord>(LS_BOOT);
  return !!b && b.ok === false;
}

/**
 * 决定本次启动该进哪个页签。
 *
 * @param wanted 偏好里记的页签
 * @param allowed 合法页签集合（防止旧版本残留了已删除的页签名 → 空白页）
 * @returns 实际要进的页签 + 需要告知用户的降级原因（null = 没降级）
 */
export function resolveStartTab(
  wanted: string | undefined,
  allowed: readonly string[],
): { tab: string; downgraded: string | null } {
  const fallback = 'overview';

  if (!wanted) return { tab: fallback, downgraded: null };

  if (!allowed.includes(wanted)) {
    return {
      tab: fallback,
      downgraded: `上次的页签「${wanted}」在当前版本已不存在，已回到今日总览。`,
    };
  }

  if (lastBootFailed()) {
    // 上次连挂载都没走完 → 很可能是原生弹窗/卡死，页签偏好不再可信
    return {
      tab: fallback,
      downgraded: '上次启动未正常完成（疑似卡死或被强制关闭），已回到今日总览。',
    };
  }

  const crash = readCrash();
  if (crash && crash.tab === wanted) {
    return {
      tab: fallback,
      downgraded: `上次在「${wanted}」页出错（${crash.message}），本次已回到今日总览；该页仍可从左侧手动打开。`,
    };
  }

  return { tab: wanted, downgraded: null };
}

/**
 * 重置界面状态：清掉页签偏好、崩溃记录、启动标记。
 *
 * ⚠️ 只清界面状态，**不动数据库**（账本/打卡记录留在原处）。
 */
export function resetUiState() {
  try {
    localStorage.removeItem(LS_PREFS);
    localStorage.removeItem(LS_CRASH);
    localStorage.removeItem(LS_BOOT);
  } catch {
    /* 同上 */
  }
}
