// 全局热键桥 —— 把 hotkeys 表里配的组合真正接上
//
// ★ 为什么要单独抽这个文件：
//   hotkeys 表（session_start / session_stop / quick_log / toggle_overlay /
//   emergency_stop）从 v2.9 就有，配置页也能改键，
//   但**从来没有任何代码去监听它们** —— 改了半天一个都不会触发。
//   这里把它们一次性接上：优先系统级全局热键（游戏在前台也能响应），
//   拿不到插件时降级成窗口内 keydown，保证功能不缺席。
//
// ★ 分发方式：
//   不在本文件里直接调业务函数（会造成循环依赖），
//   而是往 window 上抛一个 CustomEvent，谁关心谁自己监听。
//   MiniBar 关心启停，App 关心补记/紧急停止。
//
// ⚠️ 红线：本模块【只监听按键】，绝不回放、绝不向任何窗口（含游戏）发送输入。

import { invoke } from '@tauri-apps/api/core';

export type HotkeyRow = {
  action: string;
  combo: string;
  enabled: boolean;
  is_global: boolean;
  label: string;
  /** 后端 `Hotkey.description` 是 Option<String> —— 可能为 null（帮助页要判空） */
  description?: string | null;
};

export const HOTKEY_EVENT = 'brickdeck:hotkey';

/**
 * ★ v4.2.0：热键配置**变更**事件。
 *
 * 为什么必须有：`startHotkeys()` 只在 App 挂载时跑一次，把当时的组合注册给系统。
 * 用户在「设置 · 热键」里把 F1 改成 Ctrl+Alt+1 之后，
 * **系统上仍然只有 F1 有效**，而帮助页会按表显示 Ctrl+Alt+1 ——
 * 界面从此开始说谎，且要重启才能恢复。
 *
 * 所以：改键成功后必须广播这个事件，App 收到就**重新注册一遍**。
 */
export const HOTKEYS_CHANGED_EVENT = 'brickdeck:hotkeys-changed';

/** 改键成功后调用（设置页负责调用）*/
export function notifyHotkeysChanged(): void {
  window.dispatchEvent(new CustomEvent(HOTKEYS_CHANGED_EVENT));
}

/** 订阅热键配置变更；返回取消订阅函数 */
export function onHotkeysChanged(cb: () => void): () => void {
  window.addEventListener(HOTKEYS_CHANGED_EVENT, cb);
  return () => window.removeEventListener(HOTKEYS_CHANGED_EVENT, cb);
}

let globalActive = false;

/** 系统级全局热键是否已生效（生效时组件应关掉自己的 keydown 兜底，避免一次按键触发两遍） */
export function isGlobalHotkeysActive(): boolean {
  return globalActive;
}

/** 订阅热键动作；返回取消订阅函数 */
export function onHotkey(cb: (action: string) => void): () => void {
  const h = (e: Event) => {
    const d = (e as CustomEvent<{ action: string }>).detail;
    if (d?.action) cb(d.action);
  };
  window.addEventListener(HOTKEY_EVENT, h);
  return () => window.removeEventListener(HOTKEY_EVENT, h);
}

function fire(action: string) {
  window.dispatchEvent(new CustomEvent(HOTKEY_EVENT, { detail: { action } }));
}

/** "Ctrl+Shift+Q" → ["ctrl","shift","q"]，用于兜底匹配时忽略顺序 */
function parts(combo: string): string[] {
  return combo.toLowerCase().split('+').map((s) => s.trim()).filter(Boolean);
}

/**
 * 把库里的写法翻成 Tauri 插件认的写法。
 * 插件推荐 CommandOrControl（Win/Linux=Ctrl，macOS=Cmd），
 * 库里存的是 Ctrl，这里统一转换，免得换平台就失效。
 */
function toPluginCombo(combo: string): string {
  return combo
    .split('+')
    .map((s) => s.trim())
    .map((s) => (/^(ctrl|control)$/i.test(s) ? 'CommandOrControl' : s))
    .join('+');
}

/** 窗口内兜底：把一次 keydown 翻成与库里同形的组合串 */
function comboOf(e: KeyboardEvent): string {
  const out: string[] = [];
  if (e.ctrlKey || e.metaKey) out.push('Ctrl');
  if (e.shiftKey) out.push('Shift');
  if (e.altKey) out.push('Alt');
  const k = e.key.length === 1 ? e.key.toUpperCase() : e.key;
  out.push(k);
  return out.join('+');
}

function sameCombo(a: string, b: string): boolean {
  const x = [...parts(a)].sort().join('+');
  const y = [...parts(b)].sort().join('+');
  return x === y;
}

