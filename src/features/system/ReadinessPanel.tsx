// 功能就绪度总览（v4.50.0）
//
// ★ 为什么要有这一页：用户说「软件的很多功能我都没用」。真库只读探针给出的答案是
//   **不是不需要，是用不了** —— 61 张表里 29 张为空：
//   task_completions 0 / exchange_rates 0 / price_records 0 / play_sessions 0 /
//   gold_snapshot 0 / market_quotes 0 / game_versions 0 / backups 0 …
//   而 accounts 25 / characters 39 / task_templates 99 说明投入是真的。
//   ⇒ 这一页把「每一块功能现在到底能不能用、缺什么、点哪补」一次说清。
//
// ⚠️ 只查询、只报告，绝不改用户数据。数据来自后端 capability_report。

import { useCallback, useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { Btn, Card, LoadFailed, Note, SectionTitle, Stat, Tag } from '../../design/ui';
import { C, SEM, fmt } from '../../design/tokens';
import { useLatestAsync } from '../../design/useLatestAsync';

type Dep = { table: string; label: string; rows: number; ok: boolean };
type Capability = {
  code: string;
  name: string;
  tab: string;
  state: string; // ready | partial | empty
  deps: Dep[];
  ready_count: number;
  dep_count: number;
  summary: string;
  missing: string;
  next_step: string;
  urgent: boolean;
  urgent_reason: string;
};
type Report = {
  generated_at: number;
  items: Capability[];
  total: number;
  ready: number;
  partial: number;
  empty: number;
  urgent: number;
};

const STATE_LABEL: Record<string, string> = {
  ready: '能用',
  partial: '缺一半',
  empty: '还没数据',
};
function stateColor(s: string): string {
  if (s === 'ready') return C.green;
  if (s === 'partial') return C.orange;
  return SEM.muted;
}

export function ReadinessPanel({ onGo }: { onGo?: (tab: string) => void }) {
  const [rep, setRep] = useState<Report | null>(null);
  const [loading, setLoading] = useState(true);
  const [err, setErr] = useState<string | null>(null);
  const [onlyBlocked, setOnlyBlocked] = useState(false);

  const run = useLatestAsync();

  const load = useCallback(async () => {
    setLoading(true);
    setErr(null);
    const r = await run(() => invoke<Report>('capability_report'), setRep);
    // ★ 同 v4.46.0 纪律：失败不是「没有内容」，必须在主区域留下来并给重试。
    if (r === 'error') setErr('capability_report 命令没有返回数据。');
    setLoading(false);
  }, [run]);

  useEffect(() => { load(); }, [load]);

  if (loading) {
    return (
      <div className="tb-wrap">
        <SectionTitle>功能就绪度</SectionTitle>
        <div className="tb-loading" role="status">加载中…</div>
      </div>
    );
  }

  if (!rep) {
    return (
      <div className="tb-wrap">
        <SectionTitle>功能就绪度</SectionTitle>
        <LoadFailed what="功能就绪度" err={err} onRetry={() => { setRep(null); void load(); }} />
      </div>
    );
  }

  const shown = onlyBlocked ? rep.items.filter((it) => it.state !== 'ready') : rep.items;

  return (
    <div className="tb-wrap">
      <SectionTitle
        sub="每一块功能现在能不能用、缺什么、点哪补"
        right={<Btn onClick={load}>刷新</Btn>}
      >
        功能就绪度
      </SectionTitle>

      <Note kind="info">
        这一页不替你改任何数据，只回答一个问题：<b>这个功能现在用得起来吗</b>。
        「还没数据」不等于「这一块有问题」，它说的是 —— 相关的数据还没进来。
      </Note>

      <div className="tr-stats">
        <Stat label="功能域" value={fmt(rep.total)} color={C.cyan} />
        <Stat label="能用" value={fmt(rep.ready)} color={rep.ready > 0 ? C.green : SEM.muted} />
        <Stat label="缺一半" value={fmt(rep.partial)} color={rep.partial > 0 ? C.orange : SEM.muted} />
        <Stat label="还没数据" value={fmt(rep.empty)} color={SEM.muted} />
        <Stat label="有风险" value={fmt(rep.urgent)} color={rep.urgent > 0 ? C.red : SEM.muted} />
      </div>

      {rep.urgent > 0 && (
        <Note kind="bad">
          <b>有 {rep.urgent} 项不只是"没用"，是风险：</b>
          {rep.items
            .filter((it) => it.urgent)
            .map((it) => (
              <div key={it.code} style={{ marginTop: 4 }}>
                · <b>{it.name}</b> —— {it.urgent_reason}
              </div>
            ))}
        </Note>
      )}

      <SectionTitle
        right={
          <Btn onClick={() => setOnlyBlocked((v) => !v)}>
            {onlyBlocked ? '显示全部' : '只看用不了的'}
          </Btn>
        }
      >
        逐项（{shown.length} / {rep.total}）
      </SectionTitle>

      {shown.length === 0 ? (
        <Card>
          <div style={{ padding: 12, color: SEM.muted }}>
            {onlyBlocked ? '全部功能域都有数据了。' : '没有可显示的功能域。'}
          </div>
        </Card>
      ) : (
        shown.map((it) => (
          <Card key={it.code} style={{ marginBottom: 8 }}>
            <div className="pr-hd">
              <span className="pr-hd-n">{it.name}</span>
              <Tag color={stateColor(it.state)}>{STATE_LABEL[it.state] ?? it.state}</Tag>
              {it.urgent && <Tag color={C.red}>风险</Tag>}
            </div>

            <div style={{ fontSize: 12, color: SEM.muted, marginTop: 4 }}>
              {it.summary}
              {'　'}
              {it.deps.map((d) => (
                <span key={d.table} style={{ marginRight: 8 }}>
                  {d.label} {fmt(d.rows)}
                </span>
              ))}
            </div>

            {it.missing && (
              <div style={{ fontSize: 12, marginTop: 6 }}>
                <b>缺：</b>
                {it.missing}
              </div>
            )}
            {it.next_step && (
              <div style={{ fontSize: 12, marginTop: 4 }}>
                <b>下一步：</b>
                {it.next_step}
              </div>
            )}
            {onGo && (
              <div style={{ marginTop: 8 }}>
                <Btn onClick={() => onGo(it.tab)}>去「{it.name}」</Btn>
              </div>
            )}
          </Card>
        ))
      )}
    </div>
  );
}
