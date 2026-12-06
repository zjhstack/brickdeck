// ★ v4.150.0：图片源配置 + 浏览 + 下载（画廊内入口）
//
// 边界：
//   · 只列「明确允许下载/展示」的机构源；不可用源也列出来但显示原因，且不允许打开开关。
//   · 原图不落本机：存入画廊 = 官方原图 URL（kind=remote）+ 400px 缩略图链路；
//     「下载」是现取现交给用户，不进入应用缓存。
//   · 每个源独立三态：某源 403/超时，不影响其他源；错误原样显示，不伪装空列表。

import { useCallback, useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { Btn, Empty, LoadFailed, Modal, Note, Skeleton, Tag } from '../../design/ui';
import { C } from '../../design/tokens';
import { toast } from '../../design/toast';

interface ImageSourceInfo {
  key: string;
  label: string;
  license: string;
  note: string;
  enabled: boolean;
  query: string;
  available: boolean;
  unavailable_reason: string;
}
interface ImageHit {
  id: string;
  title: string;
  author: string;
  thumb_url: string;
  full_url: string;
  page_url: string;
  source: string;
  license: string;
  width: number;
  height: number;
  date: string;
  note: string;
}
interface SourceHealth {
  key: string;
  ok: boolean;
  count: number;
  elapsed_ms: number;
  note: string;
}

function safeName(s: string): string {
  return (s || 'image').replace(/[\\/:*?"<>|\r\n]+/g, '_').slice(0, 60);
}

export function ImageSourceBrowser({
  onClose,
  onSaved,
}: {
  onClose: () => void;
  onSaved?: () => void;
}) {
  const [sources, setSources] = useState<ImageSourceInfo[] | null>(null);
  const [srcErr, setSrcErr] = useState('');
  const [active, setActive] = useState('');
  const [q, setQ] = useState('');
  const [hits, setHits] = useState<ImageHit[] | null>(null);
  const [state, setState] = useState<'idle' | 'loading' | 'ok' | 'error'>('idle');
  const [err, setErr] = useState('');
  const [busyKey, setBusyKey] = useState('');
  const [health, setHealth] = useState<Record<string, SourceHealth>>({});

  const loadSources = useCallback(async () => {
    setSrcErr('');
    try {
      const rows = await invoke<ImageSourceInfo[]>('list_image_sources');
      setSources(rows);
      const first = rows.find((r) => r.available && r.enabled) ?? rows.find((r) => r.available);
      if (first && !active) {
        setActive(first.key);
        setQ(first.query);
      }
    } catch (e) {
      setSrcErr(String(e));
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  useEffect(() => {
    void loadSources();
  }, [loadSources]);

  const search = useCallback(
    async (key: string, query: string) => {
      if (!key) return;
      setActive(key);
      setState('loading');
      setErr('');
      try {
        const rows = await invoke<ImageHit[]>('search_image_source', {
          source: key,
          query: query.trim() || null,
          limit: 12,
        });
        setHits(rows);
        setState('ok');
      } catch (e) {
        setErr(String(e));
        setState('error');
        setHits(null);
      }
    },
    [],
  );

  const toggle = useCallback(
    async (s: ImageSourceInfo) => {
      try {
        await invoke('set_image_source', {
          key: s.key,
          enabled: !s.enabled,
          query: null,
        });
        await loadSources();
      } catch (e) {
        toast.warn(String(e));
      }
    },
    [loadSources],
  );

  const saveQuery = useCallback(
    async (s: ImageSourceInfo, query: string) => {
      try {
        await invoke('set_image_source', { key: s.key, enabled: null, query });
        toast.info('默认检索词已保存');
        await loadSources();
      } catch (e) {
        toast.warn(String(e));
      }
    },
    [loadSources],
  );

  const check = useCallback(async (key: string) => {
    setBusyKey(key);
    try {
      const h = await invoke<SourceHealth>('check_image_source', { source: key });
      setHealth((m) => ({ ...m, [key]: h }));
      const msg = `${h.ok ? '可达' : '不可用'}：${h.note}（${h.elapsed_ms}ms）`;
      if (h.ok) toast.info(msg);
      else toast.warn(msg);
    } catch (e) {
      toast.warn(String(e));
    } finally {
      setBusyKey('');
    }
  }, []);

  const saveToGallery = useCallback(
    async (hit: ImageHit) => {
      setBusyKey(`save:${hit.id}`);
      try {
        await invoke<string>('save_image_source_to_gallery', {
          source: hit.source,
          id: hit.id,
          title: hit.title || '未命名图片',
          author: hit.author || null,
          fullUrl: hit.full_url || null,
          pageUrl: hit.page_url || null,
        });
        toast.info('已存入画廊（原图仅存官方 URL，不落本机）');
        onSaved?.();
      } catch (e) {
        toast.warn(`存入失败：${String(e)}`);
      } finally {
        setBusyKey('');
      }
    },
    [onSaved],
  );

  const download = useCallback(async (hit: ImageHit) => {
    setBusyKey(`dl:${hit.id}`);
    try {
      const full = await invoke<string>('resolve_image_source_full', {
        source: hit.source,
        id: hit.id,
        fullUrl: hit.full_url || null,
      });
      const dataUrl = await invoke<string>('fetch_remote_image_data', { url: full });
      const a = document.createElement('a');
      const ext = (full.split('?')[0].match(/\.(jpe?g|png|webp|gif)$/i)?.[1] ?? 'jpg').toLowerCase();
      a.href = dataUrl;
      a.download = `${safeName(hit.title)}-${hit.source}.${ext === 'jpeg' ? 'jpg' : ext}`;
      document.body.appendChild(a);
      a.click();
      a.remove();
      toast.info('已下载到本机下载目录');
    } catch (e) {
      toast.warn(`下载失败：${String(e)}`);
    } finally {
      setBusyKey('');
    }
  }, []);

  const activeInfo = sources?.find((s) => s.key === active);

  return (
    <Modal title="图片源 · 检索与下载" onClose={onClose} width={920}>
      {srcErr && <LoadFailed what="图片源配置" err={srcErr} onRetry={() => void loadSources()} />}
      {!srcErr && sources === null && <Skeleton rows={4} />}
      {sources && (
        <div style={{ display: 'grid', gridTemplateColumns: '220px minmax(0,1fr)', gap: 12 }}>
          <div style={{ display: 'flex', flexDirection: 'column', gap: 6 }}>
            {sources.map((s) => (
              <div
                key={s.key}
                style={{
                  border: `1px solid ${active === s.key ? 'rgba(34,211,238,.5)' : C.line}`,
                  background: active === s.key ? 'rgba(34,211,238,.07)' : 'transparent',
                  borderRadius: 9,
                  padding: 8,
                }}
              >
                <button
                  type="button"
                  onClick={() => {
                    setActive(s.key);
                    setQ(s.query);
                    setHits(null);
                    setState('idle');
                  }}
                  style={{
                    display: 'flex',
                    flexDirection: 'column',
                    gap: 2,
                    background: 'none',
                    border: 'none',
                    color: C.txt,
                    textAlign: 'left',
                    cursor: 'pointer',
                    width: '100%',
                    padding: 0,
                  }}
                >
                  <span style={{ fontSize: 12.5, fontWeight: 600 }}>
                    {s.label}
                    {!s.available && <span style={{ color: C.orange, fontSize: 10 }}> · 未接入</span>}
                  </span>
                  <span style={{ fontSize: 10.5, color: C.dim2 }}>{s.license}</span>
                </button>
                <div style={{ display: 'flex', alignItems: 'center', gap: 6, marginTop: 6 }}>
                  <label style={{ display: 'flex', alignItems: 'center', gap: 4, fontSize: 10.5, color: C.dim }}>
                    <input
                      type="checkbox"
                      checked={s.enabled}
                      disabled={!s.available}
                      onChange={() => void toggle(s)}
                    />
                    启用
                  </label>
                  <div style={{ flex: 1 }} />
                  {s.available && (
                    <button
                      type="button"
                      onClick={() => void check(s.key)}
                      disabled={busyKey === s.key}
                      style={{ background: 'none', border: 'none', color: C.cyan, fontSize: 10.5, cursor: 'pointer' }}
                    >
                      {busyKey === s.key ? '体检中' : '体检'}
                    </button>
                  )}
                </div>
                {health[s.key] && (
                  <div style={{ fontSize: 10, color: health[s.key].ok ? C.green : C.orange, marginTop: 3, lineHeight: 1.5 }}>
                    {health[s.key].note} · {health[s.key].elapsed_ms}ms
                  </div>
                )}
                {!s.available && (
                  <div style={{ fontSize: 10, color: C.dim2, marginTop: 4, lineHeight: 1.5 }}>
                    {s.unavailable_reason}
                  </div>
                )}
              </div>
            ))}
            <Note>
              只接允许下载/展示的机构源。原图不落本机：存入画廊只保存官方 URL；下载是现取现交给你。
            </Note>
          </div>

          <div style={{ display: 'flex', flexDirection: 'column', gap: 8, minWidth: 0 }}>
            <div style={{ display: 'flex', gap: 6, alignItems: 'center', flexWrap: 'wrap' }}>
              <input
                value={q}
                onChange={(e) => setQ(e.target.value)}
                onKeyDown={(e) => e.key === 'Enter' && active && void search(active, q)}
                placeholder={activeInfo ? `${activeInfo.label} 检索词（英文更准）` : '检索词'}
                style={{
                  flex: 1,
                  minWidth: 180,
                  padding: '6px 10px',
                  borderRadius: 8,
                  border: `1px solid ${C.line}`,
                  background: 'rgba(0,0,0,.25)',
                  color: C.txt,
                  fontSize: 12,
                  outline: 'none',
                }}
              />
              <Btn kind="primary" onClick={() => active && void search(active, q)} disabled={!active}>
                检索
              </Btn>
              {activeInfo && (
                <Btn onClick={() => void saveQuery(activeInfo, q)} title="保存为这个源的默认检索词">
                  存为默认
                </Btn>
              )}
            </div>

            {activeInfo && (
              <div style={{ fontSize: 10.5, color: C.dim2 }}>
                {activeInfo.note}
                {!activeInfo.enabled && activeInfo.available && (
                  <span style={{ color: C.orange }}> · 该源当前未启用（仍可手动检索）</span>
                )}
              </div>
            )}

            {state === 'error' && (
              <LoadFailed
                what={activeInfo?.label ?? '图片源'}
                err={err}
                onRetry={() => active && void search(active, q)}
              />
            )}
            {state === 'loading' && <Skeleton rows={4} />}
            {state === 'idle' && (
              <Empty icon="🖼" title="选一个源并检索" desc="结果可直接存入画廊，或下载到本机。NASA 源在下载时才解析原图，避免列表阶段慢。" />
            )}
            {state === 'ok' && hits && hits.length === 0 && (
              <Empty icon="🖼" title="没有结果" desc="换个英文关键词，或换一个源。" />
            )}
            {state === 'ok' && hits && hits.length > 0 && (
              <div
                style={{
                  display: 'grid',
                  gridTemplateColumns: 'repeat(auto-fill, minmax(180px, 1fr))',
                  gap: 8,
                  maxHeight: '58vh',
                  overflow: 'auto',
                  paddingRight: 4,
                }}
              >
                {hits.map((h) => (
                  <div
                    key={`${h.source}:${h.id}`}
                    style={{
                      border: `1px solid ${C.line}`,
                      borderRadius: 9,
                      overflow: 'hidden',
                      background: C.card,
                      display: 'flex',
                      flexDirection: 'column',
                    }}
                  >
                    <div style={{ aspectRatio: '4 / 3', background: '#0d1420', position: 'relative' }}>
                      {h.thumb_url ? (
                        <img
                          src={h.thumb_url}
                          alt=""
                          loading="lazy"
                          decoding="async"
                          style={{ width: '100%', height: '100%', objectFit: 'cover' }}
                          onError={(e) => {
                            (e.currentTarget as HTMLImageElement).style.display = 'none';
                          }}
                        />
                      ) : (
                        <div style={{ display: 'grid', placeItems: 'center', height: '100%', color: C.dim2 }}>🖼</div>
                      )}
                      <span style={{ position: 'absolute', left: 5, bottom: 5 }}>
                        <Tag>{h.source}</Tag>
                      </span>
                    </div>
                    <div style={{ padding: 7, display: 'flex', flexDirection: 'column', gap: 3, flex: 1 }}>
                      <div
                        style={{
                          fontSize: 11.5,
                          color: C.txt,
                          display: '-webkit-box',
                          WebkitLineClamp: 2,
                          WebkitBoxOrient: 'vertical',
                          overflow: 'hidden',
                          minHeight: 30,
                        }}
                        title={h.title}
                      >
                        {h.title || '未命名'}
                      </div>
                      <div style={{ fontSize: 10, color: C.dim2, overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>
                        {h.author || '作者未标注'}
                        {h.date ? ` · ${h.date}` : ''}
                      </div>
                      <div style={{ display: 'flex', gap: 5, marginTop: 2 }}>
                        <Btn
                          kind="primary"
                          onClick={() => void saveToGallery(h)}
                          disabled={busyKey === `save:${h.id}`}
                        >
                          {busyKey === `save:${h.id}` ? '存入中…' : '存入画廊'}
                        </Btn>
                        <Btn onClick={() => void download(h)} disabled={busyKey === `dl:${h.id}`}>
                          {busyKey === `dl:${h.id}` ? '下载中…' : '下载'}
                        </Btn>
                      </div>
                    </div>
                  </div>
                ))}
              </div>
            )}
          </div>
        </div>
      )}
    </Modal>
  );
}
