// 异常值复核面板
//
// 场景：某次记录的数量明显偏离历史（比如手误多打一个 0，或者真的爆了一次好东西）。
//   系统不会自作主张丢弃，而是标出来等用户判断：
//     - confirmed = 值没问题（真的爆了），纳入统计
//     - rejected  = 手误，剔除，不参与均值
//
// ⚠️ 这是「为什么平均值会漂移」的关键防线。
//    一条 10 倍的错误数据能把 20 次正常记录的均值拉偏，
//    进而让后面所有「预计收益」都失真。

import { useCallback, useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';

interface Outlier {
  id: number;
  game_code: string;
  game_name: string;
  item_key: string;
  value: number;
  hist_median: number | null;
  hist_mean: number | null;
  hist_count: number;
  method: string | null;
  deviation: number | null;
  reason: string | null;
  created_at: number;
}

export function OutlierPanel({ gameId }: { gameId: number }) {
  const [items, setItems] = useState<Outlier[]>([]);
  const [loading, setLoading] = useState(true);
  const [err, setErr] = useState<string | null>(null);
  const [filter, setFilter] = useState<'all' | 'game'>('all');
  const [adding, setAdding] = useState(false);
  const [fItem, setFItem] = useState('');
  const [fValue, setFValue] = useState('');
  const [fReason, setFReason] = useState('');

  const load = useCallback(async () => {
    setLoading(true);
    try {
      const r = await invoke<Outlier[]>('list_outliers', {
        gameId: filter === 'game' && gameId > 0 ? gameId : null,
      });
      setItems(r);
    } catch (e) {
      setErr(String(e));
      setItems([]);
    } finally {
      setLoading(false);
    }
  }, [filter, gameId]);

  useEffect(() => { load(); }, [load]);

  const resolve = async (id: number, action: 'confirmed' | 'rejected', corrected?: number) => {
    try {
      await invoke('resolve_outlier', {
        req: { outlier_id: id, action, corrected_value: corrected ?? null, note: null },
      });
      load();
    } catch (e) { setErr(String(e)); }
  };

  const add = async () => {
    setErr(null);
    if (!fItem.trim() || !fValue.trim()) { setErr('道具名与数值必填'); return; }
    // ★ v4.2.0：原来是 `game_id: gameId > 0 ? gameId : 1` —— 顶栏还没选出游戏时
    //   会**悄悄挂到 1 号游戏上**。异常标记决定"这条值算不算数"，
    //   挂错游戏意味着你在 A 游戏复核的异常，实际拖累的是 B 游戏的均值。
    //   宁可不写，也不猜。
    if (!(gameId > 0)) {
      setErr('请先在顶栏选择游戏 —— 这里不接受"默认 1 号游戏"，'
        + '否则手记的异常会挂到别的游戏上，把那个游戏的均值带偏。');
      return;
    }
    try {
      await invoke('record_outlier', {
        req: {
          observation_id: null,
          game_id: gameId,
          item_key: fItem.trim(),
          value: Number(fValue) || 0,
          method: 'manual',
          deviation: null,
          reason: fReason.trim() || '手动标记',
          hist_median: null, hist_mad: null, hist_mean: null, hist_count: null,
        },
      });
      setAdding(false); setFItem(''); setFValue(''); setFReason('');
      load();
    } catch (e) { setErr(String(e)); }
  };

  if (loading) return <div className="tb-loading" role="status">加载中…</div>;

  return (
    <div className="hb">
      <div className="hb-bar">
        <div className="hb-sum">
          待复核 <b>{items.length}</b> 条
          {items.length > 0 && (
            <span className="hb-a">这些值会直接影响均值与预计收益</span>
          )}
        </div>
        <div className="hb-filters">
          <button className={filter === 'all' ? 'hb-f on' : 'hb-f'} onClick={() => setFilter('all')}>全部游戏</button>
          <button className={filter === 'game' ? 'hb-f on' : 'hb-f'} onClick={() => setFilter('game')}>当前游戏</button>
          {/* ★ 没选游戏就不让开这个表单 —— 比让用户填完再报错好 */}
          <button className="hb-f" disabled={!(gameId > 0)}
            title={gameId > 0 ? '手动标记一条可疑记录' : '请先在顶栏选择游戏'}
            onClick={() => setAdding(true)}>+ 手动标记</button>
        </div>
      </div>

      {err && <div className="tb-err">出错了：{err}</div>}

      {adding && (
        <div className="tb-panel">
          <div className="tb-hint" style={{ marginBottom: 8 }}>
            手动标记一条可疑记录。自动检测基于历史样本，样本不足时不会触发——
            你亲眼看出不对的，可以自己标出来。
          </div>
          <div className="tb-row">
            <label className="tb-field">
              道具名
              <input className="tb-in" style={{ width: 160 }} placeholder="如：星历活跃度"
                value={fItem} onChange={(e) => setFItem(e.target.value)} />
            </label>
            <label className="tb-field">
              本次数值
              <input className="tb-in" style={{ width: 110 }} placeholder="99999"
                value={fValue} onChange={(e) => setFValue(e.target.value)} />
            </label>
            <label className="tb-field">
              原因
              <input className="tb-in" style={{ width: 180 }} placeholder="多打了一个 0"
                value={fReason} onChange={(e) => setFReason(e.target.value)} />
            </label>
          </div>
          <div className="tb-row" style={{ marginTop: 8 }}>
            <button className="tb-btn primary" onClick={add}>标记</button>
            <button className="tb-btn" onClick={() => setAdding(false)}>取消</button>
          </div>
        </div>
      )}

      {items.length === 0 ? (
        <div className="tb-empty">
          <div className="tb-empty-icon">✓</div>
          <div className="tb-empty-title">没有待复核的异常值</div>
          <div className="tb-empty-desc">
            记录数量明显偏离历史时会自动标出，等你判断后才会纳入统计。
          </div>
        </div>
      ) : (
        <div className="hb-grid">
          {items.map((o) => (
            <div key={o.id} className="hb-card warn">
              <div className="hb-hd">
                <span className="hb-g">{o.game_name}</span>
                <span className="hb-n">{o.item_key}</span>
                <span className="bd bd-warn">异常</span>
              </div>

              <div className="hb-metrics">
                <div className="hb-m">
                  <span className="hb-mv" style={{ color: '#fbbf24' }}>{o.value}</span>
                  <span className="hb-ml">本次记录</span>
                </div>
                <div className="hb-m">
                  <span className="hb-mv">{o.hist_median ?? '—'}</span>
                  <span className="hb-ml">历史中位数</span>
                </div>
                <div className="hb-m">
                  <span className="hb-mv">{o.hist_count}</span>
                  <span className="hb-ml">样本数</span>
                </div>
                <div className="hb-m">
                  <span className="hb-mv">
                    {o.deviation !== null ? `${o.deviation.toFixed(1)}σ` : '—'}
                  </span>
                  <span className="hb-ml">偏离度</span>
                </div>
              </div>

              <div className="hb-why">{o.reason || '偏离历史区间'}</div>

              <div className="hb-ops">
                <button className="hb-mini" onClick={() => resolve(o.id, 'confirmed')}>
                  值没问题
                </button>
                <button className="hb-mini danger" onClick={() => resolve(o.id, 'rejected')}>
                  手误，剔除
                </button>
              </div>
            </div>
          ))}
        </div>
      )}

      <div className="tb-hint" style={{ marginTop: 12 }}>
        「值没问题」= 真的发生了（比如爆了好东西），纳入统计；
        「手误剔除」= 记录错误，不参与均值计算。
        {/* ★ v4.1.0：这里原来写「样本不足 5 条」，而真值是 **3**
            （`outlier_rules.min_samples`，种子见 `0010_outlier_guard.sql:65`）。
            数字写错本身是小事，但它是「界面上说一套、后端做一套」的典型 ——
            实际 3 条就开始判定，界面却告诉用户 5 条，正好在用户第一次被提示时骗他。
            现在不写数字：门槛随游戏配置变（本页也拿不到单值），
            真实门槛由 `check_outlier` 随结果一起下发，显示在打卡弹窗里。 */}
        样本不足时系统不会判定异常——避免第一条数据就被误判。
      </div>
    </div>
  );
}
