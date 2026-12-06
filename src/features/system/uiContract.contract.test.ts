// 前端契约守卫（源码级断言，无需 DOM / jsdom）
//
// ★ 为什么用"读源码断言"而不是渲染测试：本项目的 vitest 没装 jsdom 与
//   @testing-library/react（见 design/useLatestAsync.contract.test.ts 的说明）。
//   而这几条规则恰好是**纯静态可判定**的。
//
// ★ 守的是什么（v4.3.1 真实事故，用户报「点系统提醒 → 整窗卡死、重启还是它」）：
//   ① 前端把 `overview_cmd` 的 `events_soon`（数字）当成了数组并 `.map()`
//      → 进页签必抛 `i.map is not a function` → 无错误边界 → 整棵 React 树被卸载。
//   ② 向 WebView 索要「通知权限」——桌面 WebView 不支持宿主级通知，会弹系统权限框且结果不可靠。
//   ③ 缺错误边界 / 缺启动防呆，于是"崩一次 = 永远卡在那个页签"。
//
// ★ 这三条都属于同一族：**前端单方面声称了一个后端不同意的契约，或者摆了一个
//   点了没用的控件**。靠人眼对齐两份 interface 迟早会漂，所以钉死成断言。

import { describe, expect, it } from 'vitest';

const SOURCES = import.meta.glob('../../**/*.{ts,tsx}', {
  query: '?raw',
  import: 'default',
  eager: true,
}) as Record<string, string>;

/**
 * 剥掉注释（**保留长度**，行号才不会漂），且必须识别字符串字面量 ——
 * `'http://x'` 里的 `//` 不是注释，简单正则会把它整行抹掉。
 *
 * ★ 为什么需要：本文件的断言是"源码里不得出现某个 API"。
 *   但**注释里**为了解释前因后果，恰恰要说清那个 API 叫什么
 *   （v4.3.1 的注释里就写了那两种通知 API 的名字）。
 *   不剥离的话守卫会误报，一误报就会有人把它删掉 —— 守卫反而没了。
 */
function stripComments(src: string): string {
  const out = src.split('');
  let i = 0;
  const n = src.length;
  const blank = (k: number) => {
    if (k >= 0 && k < n && out[k] !== '\n') out[k] = ' ';
  };
  while (i < n) {
    const c = src[i];
    const d = src[i + 1];
    if (c === '/' && d === '/') {
      while (i < n && src[i] !== '\n') { blank(i); i++; }
      continue;
    }
    if (c === '/' && d === '*') {
      blank(i); blank(i + 1); i += 2;
      while (i < n && !(src[i] === '*' && src[i + 1] === '/')) { blank(i); i++; }
      blank(i); blank(i + 1); i = Math.min(i + 2, n);
      continue;
    }
    if (c === '"' || c === "'" || c === '`') {
      const q = c;
      blank(i); i++;
      while (i < n) {
        if (src[i] === '\\') { blank(i); blank(i + 1); i += 2; continue; }
        const ch = src[i];
        blank(i); i++;
        if (ch === q) break;
      }
      continue;
    }
    i++;
  }
  return out.join('');
}

/** 只保留**代码**（注释与字符串字面量已抹掉） */
const CODE = Object.fromEntries(
  Object.entries(SOURCES).map(([p, s]) => [p, stripComments(s)]),
) as Record<string, string>;

/** 按路径后缀取一份源码（glob 的键相对本文件，用后缀匹配最省心） */
function find(suffix: string): string {
  const hit = Object.entries(CODE).find(([p]) => p.endsWith(suffix));
  if (!hit) {
    throw new Error(`守卫找不到源码：${suffix}（glob 键：${Object.keys(CODE).join(', ')}）`);
  }
  return hit[1];
}

const REMINDER = find('SystemReminderPanel.tsx');
const APP = find('/App.tsx');
const GUARD = find('design/crashGuard.ts');

/** `overview_cmd` 里后端给的是**计数（数字）**的字段，前端一律不能当列表用 */
const SCALAR_FIELDS = ['events_soon', 'stale_count', 'pending_outliers'] as const;

describe('overview_cmd 的计数字段不能被当数组用', () => {
  for (const f of SCALAR_FIELDS) {
    it(`${f} 不得声明成数组类型`, () => {
      const bad: string[] = [];
      for (const [path, src] of Object.entries(CODE)) {
        if (new RegExp(`${f}\\s*\\??\\s*:\\s*[^;\\n]*\\[\\s*\\]`).test(src)) bad.push(path);
      }
      expect(
        bad,
        `${f} 在后端是**计数**（见 ipc::ui::overview_json 及其守卫测试），以下文件却声明成数组：${bad.join(', ')}\n` +
          '→ 一旦对它 .map()，进那个页签就必崩：整棵 React 树被卸载（内容空白、按钮全失效）。',
      ).toEqual([]);
    });

    it(`${f} 不得出现在 .map() 左边`, () => {
      const bad: string[] = [];
      for (const [path, src] of Object.entries(CODE)) {
        if (new RegExp(`\\b${f}\\s*\\.map\\(|\\b${f}\\s*\\)\\s*\\.map\\(`).test(src)) bad.push(path);
      }
      expect(bad).toEqual([]);
    });
  }

  it('系统提醒页读 events_soon 后必须过一次数值收敛（最后一道不崩的防线）', () => {
    expect(REMINDER).toMatch(/asCount\s*\(/);
    expect(REMINDER).toContain('events_soon?: number');
  });
});

describe('不允许再向 WebView 索要通知权限', () => {
  it('任何文件都不得出现 requestPermission', () => {
    const bad = Object.entries(CODE)
      .filter(([, src]) => src.includes('requestPermission'))
      .map(([p]) => p);
    expect(
      bad,
      '桌面 WebView 不支持宿主级通知：向系统索要通知权限会弹出权限框、且结果不可靠。\n' +
        `出现在：${bad.join(', ')}`,
    ).toEqual([]);
  });

  it('任何文件都不得构造 WebView 通知对象', () => {
    const bad = Object.entries(CODE)
      .filter(([, src]) => /new\s+Notification\s*\(/.test(src))
      .map(([p]) => p);
    expect(bad, `出现在：${bad.join(', ')}`).toEqual([]);
  });
});

describe('启动防呆与错误边界不能丢', () => {
  it('页签内容必须包在 ErrorBoundary 里（按 tab 做 key）', () => {
    expect(APP).toContain('ErrorBoundary');
    expect(APP).toMatch(/<ErrorBoundary[\s\S]{0,200}key=\{tab\}/);
  });

  it('初始页签必须过 resolveStartTab，不许直接恢复偏好值', () => {
    expect(APP).toContain('resolveStartTab');
    // 反例：直接 useState(pref0.tab) 会让"崩过的页签"每次启动都被恢复
    expect(APP).not.toMatch(/useState<Tab>\(\s*\(?\s*pref0\.tab/);
  });

  it('挂载完成后必须标记启动成功', () => {
    expect(APP).toContain('markBootOk()');
    expect(APP).toContain('markBootStart()');
  });

  it('重置界面状态只能清界面，绝不碰数据库', () => {
    expect(GUARD).toContain('resetUiState');
    expect(GUARD).toContain('localStorage.removeItem(LS_PREFS)');
    // 界面状态模块**不许**调用后端命令：账本与打卡记录不是缓存
    expect(GUARD).not.toContain('invoke(');
  });
});
