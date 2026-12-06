// v3 Phase1 残余：路线计算器
// 维护地点与带权连接（本地数据），Dijkstra 求最短路径。纯本地，不抓游戏内存。
//
// ★ v4.85.0 P1-4：地点（地图节点）**全部由用户录入**，本程序不预置、不代填任何地图名
//   —— 真实地图名只有玩家自己确认得准，程序编一个就是假数据。
//   三条录入通道：逐个添加 / CSV·JSON 批量导入 / 载入示例环线（仅演示算法，可一键清除）。
import { downloadBlob } from '../../design/feedback';
import { invoke } from '@tauri-apps/api/core';
import { useEffect, useState } from 'react';
import { Empty, Note, SectionTitle } from '../../design/ui';
import { toast } from '../../design/toast';

interface RouteNode {
  id: number;
  name: string;
  note: string | null;
  /** 本程序生成的示例占位节点（非真实地图数据） */
  is_demo: boolean;
}
interface RouteEdge {
  id: number;
  from_id: number;
  to_id: number;
  cost: number;
  note: string | null;
}
interface RouteGraph {
  nodes: RouteNode[];
  edges: RouteEdge[];
}
interface RouteResult {
  found: boolean;
  path: number[];
  cost: number;
  names: string[];
}
/** 与后端 core::route::RouteNodeInput 对齐（snake_case） */
interface RouteNodeInput {
  /** P1-4 节点表第一列。留空 = 归到当前游戏 */
  game_code: string | null;
  name: string;
  note: string | null;
}
/** 与后端 core::route::RouteEdgeInput 对齐；端点写**节点名** */
interface RouteEdgeInput {
  game_code: string | null;
  from_node: string;
  to_node: string;
  cost: number | null;
  note: string | null;
}
interface RouteImportResult {
  nodes_added: number;
  nodes_existing: number;
  edges_added: number;
  edges_skipped: number;
  /** 本次落到几款游戏上（>1 = 跨游戏导入） */
  games: number;
}
/** 导出结果：结构与导入输入一致，所以导出的文件能直接再导回来 */
interface RouteSheet {
  game_code: string;
  nodes: RouteNodeInput[];
  edges: RouteEdgeInput[];
}
/** 图自检 */
interface RouteStats {
  nodes: number;
  edges: number;
  /** 还没连任何线的地点（必然算不出路线） */
  isolated: string[];
  /** 连通分量数，>1 = 图被切成互不相通的几块 */
  components: number;
}
interface Props {
  gameId: number;
}

/** CSV 行切分：支持双引号包裹（地点名里带逗号也不会切错） */
function splitCsv(line: string): string[] {
  const out: string[] = [];
  let cur = '';
  let inQ = false;
  for (let i = 0; i < line.length; i++) {
    const ch = line[i];
    if (inQ) {
      if (ch === '"') {
        if (line[i + 1] === '"') {
          cur += '"';
          i++;
        } else inQ = false;
      } else cur += ch;
    } else if (ch === '"') inQ = true;
    else if (ch === ',') {
      out.push(cur.trim());
      cur = '';
    } else cur += ch;
  }
  out.push(cur.trim());
  return out;
}

/**
 * 解析导入文本（CSV 或 JSON），失败时返回错误串。
 * 口径照 docs/P1-4_maplines.md：邻接用**节点名**表达，cost 可留白。
 */
