// 变现路径提示卡片（v4.5.0 / M-B1）
//
// ⚠️ 只提示官方渠道 + 风险 + 免责。不承诺收益、不编网址、不代你交易。
//   数据来自后端 payout_guide（纯提示，不读游戏、不碰账号）。

import { useCallback, useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { Btn, Card, Empty, LoadFailed, Note, SectionTitle, Stat, Tag } from '../../design/ui';
import { C, fmt } from '../../design/tokens';
import { useLatestAsync } from '../../design/useLatestAsync';

type PayoutChannel = { name: string; note: string };
type RiskNote = { level: string; text: string };
type OfficialCashout = {
  channel: string;
  fee_note: string;
  membership_gate: string | null;
  rmb_channel: boolean;
  note: string | null;
};
type PayoutGuide = {
  game_code: string | null;
  game_name: string | null;
  channels: PayoutChannel[];
  official_cashout: OfficialCashout | null;
  risks: RiskNote[];
  disclaimer: string;
  generated_at: number;
};

function riskColor(level: string): string {
  if (level === 'high') return C.red;
  if (level === 'mid') return C.orange;
  return C.cyan;
}
const RISK_LABEL: Record<string, string> = { high: '高', mid: '中', low: '低' };

export function PayoutGuide({ gameId }: { gameId: number }) {
  const [data, setData] = useState<PayoutGuide | null>(null);
  const [loading, setLoading] = useState(true);
  // ★ v4.46.0：加载失败要留在主区域显示（不再是只闪一下的 toast）
  const [err, setErr] = useState<string | null>(null);

  const run = useLatestAsync();

  const load = useCallback(async () => {
    setLoading(true);
    setErr(null);
    const res = await run(
      () => invoke<PayoutGuide>('payout_guide', { gameId }),
      setData,
    );
    if (res === 'stale') return;
    // ★ v4.46.0：失败不只靠 toast（一闪而过），主区域要如实显示并给重试
    if (res === 'error') setErr('payout_guide 命令没有返回数据。');
    setLoading(false);
  }, [gameId, run]);

  useEffect(() => { load(); }, [load]);

  if (loading) {
    return (
      <div className="tb-wrap">
        <SectionTitle>变现路径提示</SectionTitle>
        <div className="tb-loading" role="status">加载中…</div>
      </div>
    );
  }

  if (!data) {
    return (
      <div className="tb-wrap">
        <SectionTitle>变现路径提示</SectionTitle>
        {/* ★ v4.46.0：这不是"没有可提示的内容"，是**读取失败**。
            旧文案把责任推给用户的数据库，而真库是好的。 */}
        <LoadFailed what="变现路径提示" err={err} onRetry={() => { setData(null); void load(); }} />
      </div>
    );
  }

  const scope = data.game_name
    ? `当前游戏：${data.game_name}（${data.game_code}）`
    : '未选择具体游戏，以下为通用提示';

  return (
    <div className="tb-wrap">
      <SectionTitle
        sub="只提示官方渠道与风险，不承诺收益、不代你交易"
        right={<Btn onClick={load}>刷新</Btn>}
      >
        变现路径提示
      </SectionTitle>

      <Note kind="warn">
        <b>这不是变现入口，也不保证任何收益。</b> 只看官方渠道、只给风险提醒。
        是否变现、走哪条路、能换多少，请以你自己的账本与官方公告为准。
      </Note>

      <div className="tr-stats">
        <Stat label="当前游戏" value={data.game_name ?? '通用'} />
        <Stat label="官方渠道" value={fmt(data.channels.length)} color={C.cyan} />
        <Stat label="风险提醒" value={fmt(data.risks.length)} color={C.orange} />
      </div>

      <div className="qa-foot" style={{ marginTop: 4, marginBottom: 8 }}>
        {scope}
      </div>

      <SectionTitle>官方渠道（只走游戏官网入口）</SectionTitle>
      {data.channels.length === 0 ? (
        <Empty icon="🏦" title="暂无可列渠道" desc="以游戏官网公告为准。" />
      ) : (
        data.channels.map((ch, i) => (
          <Card key={i} style={{ marginBottom: 8 }}>
            <div className="pr-hd">
              <span className="pr-hd-n">{ch.name}</span>
            </div>
            <div className="pr-h-note" style={{ whiteSpace: 'normal' }}>{ch.note}</div>
          </Card>
        ))
      )}

      {data.official_cashout && (
        <>
          <SectionTitle>官方变现结算（已核实）</SectionTitle>
          <Card style={{ marginBottom: 8 }}>
            <div className="pr-hd">
              <span className="pr-hd-n">{data.official_cashout.channel}</span>
              <Tag color={data.official_cashout.rmb_channel ? C.green : C.red}>
                {data.official_cashout.rmb_channel ? '有官方人民币通道' : '无官方人民币通道'}
              </Tag>
            </div>
            <div className="pr-h-note" style={{ whiteSpace: 'normal', marginTop: 4 }}>{data.official_cashout.fee_note}</div>
            {data.official_cashout.membership_gate && (
              <div className="pr-h-note" style={{ whiteSpace: 'normal', marginTop: 4 }}>
                门槛：{data.official_cashout.membership_gate}
              </div>
            )}
            {data.official_cashout.note && (
              <div className="pr-h-note" style={{ whiteSpace: 'normal', marginTop: 4, opacity: 0.85 }}>{data.official_cashout.note}</div>
            )}
          </Card>
        </>
      )}

      <SectionTitle>风险提醒</SectionTitle>
      {data.risks.map((r, i) => (
        <Card key={i} style={{ marginBottom: 8 }}>
          <div className="pr-hd">
            <span className="pr-hd-n">{r.text}</span>
            <Tag color={riskColor(r.level)}>{RISK_LABEL[r.level] ?? r.level}风险</Tag>
          </div>
        </Card>
      ))}

      <Note kind="info">{data.disclaimer}</Note>
    </div>
  );
}
