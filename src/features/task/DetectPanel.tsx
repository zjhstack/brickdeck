// 任务完成检测标定 + 一键自动完成（只读感知 + 本软件内勾选）
//
// ⚠️ 本面板只做两件事：
//   1) 让用户框选游戏任务面板的某个"已完成"区域，抓屏生成视觉指纹存库；
//   2) 点「自动完成」时，重新抓屏与指纹做 NCC 匹配，命中后复用与手动勾选
//      完全一致的批量记账路径（earnings.record_batch）—— 在 BrickDeck 自己的账本里勾选。
//   绝不向游戏窗口发任何输入、绝不读游戏内存、绝不注入。

import { useCallback, useEffect, useMemo, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { Card, Btn, Note, Tag, Empty, SectionTitle, Stat } from '../../design/ui';
import { toast } from '../../design/toast';
import { isBlank, finiteIn } from '../../design/validate';

type Win = { hwnd: number; title: string };
type Region = {
  id: number; uuid: string; game_id: number; template_id: number; cycle: string;
  name: string; window_title: string; x: number; y: number; w: number; h: number;
  threshold: number; template_w: number; template_h: number; created_at: number;
};
type DetectOut = {
  region_id: number; matched: boolean; score: number; method: string;
  bmp_base64: string; w: number; h: number;
};
type Summary = {
  regions_checked: number; templates_matched: number; targets_written: number;
  targets_skipped: number; details: any[];
  /** v4.4.0：本次实际写入的清单（带可读名称） */
  written: WrittenItem[];
  /** v4.4.0：本次写入共用的周期键，撤销时原样回传 */
  cycle_key: string;
};
type WrittenItem = {
  template_id: number; account_id: number; character_id: number | null;
  cycle_key: string; template_name: string; account_name: string;
  character_name: string | null;
};
type DetectLog = {
  id: number; region_id: number; region_name: string; detected_at: number;
  matched: boolean; score: number; method: string; thumb_bmp: string;
};

const CYCLES = [
  { k: 'daily', label: '每日' },
  { k: 'weekly', label: '每周' },
  { k: 'monthly', label: '每月' },
  { k: 'seasonal', label: '赛季' },
];

export function DetectPanel({ gameId, gameName }: { gameId: number; gameName: string }) {
  const [wins, setWins] = useState<Win[]>([]);
  const [winTitle, setWinTitle] = useState('');
  const [name, setName] = useState('');
  const [cycle, setCycle] = useState('daily');
  const [x, setX] = useState(0);
  const [y, setY] = useState(0);
  const [w, setW] = useState(220);
  const [h, setH] = useState(60);
  const [threshold, setThreshold] = useState(0.82);
  const [preview, setPreview] = useState<string>('');
  const [regions, setRegions] = useState<Region[]>([]);
  const [busy, setBusy] = useState(false);
  const [lastDetect, setLastDetect] = useState<DetectOut | null>(null);
  const [summary, setSummary] = useState<Summary | null>(null);
  const [ocrOn, setOcrOn] = useState(false);
  const [logs, setLogs] = useState<DetectLog[]>([]);
  useEffect(() => {
    void (async () => {
      try { setLogs(await invoke<DetectLog[]>('list_detection_logs', { gameId, limit: 30 })); }
      catch { /* 日志非关键，静默 */ }
    })();
  }, [gameId]);

  const refreshRegions = useCallback(async () => {
    try { setRegions(await invoke<Region[]>('list_detect_regions', { gameId })); } catch (e) { toast.err(String(e)); }
  }, [gameId]);

  useEffect(() => { void refreshRegions(); }, [refreshRegions]);
  useEffect(() => { void invoke<boolean>('ocr_available').then(setOcrOn).catch(() => setOcrOn(false)); }, []);

  const listWins = useCallback(async () => {
    try { const list = await invoke<Win[]>('list_capture_windows'); setWins(list); }
    catch (e) { toast.err(String(e)); }
  }, []);

  const doPreview = useCallback(async () => {
    try {
      const r = await invoke<{ bmp_base64: string; w: number; h: number }>(
        'capture_preview', { x: Math.round(x), y: Math.round(y), w: Math.round(w), h: Math.round(h) },
      );
      setPreview(r.bmp_base64);
    } catch (e) { toast.err(String(e)); }
  }, [x, y, w, h]);

  const saveRegion = useCallback(async () => {
    if (isBlank(winTitle) || isBlank(name)) { toast.warn('先填「窗口标题」和「区域名称」'); return; }
    // ★ v4.137.0：number 输入框清空后会得到 NaN；阈值是 NaN 时后端
    //   `score >= threshold` 永远不成立（永远检不出），≤0 又恒命中（误打卡）。
    //   坐标 / 宽高非法值还会在 GDI 截屏里变成未定义行为，保存前一律拦下。
    if (![x, y, w, h, threshold].every(Number.isFinite)) {
      toast.warn('区域坐标、宽高与阈值都必须是有效数字');
      return;
    }
    if (w <= 0 || h <= 0) { toast.warn('区域宽高必须大于 0'); return; }
    if (w > 4096 || h > 4096) { toast.warn('区域宽高不能超过 4096 像素'); return; }
    const thr = finiteIn(String(threshold), 0, 1, '相似度阈值');
    if (!thr.ok) { toast.warn(thr.reason); return; }
    setBusy(true);
    try {
      // template_id 暂用 0：检测按区域独立匹配，不绑定具体任务模板；
      // 命中后 auto_complete 仍按「角色未完成」批量记账，逻辑与手动勾选一致。
      const id = await invoke<number>('save_detect_region', {
        gameId, templateId: 0, cycle, name: name.trim(),
        windowTitle: winTitle.trim(), x: Math.round(x), y: Math.round(y),
        w: Math.round(w), h: Math.round(h), threshold: thr.value,
      });
      toast.ok(`已保存检测区域 #${id}（已抓取"已完成"指纹）`);
      setName(''); setPreview('');
      await refreshRegions();
    } catch (e) { toast.err(String(e)); }
    finally { setBusy(false); }
  }, [gameId, templateIdZero(), cycle, name, winTitle, x, y, w, h, threshold, refreshRegions]);

  const detectOne = useCallback(async (id: number) => {
    setBusy(true);
    try {
      const r = await invoke<DetectOut>('detect_region', { regionId: id });
      setLastDetect(r);
      toast.ok(r.matched ? `命中（相似度 ${r.score.toFixed(3)}）` : `未命中（${r.score.toFixed(3)}）`);
    } catch (e) { toast.err(String(e)); }
    finally { setBusy(false); }
  }, []);

  const delRegion = useCallback(async (id: number) => {
    try { await invoke('delete_detect_region', { id }); await refreshRegions(); toast.ok('已删除'); }
    catch (e) { toast.err(String(e)); }
  }, [refreshRegions]);

  const autoComplete = useCallback(async () => {
    setBusy(true);
    try {
      const s = await invoke<Summary>('auto_complete_game', { gameId, cycle });
      setSummary(s);
      const msg = `检测 ${s.regions_checked} 处 · 命中 ${s.templates_matched} · 勾选 ${s.targets_written} · 跳过 ${s.targets_skipped}`;
      if (s.targets_written > 0) toast.ok('自动完成：' + msg); else toast.info('自动完成：' + msg);
    } catch (e) { toast.err(String(e)); }
    finally { setBusy(false); }
  }, [gameId, cycle]);

  // ★ v4.4.0：一键撤销「本次自动勾选」—— 复用 undo_completion_batch，并把写入时的周期键原样回传，
  //   杜绝写撤之间跨过重置点导致键漂移「撤不掉」。文案明确提示「本期收益会相应减少」。
  const undoWritten = useCallback(async (items: WrittenItem[]) => {
    if (items.length === 0) return;
    if (!confirm(`确定撤销本次自动勾选的 ${items.length} 项？\n撤销后本期收益会相应减少。`)) return;
    setBusy(true);
    try {
      const r = await invoke<{ removed: number; missing: number; cycle_key: string }>(
        'undo_completion_batch',
        {
          req: {
            cycle,
            cycleKey: summary?.cycle_key,
            targets: items.map((it) => ({
              template_id: it.template_id,
              account_id: it.account_id,
              character_id: it.character_id,
            })),
          },
        },
      );
      toast.ok(`已撤销 ${r.removed} 项` + (r.missing > 0 ? ` · ${r.missing} 项本来就没记过` : ''));
      setSummary((prev) => prev ? { ...prev, written: [], targets_written: 0 } : prev);
    } catch (e) { toast.err(String(e)); }
    finally { setBusy(false); }
  }, [cycle, summary?.cycle_key]);

  // ★ v4.4.0：逐条撤销某一个误判项
  const undoOne = useCallback(async (it: WrittenItem) => {
    await undoWritten([it]);
  }, [undoWritten]);

  const matched = useMemo(() => regions.length > 0, [regions]);

  return (
    <div className="ver-wrap">
      <SectionTitle sub={`游戏：${gameName || '—'} · 只读截屏识别，绝不操作游戏`}>
        任务完成检测
      </SectionTitle>

      <Note kind="info">
        用法：在游戏任务面板里，框选一个代表「已完成」的区域（如对勾/「已领取」字样），保存为检测区域；
        之后点「自动完成」，本软件重新抓屏与指纹比对，命中即在打卡矩阵里勾选。识别区域需游戏处于窗口/无边框模式（全屏独占可能抓不到）。
      </Note>

      <div className="detect-grid">
        <Card>
          <div className="ui-sec-t" style={{ marginBottom: 10 }}>① 框选并保存检测区域</div>
          <div className="form-row">
            <label>窗口标题</label>
            <div className="form-inline">
              <input
                value={winTitle}
                placeholder="如 诛仙世界"
                onChange={(e) => setWinTitle(e.target.value)}
                list="winlist"
              />
              <Btn kind="plain" onClick={listWins} title="列出当前可见窗口">列举窗口</Btn>
            </div>
            <datalist id="winlist">
              {wins.map((wn) => <option key={wn.hwnd} value={wn.title}>{wn.title}</option>)}
            </datalist>
          </div>
          <div className="form-row">
            <label>区域名称</label>
            <input value={name} placeholder="如 雪山日常-已完成对勾" onChange={(e) => setName(e.target.value)} />
          </div>
          <div className="form-row">
            <label>周期</label>
            <select value={cycle} onChange={(e) => setCycle(e.target.value)}>
              {CYCLES.map((c) => <option key={c.k} value={c.k}>{c.label}</option>)}
            </select>
          </div>
          <div className="form-row">
            <label>区域坐标</label>
            <div className="xy-grid">
              <input type="number" value={x} onChange={(e) => setX(Number(e.target.value))} title="x" />
              <input type="number" value={y} onChange={(e) => setY(Number(e.target.value))} title="y" />
              <input type="number" value={w} onChange={(e) => setW(Number(e.target.value))} title="宽 w" />
              <input type="number" value={h} onChange={(e) => setH(Number(e.target.value))} title="高 h" />
            </div>
          </div>
          <div className="form-row">
            <label>阈值</label>
            <div className="form-inline">
              <input
                type="range" min={0.6} max={0.98} step={0.01}
                value={threshold} onChange={(e) => setThreshold(Number(e.target.value))}
              />
              <span className="thr-val">{threshold.toFixed(2)}</span>
            </div>
          </div>
          <div className="form-actions">
            <Btn kind="ghost" onClick={doPreview} disabled={busy}>抓取预览</Btn>
            <Btn kind="primary" onClick={saveRegion} disabled={busy}>保存检测区域</Btn>
          </div>
          {preview && (
            <div className="preview-box">
              <img src={preview} alt="区域预览" />
              <div className="preview-cap">预览 {w}×{h}（保存时会抓同区域生成"已完成"灰度指纹）</div>
            </div>
          )}
        </Card>

        <Card>
          <div className="ui-sec-t" style={{ marginBottom: 10 }}>② 一键自动完成（本软件内勾选）</div>
          <div className="form-row">
            <label>周期</label>
            <select value={cycle} onChange={(e) => setCycle(e.target.value)}>
              {CYCLES.map((c) => <option key={c.k} value={c.k}>{c.label}</option>)}
            </select>
          </div>
          <Btn kind="primary" onClick={autoComplete} disabled={busy || !matched}
            title={matched ? '重新抓屏比对，命中即勾选' : '请先保存至少一个检测区域'}>
            {busy ? '识别中…' : '自动完成'}
          </Btn>
          {!ocrOn && <Note kind="warn">OCR 未启用（可选增强）。当前仅用模板匹配，请在游戏界面稳定后框选。</Note>}

          {summary && (
            <div className="summary-box">
              <div className="summary-grid">
                <Stat label="检测区域" value={summary.regions_checked} />
                <Stat label="模板命中" value={summary.templates_matched} color="var(--cyan)" />
                <Stat label="勾选完成" value={summary.targets_written} color="var(--green)" />
                <Stat label="跳过" value={summary.targets_skipped} sub="已存在/无数据" />
              </div>
              <div className="ui-sec-s" style={{ marginTop: 8 }}>
                仅在本软件账本内勾选，未向游戏发送任何输入。
              </div>

              {summary.written.length > 0 && (
                <div className="written-box" style={{ marginTop: 10 }}>
                  <div className="written-hd">
                    <b>本次自动勾选了 {summary.written.length} 项</b>
                    <Btn kind="ghost" onClick={() => undoWritten(summary.written)} disabled={busy}
                      title="撤销全部本次自动勾选（本期收益会相应减少）">
                      撤销全部
                    </Btn>
                  </div>
                  <div className="written-list">
                    {summary.written.map((it, i) => (
                      <div className="written-item" key={`${it.template_id}-${it.character_id}-${i}`}>
                        <span className="written-name">
                          {it.character_name ?? '（无角色）'} · {it.account_name}
                        </span>
                        <span className="written-task">{it.template_name}</span>
                        <Btn kind="plain" onClick={() => undoOne(it)} disabled={busy}>撤销</Btn>
                      </div>
                    ))}
                  </div>
                </div>
              )}
            </div>
          )}
        </Card>
      </div>

      <SectionTitle sub={`已保存 ${regions.length} 个检测区域`}>检测区域列表</SectionTitle>
      {regions.length === 0 ? (
        <Empty icon="▦" title="还没有检测区域" desc="在左侧框选一个「已完成」区域并保存，才能用自动完成。" />
      ) : (
        <div className="region-list">
          {regions.map((r) => (
            <Card key={r.id} pad={12}>
              <div className="region-hd">
                <div>
                  <b>{r.name}</b>
                  <Tag color="var(--purple)">{CYCLES.find((c) => c.k === r.cycle)?.label ?? r.cycle}</Tag>
                </div>
                <div className="region-acts">
                  <Btn kind="plain" onClick={() => detectOne(r.id)} disabled={busy}>检测一次</Btn>
                  <Btn kind="ghost" onClick={() => delRegion(r.id)} disabled={busy}>删除</Btn>
                </div>
              </div>
              <div className="region-meta">
                {r.window_title} · 坐标 {r.x},{r.y} · {r.w}×{r.h} · 阈值 {r.threshold.toFixed(2)}
              </div>
            </Card>
          ))}
        </div>
      )}

      {lastDetect && (
        <Card pad={12} style={{ marginTop: 12 }}>
          <div className="ui-sec-t" style={{ marginBottom: 8 }}>
            最近一次识别：{lastDetect.matched
              ? <Tag color="var(--green)" solid>命中</Tag>
              : <Tag color="var(--dim)" solid>未命中</Tag>}
            <span className="thr-val"> 相似度 {lastDetect.score.toFixed(3)}</span>
          </div>
          <img className="detect-thumb" src={lastDetect.bmp_base64} alt="识别截图" />
        </Card>
      )}

      <SectionTitle sub="每次识别留证，可溯源复核">识别日志</SectionTitle>
      {logs.length === 0 ? (
        <Note kind="info">暂无识别记录（做一次检测或「自动完成」后会出现在这里）。</Note>
      ) : (
        <div className="dt-logs">
          {logs.map((l) => (
            <div key={l.id} className="dt-log">
              <img className="dt-log-thumb" src={l.thumb_bmp} alt="识别缩略图" />
              <div className="dt-log-info">
                <div className="dt-log-name">{l.region_name}</div>
                <div className="dt-log-meta">
                  <Tag color={l.matched ? 'var(--green)' : 'var(--dim)'} solid>{l.matched ? '命中' : '未命中'}</Tag>
                  <span>相似度 {l.score.toFixed(3)}</span>
                  <span>{new Date(l.detected_at).toLocaleString()}</span>
                </div>
              </div>
            </div>
          ))}
        </div>
      )}
    </div>
  );
}

// 占位：template_id 当前固定为 0（检测按区域独立匹配，不绑定具体任务模板）。
function templateIdZero() { return 0; }
