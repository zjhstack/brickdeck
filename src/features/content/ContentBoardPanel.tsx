// ★ v4.141.0 内容榜与来源台账（独立页签）
//   v4.142.0 增补：CC0 机构真实藏品（载入 / 存入画廊）+ 带出处的人工精选清单导入。
//
// 为什么独立成页：音乐播放器的 13 个榜单页签被 musicCharts.contract.test.ts 钉死，
// 有声书榜 / 图源目录 / 来源合规状态是跨模块的「来源治理」视图，塞进去会同时
// 破坏音乐面板的加性纪律和「避免重复功能」。
//
// 三态纪律：某分区取不到 → 显示具体原因 + 「其他分区照常可用」；
// 0 条 → 如实说明这个分区的数据口径，绝不把它说成「没有内容」。
// A8 同款纪律：CC0 藏品**用户点「载入」才联网**，绝不后台自动抓；原图不落本机。

import { useCallback, useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { Btn, Card, SectionTitle } from '../../design/ui';
import { C } from '../../design/tokens';
import { errText } from '../../design/feedback';

export interface BoardEntry {
  id: string;
  title: string;
  subtitle?: string;
  metric: number;
  metric_label?: string;
  license?: string;
  detail_url?: string;
  note?: string;
  image_url?: string;
  download_url?: string;
  status?: string;
  verified_at?: string;
}

export interface BoardSection {
  code: string;
  title: string;
  status: 'ok' | 'error' | 'hidden';
  error?: string;
  entries: BoardEntry[];
}

interface CuratedItem {
  chart_code: string;
  title: string;
  artist?: string;
  source_name: string;
  source_url: string;
  captured_at: string;
  note?: string;
}

interface CuratedRow {
  id: number;
  chart_code: string;
  title: string;
  artist: string;
  source_name: string;
  source_url: string;
  captured_at: string;
  note: string;
}

const EMPTY_NOTE: Record<string, string> = {
  ab_new: '本机还没有导入过有声书。本榜只按你自己导入的书生成，不从网上编条目。',
  ab_progress: '还没有任何章节留下续播位置。本榜按本机真实的 position_ms 生成。',
  ab_librivox: 'LibriVox 公版目录这次没有返回条目。',
  gallery_sources: '图源目录为空（不该发生，请检查版本）。',
  cc0_artworks: '尚未载入。本页绝不在后台自动联网，点上面的「载入 CC0 公版藏品」才会向两家博物馆官方 API 取数据；没载入 ≠ 没有藏品。',
  source_registry: '来源台账为空（不该发生，请检查版本）。',
};

const IMPORT_EXAMPLE = `[
  {
    "chart_code": "douyin",
    "title": "<歌名>",
    "artist": "<艺人>",
    "source_name": "<出处名，例如：抖音音乐榜 · 人工摘录>",
    "source_url": "https://<出处链接>",
    "captured_at": "2026-11-14",
    "note": "<可选备注>"
  }
]`;

export function ContentBoardPanel() {
  const [sections, setSections] = useState<BoardSection[] | null>(null);
  const [tab, setTab] = useState<string>('ab_new');
  const [loading, setLoading] = useState(false);
  const [err, setErr] = useState('');

  // ── CC0 真实藏品 ──
  const [artworks, setArtworks] = useState<BoardEntry[] | null>(null);
  const [artLoading, setArtLoading] = useState(false);
  const [artErr, setArtErr] = useState('');
  const [saved, setSaved] = useState<Record<string, string>>({});

  // ── 人工精选清单 ──
  const [counts, setCounts] = useState<[number, number] | null>(null);
  const [countsErr, setCountsErr] = useState('');
  const [curatedRows, setCuratedRows] = useState<CuratedRow[] | null>(null);
  const [curatedErr, setCuratedErr] = useState('');
  const [curatedCode, setCuratedCode] = useState<'douyin' | 'guofeng'>('douyin');
  const [importText, setImportText] = useState('');
  const [importMsg, setImportMsg] = useState('');
  const [busy, setBusy] = useState(false);

  const load = useCallback(async () => {
    setLoading(true);
    setErr('');
    try {
      const r = await invoke<BoardSection[]>('list_content_board');
      setSections(r ?? []);
      setTab((prev) => {
        const visible = (r ?? []).filter((s) => s.status !== 'hidden');
        if (visible.length === 0) return prev;
        return visible.some((s) => s.code === prev) ? prev : visible[0].code;
      });
    } catch (e) {
      setSections(null);
      setErr(errText(e));
    } finally {
      setLoading(false);
    }
  }, []);

  const loadCounts = useCallback(async () => {
    setCountsErr('');
    try {
      const r = await invoke<[number, number]>('curated_chart_counts');
      setCounts(r ?? [0, 0]);
    } catch (e) {
      // ★ v4.151.0：读取失败不能显示「0 条」——那是替数据说话。
      setCounts(null);
      setCountsErr(errText(e));
    }
  }, []);

  const loadCurated = useCallback(async (code: 'douyin' | 'guofeng') => {
    setCuratedCode(code);
    setCuratedErr('');
    setCuratedRows(null);
    try {
      const r = await invoke<CuratedRow[]>('list_curated_chart', { code });
      setCuratedRows(r ?? []);
    } catch (e) {
      setCuratedRows(null);
      setCuratedErr(errText(e));
    }
  }, []);

  useEffect(() => {
    void load();
    void loadCounts();
  }, [load, loadCounts]);

  const visible = (sections ?? []).filter((s) => s.status !== 'hidden');
  const sec = visible.find((s) => s.code === tab);

  const copyUrl = (u: string) => {
    void navigator.clipboard.writeText(u).catch(() => {});
  };

  const loadArtworks = async () => {
    setArtLoading(true);
    setArtErr('');
    try {
      const r = await invoke<BoardEntry[]>('list_cc0_artworks', { limit: 12 });
      setArtworks(r ?? []);
    } catch (e) {
      setArtworks(null);
      setArtErr(errText(e));
    } finally {
      setArtLoading(false);
    }
  };

  const saveArtwork = async (x: BoardEntry) => {
    setBusy(true);
    setImportMsg('');
    try {
      await invoke<string>('save_cc0_artwork', {
        req: {
          title: x.title,
          artist: (x.subtitle ?? '').split(' · ')[0] ?? '',
          image_url: x.image_url ?? '',
          download_url: x.download_url ?? '',
          detail_url: x.detail_url ?? '',
          source: x.id.startsWith('clev:') ? 'cleveland' : 'met',
        },
      });
      setSaved((m) => ({ ...m, [x.id]: '已存入' }));
    } catch (e) {
      setSaved((m) => ({ ...m, [x.id]: errText(e) }));
    } finally {
      setBusy(false);
    }
  };

  const doImport = async () => {
    setImportMsg('');
    let items: CuratedItem[];
    try {
      const parsed: unknown = JSON.parse(importText);
      if (!Array.isArray(parsed)) throw new Error('顶层必须是数组');
      items = parsed as CuratedItem[];
    } catch (e) {
      setImportMsg(`JSON 解析失败：${String(e)}`);
      return;
    }
    setBusy(true);
    try {
      const n = await invoke<number>('import_curated_chart', { items });
      setImportMsg(`导入完成：新增 ${n} 条（重复条目已按出处去重忽略）。`);
      setImportText('');
      await loadCounts();
      await load();
      if (curatedRows !== null) await loadCurated(curatedCode);
    } catch (e) {
      setImportMsg(`导入被拒：${errText(e)}`);
    } finally {
      setBusy(false);
    }
  };

  const doClear = async (code: string) => {
    setBusy(true);
    setImportMsg('');
    try {
      const n = await invoke<number>('clear_curated_chart', { code });
      setImportMsg(`已清空 ${code === 'douyin' ? '抖音' : '古风'}清单：${n} 条。`);
      await loadCounts();
      if (code === 'douyin' || code === 'guofeng') await loadCurated(code);
    } catch (e) {
      setImportMsg(`清空失败：${errText(e)}`);
    } finally {
      setBusy(false);
    }
  };

  const pickFile = (f: File | undefined) => {
    if (!f) return;
    const r = new FileReader();
    r.onload = () => setImportText(String(r.result ?? ''));
    r.readAsText(f);
  };

  const badge = (x: BoardEntry) => (
    <>
      {x.status && (
        <span style={{ marginLeft: 8, fontSize: 10.5, color: C.cyan }}>{x.status}</span>
      )}
      {x.verified_at && (
        <span style={{ marginLeft: 6, fontSize: 10.5, color: C.dim2 }}>核实 {x.verified_at}</span>
      )}
    </>
  );

  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
      <Card>
        <SectionTitle>内容榜与来源台账</SectionTitle>
        <div style={{ fontSize: 12, color: C.dim2, lineHeight: 1.8 }}>
          本页只展示「有官方依据」的内容源：授权状态、覆盖范围、可用性与维护信息逐条可查。
          商业曲库、第三方解锁、聚合爬虫、禁再分发的图库一律不进目录；取不到的分区如实标红，
          不拿空列表冒充「没有内容」。
        </div>
        <div style={{ marginTop: 8, display: 'flex', gap: 6, flexWrap: 'wrap' }}>
          <Btn kind="ghost" onClick={() => void load()} title="重新读取内容榜（LibriVox 公版目录会重新拉取）">
            ↻ 重新读取
          </Btn>
          <Btn kind="ghost" onClick={() => void loadArtworks()} disabled={artLoading} title="向两家博物馆官方 API 取 CC0 藏品（仅用户点击时联网）">
            {artLoading ? '正在载入…' : '⬇ 载入 CC0 公版藏品'}
          </Btn>
        </div>
      </Card>

      <Card>
        <SectionTitle>精选清单导入 · 带出处才收</SectionTitle>
        <div style={{ fontSize: 12, color: C.dim2, lineHeight: 1.8 }}>
          抖音开放平台音乐榜权限已于 2024-11 停发并回收，国内其它平台也没有可合法自动采集的开放源。
          抖音歌曲榜 / 古风歌曲榜要出现内容，只能由你导入人工摘录清单；
          <b>每条必须有出处名、出处链接、摘录日期，缺一项整批拒收</b>。本应用不预置、不编造任何条目。
          <br />
          {countsErr ? (
            <span style={{ color: C.orange }}>
              精选条数读取失败：{countsErr}（这是读取失败，不是 0 条）
              <Btn kind="ghost" onClick={() => void loadCounts()}>↻ 重试</Btn>
            </span>
          ) : counts === null ? (
            <span style={{ color: C.dim2 }}>精选条数：正在读取…</span>
          ) : (
            <span>当前：抖音 {counts[0]} 条 · 古风 {counts[1]} 条。</span>
          )}
        </div>
        <div style={{ marginTop: 8, display: 'flex', gap: 6, alignItems: 'center', flexWrap: 'wrap' }}>
          <label style={{ fontSize: 12, color: C.dim2 }}>
            选择 JSON 文件：
            <input
              type="file"
              accept=".json,application/json"
              style={{ marginLeft: 6, fontSize: 12 }}
              onChange={(e) => pickFile(e.target.files?.[0])}
            />
          </label>
        </div>
        <textarea
          value={importText}
          onChange={(e) => setImportText(e.target.value)}
          placeholder={IMPORT_EXAMPLE}
          spellCheck={false}
          style={{
            marginTop: 8,
            width: '100%',
            minHeight: 110,
            boxSizing: 'border-box',
            fontFamily: 'monospace',
            fontSize: 11.5,
            lineHeight: 1.6,
            padding: 8,
            borderRadius: 8,
            border: '1px solid rgba(127,127,127,0.3)',
            background: 'transparent',
            color: C.txt,
          }}
        />
        <div style={{ marginTop: 8, display: 'flex', gap: 6, flexWrap: 'wrap' }}>
          <Btn kind="primary" onClick={() => void doImport()} disabled={busy || !importText.trim()}>
            导入清单
          </Btn>
          <Btn kind="ghost" onClick={() => void doClear('douyin')} disabled={busy} title="只清抖音清单，不动古风">
            清空抖音清单
          </Btn>
          <Btn kind="ghost" onClick={() => void doClear('guofeng')} disabled={busy} title="只清古风清单，不动抖音">
            清空古风清单
          </Btn>
          <Btn kind="ghost" onClick={() => void loadCurated('douyin')} title="读取已导入的抖音清单逐条明细">
            查看抖音明细
          </Btn>
          <Btn kind="ghost" onClick={() => void loadCurated('guofeng')} title="读取已导入的古风清单逐条明细">
            查看古风明细
          </Btn>
        </div>
        {importMsg && (
          <div style={{ marginTop: 8, fontSize: 12, color: C.dim2, lineHeight: 1.8 }}>{importMsg}</div>
        )}
        {(curatedRows !== null || curatedErr) && (
          <div style={{ marginTop: 10, borderTop: '1px solid rgba(127,127,127,0.2)', paddingTop: 8 }}>
            <div style={{ fontSize: 12, color: C.txt, marginBottom: 6 }}>
              {curatedCode === 'douyin' ? '抖音' : '古风'}清单明细
              {curatedRows !== null ? ` · 共 ${curatedRows.length} 条（真实入库行数）` : ''}
            </div>
            {curatedErr ? (
              <div style={{ fontSize: 12, color: C.orange, lineHeight: 1.8 }}>
                <div><b>明细读取失败</b>：{curatedErr}</div>
                <div style={{ color: C.dim2 }}>这是命令层失败，不是「清单为空」。</div>
                <Btn kind="ghost" onClick={() => void loadCurated(curatedCode)}>↻ 重试</Btn>
              </div>
            ) : curatedRows && curatedRows.length === 0 ? (
              <div style={{ fontSize: 12, color: C.dim2, lineHeight: 1.8 }}>
                该榜确实 0 条：本应用不预置、不编造条目。导入后点「↻ 重新读取」。
              </div>
            ) : (
              <div style={{ display: 'flex', flexDirection: 'column', gap: 6 }}>
                {(curatedRows ?? []).map((r) => (
                  <div key={r.id} style={{ fontSize: 11.5, color: C.dim2, lineHeight: 1.7 }}>
                    <b style={{ color: C.txt }}>{r.title}</b>
                    {r.artist ? ` · ${r.artist}` : ''} · 出处：
                    <a href={r.source_url} target="_blank" rel="noopener noreferrer">{r.source_name}</a>
                    {' · 摘录 '}{r.captured_at}
                    {r.note ? ` · ${r.note}` : ''}
                  </div>
                ))}
              </div>
            )}
          </div>
        )}
      </Card>

      {err && (
        <Card>
          <div style={{ fontSize: 12.5, color: C.orange, lineHeight: 1.8 }}>
            <b>内容榜整体取不到</b>：{err}
          </div>
          <div style={{ fontSize: 12, color: C.dim2 }}>这是命令层失败，不是「没有任何内容」。</div>
        </Card>
      )}

      {visible.length > 0 && (
        <div style={{ display: 'flex', flexWrap: 'wrap', gap: 6 }}>
          {visible.map((s) => (
            <Btn
              key={s.code}
              kind={tab === s.code ? 'primary' : 'ghost'}
              onClick={() => setTab(s.code)}
              title={s.title}
            >
              {s.title}
              {s.status === 'error' && <span style={{ color: C.orange, marginLeft: 4 }}>!</span>}
            </Btn>
          ))}
        </div>
      )}

      {loading && <div style={{ fontSize: 12, color: C.dim2, padding: '10px 0' }}>正在读取内容榜…</div>}

      {!loading && sec && (
        <Card>
          <div style={{ fontSize: 13, fontWeight: 600, color: C.txt, marginBottom: 8 }}>{sec.title}</div>

          {sec.code === 'cc0_artworks' ? (
            <>
              <div style={{ fontSize: 11.5, color: C.dim2, lineHeight: 1.8, marginBottom: 8 }}>
                两家 CC0 机构（Met Open Access / Cleveland Open Access）官方 API 逐件核验：
                isPublicDomain=true / share_license_status=CC0 且确有官方图直链。
                可合法下载、可展示、可再分发；本应用<b>只存 URL，原图绝不落本机</b>。
              </div>
              {artErr ? (
                <div style={{ fontSize: 12, color: C.orange, lineHeight: 1.8 }}>
                  <div><b>CC0 藏品取不到</b>：{artErr}</div>
                  <div style={{ color: C.dim2 }}>这不是「没有藏品」，是官方 API 暂时连不上；其他分区照常可用。</div>
                </div>
              ) : artworks === null ? (
                <div style={{ fontSize: 12, color: C.dim2, lineHeight: 1.8 }}>
                  {EMPTY_NOTE.cc0_artworks}
                </div>
              ) : artworks.length === 0 ? (
                <div style={{ fontSize: 12, color: C.orange, lineHeight: 1.8 }}>
                  官方 API 返回 0 条有效藏品。按纪律不把它当成「没有藏品」，请稍后重试。
                </div>
              ) : (
                <>
                  <div style={{ fontSize: 11.5, color: C.dim2, marginBottom: 8 }}>{artworks.length} 件</div>
                  <div style={{ display: 'flex', flexDirection: 'column', gap: 8 }}>
                    {artworks.map((x) => (
                      <div
                        key={x.id}
                        style={{
                          display: 'flex',
                          alignItems: 'flex-start',
                          gap: 10,
                          padding: 8,
                          borderRadius: 8,
                          background: 'rgba(127,127,127,0.06)',
                        }}
                      >
                        {x.image_url && (
                          <img
                            src={x.image_url}
                            alt={x.title}
                            style={{ width: 72, height: 72, objectFit: 'cover', borderRadius: 6, flexShrink: 0 }}
                          />
                        )}
                        <div style={{ minWidth: 0, flex: 1 }}>
                          <div style={{ fontSize: 13, fontWeight: 600, color: C.txt }} title={x.title}>
                            {x.title}
                            {x.license && <span style={{ marginLeft: 8, fontSize: 10.5, color: C.dim2 }}>{x.license}</span>}
                            {badge(x)}
                          </div>
                          {x.subtitle && <div style={{ fontSize: 11.5, color: C.dim2, marginTop: 2 }}>{x.subtitle}</div>}
                          {x.note && <div style={{ fontSize: 11.5, color: C.dim2, lineHeight: 1.7, marginTop: 4 }}>{x.note}</div>}
                        </div>
                        <div style={{ display: 'flex', flexDirection: 'column', gap: 6, flexShrink: 0 }}>
                          <Btn kind="plain" onClick={() => void saveArtwork(x)} disabled={busy} title="存入画廊（只存 URL 与元数据，原图不落盘）">
                            {saved[x.id] === '已存入' ? '✓ 已存入' : '＋ 存入画廊'}
                          </Btn>
                          {x.detail_url && (
                            <Btn kind="plain" onClick={() => copyUrl(x.detail_url ?? '')} title={`复制官方依据链接：${x.detail_url}`}>
                              ↗ 官方出处
                            </Btn>
                          )}
                        </div>
                      </div>
                    ))}
                  </div>
                </>
              )}
            </>
          ) : sec.status === 'error' ? (
            <div style={{ fontSize: 12, color: C.orange, lineHeight: 1.8 }}>
              <div>
                <b>{sec.title}取不到</b>：{sec.error}
              </div>
              <div style={{ color: C.dim2 }}>其他分区照常可用；这不是「没有上榜内容」，是数据源暂时连不上。</div>
            </div>
          ) : sec.entries.length === 0 ? (
            <div style={{ fontSize: 12, color: C.dim2, lineHeight: 1.8 }}>
              {EMPTY_NOTE[sec.code] ?? '还没有数据。'}
            </div>
          ) : (
            <>
              <div style={{ fontSize: 11.5, color: C.dim2, marginBottom: 8 }}>{sec.entries.length} 条</div>
              <div style={{ display: 'flex', flexDirection: 'column', gap: 6 }}>
                {sec.entries.map((x, i) => (
                  <div
                    key={x.id}
                    style={{
                      display: 'flex',
                      alignItems: 'flex-start',
                      gap: 8,
                      padding: '8px 8px',
                      borderRadius: 8,
                      background: i % 2 === 0 ? 'transparent' : 'rgba(127,127,127,0.06)',
                    }}
                  >
                    <span style={{ fontSize: 12, color: C.dim2, width: 20, textAlign: 'right', flexShrink: 0 }}>
                      {i + 1}
                    </span>
                    <div style={{ minWidth: 0, flex: 1 }}>
                      <div style={{ fontSize: 13, fontWeight: 600, color: C.txt }} title={x.title}>
                        {x.title}
                        {x.license && (
                          <span style={{ marginLeft: 8, fontSize: 10.5, color: C.dim2 }}>{x.license}</span>
                        )}
                        {badge(x)}
                      </div>
                      {x.subtitle && (
                        <div style={{ fontSize: 11.5, color: C.dim2, marginTop: 2 }}>{x.subtitle}</div>
                      )}
                      {x.note && (
                        <div style={{ fontSize: 11.5, color: C.dim2, lineHeight: 1.7, marginTop: 4 }}>{x.note}</div>
                      )}
                    </div>
                    {x.metric_label && (
                      <div style={{ fontSize: 12, color: C.txt, flexShrink: 0 }}>
                        {x.metric} <span style={{ color: C.dim2 }}>{x.metric_label}</span>
                      </div>
                    )}
                    {x.detail_url && (
                      <Btn
                        kind="plain"
                        onClick={() => copyUrl(x.detail_url ?? '')}
                        title={`复制官方依据链接：${x.detail_url}`}
                      >
                        ↗
                      </Btn>
                    )}
                  </div>
                ))}
              </div>
            </>
          )}
        </Card>
      )}
    </div>
  );
}
