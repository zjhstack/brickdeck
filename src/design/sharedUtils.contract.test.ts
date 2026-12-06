// v4.137.0 · 共享基础模块行为守卫
//
// ★ 为什么需要它：本轮补齐了 3 个全应用共用的横切模块（输入校验 / 体积格式 / 失败反馈）。
//   这类模块最危险的失败方式不是「报错」，而是「悄悄放行」：
//   NaN 被当 0 写进健康快照、路径穿越被拼进文件名、对象异常显示成 [object Object]。
//   这里直接跑纯函数把边界钉死，再用源码子串守住「各处确实接了线」。

import { describe, expect, it } from 'vitest';
import { finiteIn, intIn, safeId, httpUrl, oneOf, isBlank } from './validate';
import { formatBytes } from './format';
import { errText, failHint } from './feedback';

const SOURCES = import.meta.glob('../**/*.{ts,tsx}', {
  query: '?raw',
  import: 'default',
  eager: true,
}) as Record<string, string>;

function srcOf(name: string): string {
  for (const [path, src] of Object.entries(SOURCES)) {
    if (path.endsWith(name)) return src;
  }
  throw new Error(`找不到 ${name}，契约测试静默匹配到空集等于全空转`);
}

describe('validate：非法输入一律拦下，0 必须被当成「已填」', () => {
  it('空 / 非数字 / 尾部带字母 / 无穷大全部拒绝，且给出可读原因', () => {
    for (const raw of ['', '   ', 'abc', '12abc', 'Infinity', '-Infinity', 'NaN']) {
      const r = finiteIn(raw, 0, 100, '收益（元）');
      expect(r.ok, `「${raw}」不该被放行`).toBe(false);
      if (!r.ok) expect(r.reason).toContain('收益（元）');
    }
  });

  it('越界拒绝；0 是合法值，不能被当成没填', () => {
    expect(finiteIn('0', 0, 1, '阈值')).toEqual({ ok: true, value: 0 });
    expect(finiteIn('0.85', 0, 1, '阈值')).toEqual({ ok: true, value: 0.85 });
    expect(finiteIn('2', 0, 1, '阈值').ok).toBe(false);
    expect(finiteIn('-1', 0, 1, '阈值').ok).toBe(false);
  });

  it('intIn 只接受整数，parseInt 那种静默截断不复存在', () => {
    expect(intIn('12', 0, 100, '完成数')).toEqual({ ok: true, value: 12 });
    for (const raw of ['1.5', '12abc', '', '1e3junk']) {
      expect(intIn(raw, 0, 100, '完成数').ok, `「${raw}」不该被放行`).toBe(false);
    }
  });

  it('safeId 挡住路径穿越 / 分隔符 / 空白 / 超长，放行正常标识', () => {
    for (const bad of ['../escape', 'a/b', '..', '', '   ', 'a b', 'x'.repeat(200)]) {
      expect(safeId(bad).ok, `「${bad}」不该被放行`).toBe(false);
    }
    expect(safeId('g_20261112-ab12')).toEqual({ ok: true, value: 'g_20261112-ab12' });
  });

  it('httpUrl 只收 http/https，且必须是能解析的 URL', () => {
    expect(httpUrl('https://example.com/a.jpg').ok).toBe(true);
    for (const bad of ['ftp://example.com', 'javascript:alert(1)', 'not a url', '']) {
      expect(httpUrl(bad).ok, `「${bad}」不该被放行`).toBe(false);
    }
  });

  it('oneOf / isBlank 覆盖空白目录与非法枚举', () => {
    expect(oneOf('csv', ['csv', 'json'] as const, '导出格式').ok).toBe(true);
    expect(oneOf('xlsx', ['csv', 'json'] as const, '导出格式').ok).toBe(false);
    expect(isBlank('   ')).toBe(true);
    expect(isBlank(null)).toBe(true);
    expect(isBlank(' D:\\bak ')).toBe(false);
  });
});

