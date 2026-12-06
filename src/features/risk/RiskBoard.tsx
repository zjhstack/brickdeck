// 风险总览评估面（v4.6.0 / M-C 风险族 T-G01–G07）
//
// ⚠️ 只评估、不操作。数据来自后端 risk_assessment（纯查询）。
//   每一条风险都带「证据」——展示数据实际说了什么。

import { useCallback, useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { Btn, Card, Empty, LoadFailed, Note, SectionTitle, Stat, Tag } from '../../design/ui';
import { C, fmt } from '../../design/tokens';
import { useLatestAsync } from '../../design/useLatestAsync';

type RiskItem = {
  code: string;
  title: string;
  level: string; // high | mid | low | info
  text: string;
  evidence: string;
};
type RiskReport = {
  game_code: string | null;
  game_name: string | null;
  generated_at: number;
  items: RiskItem[];
  max_level: string;
  summary: string;
};

function riskColor(level: string): string {
  if (level === 'high') return C.red;
  if (level === 'mid') return C.orange;
  if (level === 'low') return C.cyan;
  return C.blue; // info
}
const RISK_LABEL: Record<string, string> = { high: '高', mid: '中', low: '低', info: '提示' };

export function RiskBoard({ gameId }: { gameId: number }) {
  const [data, setData] = useState<RiskReport | null>(null);
  const [loading, setLoading] = useState(true);
  // ★ v4.46.0：加载失败要留在主区域显示（不再是只闪一下的 toast）
  const [err, setErr] = useState<string | null>(null);

  const run = useLatestAsync();

  const load = useCallback(async () => {
    setLoading(true);
    setErr(null);
    const res = await run(
      () => invoke<RiskReport>('risk_assessment', { gameId }),
      setData,
    );
    if (res === 'stale') return;
    // ★ v4.46.0：失败不只靠 toast（一闪而过），主区域要如实显示并给重试
    if (res === 'error') setErr('risk_assessment 命令没有返回数据。');
    setLoading(false);
  }, [gameId, run]);

  useEffect(() => { load(); }, [load]);

  if (loading) {
    return (
      <div className="tb-wrap">
        <SectionTitle>风险总览</SectionTitle>
        <div className="tb-loading" role="status">加载中…</div>
      </div>
    );
  }

  if (!data) {
    return (
      <div className="tb-wrap">
        <SectionTitle>风险总览</SectionTitle>
        {/* ★ v4.46.0：这不是"没有可评估的内容"，是**读取失败**。
            旧文案把责任推给用户的数据库，而真库是好的。 */}
        <LoadFailed what="风险总览" err={err} onRetry={() => { setData(null); void load(); }} />
      </div>
    );
  }

  const scope = data.game_name
    ? `当前游戏：${data.game_name}（${data.game_code}）`
    : '未选择具体游戏，以下为通用提示';

  const highs = data.items.filter((i) => i.level === 'high').length;
  const mids = data.items.filter((i) => i.level === 'mid').length;

  return (
    <div className="tb-wrap">
      <SectionTitle
        sub="只评估、不操作；每条风险都附数据证据"
        right={<Btn onClick={load}>刷新</Btn>}
      >
        风险总览
      </SectionTitle>

      <Note kind="warn">
        <b>这是只读评估，不是操作入口。</b> 所有结论来自你自己的本地数据，
        既不读游戏内存、也不代你做任何事。发现风险请自行判断。
      </Note>

      <div className="tr-stats">
        <Stat label="当前游戏" value={data.game_name ?? '通用'} />
        <Stat label="风险信号" value={fmt(data.items.length)} color={C.cyan} />
        <Stat label="高/中" value={`${highs} / ${mids}`} color={highs > 0 ? C.red : C.orange} />
      </div>

      <div className="qa-foot" style={{ marginTop: 4, marginBottom: 8 }}>
        {scope}　·　{data.summary}
      </div>

      {data.items.length === 0 ? (
        <Empty icon="✅" title="暂无可评估的数据" desc="录入账号与完成记录后，这里会出现风险信号。" />
      ) : (
        data.items.map((it, i) => (
          <Card key={i} style={{ marginBottom: 8 }}>
            <div className="pr-hd">
              <span className="pr-hd-n">
                <span style={{ color: C.blue, marginRight: 6, fontSize: 12 }}>{it.code}</span>
                {it.title}
              </span>
              <Tag color={riskColor(it.level)}>{RISK_LABEL[it.level] ?? it.level}风险</Tag>
            </div>
            <div className="pr-h-note" style={{ whiteSpace: 'normal' }}>{it.text}</div>
            <div className="qa-foot" style={{ marginTop: 6, opacity: 0.75 }}>证据：{it.evidence}</div>
          </Card>
        ))
      )}
    </div>
  );
}
