// v3 Phase1 残余：跨区比价 + 涨跌告警（合并为「行情分析」面板）
// 数据来自手工物价台账 price_records（item_code / server_name / price / observed_at）。
// 纯只读聚合，无抓取、无游戏内存访问。
import { invoke } from '@tauri-apps/api/core';
import { useEffect, useState } from 'react';
import { Empty, LoadFailed, Note, SectionTitle, Tag } from '../../design/ui';

interface ServerPrice {
  server_name: string | null;
  price: number;
  observed_at: number;
}
interface CrossRow {
  item_code: string;
  item_name: string;
  unit: string | null;
  servers: ServerPrice[];
  min_price: number;
  max_price: number;
  spread_pct: number;
}
interface PriceAlert {
  item_code: string;
  item_name: string;
  server_name: string | null;
  old_price: number;
  new_price: number;
  pct: number;
  direction: string;
}

/**
 * ★ v4.45.0：涨跌告警的「能不能算」判据。
 *
 * 后端 `price_alerts` 对"没数据"和"没波动"返回**同一个空数组**
 * （`hist.len() < 2` 直接跳过），前端拿空数组只能说"未超阈值" ——
 * 而真库 `price_records` 实测 **0 条**，那是**根本比不了**，不是"比了没波动"。
 */
interface PriceAlertBasis {
  total_records: number;
  comparable_groups: number;
  no_records: boolean;
  not_comparable: boolean;
}
interface Props {
  gameId: number;
}

const fmtP = (p: number, unit: string | null) => `${p}${unit ? ' ' + unit : ''}`;

export function PriceAnalysisPanel({ gameId }: Props) {
  const [threshold, setThreshold] = useState(10);
  const [cross, setCross] = useState<CrossRow[] | null>(null);
  const [alerts, setAlerts] = useState<PriceAlert[] | null>(null);
  // ★ v4.45.0：空数组分不清「没得比」与「没波动」，所以额外问一次"能不能算"
  const [basis, setBasis] = useState<PriceAlertBasis | null>(null);
  const [loading, setLoading] = useState(true);
  // ★ v4.48.0：三个命令全失败时要如实说（原来只让涨跌告警那栏保守）
  const [err, setErr] = useState<string | null>(null);

  useEffect(() => {
    let alive = true;
    (async () => {
      setLoading(true);
      setErr(null);
      try {
        const [c, a, b] = await Promise.all([
          invoke<CrossRow[]>('cross_region_prices', { gameId }),
          invoke<PriceAlert[]>('price_alerts', { gameId, thresholdPct: threshold }),
          invoke<PriceAlertBasis>('price_alert_basis', { gameId }),
        ]);
        if (alive) {
          setCross(c);
          setAlerts(a);
          setBasis(b);
        }
      } catch (e) {
        if (alive) {
          // ★ v4.48.0：原来只有 setBasis(null) —— 涨跌告警会说"判据未取到"，
          //   但**跨区比价**那栏仍显示「暂无可比价的物品」，
          //   等于把"三个命令全失败"说成"你没录够两个区服的价"。
          setErr(String(e));
          setCross([]);
          setAlerts([]);
          setBasis(null);
        }
      } finally {
        if (alive) setLoading(false);
      }
    })();
    return () => {
      alive = false;
    };
  }, [gameId, threshold]);

  if (loading) return <div className="ui-card"><Note kind="info">加载中…</Note></div>;

  return (
    <div className="ui-card">
      <SectionTitle sub="基于手工物价台账：跨区服比价 + 涨跌幅告警（阈值可调）">行情分析</SectionTitle>

      <div className="pa-sec">
        <div className="pa-sec-h">跨区比价</div>
        {err ? (
          <LoadFailed what="行情分析" err={err} onRetry={() => { setErr(null); setLoading(true); }} />
        ) : !cross || cross.length === 0 ? (
          /* ★ v4.47.0：补 desc —— 原来只有一句"没有可比价的东西"，
             没说下一步该做什么（§8.11：空态必须带"去哪做什么"）。 */
          <Empty
            title="暂无可比价的物品"
            desc="跨区比价要拿同一个物品在 ≥2 个区服的价格才比得出。到「物价台账」给同一件东西记两条不同区服的价，这里就会列出价差。"
          />
        ) : (
          <table className="roi-table">
            <thead>
              <tr>
                <th>物品</th>
                <th>各区服最新价</th>
                <th>价差</th>
              </tr>
            </thead>
            <tbody>
              {cross.map((r) => (
                <tr key={r.item_code}>
                  <td className="roi-name">
                    {r.item_name}
                    {r.unit ? ` (${r.unit})` : ''}
                  </td>
                  <td>
                    {r.servers.map((s, i) => (
                      <span key={i} className="pa-srv">
                        {s.server_name || '默认'}：{fmtP(s.price, r.unit)}
                        {i < r.servers.length - 1 ? '；' : ''}
                      </span>
                    ))}
                  </td>
                  <td>
                    <span className={r.spread_pct >= 20 ? 'pa-spread-hi' : 'pa-spread'}>
                      {r.spread_pct}%
                    </span>
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        )}
      </div>

      <div className="pa-sec">
        <div className="pa-sec-h">
          <span>涨跌告警</span>
          <span className="pa-thresh">
            阈值
            <input
              className="roi-input"
              type="number"
              value={threshold}
              min={1}
              onChange={(e) => setThreshold(Math.max(1, parseInt(e.target.value || '1', 10)))}
            />
            %
          </span>
        </div>
        {!alerts || alerts.length === 0 ? (
          /* ★ v4.45.0：三态分开。判据查不到时（basis === null）也**不装懂** ——
             兜底显示"判据未取到"，而不是退回"未超阈值"（§8.13 兜底必须最保守）。 */
          basis === null ? (
            <Empty title="判据未取到" desc="无法确认是否有可比数据，请刷新重试。" />
          ) : basis.no_records ? (
            <Empty
              title="还没有价格记录"
              desc="一次价都没录过，无从比较波动。到「物价台账」记一笔真实成交价，这里就会开始盯涨跌。"
            />
          ) : basis.not_comparable ? (
            <Empty
              title={`有 ${basis.total_records} 条记录，但还比不了`}
              desc="涨跌要拿同一个物品、同一个区服的前后两条比。现有记录里没有任何物品攒够 2 条——再录一笔同一物品同区服的价即可。"
            />
          ) : (
            <Empty
              title="近期价格波动未超阈值"
              desc={`已比较 ${basis.comparable_groups} 组（同物品同区服的前后两条），均未超过 ${threshold}%。`}
            />
          )
        ) : (
          <ul className="pa-list">
            {alerts.map((a, i) => (
              <li key={i} className="pa-item">
                <span className="roi-name">
                  {a.item_name}
                  {a.server_name ? `（${a.server_name}）` : ''}
                </span>
                <span className="pa-change">
                  {fmtP(a.old_price, null)} → {fmtP(a.new_price, null)}
                </span>
                <Tag color={a.direction === 'up' ? 'var(--red)' : 'var(--green)'} solid>
                  {a.direction === 'up' ? '↑' : '↓'} {Math.abs(a.pct)}%
                </Tag>
              </li>
            ))}
          </ul>
        )}
      </div>

      <Note kind="info">
        数据来自「物价台账」手工记录（你在游戏内看到的价格）。跨区比价要求同一物品在多个区服各记一条；涨跌告警对比同区服最近两次记录。
      </Note>
    </div>
  );
}
