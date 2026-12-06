// v4.32.0 联网搜索面板 —— 检索 → 看来源 → 抓正文（AI 的"联网半边"）
//
// ★ 诚实纪律（与金价面板同一条）：
//   后端返回 ok=false 时**原样展示失败原因**（空词/超长/连不上/结果被黑名单清空），
//   前端绝不自己补一条"示例结果"、绝不把空列表画成成功。
//   搜索只发不带凭据的 GET，抓回来的只有网页文本，不含本应用任何密钥。

import { useCallback, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { Btn, Card, Empty, Note, SectionTitle, Tag } from '../../design/ui';
import { C } from '../../design/tokens';

export interface SearchHit {
  title: string;
  url: string;
  snippet: string;
  published: string;
  engine: string;
}

export interface SearchSource {
  engine: string;
  ok: boolean;
  error: string;
  count: number;
}

export interface SearchResult {
  query: string;
  hits: SearchHit[];
  sources: SearchSource[];
  ok: boolean;
  error: string;
  blocked: number;
  as_of_ms: number;
}

export interface WebPageText {
  url: string;
  title: string;
  text: string;
  ok: boolean;
  error: string;
}

export interface VerifyResult {
  query: string;
  hits: SearchHit[];
  pages: WebPageText[];
  sources: SearchSource[];
  ok: boolean;
  error: string;
  blocked: number;
  as_of_ms: number;
}

const PRESETS = [
  '魔兽世界 时光服 金价',
  '暗黑破坏神4 国服 上线时间',
  '地下城与勇士 周常 重置时间',
  '逆水寒 搬砖 收益',
];

function hostOf(url: string) {
  try {
    return new URL(url).host;
  } catch {
    return url;
  }
}

export function WebSearchPanel() {
  const [q, setQ] = useState('');
  const [res, setRes] = useState<SearchResult | null>(null);
  const [loading, setLoading] = useState(false);
  const [err, setErr] = useState('');
  const [openUrl, setOpenUrl] = useState<string | null>(null);
  const [page, setPage] = useState<WebPageText | null>(null);
  const [verifying, setVerifying] = useState(false);
  const [verify, setVerify] = useState<VerifyResult | null>(null);

  const doSearch = useCallback((query: string) => {
    const t = query.trim();
    if (!t) {
      setErr('先输入要核实的内容');
      return;
    }
    setLoading(true);
    setErr('');
    setOpenUrl(null);
    setPage(null);
    invoke<SearchResult>('web_search', { query: t })
      .then((r) => setRes(r))
      .catch((e) => {
        setRes(null);
        setErr(String(e));
      })
      .finally(() => setLoading(false));
  }, []);

  // 点某一条 → 抓这条的正文（复用既有 web_fetch，SSRF 守卫一致）
  const readPage = useCallback((url: string) => {
    setOpenUrl(url);
    setPage(null);
    invoke<WebPageText[]>('web_fetch', { urls: [url] })
      .then((r) => setPage(r && r[0] ? r[0] : null))
      .catch((e) => setErr(String(e)));
  }, []);

  // 一键核实：检索 + 把前 3 条正文抓回来，给 AI 当外部资料
  const doVerify = useCallback((query: string) => {
    const t = query.trim();
    if (!t) {
      setErr('先输入要核实的内容');
      return;
    }
    setVerifying(true);
    setErr('');
    invoke<VerifyResult>('web_verify', { query: t, pageLimit: 3 })
      .then((r) => setVerify(r))
      .catch((e) => {
        setVerify(null);
        setErr(String(e));
      })
      .finally(() => setVerifying(false));
  }, []);

  const src = res?.sources?.[0];

  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
      <SectionTitle sub="检索公开网页，拿可点开核验的来源；正文只做只读抓取">
        联网搜索 / 事实核查
      </SectionTitle>

      <Card>
        <div style={{ display: 'flex', gap: 8, alignItems: 'center', flexWrap: 'wrap' }}>
          <input
            value={q}
            onChange={(e) => setQ(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === 'Enter') doSearch(q);
            }}
            placeholder="例如：魔兽世界 时光服 金价（回车即搜）"
            style={{
              flex: 1,
              minWidth: 220,
              background: 'rgba(255,255,255,.04)',
              border: `1px solid ${C.line}`,
              borderRadius: 8,
              color: C.txt,
              padding: '8px 10px',
            }}
          />
          <Btn kind="primary" onClick={() => doSearch(q)} disabled={loading}>
            {loading ? '检索中…' : '检索'}
          </Btn>
          <Btn kind="ghost" onClick={() => doVerify(q)} disabled={verifying || !q.trim()}>
            {verifying ? '核实中…' : '一键核实（含正文）'}
          </Btn>
        </div>

        <div style={{ display: 'flex', gap: 6, marginTop: 10, flexWrap: 'wrap' }}>
          {PRESETS.map((p) => (
            <Tag key={p} color={C.cyan}>
              <button
                type="button"
                onClick={() => {
                  setQ(p);
                  doSearch(p);
                }}
                style={{ background: 'none', border: 0, color: C.cyan, cursor: 'pointer', padding: 0 }}
              >
                {p}
              </button>
            </Tag>
          ))}
        </div>
      </Card>

      {/* 引擎状态：成功/失败都如实摆出来 */}
      {src && (
        <Note kind={src.ok ? 'info' : 'bad'}>
          {src.ok ? (
            <>
              引擎 <b>{src.engine}</b> 返回 <b>{src.count}</b> 条
              {res?.blocked ? ` · 另有 ${res.blocked} 条命中命中黑名单域名，已丢弃（不是真没结果）` : ''}
            </>
          ) : (
            <>
              引擎 <b>{src.engine}</b> 失败：{src.error || res?.error || '未知原因'}
            </>
          )}
        </Note>
      )}

      {err && <Note kind="bad">调用后端失败：{err}</Note>}

      {res && !res.ok && !err && <Note kind="warn">本次没有取到结果：{res.error}</Note>}

      {loading && <Empty title="正在检索公开页面…" desc="只发 GET，不带任何登录态" />}

      {res?.ok && res.hits.length === 0 && !loading && <Empty
            title="这次一次都没搜到"
            desc="换个说法再搜一次试试 —— 关键词太长或太具体时容易搜不到。若你本来要找的是游戏内信息，去「攻略导航」查已收录的内容（不联网、离线可用）。"
          />}

      {res?.ok && res.hits.length > 0 && (
        <div style={{ display: 'flex', flexDirection: 'column', gap: 8 }}>
          {res.hits.map((h) => (
            <Card key={h.url} pad={12}>
              <div style={{ display: 'flex', gap: 8, alignItems: 'baseline', flexWrap: 'wrap' }}>
                <a
                  href={h.url}
                  target="_blank"
                  rel="noreferrer"
                  onClick={(e) => {
                    e.preventDefault();
                    window.open(h.url, '_blank', 'noopener,noreferrer');
                  }}
                  style={{ color: C.cyan, fontWeight: 600, textDecoration: 'none' }}
                  title={h.url}
                >
                  {h.title || h.url}
                </a>
                <Tag color={C.dim}>{hostOf(h.url)}</Tag>
                {h.published && <Tag color={C.dim2}>{h.published}</Tag>}
                <Tag color={C.green}>{h.engine}</Tag>
              </div>

              {h.snippet && (
                <div style={{ color: C.dim, fontSize: 12, marginTop: 6, lineHeight: 1.6 }}>{h.snippet}</div>
              )}

              <div style={{ display: 'flex', gap: 6, marginTop: 8 }}>
                <Btn kind="ghost" onClick={() => readPage(h.url)}>
                  看正文
                </Btn>
                <Btn kind="plain" onClick={() => window.open(h.url, '_blank', 'noopener,noreferrer')}>
                  浏览器打开
                </Btn>
              </div>

              {openUrl === h.url && page && (
                <div
                  style={{
                    marginTop: 8,
                    maxHeight: 260,
                    overflow: 'auto',
                    background: 'rgba(0,0,0,.22)',
                    border: `1px solid ${C.line}`,
                    borderRadius: 8,
                    padding: 10,
                    whiteSpace: 'pre-wrap',
                    fontSize: 12,
                    lineHeight: 1.7,
                    color: C.dim,
                  }}
                >
                  {page.ok ? page.text || '（正文是空的）' : `抓正文失败：${page.error}`}
                </div>
              )}
              {openUrl === h.url && page === null && <div style={{ marginTop: 8, color: C.dim2, fontSize: 12 }}>正在抓正文…</div>}
            </Card>
          ))}
        </div>
      )}

      {verify && (
        <Card pad={12}>
          <div style={{ fontWeight: 600, marginBottom: 6 }}>
            核实「{verify.query}」· 抓回 {verify.pages.filter((p) => p.ok).length}/{verify.pages.length} 条正文
          </div>
          {!verify.ok && <Note kind="warn">{verify.error || '核实没拿到正文'}</Note>}
          {verify.pages.map((p) => (
            <div key={p.url} style={{ marginTop: 8 }}>
              <div style={{ display: 'flex', gap: 6, alignItems: 'baseline', flexWrap: 'wrap' }}>
                <span style={{ color: p.ok ? C.green : C.red }}>{p.ok ? '✓' : '⛌'}</span>
                <a
                  href={p.url}
                  target="_blank"
                  rel="noreferrer"
                  onClick={(e) => {
                    e.preventDefault();
                    window.open(p.url, '_blank', 'noopener,noreferrer');
                  }}
                  style={{ color: C.cyan, textDecoration: 'none' }}
                >
                  {p.title || p.url}
                </a>
              </div>
              <div
                style={{
                  marginTop: 4,
                  maxHeight: 160,
                  overflow: 'auto',
                  background: 'rgba(0,0,0,.22)',
                  border: `1px solid ${C.line}`,
                  borderRadius: 8,
                  padding: 8,
                  whiteSpace: 'pre-wrap',
                  fontSize: 12,
                  lineHeight: 1.7,
                  color: C.dim,
                }}
              >
                {p.ok ? p.text || '（正文是空的）' : `抓正文失败：${p.error}`}
              </div>
            </div>
          ))}
        </Card>
      )}

      <Note kind="info">
        所有结果都来自公开网页的实时检索，带原链接可自行核验；本程序不会把检索结果当成"已核实"的事实，
        只是把线索摆给你和 AI。
      </Note>
    </div>
  );
}