/**
 * 启动热键监听。返回 stop() —— 组件卸载时调用，务必成对。
 *
 * ★ v4.2.0：stop() 现在是 **async**，会在系统级注销**做完之后**才 resolve。
 *   原因是改键要「先注销旧的、再注册新的」，而 `unregisterAll` 与 `register`
 *   都是 IPC —— 不等注销完就注册，新键有概率被随后的 unregisterAll 一起抹掉，
 *   表现是「改完键两个都不灵」。等它，代价只有一次 IPC。
 *
 * ★ 失败一律降级，绝不抛出去打断启动：
 *   热键用不了只是不方便，不该让整个界面打不开。
 */
export async function startHotkeys(): Promise<() => Promise<void>> {
  const rows = await loadHotkeys();
  const active = (rows ?? []).filter((r) => r.enabled && r.combo);
  if (!active.length) return async () => { /* 没配热键（或读不到表），nothing to do */ };

  // combo(库写法) -> action
  const byCombo = new Map<string, string>();
  for (const r of active) byCombo.set(r.combo, r.action);

  // ── 1) 系统级全局热键 ──────────────────────────────
  try {
    const mod = await import('@tauri-apps/plugin-global-shortcut');
    const pluginCombos = active.map((r) => toPluginCombo(r.combo));
    // 插件返回的 shortcut 与注册时同形，直接用它反查 action
    const byPlugin = new Map<string, string>();
    active.forEach((r, i) => byPlugin.set(pluginCombos[i], r.action));

    await mod.register(pluginCombos, (ev: { shortcut: string; state: string }) => {
      // ★ 一次按键会来 Pressed + Released 两趟，只认按下，否则动作执行两遍
      if (ev.state !== 'Pressed') return;
      const act = byPlugin.get(ev.shortcut)
        ?? [...byPlugin.entries()].find(([c]) => sameCombo(c, ev.shortcut))?.[1];
      if (act) fire(act);
    });
    globalActive = true;
    return async () => {
      globalActive = false;
      try { await mod.unregisterAll(); } catch { /* 退出时清不干净也无妨 */ }
    };
  } catch (e) {
    console.warn('[hotkeys] 全局热键不可用，降级为窗口内快捷键：', e);
  }

  // ── 2) 窗口内兜底 ─────────────────────────────────
  const onKey = (e: KeyboardEvent) => {
    const t = e.target;
    const inField = t instanceof HTMLInputElement
      || t instanceof HTMLTextAreaElement
      || t instanceof HTMLSelectElement;
    if (inField) return;
    const cur = comboOf(e);
    for (const [combo, action] of byCombo) {
      if (sameCombo(combo, cur)) { e.preventDefault(); fire(action); return; }
    }
  };
  window.addEventListener('keydown', onKey);
  return async () => window.removeEventListener('keydown', onKey);
}


// ══════════════════════════════════════════════════════════════
// ★ v4.2.0 新增：**窗口内快捷键**的唯一真源
//
// 为什么要有这一段：本项目有**两套**快捷键，职责不同，但以前被写成了四份：
//
//   ┌ 全局热键 ── `hotkeys` 表（可在设置里改键），能穿透到游戏前台
//   │            由本文件 `startHotkeys()` 统一注册 → 抛 HOTKEY_EVENT
//   └ 窗口内快捷键 ── Ctrl+K / Ctrl+Q / `/` / `?` / Esc，只在应用窗口里生效
//                    以前：`App.tsx` 写一份判定、`ShortcutHelp.tsx` 写一份展示
//
// 后果（实测过的两个）：
//   1. 帮助页把 Ctrl+Q 列了出来，但**完全没列 F1~F4 与 Ctrl+Shift+Q** ——
//      而那五个才是能穿透到游戏前台、真正省事的；用户根本不知道它们存在。
//   2. 两处各写一份，改一处忘一处必然漂移（本项目已经因同样的原因翻过几次车）。
//
// 现在：窗口内快捷键只有**这一份**，`App.tsx` 用它判定、`ShortcutHelp` 用它展示。
//      全局热键仍然以 `hotkeys` 表为唯一真源，帮助页**动态读取**它。
//
// ★ 纪律：以后要加窗口内快捷键，只改这个数组 —— 不要再在组件里写 keydown 判断。
// ══════════════════════════════════════════════════════════════

export type WindowShortcutId = 'palette' | 'quicklog' | 'help' | 'close';

