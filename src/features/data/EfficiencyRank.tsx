// 账号效率排行 —— 哪个号值得继续投入时间
//
// ★ 回答的问题：
//   106 个角色不可能平均用力。哪个号时薪高、哪个号在拖后腿，
//   这决定了明天该先刷谁。
//
// ★ 为什么用「今日」而不是「7日均」算时薪：
//   scan_health 只给今日时长（today_minutes），没有 7 日时长。
//   拿今日收益 / 7日均时长 是错的，会算出荒谬的时薪。
//   所以这里坦白标注「样本 = 今日」，不冒充长期结论。
//
//   7日均收益（avg7_cents）单独作为一列的对照，
//   让你自己判断今日是不是异常值。
//
// ⚠️ 本组件只读数据，不涉及任何游戏操作。

import { useCallback, useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { Card, Empty, LoadFailed, Note, SectionTitle, Skeleton } from '../../design/ui';
import { C } from '../../design/tokens';

type Health = {
  account_id: number;
  account_label: string;
  game_code: string;
  game_name: string;
  today_minutes: number;
  today_done: number;
  today_total: number;
  today_revenue_cents: number;
  avg7_cents?: number;
};

type Rank = {
  account_id: number;
  label: string;
  game: string;
  /** 时薪（元/小时）。null = 没记时长，算不出来 */
  perHour: number | null;
  revenue: number;
  minutes: number;
  avg7: number;
  /** 相对 7 日均的偏离 */
  dev: number | null;
};

const yuan = (c: number) => (c / 100).toFixed(2).replace(/\.00$/, '');

export function EfficiencyRank() {
  const [rows, setRows] = useState<Rank[]>([]);
  // ★ v4.48.0：读取失败要与「真的没数据」分开
  const [err, setErr] = useState<string | null>(null);
  const [loading, setLoading] = useState(true);
  const [floor, setFloor] = useState<number>(30);

  const load = useCallback(async () => {
    setLoading(true);
    const d = new Date();
    const ds = `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, '0')}-${String(d.getDate()).padStart(2, '0')}`;
    try {
      const hs = await invoke<Health[]>('scan_health', { today: ds });
      const out: Rank[] = hs.map((h) => {
        const m = h.today_minutes ?? 0;
        // ★ 没记时长就不算时薪。除零会得到 Infinity，记时长为 0
        //   很可能是"忘了记"而不是"真的没花时间"，标 0 会冤枉这个号。
        const perHour = m > 0 ? (h.today_revenue_cents / 100) / (m / 60) : null;
        const a7 = h.avg7_cents ?? 0;
        return {
          account_id: h.account_id,
          label: h.account_label,
          game: h.game_name,
          perHour,
          revenue: h.today_revenue_cents,
          minutes: m,
          avg7: a7,
          dev: a7 > 0 ? (h.today_revenue_cents - a7) / a7 : null,
        };
      });
      // 有时薪的排前面，按效率降序；算不出时薪的排在后面
      out.sort((a, b) => {
        if (a.perHour === null && b.perHour === null) return b.revenue - a.revenue;
        if (a.perHour === null) return 1;
        if (b.perHour === null) return -1;
        return b.perHour - a.perHour;
      });
      setRows(out);
    } catch (e) {
      // ★ v4.48.0：原来 `catch { setRows([]) }` —— 读取失败被吞掉，
      //   页面显示「暂无数据」，用户以为是自己没录收益。
      setErr(String(e));
      setRows([]);
    }
    setLoading(false);
  }, []);

  useEffect(() => { load(); }, [load]);

  const measured = rows.filter((r) => r.perHour !== null);
  const hasFloor = measured.filter((r) => (r.perHour ?? 0) < floor);

  return (
    <Card>
      <SectionTitle
        sub="按今日时薪排序，看清哪个号值得先刷"
        right={
          <div className="er-floor">
            <span>时薪底线 ¥</span>
            <input
              type="number" min={0} step={5} value={floor}
              onChange={(e) => setFloor(Math.max(0, Number(e.target.value) || 0))}
              className="er-floor-in"
            />
            <button className="cl-b" onClick={load}>刷新</button>
          </div>
        }
      >
        效率排行
      </SectionTitle>

      {loading ? (
        <Skeleton h={120} />
      ) : err ? (
        <LoadFailed what="效率排名" err={err} onRetry={() => { setErr(null); setLoading(true); void load(); }} />
      ) : rows.length === 0 ? (
        <Empty title="暂无数据" desc="先在总览或补记里记录今日收益和时长。" />
      ) : (
        <>
          <div className="er-tbl">
            <div className="er-tr er-th">
              <span>#</span>
              <span>账号</span>
              <span>今日收益</span>
              <span>时长</span>
              <span>时薪</span>
              <span>7日均</span>
            </div>
            {rows.map((r, i) => {
              const low = r.perHour !== null && r.perHour < floor;
              return (
                <div key={r.account_id} className={low ? 'er-tr low' : 'er-tr'}>
                  <span className="er-i">{i + 1}</span>
                  <span className="er-n" title={r.label}>
                    {r.label}
                    <i className="er-g">{r.game}</i>
                  </span>
                  <span>¥{yuan(r.revenue)}</span>
                  <span className="er-dim">
                    {r.minutes > 0 ? `${Math.floor(r.minutes / 60)}时${r.minutes % 60}分` : '—'}
                  </span>
                  <span className={low ? 'er-h low' : 'er-h'}>
                    {r.perHour === null
                      ? <i className="er-na">未记时长</i>
                      : `¥${r.perHour.toFixed(1)}`}
                  </span>
                  <span className="er-dim">
                    {r.avg7 > 0 ? `¥${yuan(r.avg7)}` : '—'}
                  </span>
                </div>
              );
            })}
          </div>

          {hasFloor.length > 0 && (
            <div className="er-warn">
              <b>{hasFloor.length} 个号</b>今日时薪低于 ¥{floor}：
              {hasFloor.map((r) => r.label).join('、')}
              。可能是低效，也可能只是今天还没刷完 —— 结合 7 日均一起看。
            </div>
          )}

          <div className="tb-hint" style={{ marginTop: 10 }}>
            时薪 = 今日收益 ÷ 今日时长。
            <b style={{ color: C.orange }}>样本只有今天一天</b>，
            单日波动很大，别拿它做长期决策 —— 7日均那列是给你做对照的。
            「未记时长」不是 0，是<b>你没有记录</b>，所以不给结论。
          </div>
        </>
      )}

      <Note>
        这个排行的价值在于<b>排序</b>而非绝对值。今天谁效率高就先刷谁，
        长期结论要等数据积累够了看趋势页。
      </Note>
    </Card>
  );
}
