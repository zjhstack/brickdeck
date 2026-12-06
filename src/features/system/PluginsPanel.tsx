// 插件面板（v4.15.0）
// ════════════════════════════════════════════════════════════════
// 两个插件：
//   ① 本地文档生成 —— 把已有的只读收益汇总导出成真正的 .xlsx 周报（后端手写 ZIP+XML，零依赖）。
//   ② 数据源连接器 —— 命名数据源（金价 / 汇率 / 游戏公告），只做只读抓取，
//      结果存在本地 JSON，绝不入库、绝不外发。
//
// ★ 红线：本面板所有按钮最终只调只读查询 / 本地写文件 / 只读抓取，绝不操作游戏。

import { useCallback, useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { Btn, Card, Note, SectionTitle } from '../../design/ui';
import { toast } from '../../design/toast';

interface ConnectorView {
  id: string;
  name: string;
  url: string;
  kind: string;
  last_fetched_ms: number | null;
  last_status: number | null;
  last_error: string | null;
  content: string | null;
}

export function PluginsPanel({ gameId }: { gameId: number }) {
  // ── 周报 ──
  const [days, setDays] = useState<number>(7);
  const [allGames, setAllGames] = useState<boolean>(false);
  const [reportPath, setReportPath] = useState<string>('');
  const [reportBusy, setReportBusy] = useState<boolean>(false);

  // ── 连接器 ──
  const [connectors, setConnectors] = useState<ConnectorView[]>([]);
  const [cName, setCName] = useState('');
  const [cUrl, setCUrl] = useState('');
  const [cKind, setCKind] = useState('web');
  const [fetchingId, setFetchingId] = useState<string>('');
  const [viewing, setViewing] = useState<{ id: string; name: string; content: string } | null>(null);

  const reloadConnectors = useCallback(async () => {
    try {
      const list = await invoke<ConnectorView[]>('list_connectors');
      setConnectors(list);
    } catch (e) {
      toast.err('读取连接器失败：' + String(e));
    }
  }, []);

  useEffect(() => {
    void reloadConnectors();
  }, [reloadConnectors]);

  // ── 周报生成 ──
  const genReport = async () => {
    setReportBusy(true);
    try {
      const gid = allGames ? 0 : gameId;
      const path = await invoke<string>('export_weekly_report_xlsx', {
        game_id: gid,
        days,
        out_path: null,
      });
      setReportPath(path);
      toast.ok('周报已生成：' + path);
    } catch (e) {
      toast.err('生成失败：' + String(e));
    } finally {
      setReportBusy(false);
    }
  };

  // ── 连接器增删抓 ──
  const addConn = async () => {
    if (!cName.trim() || !cUrl.trim()) {
      toast.warn('名称和地址都要填');
      return;
    }
    try {
      await invoke('add_connector', { name: cName.trim(), url: cUrl.trim(), kind: cKind });
      setCName('');
      setCUrl('');
      setCKind('web');
      await reloadConnectors();
      toast.ok('已添加连接器');
    } catch (e) {
      toast.err('添加失败：' + String(e));
    }
  };

  const delConn = async (id: string) => {
    try {
      await invoke('delete_connector', { id });
      if (viewing?.id === id) setViewing(null);
      await reloadConnectors();
    } catch (e) {
      toast.err('删除失败：' + String(e));
    }
  };

  // ── v4.89.0：连接器的「改」（此前只能添加 / 删除，地址写错只能删了重加）──
  // ★ 三项逐项 prompt，任一项取消就整体放弃 —— 不落"改了一半"的连接器。
  //   只把与当前值不同的字段发给后端（后端 update_connector 全是 Option，
  //   没传的字段保持原样）。
  const editConn = async (c: ConnectorView) => {
    const name = window.prompt('连接器名称：', c.name);
    if (name == null || !name.trim()) return;
    const url = window.prompt('数据源地址 URL：', c.url);
    if (url == null || !url.trim()) return;
    const kind = window.prompt('类型（web / rss / json）：', c.kind);
    if (kind == null || !kind.trim()) return;
    try {
      const v = await invoke<ConnectorView>('update_connector', {
        id: c.id,
        name: name.trim() === c.name ? null : name.trim(),
        url: url.trim() === c.url ? null : url.trim(),
        kind: kind.trim() === c.kind ? null : kind.trim(),
      });
      await reloadConnectors();
      if (viewing?.id === c.id) setViewing({ id: v.id, name: v.name, content: v.content ?? '' });
      toast.ok(`已保存「${v.name}」`);
    } catch (e) {
      toast.err('保存失败：' + String(e));
    }
  };

  const fetchConn = async (id: string) => {
    setFetchingId(id);
    try {
      const v = await invoke<ConnectorView>('fetch_connector_now', { id });
      setConnectors((prev) => prev.map((c) => (c.id === id ? v : c)));
      if (v.last_error) {
        toast.warn(`抓取完成但有提示：${v.last_error}`);
      } else {
        toast.ok(`已抓取 ${v.name}`);
      }
      setViewing({ id: v.id, name: v.name, content: v.content ?? '' });
    } catch (e) {
      toast.err('抓取失败：' + String(e));
    } finally {
      setFetchingId('');
    }
  };

  const viewContent = async (id: string, name: string) => {
    try {
      const content = await invoke<string>('connector_content', { id });
      setViewing({ id, name, content });
    } catch (e) {
      toast.err('读取内容失败：' + String(e));
    }
  };

  return (
    <div className="plugins-wrap">
      {/* ══════ ① 本地文档生成 ══════ */}
      <Card>
        <SectionTitle>① 本地文档生成 · 周报导出</SectionTitle>
        <Note>
          把已有的只读收益汇总（记账条数 / 折汇 / 按角色 / 未折汇项）导出成一个真正的 Excel
          文件（.xlsx，三张表）。文件写在本地 <code>%LOCALAPPDATA%\BrickDeck\reports\</code>，
          可直接用 Excel / WPS 打开，绝不操作游戏、绝不外发。
        </Note>
        <div className="bd-row">
          <label className="bd-kv">
            统计周期
            <select
              className="ai-field"
              value={days}
              onChange={(e) => setDays(Number(e.target.value))}
            >
              <option value={7}>近 7 天</option>
              <option value={14}>近 14 天</option>
              <option value={30}>近 30 天</option>
              <option value={90}>近 90 天</option>
            </select>
          </label>
          <label className="bd-kv ai-ctx-note">
            <input
              type="checkbox"
              checked={allGames}
              onChange={(e) => setAllGames(e.target.checked)}
            />
            全部游戏（跨游戏总览）
          </label>
          <Btn kind="primary" disabled={reportBusy} onClick={() => void genReport()}>
            {reportBusy ? '生成中…' : '生成 Excel 周报'}
          </Btn>
        </div>
        {reportPath && (
          <div className="ai-ctx-note bd-ok">已生成：{reportPath}</div>
        )}
      </Card>

      {/* ══════ ② 数据源连接器 ══════ */}
      <Card>
        <SectionTitle>② 数据源连接器 · 只读抓取</SectionTitle>
        <Note>
          命名一个数据源（如金价 / 汇率 / 游戏公告页），点「抓取」用只读方式取回正文，
          存在本地 JSON。<b>只抓不改</b>，不入库、不发送给任何 AI。常见用途：盯金价、汇率、
          官网公告更新。
        </Note>

        <div className="bd-row">
          <input
            className="ai-field"
            placeholder="名称，如：DNF 金价"
            value={cName}
            onChange={(e) => setCName(e.target.value)}
          />
          <input
            className="ai-field"
            placeholder="地址 URL"
            value={cUrl}
            onChange={(e) => setCUrl(e.target.value)}
          />
          <select className="ai-field" value={cKind} onChange={(e) => setCKind(e.target.value)}>
            <option value="web">网页</option>
            <option value="rss">RSS</option>
            <option value="json">JSON 接口</option>
          </select>
          <Btn kind="primary" onClick={() => void addConn()}>
            添加
          </Btn>
        </div>

        {connectors.length === 0 ? (
          <div className="ai-ctx-note">还没有连接器，先添加一个。</div>
        ) : (
          <div className="bd-conn-list">
            {connectors.map((c) => (
              <div key={c.id} className="bd-conn">
                <div className="bd-conn-hd">
                  <b>{c.name}</b>
                  <span className="ai-ctx-note">
                    {c.kind} · {c.url}
                  </span>
                </div>
                <div className="bd-conn-meta ai-ctx-note">
                  {c.last_fetched_ms
                    ? `上次抓取：${new Date(c.last_fetched_ms).toLocaleString()}`
                    : '尚未抓取'}
                  {c.last_status != null ? ` · HTTP ${c.last_status}` : ''}
                  {c.last_error ? ` · ⚠ ${c.last_error}` : ''}
                </div>
                <div className="bd-row">
                  <Btn
                    kind="ghost"
                    disabled={fetchingId === c.id}
                    onClick={() => void fetchConn(c.id)}
                  >
                    {fetchingId === c.id ? '抓取中…' : '抓取'}
                  </Btn>
                  <Btn kind="ghost" onClick={() => void viewContent(c.id, c.name)}>
                    查看内容
                  </Btn>
                  <Btn kind="ghost" onClick={() => void editConn(c)}>
                    编辑
                  </Btn>
                  <Btn kind="ghost" onClick={() => void delConn(c.id)}>
                    删除
                  </Btn>
                </div>
              </div>
            ))}
          </div>
        )}
      </Card>

      {viewing && (
        <Card>
          <SectionTitle>查看内容 · {viewing.name}</SectionTitle>
          <pre className="bd-pre">{viewing.content || '（暂无可显示内容，先点「抓取」）'}</pre>
        </Card>
      )}
    </div>
  );
}
