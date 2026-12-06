// v4.148.0 错误可见性契约守卫（源码级断言）
//
// 守的是两处「加载失败被静默吞」的真实事故：
//   - CostPanel.loadLists：三个下拉数据源（游戏/账号/角色）任一失败只 console.error，
//     下拉全空且无提示，用户误以为「没有游戏/账号/角色」。
//   - XingyuanPanel：list_accounts 失败静默，账号下拉空且无提示。
// 修复纪律：失败要落状态 + 给用户可见提示 + 可重试，区分「读取失败」与「确实为空」。
// 与 externalCharts.contract.test.ts 同源手法：读原文源码文本断言代码结构。

import { describe, expect, it } from 'vitest';

const FILES = import.meta.glob('../../**/*.{ts,tsx}', {
  query: '?raw',
  import: 'default',
  eager: true,
}) as Record<string, string>;

function srcOf(name: string): string {
  // 排除 _bak_vXXXX 备份目录里的同名副本（它们也 endsWith 文件名，会命中旧版本）
  const hits = Object.entries(FILES).filter(([path]) => path.endsWith(name) && !path.includes('_bak'));
  if (hits.length) return hits[0][1];
  throw new Error(`找不到 ${name}`);
}

describe('v4.148.0 下拉数据源加载失败必须可见', () => {
  it('CostPanel.loadLists 失败落 listsErr + toast + 可重试', () => {
    const s = srcOf('CostPanel.tsx');
    expect(s).toContain('const [listsErr, setListsErr]');
    // 带缩进的精确锚：注释掉后会变成 "//       setListsErr"，不再匹配行首缩进
    expect(s).toContain('\n      setListsErr(String(e));\n      toast.err(');
    expect(s).toContain('toast.err(`游戏/账号/角色列表加载失败');
    expect(s).toContain('onClick={() => void loadLists()}');
    // 回归：catch 不能再只有 console.error
    expect(s).not.toMatch(/\}catch\(e\)\{ console\.error\(e\); \}/);
  });

  it('XingyuanPanel list_accounts 失败落 acctErr + 可见提示 + 可重试', () => {
    const s = srcOf('XingyuanPanel.tsx');
    expect(s).toContain('const [acctErr, setAcctErr]');
    expect(s).toContain('.catch((e) => { setAcctErr(String(e)); setAccounts([]); })');
    expect(s).toContain('账号列表加载失败');
    expect(s).toContain('onClick={loadAccounts}');
    expect(s).not.toMatch(/\.catch\(\(e\) => console\.error\('list_accounts', e\)\)/);
  });
});
