// v4.138.0 · 门禁收口的防回退守卫（前端侧）
//
// 本版修的是「看起来没事、其实一直在骗人」的四类工具链/反馈缺陷：
//   ① 类名门禁只读 index.css，把 lx-music.css 里 24 个类误报成缺失；
//   ② 整机包体积估算失败只有一行提示、没有重试，用户只能切页签重进；
//   ③ A4/A5 两个容器类名从来没写过 CSS；
//   ④ API 台账落后 10 条命令，接口核实守卫常年红。
// Node 侧总守卫见 scripts/check_v4138_gates.cjs，这里只钉前端源码形态。

import { describe, expect, it } from 'vitest';

const SOURCES = import.meta.glob('../../**/*.{ts,tsx}', {
  query: '?raw',
  import: 'default',
  eager: true,
}) as Record<string, string>;

// v4.152：门禁自身也会坏 —— 第 15 道门的脚本还写死已清理的 D:/dev/cargo，
// 表面 gate.sh 全绿其实是「根本没跑到 Rust 单测」。把脚本形态也纳入守卫。
const SCRIPTS = import.meta.glob('../../../scripts/*.sh', {
  query: '?raw',
  import: 'default',
  eager: true,
}) as Record<string, string>;

function srcOf(name: string): string {
  const key = Object.keys(SOURCES).find((k) => k.endsWith('/' + name));
  return key ? SOURCES[key] : '';
}

describe('整机包体积估算：失败必须可见且可重试', () => {
  const panel = srcOf('BundlePanel.tsx');

  it('接了 LoadFailed，且带真实重试入口', () => {
    expect(panel).toContain("import { LoadFailed } from '../../design/ui'");
    expect(panel).toContain('<LoadFailed what="媒体目录体积估算"');
    expect(panel).toContain('onRetry={() => void loadEstimate()}');
  });

  it('失败态独立成 state，成功时清空，不会残留红条', () => {
    expect(panel).toContain("const [estErr, setEstErr] = useState('')");
    expect(panel).toContain('setEstErr(String(e))');
    expect(panel).toContain("setEstErr('')");
  });

  it('原有 setMsg 反馈保留（加性修订，不替掉既有提示）', () => {
    expect(panel).toContain('体积估算读取失败');
    expect(panel).toContain('（体积估算取不到，已如实留空）');
  });

  it('A5 三条红线不动：不自动上传、inspect 先于导入、坏包禁用导入', () => {
    expect(panel).toContain('不自动上传');
    expect(panel).toContain('不联网、不调用任何云服务');
    expect(panel).toContain('const canImport = !!inspect && inspect.problems.length === 0 && !busy;');
    expect(panel).not.toContain('fetch(');
  });
});

describe('v4.152 Rust 门禁脚本自身不能坏', () => {
  const key = Object.keys(SCRIPTS).find((p) => p.endsWith('/_gate_cargo_test.sh'));

  it('不再写死已清理的 D:/dev/cargo，复用验证过的 _do_cargo_test.sh', () => {
    expect(key, '必须能读到 scripts/_gate_cargo_test.sh').toBeTruthy();
    const sh = SCRIPTS[key!];
    expect(sh).not.toContain('D:/dev/cargo');
    expect(sh).toContain('_do_cargo_test.sh');
  });

  it('必须校验日志里的退出码，不能「进程退出即算绿」', () => {
    expect(SCRIPTS[key!]).toContain('CARGO_TEST_EXIT=0');
    expect(SCRIPTS[key!]).toContain('test result: FAILED');
  });
});