export type WindowShortcut = {
  id: WindowShortcutId;
  /** 展示用：按顺序渲染成 <kbd>，中间自动加 + */
  keys: string[];
  /** 命中判定。**必须显式排除 shift/alt** —— 否则会撞上 hotkeys 表里的组合
   *  （`emergency_stop` = Ctrl+Shift+Q 就是这么撞上 Ctrl+Q 的）。 */
  match: (e: KeyboardEvent) => boolean;
  /** true = 焦点在输入框里时不触发（`/` 与 `?` 是普通字符，必须让开） */
  needOutsideField?: boolean;
  desc: string;
  /** 帮助页的分组标题 */
  grp: string;
};

/** 只有 ctrl/meta，没有 shift/alt —— 全局热键里的组合按惯例都带 shift，这样天然错开 */
function plainMod(e: KeyboardEvent, key: string): boolean {
  return (e.ctrlKey || e.metaKey) && !e.shiftKey && !e.altKey
    && e.key.toLowerCase() === key;
}

/** 无任何修饰键的单字符键 */
function bareKey(e: KeyboardEvent, key: string): boolean {
  return !e.ctrlKey && !e.metaKey && !e.altKey && e.key === key;
}

export const WINDOW_SHORTCUTS: WindowShortcut[] = [
  {
    id: 'palette',
    keys: ['Ctrl', 'K'],
    match: (e) => plainMod(e, 'k'),
    desc: '命令面板 —— 搜索页面 / 账号 / 角色',
    grp: '窗口内',
  },
  {
    id: 'quicklog',
    keys: ['Ctrl', 'Q'],
    match: (e) => plainMod(e, 'q'),
    desc: '快速补记今日数据',
    grp: '窗口内',
  },
  {
    id: 'help',
    keys: ['?'],
    match: (e) => bareKey(e, '?'),
    needOutsideField: true,
    desc: '打开本帮助',
    grp: '窗口内',
  },
  {
    id: 'palette',
    keys: ['/'],
    match: (e) => bareKey(e, '/'),
    needOutsideField: true,
    desc: '唤起命令面板（不在输入框时）',
    grp: '窗口内',
  },
  {
    id: 'close',
    keys: ['Esc'],
    match: (e) => e.key === 'Escape',
    desc: '关闭当前浮层',
    grp: '窗口内',
  },
];

/** 焦点是否在可输入控件里（输入框 / 文本域 / 下拉框） */
export function isInField(e: KeyboardEvent): boolean {
  const t = e.target;
  return t instanceof HTMLInputElement
    || t instanceof HTMLTextAreaElement
    || t instanceof HTMLSelectElement;
}

/**
 * 取某条窗口内快捷键的**展示串**，如 `"Ctrl+K"`。
 *
 * ★ 用它，不要在组件里写 `<kbd>Ctrl+K</kbd>` —— 写死之后改了数组，
 *   按钮上印的键和实际生效的键就会不一样（本项目翻过这种车）。
 *   找不到时返回空串，调用方应当**不渲染** `<kbd>`。
 */
export function windowShortcutKeys(id: WindowShortcutId): string {
  const s = WINDOW_SHORTCUTS.find((x) => x.id === id);
  return s ? s.keys.join('+') : '';
}

/**
 * 命中就返回那一条，否则 null。**按数组顺序取第一个命中的**，
 * 所以数组里放前面的优先。
 */
export function matchWindowShortcut(e: KeyboardEvent): WindowShortcut | null {
  const inField = isInField(e);
  for (const s of WINDOW_SHORTCUTS) {
    if (s.needOutsideField && inField) continue;
    if (s.match(e)) return s;
  }
  return null;
}

/**
 * 读整张热键表。
 *
 * ★ 失败时返回 **null**（而不是空数组），因为「取不到」和「表里没有」
 *   在界面上必须长得不一样：空数组意味着"用户没配热键"，
 *   而 null 意味着"读不到，别下结论"。这是本项目的通行纪律（缺数据留空不填 0）。
 */
export async function loadHotkeys(): Promise<HotkeyRow[] | null> {
  try {
    const rows = await invoke<HotkeyRow[]>('list_hotkeys');
    return rows ?? [];
  } catch {
    return null;
  }
}

/**
 * 读全局热键的 action → combo。
 *
 * ★ 读不到时返回**空对象**，不返回一份写死的默认值 ——
 *   写死默认值会让"读不到（表空了 / 库没起来）"和"用户把键删了"
 *   在界面上长得一模一样，用户会照着一个不存在的键去按。
 *   调用方拿到空对象应当**不显示键名**，而不是显示一个猜的。
 */
export async function loadHotkeyCombos(): Promise<Record<string, string>> {
  const rows = await loadHotkeys();
  const out: Record<string, string> = {};
  for (const r of rows ?? []) {
    if (r.enabled && r.combo) out[r.action] = r.combo;
  }
  return out;
}
