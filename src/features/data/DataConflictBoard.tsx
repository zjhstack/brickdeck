// M-A0 数据冲突复核（下一步开发规划里程碑 A0）
//
// ★ 本页只做「核对 + 记录决策」，绝不自动改用户的任务数据。
//   外部参考值仅作对照；选「改为外部值」后，真正的改值需用户据此重新生成种子。
//   这一约束与项目红线（每个数字可溯源、系统不替用户改数）一致。

import { useCallback, useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { Btn } from '../../design/ui';

interface ConflictRecord {
  id: string;
  task_code: string;
  item: string;
  db_min: number | null;
  db_max: number | null;
  db_note: string | null;
  db_confidence: string | null;
  external_min: number;
  external_max: number;
  external_unit: string;
  external_source: string;
  external_as_of: string;
  question: string;
  resolution: string | null;
  chosen_min: number | null;
  chosen_max: number | null;
  decided_note: string | null;
}

type Resolution = 'keep' | 'adopt' | 'pending';

const fmt = (v: number | null): string => (v == null ? '—' : v.toLocaleString('zh-CN'));

export function DataConflictBoard() {
  const [recs, setRecs] = useState<ConflictRecord[] | null>(null);
  const [loading, setLoading] = useState(true);
  const [busyId, setBusyId] = useState<string | null>(null);
  const [msg, setMsg] = useState<string | null>(null);

  const load = useCallback(async () => {
    setLoading(true);
    setMsg(null);
    try {
      const r = await invoke<ConflictRecord[]>('list_data_conflicts');
      setRecs(r);
    } catch (e) {
      // 这里**故意不再弹 toast**：下面 `if (!recs)` 已经渲染了
      // 独立错误态 + 重试入口，再叠一条浮层提示只是重复打扰。
      console.error(e);
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => { load(); }, [load]);

  if (loading) return <div className="tb-loading" role="status">加载中…</div>;
  // 失败必须给出独立错误态 + 重试入口，不能只留一行字让用户去重启软件
  if (!recs) return (
    <div className="tb-loading tb-nospin" role="alert">
      加载失败
      <Btn kind="primary" onClick={() => void load()}>重试</Btn>
    </div>
  );

  // ★ v4.1.0：补**空列表态**。此前这里没有这一分支，`recs.map(...)` 在空数组上渲染出
  //   统计卡 + 警告条 + 一片空白 —— 用户分不清是「**真的没有冲突**」还是「**扫描没跑 / 坏了**」。
  //   「空白」是最贵的一种 UI：它把两种完全相反的含义映射成同一张脸。
  //   与「没有数据」和「取不到」必须分开说是同一条铁律。
  if (recs.length === 0) return (
    <div className="tb-empty">
      <div className="tb-empty-icon">✓</div>
      <div className="tb-empty-title">没有需要核对的冲突</div>
      <div className="tb-empty-desc">
        本页列出的是「<b>你自己录入的实测值</b>」与「<b>外部参考值</b>」对不上的记录。
        现在一条都没有 —— 说明<b>扫描跑过了、结果是空</b>，不是加载失败。<br />
        若你刚更新过任务数据，可以点下面再看一次。
      </div>
      <Btn kind="primary" onClick={() => void load()}>重新扫描</Btn>
    </div>
  );

  const unresolved = recs.filter((r) => r.resolution == null).length;

  const resolve = async (r: ConflictRecord, resolution: Resolution, note: string) => {
    setBusyId(r.id);
    setMsg(null);
    try {
      const chosen_min = resolution === 'keep' ? r.db_min : resolution === 'adopt' ? r.external_min : null;
      const chosen_max = resolution === 'keep' ? r.db_max : resolution === 'adopt' ? r.external_max : null;
      await invoke('resolve_data_conflict', {
        req: { conflict_id: r.id, resolution, chosen_min, chosen_max, note: note || null },
      });
      await load();
      setMsg(`已记录核对结论：${r.task_code} → ${resolution === 'keep' ? '保留实测值' : resolution === 'adopt' ? '改为外部值' : '暂标待定'}`);
    } catch (e: any) {
      setMsg(String(e));
    } finally {
      setBusyId(null);
    }
  };

  return (
    <div className="sl">
      <div className="sl-top">
        <div className="sl-score">
          <div className="sl-sv" style={{ color: unresolved > 0 ? '#FCA5A5' : '#6EE7B7' }}>
            {recs.length - unresolved}
          </div>
          <div className="sl-sl">已核对 / 共 {recs.length}</div>
        </div>
        <div className="sl-counts">
          <div className="sl-c review"><b>{unresolved}</b><span>待核对</span></div>
          <div className="sl-c expired"><b>{recs.length}</b><span>已知冲突</span></div>
        </div>
        <button className="sl-rescan" onClick={load}>重新加载</button>
      </div>

      {msg && <div className="cp-hint">{msg}</div>}

      <div className="af-warn">
        ⚠ 本页只做 <b>核对与记录决策</b>，<b>绝不自动改你的任务数据</b>。外部参考值仅作对照；
        选「改为外部值」后，真正的改值需你据此重新生成种子。
      </div>

      {recs.map((r) => (
        <ConflictCard key={r.id} r={r} busy={busyId === r.id} onResolve={resolve} />
      ))}
    </div>
  );
}

function ConflictCard({
  r,
  busy,
  onResolve,
}: {
  r: ConflictRecord;
  busy: boolean;
  onResolve: (r: ConflictRecord, resolution: Resolution, note: string) => void;
}) {
  const [note, setNote] = useState(r.decided_note || '');
  const ratio =
    r.db_max && r.external_max ? r.external_max / Math.max(r.db_max, 1) : null;
  const tag =
    r.resolution === 'keep'
      ? '保留实测'
      : r.resolution === 'adopt'
        ? '改为外部'
        : r.resolution === 'pending'
          ? '暂标待定'
          : null;

  return (
    <div className={`af-src ${r.resolution ? 'on' : ''}`}>
      <div className="af-hd">
        <b>{r.task_code}</b>
        <span style={{ color: 'var(--dim)' }}>· {r.item}</span>
        {tag && (
          <span
            style={{
              marginLeft: 'auto',
              fontSize: 12,
              padding: '2px 8px',
              borderRadius: 999,
              background: 'var(--accent2, #2b3a55)',
              color: '#cfe0ff',
            }}
          >
            {tag}
          </span>
        )}
      </div>

      <div
        style={{
          display: 'flex',
          gap: 10,
          alignItems: 'stretch',
          margin: '8px 0',
          flexWrap: 'wrap',
        }}
      >
        <div style={{ flex: 1, minWidth: 160, background: 'rgba(255,255,255,0.04)', borderRadius: 8, padding: 10 }}>
          <div style={{ fontSize: 12, opacity: 0.7 }}>库内当前值</div>
          <div style={{ fontSize: 18, fontWeight: 700 }}>
            {fmt(r.db_min)} ~ {fmt(r.db_max)}
          </div>
          {r.db_confidence && (
            <div style={{ fontSize: 12, opacity: 0.7 }}>置信：{r.db_confidence}</div>
          )}
          {r.db_note && (
            <div style={{ fontSize: 12, opacity: 0.7, marginTop: 4 }}>{r.db_note}</div>
          )}
        </div>
        <div style={{ alignSelf: 'center', opacity: 0.5, fontWeight: 700 }}>vs</div>
        <div style={{ flex: 1, minWidth: 160, background: 'rgba(255,255,255,0.04)', borderRadius: 8, padding: 10 }}>
          <div style={{ fontSize: 12, opacity: 0.7 }}>外部参考</div>
          <div style={{ fontSize: 18, fontWeight: 700 }}>
            {fmt(r.external_min)} ~ {fmt(r.external_max)}
          </div>
          <div style={{ fontSize: 12, opacity: 0.7 }}>{r.external_unit}</div>
          <div style={{ fontSize: 12, opacity: 0.7 }}>{r.external_source}（{r.external_as_of}）</div>
          {ratio != null && (
            <div style={{ fontSize: 12, color: ratio > 2 ? '#FCA5A5' : '#FDBA74', marginTop: 4 }}>
              倍数 ≈ {ratio.toFixed(1)}×
            </div>
          )}
        </div>
      </div>

      <div className="cp-note">{r.question}</div>

      <div style={{ display: 'flex', gap: 8, flexWrap: 'wrap', alignItems: 'center', marginTop: 8 }}>
        <button className="af-btn" disabled={busy} onClick={() => onResolve(r, 'keep', note)}>
          保留我的实测值
        </button>
        <button className="af-btn" disabled={busy} onClick={() => onResolve(r, 'adopt', note)}>
          改为外部参考值
        </button>
        <button className="af-btn" disabled={busy} onClick={() => onResolve(r, 'pending', note)}>
          暂标待定
        </button>
        <input
          className="cp-in"
          style={{ flex: 1, minWidth: 220 }}
          placeholder="核对依据（建议填写：版本 / 口径 / 实测时间）"
          value={note}
          onChange={(e) => setNote(e.target.value)}
        />
      </div>
    </div>
  );
}