describe('formatBytes：全应用同一套体积口径', () => {
  it('B / KB / MB / GB 各档与小数位固定', () => {
    expect(formatBytes(0)).toBe('0 B');
    expect(formatBytes(512)).toBe('512 B');
    expect(formatBytes(1024)).toBe('1.0 KB');
    expect(formatBytes(1024 * 1024)).toBe('1.0 MB');
    expect(formatBytes(1024 ** 3)).toBe('1.00 GB');
  });

  it('NaN / 负数 / 非数字不会显示成 NaN MB', () => {
    expect(formatBytes(Number.NaN)).toBe('0 B');
    expect(formatBytes(-5)).toBe('0 B');
    expect(formatBytes(Number.POSITIVE_INFINITY)).toBe('0 B');
  });

  it('三处 fmtSize 全部委托共享实现，不再各写一套', () => {
    for (const name of ['BackupPanel.tsx', 'BundlePanel.tsx', 'CacheCleanPanel.tsx']) {
      const src = srcOf(name);
      expect(src, `${name} 未接 formatBytes`).toContain('formatBytes');
      expect(src, `${name} 仍在自己算 1048576`).not.toContain('/1048576');
      expect(src, `${name} 仍在自己算 1024 ** 3`).not.toContain('1024 ** 3');
    }
  });
});

describe('feedback：失败原因可读 + 下载不会静默丢文件', () => {
  it('errText 不返回 [object Object]，空值也有交代', () => {
    expect(errText(new Error('磁盘已满'))).toBe('磁盘已满');
    expect(errText('网络超时')).toBe('网络超时');
    expect(errText({ code: 5 })).toContain('5');
    expect(errText(null)).toContain('未知错误');
    expect(errText(undefined)).toContain('未知错误');
  });

  it('failHint 把范围、原因、下一步一次说清', () => {
    expect(failHint('待补缩略图清单读取', new Error('E'))).toBe(
      '待补缩略图清单读取失败：E（请稍后重试）',
    );
  });

  it('共享 downloadBlob 延后释放 ObjectURL', () => {
    const fb = srcOf('feedback.ts');
    expect(fb).toContain('window.setTimeout(() => URL.revokeObjectURL(url), 10_000)');
    expect(fb).not.toContain('a.click();\n  URL.revokeObjectURL');
  });

  it('全应用 10 个面板的导出都改走共享下载，零处同步 revoke', () => {
    // ★ v4.137.0 自检时发现首轮只接了 3 个面板，另 7 个面板 9 处还是
    //   「a.click() 后立刻 revoke」——同一个缺陷不能只修一半。这里把清单钉死到全应用。
    for (const name of [
      'BackupPanel.tsx', 'GalleryPanel.tsx', 'MusicPlayerPanel.tsx',
      'TrendPanel.tsx', 'XingyuanPanel.tsx', 'GoldSourcePanel.tsx', 'RateLedger.tsx',
      'ReportPanel.tsx', 'RoutePlannerPanel.tsx', 'SelfCheckPanel.tsx',
    ]) {
      const src = srcOf(name);
      expect(src, `${name} 未接 downloadBlob`).toContain('downloadBlob(');
      expect(src, `${name} 仍有同步 revoke`).not.toContain('URL.revokeObjectURL(a.href)');
      expect(src, `${name} 仍有 a.click() 后立刻 revoke`).not.toContain('a.click();\n      URL.revokeObjectURL(url);');
      expect(src, `${name} 仍有裸露的同步 revoke`).not.toMatch(/a\.click\(\);\r?\n\s*URL\.revokeObjectURL/);
    }
  });

  it('downloadBlob 是全应用唯一的下载实现处（延后释放，且 a 挂进 DOM）', () => {
    const fb = srcOf('feedback.ts');
    expect(fb).toContain('document.body.appendChild(a)');
    expect(fb).toContain('a.remove()');
    expect(fb).toContain('window.setTimeout(() => URL.revokeObjectURL(url), 10_000)');
  });
});