function parseImport(
  text: string,
): { nodes: RouteNodeInput[]; edges: RouteEdgeInput[] } | string {
  const t = text.trim();
  if (!t) return '先把地点表贴进来，或选一个 CSV / JSON 文件';
  let rows: Record<string, string>[] = [];
  let nodes: RouteNodeInput[] = [];
  let edges: RouteEdgeInput[] = [];

  if (t.startsWith('{') || t.startsWith('[')) {
    let j: unknown;
    try {
      j = JSON.parse(t);
    } catch {
      return 'JSON 解析失败：格式不对（例：{"nodes":[{"name":"地点A"}],"edges":[{"from_node":"地点A","to_node":"地点B","cost":2}]}）';
    }
    const o = j as { nodes?: unknown[]; edges?: unknown[] };
    nodes = (o.nodes ?? []).map((n) => {
      const r = n as Record<string, unknown>;
      return {
        game_code: r.game_code ? String(r.game_code).trim() : null,
        name: String(r.name ?? r.node_name ?? ''),
        note: r.note ? String(r.note) : null,
      };
    });
    edges = (o.edges ?? []).map((e) => {
      const r = e as Record<string, unknown>;
      const c = r.cost;
      return {
        game_code: r.game_code ? String(r.game_code).trim() : null,
        from_node: String(r.from_node ?? r.from ?? ''),
        to_node: String(r.to_node ?? r.to ?? ''),
        cost: c === undefined || c === '' || c === null ? null : Number(c),
        note: r.note ? String(r.note) : null,
      };
    });
  } else {
    const lines = t.split(/\r?\n/).filter((l) => l.trim() && !l.trim().startsWith('#'));
    if (lines.length < 2) return 'CSV 至少需要表头 + 1 行数据';
    const header = splitCsv(lines[0]);
    rows = lines.slice(1).map((line) => {
      const cells = splitCsv(line);
      const o: Record<string, string> = {};
      header.forEach((h, i) => (o[h] = cells[i] ?? ''));
      return o;
    });
    for (const r of rows) {
      // game_code 是可选列（P1-4 两张表的第一列）：没写就留空 = 归到当前游戏
      const gc = (r.game_code ?? '').trim();
      const kind = (r.type ?? '').trim().toLowerCase();
      if (kind === 'node') {
        nodes.push({
          game_code: gc || null,
          name: (r.node_name ?? '').trim(),
          note: r.note ? r.note.trim() : null,
        });
      } else if (kind === 'edge') {
        const c = (r.cost ?? '').trim();
        edges.push({
          game_code: gc || null,
          from_node: (r.from_node ?? '').trim(),
          to_node: (r.to_node ?? '').trim(),
          cost: c === '' ? null : Number(c),
          note: r.note ? r.note.trim() : null,
        });
      } else {
        return `看不懂的行：type 必须是 node 或 edge（收到「${kind || '空'}」）`;
      }
    }
  }

  // 空名行（表尾空行）直接剔除，不算错误
  nodes = nodes.filter((n) => n.name);
  edges = edges.filter((e) => e.from_node || e.to_node);
  if (nodes.length === 0 && edges.length === 0) return '没有解析到任何地点或连接';
  return { nodes, edges };
}

