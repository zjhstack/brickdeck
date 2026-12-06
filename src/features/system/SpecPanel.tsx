// ★ v4.73.3 接口规范与数据口径核实台账面板（只读）
//
// 数据真源是 `data/api_spec.json`（由 scripts/gen_api_spec.cjs 从 lib.rs 的
// invoke_handler! 实时抽取生成），一致性由 scripts/check_api_spec.cjs 把关：
//   · 命令清单与 lib.rs 双向核对（少一条、多一条都会红）
//   · 依赖版本逐一比对 package.json / Cargo.toml
//   · 常量取值回 source 文件原文比对
//   · external 必须带 https 来源，assumed 必须写推测依据
//   · 角色位不得写死（一个区付费可扩到 6 个角色）
// 所以这个面板不是「抄一份文档进来」，而是把守卫核对的结果摆给人看。
import spec from '../../../data/api_spec.json';
import { useMemo, useState } from 'react';
import { Note, SectionTitle } from '../../design/ui';

interface ConstItem { key: string; value: string | number; unit?: string; scope: string; source: string; note: string }
interface DepItem { name: string; version: string; why: string; source: string }
interface ExtItem {
  id: string; topic: string; value: string; status: 'confirmed' | 'assumed';
  source: string; source_name: string; published_at: string; note: string;
}
interface OpenItem { id: string; topic: string; status: string; blocking: string; need: string }

const data = spec as unknown as {
  schema_version: string;
  title: string;
  updated_at: string;
  how_to_read: string[];
  commands: { count: number; by_module: Record<string, string[]>; list: string[] };
  constants: ConstItem[];
  dependencies: { frontend: { source: string; items: DepItem[] }; backend: { source: string; items: DepItem[] } };
  external: ExtItem[];
  open_questions: OpenItem[];
};

function StatusTag({ status }: { status: string }) {
  const ok = status === 'confirmed';
  return <span className={`sp-tag sp-tag-${ok ? 'ok' : 'warn'}`}>{ok ? '已核实' : '推测'}</span>;
}

