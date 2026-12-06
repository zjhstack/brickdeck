// T-MAINT-11 公告流
//
// ★ 三条硬约束体现在界面上：
//   1. 只列官方源，界面明示「不抓第三方交易平台」
//   2. 候选默认 pending，必须点「确认」才进倒计时
//   3. 确认前可修正时间——自动解析必然有误，人眼兜底

import { useCallback, useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { toast } from '../../design/toast';

interface Candidate {
  id: number; game_code: string; game_name: string;
  event_type: string; name: string;
  start_at: number | null; end_at: number | null; claim_end_at: number | null;
  client_version: string | null; confidence: string;
  matched_text: string | null; parse_method: string;
  status: string; created_at: number;
}

interface Source {
  id: number;
  /** ★ v4.0.0：一个公告源只属于一款游戏 —— 手动粘贴公告时由它**推导** game_id，
   *  不再让用户手填数字（原先默认值硬编码成 1，会静默挂到错误的游戏上） */
  game_id: number;
  game_code: string; game_name: string;
  name: string; url: string; kind: string; fetch_mode: string;
  enabled: boolean; interval_min: number;
  last_fetched_at: number | null; last_status: string | null;
  note: string | null;
}

/** 与 market::FetchOutcome 同一形状（Rust 侧共用同一个结构体） */
interface FetchOutcome {
  source_id: number;
  status: 'ok' | 'empty' | 'skipped' | 'error';
  http_status: number | null;
  bytes: number | null;
  parsed: number;
  accepted: number;
  error: string | null;
  message: string;
}

const FETCH_MODE_LABEL: Record<string, string> = {
  rss: 'RSS 订阅',
  html_list: '网页列表',
  json_api: 'JSON 接口（暂不支持）',
};

const STATUS_LABEL: Record<string, string> = {
  ok: '成功',
  empty: '无数据',
  error: '失败',
};

const TYPE_LABEL: Record<string, string> = {
  maintenance: '停机维护',
  season_start: '赛季开启',
  activity: '活动',
  milestone: '里程碑',
  launch: '公测/上线',
  announcement: '公告',
};

const METHOD_LABEL: Record<string, string> = {
  explicit_range: '完整范围',
  split_range: '分离范围',
  single_time: '单点时间',
  date_only: '仅日期',
};

const fmt = (ms: number | null) =>
  ms ? new Date(ms).toLocaleString('zh-CN', { month: '2-digit', day: '2-digit', hour: '2-digit', minute: '2-digit' }) : '—';

export function AnnouncementFeed({ gameId }: { gameId: number | null }) {
  const [tab, setTab] = useState<'cand' | 'src' | 'ingest' | 'test'>('cand');
  const [cands, setCands] = useState<Candidate[]>([]);
  const [sources, setSources] = useState<Source[]>([]);
  const [loading, setLoading] = useState(true);
  const [editing, setEditing] = useState<Candidate | null>(null);
  /** 正在抓取的源 id；-1 表示"全部到期源"。抓取期间禁用按钮，避免连点发起并发请求 */
  const [busyId, setBusyId] = useState<number | null>(null);

  const load = useCallback(async () => {
    setLoading(true);
    try {
      const [c, s] = await Promise.all([
        invoke<Candidate[]>('list_candidates', { gameId, status: 'pending' }),
        invoke<Source[]>('list_sources'),
      ]);
      setCands(c);
      setSources(s);
    } catch (e) {
      console.error(e);
      toast.err(`候选与信息源加载失败：${e}`);
    } finally {
      setLoading(false);
    }
  }, [gameId]);

  useEffect(() => { load(); }, [load]);

  const toggleSource = async (id: number, enabled: boolean) => {
    try {
      await invoke('set_source_enabled', { sourceId: id, enabled });
      load();
    } catch (e) {
      console.error(e);
      toast.err(`信息源开关失败：${e}`);
    }
  };

  /** 把一次抓取的结果说清楚：成功 / 无数据 / 跳过 / 失败 各有明确文案，不合并成"完成" */
  const report = (o: FetchOutcome) => {
    if (o.status === 'error') toast.err(o.error || o.message || '抓取失败');
    else if (o.status === 'skipped') toast.info(o.message);
    else if (o.status === 'ok') toast.ok(o.message);
    else toast.info(o.message);
  };

  const fetchOne = async (s: Source) => {
    if (busyId !== null) return;
    setBusyId(s.id);
    try {
      report(await invoke<FetchOutcome>('fetch_announcement_now', { sourceId: s.id }));
      await load();
    } catch (e) {
      toast.err(String(e));
    } finally { setBusyId(null); }
  };

  const fetchAllDue = async () => {
    setBusyId(-1);
    try {
      const out = await invoke<FetchOutcome[]>('fetch_announcement_due');
      if (out.length === 0) {
        toast.info('没有已启用的公告源——先在下面把要抓的源启用');
      } else {
        const err = out.filter((o) => o.status === 'error').length;
        const ok = out.filter((o) => o.status === 'ok').length;
        const empty = out.filter((o) => o.status === 'empty').length;
        const skipped = out.filter((o) => o.status === 'skipped').length;
        const msg = `共 ${out.length} 个已启用源：成功 ${ok} / 无数据 ${empty} / 跳过 ${skipped} / 失败 ${err}`;
        if (err > 0) {
          const first = out.find((o) => o.status === 'error');
          toast.err(`${msg}。首个失败：${first?.error ?? ''}`);
        } else if (ok > 0) {
          toast.ok(msg);
        } else {
          // 全跳过/全无数据也要明说，不能静默
          toast.info(msg);
        }
      }
      await load();
    } catch (e) {
      toast.err(String(e));
    } finally { setBusyId(null); }
  };

  if (loading) return <div className="tb-loading" role="status">加载中…</div>;

  return (
    <div className="af">
      <div className="af-warn">
        <b>只抓官方公告源</b> · 不抓取任何第三方交易平台行情 · 解析结果必须你点「确认」才进倒计时
      </div>

      <div className="af-tabs">
        <button className={tab === 'cand' ? 'af-t on' : 'af-t'} onClick={() => setTab('cand')}>
          待确认 {cands.length > 0 && <span className="af-n">{cands.length}</span>}
        </button>
        <button className={tab === 'src' ? 'af-t on' : 'af-t'} onClick={() => setTab('src')}>公告源</button>
        <button className={tab === 'ingest' ? 'af-t on' : 'af-t'} onClick={() => setTab('ingest')}>手动粘贴</button>
        <button className={tab === 'test' ? 'af-t on' : 'af-t'} onClick={() => setTab('test')}>解析测试</button>
      </div>

      {tab === 'cand' && (
        cands.length === 0 ? (
          <div className="tb-empty">
            <div className="tb-empty-icon">✓</div>
            <div className="tb-empty-title">没有待确认的公告</div>
            <div className="tb-empty-desc">
              启用公告源并抓取后，解析出的候选会显示在这里等你确认。
            </div>
          </div>
        ) : (
          <div className="af-list">
            {cands.map((c) => (
              <div key={c.id} className="af-card">
                <div className="af-hd">
                  <span className="af-g">{c.game_name}</span>
                  <span className="bd bd-gray">{TYPE_LABEL[c.event_type] ?? c.event_type}</span>
                  <span className={`bd ${c.confidence === 'estimate' ? 'bd-warn' : 'bd-gray'}`}>
                    {METHOD_LABEL[c.parse_method] ?? c.parse_method}
                  </span>
                  {c.client_version && <span className="af-v">{c.client_version}</span>}
                </div>
                <div className="af-name">{c.name}</div>
                <div className="af-times">
                  <div><span>开始</span><b>{fmt(c.start_at)}</b></div>
                  <div><span>结束</span><b>{fmt(c.end_at)}</b></div>
                  {c.claim_end_at && (
                    <div className="af-claim"><span>领取截止</span><b>{fmt(c.claim_end_at)}</b></div>
                  )}
                </div>
                {c.matched_text && (
                  <div className="af-match">匹配原文：{c.matched_text}</div>
                )}
                <div className="af-acts">
                  <button className="af-btn" onClick={() => setEditing(c)}>确认并修正</button>
                  <button className="af-btn ghost" onClick={async () => {
                    await invoke('reject_candidate', { candidateId: c.id, note: null });
                    load();
                  }}>忽略</button>
                </div>
              </div>
            ))}
          </div>
        )
      )}

      {tab === 'src' && (
        <div className="af-list">
          <div className="af-hd">
            <button className="af-btn sm" onClick={() => void fetchAllDue()} disabled={busyId !== null}>
              {busyId === -1 ? '抓取中…' : '抓取全部已启用源'}
            </button>
            <span className="af-note">
              只在点击时发一次 GET，不做后台轮询；未到间隔的源会直接跳过
            </span>
          </div>
          {sources.map((s) => (
            <div key={s.id} className={`af-src ${s.enabled ? 'on' : ''}`}>
              <div className="af-hd">
                <span className="af-g">{s.game_name}</span>
                <span className="af-sname">{s.name}</span>
                <span className={s.enabled ? 'bd bd-ok' : 'bd bd-gray'}>
                  {s.enabled ? '已启用' : '未启用'}
                </span>
                <span className="bd bd-gray">
                  {FETCH_MODE_LABEL[s.fetch_mode] ?? s.fetch_mode}
                </span>
                {s.last_status && (
                  <span className={`bd ${s.last_status === 'ok' ? 'bd-ok' : s.last_status === 'error' ? 'bd-warn' : 'bd-gray'}`}>
                    上次：{STATUS_LABEL[s.last_status] ?? s.last_status}
                  </span>
                )}
                {s.last_fetched_at && (
                  <span className="af-note">最近真实抓取 {fmt(s.last_fetched_at)}</span>
                )}
                <button className="af-btn sm" onClick={() => void fetchOne(s)} disabled={busyId !== null}>
                  {busyId === s.id ? '抓取中…' : '立即抓取'}
                </button>
                <button className="af-btn sm" onClick={() => toggleSource(s.id, !s.enabled)}>
                  {s.enabled ? '停用' : '启用'}
                </button>
              </div>
              <div className="af-url">{s.url}</div>
              {s.note && <div className="af-note">{s.note}</div>}
            </div>
          ))}
          <div className="cp-note">
            全部源<b>默认未启用</b>。网页结构会变，自动抓取可能拿到错误内容，
            请确认 URL 有效后再启用。
            <br />
            抓到的原文进 <b>announcement_raw</b>，只有解析出时间范围的才会变成「待确认」候选 ——
            <b>绝不会直接写进倒计时</b>。同一份公告重复抓取会被去重，不会重复产生候选。
          </div>
        </div>
      )}

      {tab === 'test' && <ParseTester />}
      {tab === 'ingest' && <IngestPanel sources={sources} onDone={load} />}

      {editing && (
        <ConfirmDialog
          cand={editing}
          onClose={() => setEditing(null)}
          onDone={() => { setEditing(null); load(); }}
        />
      )}
    </div>
  );
}

function ParseTester() {
  // ★ v4.1.0：这两条默认值以前是**长得像真实公告**的文案
  //   （「9月10日停机维护公告」「维护时间：2026年9月10日 07:00-14:00，客户端 1.0.3.15」）。
  //   问题不是它们假，而是它们**看起来真** —— 一个刚打开本页的人会以为
  //   "软件已经在解析某条真实公告了"，从而误判数据来源。
  //   现在统一加【示例】前缀，并保留同样的日期/版本号结构（解析器要能真的解析出东西，
  //   否则测试器就失去了意义）。
  const [title, setTitle] = useState('【示例】9月10日停机维护公告');
  const [content, setContent] = useState(
    '【示例】维护时间：2026年9月10日 07:00-14:00，客户端 1.0.3.15',
  );
  const [res, setRes] = useState<any>(null);

  const run = async () => {
    try {
      const r = await invoke('preview_parse', { title, content });
      setRes(r);
    } catch (e) {
      console.error(e);
      toast.err(`解析预览失败：${e}`);
    }
  };
  useEffect(() => { run(); }, []);

  return (
    <div className="af-test">
      <div className="cp-form">
        <label className="cp-f">标题
          <input className="cp-in" style={{ minWidth: 260 }} value={title}
            onChange={(e) => setTitle(e.target.value)} />
        </label>
        <label className="cp-f">正文
          <input className="cp-in" style={{ minWidth: 320 }} value={content}
            onChange={(e) => setContent(e.target.value)} />
        </label>
        <button className="cp-run" onClick={run}>解析</button>
      </div>
      {res ? (
        <div className="af-result">
          <div><span>类型</span><b>{TYPE_LABEL[res.event_type] ?? res.event_type}</b></div>
          <div><span>开始</span><b>{fmt(res.start_at)}</b></div>
          <div><span>结束</span><b>{fmt(res.end_at)}</b></div>
          <div><span>领取截止</span><b>{fmt(res.claim_end_at)}</b></div>
          <div><span>版本</span><b>{res.client_version ?? '—'}</b></div>
          <div><span>解析方式</span><b>{METHOD_LABEL[res.parse_method]}</b></div>
          <div><span>匹配原文</span><b>{res.matched_text ?? '—'}</b></div>
        </div>
      ) : (
        <div className="cp-note">未解析出时间信息——没有时间的公告不会产生候选，避免噪音。</div>
      )}
    </div>
  );
}

function ConfirmDialog({ cand, onClose, onDone }: {
  cand: Candidate; onClose: () => void; onDone: () => void;
}) {
  const [name, setName] = useState(cand.name);
  const [start, setStart] = useState(
    cand.start_at ? new Date(cand.start_at).toISOString().slice(0, 16) : ''
  );
  const [end, setEnd] = useState(
    cand.end_at ? new Date(cand.end_at).toISOString().slice(0, 16) : ''
  );
  const [saving, setSaving] = useState(false);
  const [err, setErr] = useState<string | null>(null);

  const save = async () => {
    setSaving(true); setErr(null);
    try {
      await invoke('accept_candidate', {
        req: {
          candidate_id: cand.id,
          start_at: start ? new Date(start).getTime() : null,
          end_at: end ? new Date(end).getTime() : null,
          claim_end_at: cand.claim_end_at,
          name,
          event_type: null,
        },
      });
      onDone();
    } catch (e: any) {
      setErr(typeof e === 'string' ? e : JSON.stringify(e));
    } finally { setSaving(false); }
  };

  return (
    <div className="cd-mask" onClick={onClose}>
      <div className="cd" onClick={(e) => e.stopPropagation()}>
        <div className="cd-title">确认公告事件</div>
        <div className="cd-sub">
          自动解析<b>必然有误</b>，请对照原文核对后再确认。确认后进入倒计时。
        </div>
        <div className="cd-list">
          <div className="cd-row cf-custom">
            <div className="cd-item"><span className="cd-iname">名称</span></div>
            <input className="cd-input" style={{ minWidth: 240 }} value={name}
              onChange={(e) => setName(e.target.value)} />
          </div>
          <div className="cd-row cf-custom">
            <div className="cd-item"><span className="cd-iname">开始</span></div>
            <input className="cd-input" type="datetime-local" value={start}
              onChange={(e) => setStart(e.target.value)} />
          </div>
          <div className="cd-row cf-custom">
            <div className="cd-item"><span className="cd-iname">结束</span></div>
            <input className="cd-input" type="datetime-local" value={end}
              onChange={(e) => setEnd(e.target.value)} />
          </div>
          {cand.matched_text && (
            <div className="af-match">解析依据：{cand.matched_text}</div>
          )}
        </div>
        {err && <div className="cp-hint bad">{err}</div>}
        <div className="cd-actions">
          <button className="cd-btn" onClick={onClose}>取消</button>
          <button className="cd-btn primary" onClick={save} disabled={saving}>
            {saving ? '保存中…' : '确认入库'}
          </button>
        </div>
      </div>
    </div>
  );
}

function IngestPanel({ sources, onDone }: { sources: Source[]; onDone: () => void }) {
  const [title, setTitle] = useState('');
  const [content, setContent] = useState('');
  const [url, setUrl] = useState('');
  const [eid, setEid] = useState('');
  // ★ v4.0.0：原来是 `useState<number>(1)` 两个数字输入框（公告源 ID / 游戏 ID）。
  //   默认 1 指向 id=1 那条记录，用户直接点「提交解析」就会把公告挂到**错误的游戏**上，
  //   而界面上没有任何提示 —— 属于"静默写错数据"，比报错难查得多。
  //   现在改成**从公告源下拉里选**，游戏由所选源推导（一个源只属于一款游戏），
  //   并且初始是空的（必须显式选一次）。
  const [sourceId, setSourceId] = useState<number | ''>('');
  const [msg, setMsg] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const picked = sources.find((s) => s.id === sourceId) ?? null;
  const gameId = picked?.game_id ?? null;

  const submit = async () => {
    if (!title.trim() || !content.trim()) { setMsg('标题和正文都要填'); return; }
    if (sourceId === '' || gameId === null) {
      setMsg('请先选择这条公告来自哪个公告源（游戏由公告源推导，不再手填游戏 ID）');
      return;
    }
    setBusy(true); setMsg(null);
    try {
      const r = await invoke<any>('ingest_announcement', {
        req: {
          source_id: sourceId,
          game_id: gameId,
          title,
          url: url || null,
          content,
          published_at: null,
          external_id: eid || `manual-${Date.now()}`,
        },
      });
      setMsg(r === null
        ? '已保存，但未解析出时间信息（没有时间的公告不产生候选，避免噪音）'
        : `已解析出候选 #${r}，请到「待确认」核对`);
      setTitle(''); setContent(''); setUrl(''); setEid('');
      onDone();
    } catch (e: any) { setMsg(String(e)); }
    finally { setBusy(false); }
  };

  return (
    <div className="af-test">
      <div className="af-warn">
        <b>手动粘贴官方公告</b> · 解析结果只进「待确认」，你点确认后才写进倒计时 ·
        没有时间信息的公告不会产生候选
      </div>
      <div className="cp-form">
        <label className="cp-f">标题
          <input className="cp-in" style={{ minWidth: 260 }} value={title}
            placeholder="如 9月10日停机维护公告"
            onChange={(e) => setTitle(e.target.value)} /></label>
      </div>
      <label className="cp-f">正文（含时间那几句就行）
        <textarea className="cp-in" style={{ minWidth: 420, minHeight: 90 }} value={content}
          placeholder="维护时间：2026年9月10日 07:00-14:00，客户端 1.0.3.15"
          onChange={(e) => setContent(e.target.value)} /></label>
      <div className="cp-form">
        <label className="cp-f">来源链接
          <input className="cp-in" value={url} placeholder="选填"
            onChange={(e) => setUrl(e.target.value)} /></label>
        <label className="cp-f">去重 ID
          <input className="cp-in" value={eid} placeholder="选填，留空自动生成"
            onChange={(e) => setEid(e.target.value)} /></label>
        <label className="cp-f">公告源（所属游戏）
          {sources.length === 0 ? (
            <span className="cp-hint">还没有公告源，请先到「公告源」页添加</span>
          ) : (
            <select
              className="cp-in"
              style={{ minWidth: 260 }}
              value={sourceId}
              onChange={(e) => setSourceId(e.target.value === '' ? '' : Number(e.target.value))}
            >
              <option value="">— 请选择 —</option>
              {sources.map((s) => (
                <option key={s.id} value={s.id}>
                  {s.game_name} · {s.name}
                </option>
              ))}
            </select>
          )}
        </label>
        <button className="af-btn" onClick={submit}
          disabled={busy || sources.length === 0 || sourceId === ''}>
          {busy ? '解析中…' : '提交解析'}
        </button>
      </div>
      {msg && <div className="cp-hint">{msg}</div>}
    </div>
  );
}