export function RoutePlannerPanel({ gameId }: Props) {
  const [graph, setGraph] = useState<RouteGraph | null>(null);
  const [loading, setLoading] = useState(true);
  const [nodeName, setNodeName] = useState('');
  /** ★ v4.87.0：地点备注（P1-4 节点表的 note 列：用途 / 危险等级）。
   *  后端 add_route_node 一直支持 note，前端此前永远传 null —— 导入能带备注、
   *  逐个添加却不能，两条通道不一致。 */
  const [nodeNote, setNodeNote] = useState('');
  /** 连接备注（同上，cost 之外的说明，如「走传送 / 要绕开怪区」） */
  const [edgeNote, setEdgeNote] = useState('');
  const [fromId, setFromId] = useState<number | ''>('');
  const [toId, setToId] = useState<number | ''>('');
  const [cost, setCost] = useState('1');
  const [result, setResult] = useState<RouteResult | null>(null);
  const [busy, setBusy] = useState(false);
  const [importText, setImportText] = useState('');
  const [importMsg, setImportMsg] = useState('');
  const [stats, setStats] = useState<RouteStats | null>(null);
  /** 操作/读取失败的错误条：★ 不再静默吞错——后端拒绝要有地方看得见（此前 addEdge 的 catch 是空的） */
  const [err, setErr] = useState('');

  /** 图数据与自检一起刷新（自检依赖图，同一次 invoke 各拿各的，失败互不影响） */
  const load = async () => {
    setLoading(true);
    try {
      setGraph(await invoke<RouteGraph>('route_graph', { gameId }));
    } catch {
      setGraph({ nodes: [], edges: [] });
    }
    try {
      setStats(await invoke<RouteStats>('route_stats', { gameId }));
    } catch (e) {
      // ★ 读不到自检也要说一声：静默置空会让「图断在哪」这个功能假装没这回事
      setStats(null);
      setErr('图自检读取失败：' + String(e));
    } finally {
      setLoading(false);
    }
  };
  useEffect(() => {
    void load();
  }, [gameId]);

  const addNode = async () => {
    if (!nodeName.trim()) return;
    setBusy(true);
    setErr('');
    try {
      await invoke('add_route_node', {
        gameId,
        name: nodeName.trim(),
        note: nodeNote.trim() || null,
      });
      setNodeName('');
      setNodeNote('');
      await load();
    } catch (e) {
      // 空名 / 重名会被后端拦下，如实显示（此前这两个错误无处可见）
      setErr(String(e));
    } finally {
      setBusy(false);
    }
  };
  const addEdge = async () => {
    if (fromId === '' || toId === '' || fromId === toId) return;
    setBusy(true);
    setErr('');
    try {
      await invoke('add_route_edge', {
        gameId,
        fromId,
        toId,
        cost: parseFloat(cost) || 1,
        note: edgeNote.trim() || null,
      });
      setEdgeNote('');
      await load();
    } catch (e) {
      // ★ 这里以前是空的 catch：点了「连」没反应，用户不知道是重边还是别的原因
      setErr(String(e));
    } finally {
      setBusy(false);
    }
  };
  const delNode = async (id: number) => {
    setBusy(true);
    setErr('');
    try {
      await invoke('del_route_node', { id });
      // ★ 删掉节点后旧结果里还留着它的名字，会显示一条已经不存在的路线
      setResult(null);
      await load();
    } catch (e) {
      setErr(String(e));
    } finally {
      setBusy(false);
    }
  };
  const delEdge = async (id: number) => {
    setBusy(true);
    setErr('');
    try {
      await invoke('del_route_edge', { id });
      setResult(null);
      await load();
    } catch (e) {
      setErr(String(e));
    } finally {
      setBusy(false);
    }
  };
  // ── v4.89.0：地点与连接的「改」（此前只能增 / 删，改个错别字得删了重录）──
  // ★ 改名会撞重名校验（后端拦）：提示里带当前名，方便用户对照着改。
  const editNode = async (n: RouteNode) => {
    const name = window.prompt(`改正地点名（不能和别的地点重名）：`, n.name);
    if (name == null) return;
    if (!name.trim()) {
      setErr('地点名不能为空');
      return;
    }
    const note = window.prompt(
      `备注（留空 = 不改动；输入 - 清除备注）：`,
      n.note ?? '',
    );
    if (note == null) return;
    setBusy(true);
    setErr('');
    try {
      await invoke('update_route_node', {
        id: n.id,
        name: name.trim(),
        note: note.trim() === '-' ? null : note.trim() || null,
      });
      // ★ 改名后旧结果里是旧名字，必须作废，否则显示一条含旧名的"路线"
      setResult(null);
      await load();
    } catch (e) {
      setErr(String(e));
    } finally {
      setBusy(false);
    }
  };
  // ★ 代价必须 > 0（后端校验），这里先挡一道常见手误，省一次 IPC 往返
  const editEdge = async (e: RouteEdge) => {
    const inp = window.prompt(
      `改正这条连接的代价（单程耗时/距离，必须 > 0）：`,
      String(e.cost),
    );
    if (inp == null) return;
    const c = parseFloat(inp.trim());
    if (!Number.isFinite(c) || c <= 0) {
      setErr('代价必须是一个大于 0 的数字');
      return;
    }
    setBusy(true);
    setErr('');
    try {
      await invoke('update_route_edge', {
        id: e.id,
        cost: c,
        note: e.note,
      });
      setResult(null);
      await load();
    } catch (err) {
      setErr(String(err));
    } finally {
      setBusy(false);
    }
  };
  const compute = async () => {
    if (fromId === '' || toId === '') return;
    setResult(await invoke<RouteResult>('shortest_route', { gameId, fromId, toId }));
  };

  /** 批量导入（CSV / JSON）：端点写节点名，后端按名字解析成 id */
  const doImport = async () => {
    const parsed = parseImport(importText);
    if (typeof parsed === 'string') {
      setImportMsg(parsed);
      return;
    }
    setBusy(true);
    setImportMsg('');
    try {
      const r = await invoke<RouteImportResult>('route_import', {
        gameId,
        nodes: parsed.nodes,
        edges: parsed.edges,
      });
      setImportMsg(
        `已导入：新增地点 ${r.nodes_added}（复用同名 ${r.nodes_existing}）、新增连接 ${r.edges_added}（重复跳过 ${r.edges_skipped}）`
        + (r.games > 1 ? `；落到 ${r.games} 款游戏上（按 game_code 分行）` : ''),
      );
      setImportText('');
      await load();
    } catch (e) {
      // 后端校验失败是**整批拒绝**，原文回显，让用户照着改
      setImportMsg('导入失败：' + String(e));
    } finally {
      setBusy(false);
    }
  };

  /** 选文件 → 内容进文本框（仍可再编辑，不直接落库） */
  const pickFile = async (f: File) => {
    setImportMsg('');
    setImportText(await f.text());
  };

  /** CSV 列顺序（导入解析与导出共用一套，保证导出的文件能原样导回来） */
  const CSV_HEADER = ['type', 'game_code', 'node_name', 'from_node', 'to_node', 'cost', 'note'];
  const cell = (c: string) => `"${(c ?? '').replace(/"/g, '""')}"`;
  const toCsvRows = (rows: string[][]) =>
    '\uFEFF' + [CSV_HEADER, ...rows].map((r) => r.map(cell).join(',')).join('\r\n');

  /** 导出当前拓扑（地点表 + 边表）—— 导入通道的另一半：录了半天得能备份 */
  const exportSheet = async (fmt: 'csv' | 'json') => {
    setBusy(true);
    setImportMsg('');
    try {
      const sheet = await invoke<RouteSheet>('route_export', { gameId });
      if (sheet.nodes.length === 0) {
        setImportMsg('当前还没有地点，没什么可导出的');
        return;
      }
      let body: string;
      let ext: string;
      if (fmt === 'json') {
        body = JSON.stringify(sheet, null, 2);
        ext = 'json';
      } else {
        body = toCsvRows([
          ...sheet.nodes.map((n) => [
            'node', n.game_code ?? '', n.name, '', '', '', n.note ?? '',
          ]),
          ...sheet.edges.map((e) => [
            'edge', e.game_code ?? '', '', e.from_node, e.to_node,
            e.cost === null ? '' : String(e.cost), e.note ?? '',
          ]),
        ]);
        ext = 'csv';
      }
      const blob = new Blob([body], {
        type: fmt === 'json' ? 'application/json;charset=utf-8' : 'text/csv;charset=utf-8',
      });
      downloadBlob(blob, `BrickDeck地图节点_${sheet.game_code}.${ext}`);
      toast.ok(`已导出 ${sheet.nodes.length} 个地点 / ${sheet.edges.length} 条连接`);
    } catch (e) {
      setImportMsg('导出失败：' + String(e));
    } finally {
      setBusy(false);
    }
  };

  /** 下载空模板：🔴 只给占位名（地点A / 地点B），不代填任何真实地图名 */
  const downloadTemplate = () => {
    const csv = toCsvRows([
      ['node', 'zsx', '地点A', '', '', '', 'game_code 不填就归到当前游戏'],
      ['node', 'zsx', '地点B', '', '', '', '照游戏内实际显示填'],
      ['edge', 'zsx', '', '地点A', '地点B', '2', 'cost 留空按 1 计（只看跳数）'],
    ]);
    const blob = new Blob([csv], { type: 'text/csv;charset=utf-8' });
    downloadBlob(blob, 'BrickDeck地图节点模板.csv');
    toast.ok('模板已下载（占位名，请照游戏内实际显示替换）');
  };

  /** 示例环线：🔴 仅演示最短路径算法，不是任何游戏的真实地图 */
  const loadDemo = async () => {
    setBusy(true);
    try {
      const r = await invoke<RouteImportResult>('route_load_demo', { gameId });
      setImportMsg(
        `已载入示例环线：地点 ${r.nodes_added} / 连接 ${r.edges_added}（占位名，仅演示算法，可一键清除）`,
      );
      await load();
    } catch (e) {
      setImportMsg('载入失败：' + String(e));
    } finally {
      setBusy(false);
    }
  };

  const clearDemo = async () => {
    setBusy(true);
    try {
      const n = await invoke<number>('route_clear_demo', { gameId });
      setImportMsg(`已清除 ${n} 个示例地点（你自己录入的地点不受影响）`);
      setResult(null);
      await load();
    } catch (e) {
      setImportMsg('清除失败：' + String(e));
    } finally {
      setBusy(false);
    }
  };

  if (loading) return <div className="ui-card"><Note kind="info">加载中…</Note></div>;
  const g = graph || { nodes: [], edges: [] };
  const nodeNameById = (id: number) => g.nodes.find((n) => n.id === id)?.name || `(${id})`;
  const demoCount = g.nodes.filter((n) => n.is_demo).length;

  return (
    <div className="ui-card">
      <SectionTitle sub="维护地点与带权连接，Dijkstra 求最短路径（本地数据，不抓游戏）">路线计算器</SectionTitle>

      <div className="rt-cols">
        <div className="rt-col">
          <div className="rt-h">地点</div>
          <div className="rt-add">
            <input
              className="roi-input rt-wide"
              placeholder="地点名"
              value={nodeName}
              onChange={(e) => setNodeName(e.target.value)}
            />
            <input
              className="roi-input rt-wide"
              placeholder="备注·选填（用途 / 危险等级）"
              value={nodeNote}
              onChange={(e) => setNodeNote(e.target.value)}
            />
            <button className="roi-pbtn" onClick={addNode} disabled={busy}>
              添加
            </button>
          </div>
          {g.nodes.length === 0 ? (
            <Empty
              title="还没有配置节点"
              desc={
                <>
                  本程序<b>不预置、也不代填任何地图名</b>
                  ——真实地图名只有你自己照游戏里看到的填才准，程序编一个就是假数据。
                  在上方逐个添加，或用下方「批量导入」一次贴完地点表 + 边表；
                  只想先看算法效果就点「载入示例环线」（占位名，可一键清除）。
                </>
              }
            />
          ) : (
            <ul className="rt-list">
              {g.nodes.map((n) => (
                <li key={n.id} className="rt-item">
                  <span>
                    {n.name}
                    {n.is_demo && <span className="rt-demo">示例</span>}
                    {n.note && <span className="rt-note">{n.note}</span>}
                  </span>
                  <span style={{ display: 'inline-flex', gap: 4 }}>
                    <button className="rt-del" title="改正地点名 / 备注" onClick={() => editNode(n)}>
                      改
                    </button>
                    <button className="rt-del" onClick={() => delNode(n.id)}>
                      删
                    </button>
                  </span>
                </li>
              ))}
            </ul>
          )}

          <div className="rt-h">连接（带权）</div>
          <div className="rt-add">
            <select
              className="roi-input"
              value={fromId}
              onChange={(e) => setFromId(e.target.value ? parseInt(e.target.value, 10) : '')}
            >
              <option value="">起点</option>
              {g.nodes.map((n) => (
                <option key={n.id} value={n.id}>
                  {n.name}
                </option>
              ))}
            </select>
            <select
              className="roi-input"
              value={toId}
              onChange={(e) => setToId(e.target.value ? parseInt(e.target.value, 10) : '')}
            >
              <option value="">终点</option>
              {g.nodes.map((n) => (
                <option key={n.id} value={n.id}>
                  {n.name}
                </option>
              ))}
            </select>
            <input
              className="roi-input rt-cost"
              type="number"
              value={cost}
              min={0.1}
              step={0.1}
              onChange={(e) => setCost(e.target.value)}
            />
            <input
              className="roi-input rt-wide"
              placeholder="备注·选填"
              value={edgeNote}
              onChange={(e) => setEdgeNote(e.target.value)}
            />
            <button className="roi-pbtn" onClick={addEdge} disabled={busy}>
              连
            </button>
          </div>
          {g.edges.length === 0 ? (
            <Empty
              title="还没有配置连接"
              desc="光有地点算不出路线：还得告诉软件哪两个点之间是通的、大概多远。在上面的地点列表里选起点与终点点「连」，或在下方批量导入里一次写完。"
            />
          ) : (
            <ul className="rt-list">
              {g.edges.map((e) => (
                <li key={e.id} className="rt-item">
                  <span>
                    {nodeNameById(e.from_id)} → {nodeNameById(e.to_id)}（{e.cost}）
                    {e.note && <span className="rt-note">{e.note}</span>}
                  </span>
                  <span style={{ display: 'inline-flex', gap: 4 }}>
                    <button className="rt-del" title="改正这条连接的代价" onClick={() => editEdge(e)}>
                      改
                    </button>
                    <button className="rt-del" onClick={() => delEdge(e.id)}>
                      删
                    </button>
                  </span>
                </li>
              ))}
            </ul>
          )}
        </div>

        <div className="rt-col">
          <div className="rt-h">最短路径</div>
          <div className="rt-add">
            <select
              className="roi-input"
              value={fromId}
              onChange={(e) => setFromId(e.target.value ? parseInt(e.target.value, 10) : '')}
            >
              <option value="">起点</option>
              {g.nodes.map((n) => (
                <option key={n.id} value={n.id}>
                  {n.name}
                </option>
              ))}
            </select>
            <select
              className="roi-input"
              value={toId}
              onChange={(e) => setToId(e.target.value ? parseInt(e.target.value, 10) : '')}
            >
              <option value="">终点</option>
              {g.nodes.map((n) => (
                <option key={n.id} value={n.id}>
                  {n.name}
                </option>
              ))}
            </select>
            <button className="roi-pbtn roi-on" onClick={compute} disabled={busy}>
              计算
            </button>
          </div>
          {result &&
            (result.found ? (
              <div className="rt-path">
                <div className="rt-path-route">{result.names.join(' → ')}</div>
                <div className="rt-path-cost">总代价 {result.cost}</div>
              </div>
            ) : (
              <Note kind="info">两点之间无连通路径。</Note>
            ))}
          {!result && <Note kind="info">选择起点与终点后点击「计算」。</Note>}
        </div>
      </div>
      {demoCount > 0 && (
        <Note kind="warn">
          当前有 {demoCount} 个<b>示例地点</b>（占位名，非真实地图数据）。
          它们只用来演示最短路径算法，别拿去当真实跑法。
          <button className="roi-pbtn" style={{ marginLeft: 8 }} onClick={clearDemo} disabled={busy}>
            清除示例地点
          </button>
        </Note>
      )}

      <div className="rt-import">
        <div className="rt-h">批量导入（地点表 + 边表）</div>
        <div className="rt-add">
          <button className="roi-pbtn" onClick={downloadTemplate}>
            下载空模板 (CSV)
          </button>
          <button className="roi-pbtn" onClick={() => void exportSheet('csv')} disabled={busy}>
            导出 CSV
          </button>
          <button className="roi-pbtn" onClick={() => void exportSheet('json')} disabled={busy}>
            导出 JSON
          </button>
          <label className="roi-pbtn">
            选文件…
            <input
              type="file"
              accept=".csv,.json,.txt"
              style={{ display: 'none' }}
              onChange={(e) => {
                const f = e.target.files?.[0];
                if (f) void pickFile(f);
                e.target.value = '';
              }}
            />
          </label>
          <button className="roi-pbtn" onClick={loadDemo} disabled={busy}>
            载入示例环线（仅演示）
          </button>
        </div>
        <textarea
          className="roi-input rt-wide rt-text"
          rows={6}
          placeholder={
            'CSV（type 列区分地点与连接，game_code 可留空）：\n' +
            'type,game_code,node_name,from_node,to_node,cost,note\n' +
            'node,zsx,地点A\n' +
            'edge,zsx,,地点A,地点B,2\n' +
            '\n或 JSON：\n' +
            '{"nodes":[{"name":"地点A"}],"edges":[{"from_node":"地点A","to_node":"地点B","cost":2}]}'
          }
          value={importText}
          onChange={(e) => setImportText(e.target.value)}
        />
        <div className="rt-add">
          <button className="roi-pbtn roi-on" onClick={doImport} disabled={busy}>
            导入
          </button>
          {importText && (
            <button className="roi-pbtn" onClick={() => setImportText('')} disabled={busy}>
              清空
            </button>
          )}
        </div>
        {importMsg && <div className="rt-msg">{importMsg}</div>}
        <div className="rt-tip">
          邻接写<b>节点名</b>就行（后端按名字解析成 id）；边表里的名字必须也在节点表里，
          否则<b>整批报错</b>、一行都不落 —— 不会静默丢掉你写的某几条。
          cost 是单程耗时/距离，<b>不确定就留空</b>（按 1 计，只看跳数）。
          <code>game_code</code> 是 P1-4 两张表的第一列，<b>留空就归到当前这款游戏</b>，
          填了就能一次给多款游戏各导入一份。
        </div>
      </div>

      {stats && stats.nodes > 0 && (
        <div className="rt-stats">
          <span>
            共 <b>{stats.nodes}</b> 个地点 / <b>{stats.edges}</b> 条连接
          </span>
          {stats.isolated.length > 0 && (
            <span className="rt-warn">
              还有 {stats.isolated.length} 个点没连任何线（{stats.isolated.join('、')}）
              —— 它们算不出路线
            </span>
          )}
          {stats.components > 1 && (
            <span className="rt-warn">
              这张图被切成 {stats.components} 块互不相通的区域，跨块的两点算不出路线
            </span>
          )}
        </div>
      )}

      {err && <div className="rt-msg">{err}</div>}

      <Note kind="info">
        连接为无向（双向可达）。代价单位由你定义（如分钟 / 距离），仅用于排序比较。
        本页所有地点都是你自己填的本地数据，程序不联网、不读游戏内存。
      </Note>
    </div>
  );
}