export function SpecPanel() {
  const mods = Object.entries(data.commands.by_module);
  const fe = data.dependencies.frontend;
  const be = data.dependencies.backend;
  // 242 条命令靠肉眼翻不现实 —— 给个本地过滤框（纯前端，不走 IPC）
  const [kw, setKw] = useState('');
  const [onlyMine, setOnlyMine] = useState(false);
  const hit = useMemo(() => {
    const k = kw.trim().toLowerCase();
    return mods
      .map(([mod, list]) => {
        const cmds = list.filter((c) => {
          if (!k) return true;
          return c.toLowerCase().includes(k) || mod.toLowerCase().includes(k);
        });
        return [mod, cmds] as [string, string[]];
      })
      .filter(([, cmds]) => (onlyMine ? cmds.length > 0 : true));
  }, [mods, kw, onlyMine]);
  const hitCount = hit.reduce((n, [, c]) => n + c.length, 0);

  return (
    <div className="ui-card">
      <SectionTitle
        sub={`台账版本 ${data.schema_version} · 更新于 ${data.updated_at} · 守卫 scripts/check_api_spec.cjs`}
        right={<span className="ui-tag">只读</span>}
      >
        接口规范与数据口径
      </SectionTitle>

      <div className="ui-stat sp-stats">
        <div className="ui-stat-s"><span className="ui-stat-v">{data.commands.count}</span><span className="ui-stat-l">IPC 命令</span></div>
        <div className="ui-stat-s"><span className="ui-stat-v">{mods.length}</span><span className="ui-stat-l">模块</span></div>
        <div className="ui-stat-s"><span className="ui-stat-v">{data.constants.length}</span><span className="ui-stat-l">常量/白名单</span></div>
        <div className="ui-stat-s"><span className="ui-stat-v">{fe.items.length + be.items.length}</span><span className="ui-stat-l">依赖</span></div>
        <div className="ui-stat-s"><span className="ui-stat-v">{data.external.length}</span><span className="ui-stat-l">外部事实</span></div>
        <div className="ui-stat-s"><span className="ui-stat-v">{data.open_questions.length}</span><span className="ui-stat-l">待确认</span></div>
      </div>

      <Note kind="info">
        <b>这个面板是什么</b>：把「当前实现里缺失或存疑的关键数据」逐项核实后的结果落点 ——
        字段定义、参数取值与范围、接口规范、依赖及版本。每项都带出处；查不到的明确标「推测」并写清依据。
      </Note>
      <ul className="sp-how">
        {data.how_to_read.map((h) => <li key={h}>{h}</li>)}
      </ul>

      {/* ── 外部权威事实（官方渠道核实）── */}
      <SectionTitle sub="来自游戏官方 / 权威渠道，带来源链接与发布时间">官方口径</SectionTitle>
      <div className="sp-list">
        {data.external.map((e) => (
          <div className="sp-item" key={e.id}>
            <div className="sp-item-hd">
              <span className="sp-item-t">{e.topic}</span>
              <StatusTag status={e.status} />
            </div>
            <div className="sp-item-v">{e.value}</div>
            <div className="sp-src">
              <a className="sp-link" href={e.source} target="_blank" rel="noreferrer">{e.source_name}</a>
              <span className="sp-date">发布于 {e.published_at}</span>
            </div>
            <div className="sp-note">{e.note}</div>
          </div>
        ))}
      </div>

      {/* ── 常量与白名单 ── */}
      <SectionTitle sub="每项都标了在哪个源文件里能原样查到；守卫会回原文比对">常量与白名单</SectionTitle>
      <div className="sp-list">
        {data.constants.map((c) => (
          <div className="sp-item" key={c.key}>
            <div className="sp-item-hd">
              <span className="sp-item-t">{c.key}</span>
              <span className="sp-val">
                {String(c.value)}{c.unit ? ` ${c.unit}` : ''}
              </span>
            </div>
            <div className="sp-kv"><span>适用范围</span><b>{c.scope}</b></div>
            <div className="sp-kv"><span>出处</span><b className="sp-path">{c.source}</b></div>
            <div className="sp-note">{c.note}</div>
          </div>
        ))}
      </div>

      {/* ── 依赖与版本 ── */}
      <SectionTitle sub={`版本逐一比对 ${fe.source} / ${be.source}，不一致即红`}>依赖与版本</SectionTitle>
      <div className="sp-deps">
        {([[ '前端', fe ], [ '后端', be ]] as const).map(([label, group]) => (
          <div className="sp-dep-g" key={label}>
            <div className="sp-dep-hd">{label}（{group.items.length}）</div>
            {group.items.map((d) => (
              <div className="sp-dep" key={d.name}>
                <span className="sp-dep-n">{d.name}</span>
                <span className="sp-dep-v">{d.version}</span>
                <span className="sp-dep-w">{d.why}</span>
              </div>
            ))}
          </div>
        ))}
      </div>

      {/* ── 待确认 ── */}
      <SectionTitle sub="官方查不到 / 截图口径冲突 —— 一律不建模板，把冲突写在这里">待确认问题</SectionTitle>
      <Note kind="warn">
        下面这些项<b>故意留空不填</b>：缺数据 ≠ 缺代码，凑出来的数据比没有更糟
        （会让人以为「这周要做 3 次锻造」）。
      </Note>
      <div className="sp-list">
        {data.open_questions.map((q) => (
          <div className="sp-item" key={q.id}>
            <div className="sp-item-hd">
              <span className="sp-item-t">{q.topic}</span>
              <StatusTag status={q.status === 'confirmed' ? 'confirmed' : 'assumed'} />
            </div>
            <div className="sp-kv"><span>卡在哪</span><b>{q.blocking}</b></div>
            <div className="sp-kv"><span>需要什么</span><b>{q.need}</b></div>
          </div>
        ))}
      </div>

      {/* ── 命令清单 ── */}
      <SectionTitle sub={`${data.commands.count} 条 · 按模块折叠 · 与 lib.rs invoke_handler! 实时核对`}>IPC 命令清单</SectionTitle>
      <div className="sp-filter">
        <input
          className="tb-in"
          placeholder="过滤命令名 / 模块名，如 quota、list_"
          value={kw}
          onChange={(e) => setKw(e.target.value)}
          autoComplete="off"
        />
        <label className="sp-only">
          <input type="checkbox" checked={onlyMine} onChange={(e) => setOnlyMine(e.target.checked)} />
          只显示有命中的模块（当前 {hitCount} 条）
        </label>
      </div>
      <div className="sp-cmds">
        {hit.map(([mod, list]) => (
          <details className="sp-mod" key={mod} open={list.length > 0 && list.length <= 12}>
            <summary className="sp-mod-s">
              <span className="sp-mod-n">{mod}</span>
              <span className="ui-tag">{list.length}</span>
            </summary>
            {list.length > 0 && (
              <ul className="sp-cmd-list">
                {list.map((c) => <li key={c} className="sp-cmd">{c}</li>)}
              </ul>
            )}
          </details>
        ))}
        {hitCount === 0 && <Note kind="warn">没有匹配「{kw}」的命令或模块。</Note>}
      </div>
      <Note kind="info">
        命令名与 <code>src-tauri/src/lib.rs</code> 的 <code>invoke_handler!</code> 一一对应；
        改了 Rust 侧没重新生成台账，守卫会直接报错，不会静默漂移。
      </Note>
    </div>
  );
}
