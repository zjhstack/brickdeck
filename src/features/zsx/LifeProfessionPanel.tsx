// v4.92.0 生活职业收益统计面板
//
// ★ 对应需求：生活职业（采集/采矿/钓鱼/制造）收益过低、每周波动大难统计、
//   收益统计此前暂停、收益随赛季推进贬值。
//   → 本面板把产出以「数量 × 单价」逐条登记，给出**稳定统计与清晰展示**：
//     按周聚合、4 周移动平均平滑曲线、各职业小计、赛季贬值曲线、元气上限约束提示。
//
// ★ 与「打卡栏」的关系：打卡栏（ChecklistPanel）只记录「今天谁刷没刷」完成态，
//   本面板记录「产出值多少钱」—— 两者互补，互不替代。打卡栏保持原样不动。
import { useMemo, useState, type CSSProperties } from 'react';
import { BarChart, LineChart } from '../../design/chart';
import { Btn, Card, Empty, Note, SectionTitle, Stat, Tag } from '../../design/ui';
import { C, fmt, fmtLocalDate } from '../../design/tokens';
import { toast } from '../../design/toast';
import {
  PROFS, PROF_NAME, addEntry, byProfession, listEntries, median, movingAverage,
  removeEntry, seasonCurve, valueOf, weekKey, weeklyTotal, type LifeEntry, type Profession,
} from './lifeProfessionStore';

const VITAL_NOTE =
  '采集 / 采矿 / 钓鱼 受「元气」约束 —— 元气每周获取上限 3000 点（官方攻略与实机浮层双重印证），' +
  '是这三类产出真正的产能天花板。制造不受元气限制，但受材料供给与市价波动影响。';

export function LifeProfessionPanel(props: { gameId?: number; gameName?: string }) {
  const { gameName } = props;
  const [entries, setEntries] = useState<LifeEntry[]>(() => listEntries());
  const [profession, setProfession] = useState<Profession>('gather');
  const [date, setDate] = useState(fmtLocalDate());
  const [item, setItem] = useState('');
  const [qty, setQty] = useState('');
  const [price, setPrice] = useState('');
  const [season, setSeason] = useState('S4');
  const [busy, setBusy] = useState(false);

  const refresh = () => setEntries(listEntries());

  // ── 统计（纯函数，面板只渲染）─────────────────────────────
  const stats = useMemo(() => {
    const weekly = weeklyTotal(entries);
    const ma = movingAverage(weekly, 4);
    const prof = byProfession(entries);
    const seasons = seasonCurve(entries);
    const thisWeek = weekKey(fmtLocalDate());
    const weekVal = entries
      .filter((e) => e.unitPrice > 0 && weekKey(e.date) === thisWeek)
      .reduce((s, e) => s + valueOf(e), 0);
    const rawWeekly = weekly.map((p) => p.value);
    return {
      total: entries.reduce((s, e) => s + (e.unitPrice > 0 ? valueOf(e) : 0), 0),
      count: entries.length,
      weekly,
      ma,
      prof,
      seasons,
      weekVal,
      medianWeek: median(rawWeekly),
      weeks: weekly.length,
    };
  }, [entries]);

  const add = () => {
    const q = Number(qty);
    const p = Number(price);
    if (!date.trim()) return toast.err('先选日期');
    if (!Number.isFinite(q) || q <= 0) return toast.err('数量要填正数');
    if (price.trim() && (!Number.isFinite(p) || p < 0)) return toast.err('单价要填合法数字（可留空只记产量）');
    setBusy(true);
    try {
      addEntry({
        profession,
        date: date.trim(),
        item: item.trim() || PROF_NAME[profession] + '产出',
        qty: q,
        unitPrice: price.trim() ? p : 0,
        season: season.trim(),
      });
      refresh();
      setItem('');
      setQty('');
      setPrice('');
      toast.ok('已登记');
    } finally {
      setBusy(false);
    }
  };

  const del = (id: string) => {
    removeEntry(id);
    refresh();
  };

  const recent = useMemo(
    () => [...entries].sort((a, b) => (a.date < b.date ? 1 : a.date > b.date ? -1 : b.createdAt - a.createdAt)).slice(0, 12),
    [entries],
  );

  const inp: CSSProperties = {
    background: 'rgba(255,255,255,.04)',
    border: `1px solid ${C.line}`,
    borderRadius: 8,
    color: C.txt,
    padding: '8px 10px',
  };

  // 折线图数据：把 WeekPoint 转成 {x,y,label}
  const lineData = stats.weekly.map((p, i) => ({ x: i, y: p.value, label: p.label }));
  const maData = stats.ma.map((p, i) => ({ x: i, y: p.value, label: p.label }));
  const seasonData = stats.seasons.map((s) => ({ x: 0, y: s.avg, label: s.season }));

  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
      <SectionTitle
        sub={`${gameName ? gameName + ' · ' : ''}生活职业（采集/采矿/钓鱼/制造）收益统计。逐条登记产出，自动按周聚合、平滑曲线、看赛季贬值`}
        right={<span style={{ fontSize: 12, color: C.dim }}>{entries.length} 条记录</span>}
      >
        生活职业收益统计
      </SectionTitle>

      {/* 概览 */}
      <div style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fit, minmax(150px, 1fr))', gap: 10 }}>
        <Card><Stat label="累计收益（已定价）" value={'¥' + fmt(stats.total)} sub={`${stats.count} 条记录`} color={C.cyan} /></Card>
        <Card><Stat label="本周收益" value={'¥' + fmt(stats.weekVal)} sub={`周 ${weekKey(fmtLocalDate()).replace(/^\d+-/, '')}`} color={C.green} /></Card>
        <Card><Stat label="周收益中位数" value={'¥' + fmt(stats.medianWeek)} sub={`${stats.weeks} 个有数周 · 抗极端`} color={C.purple} /></Card>
        <Card><Stat label="赛季贬值" value={stats.seasons.length >= 2 ? (() => {
          const a = stats.seasons[0].avg;
          const b = stats.seasons[stats.seasons.length - 1].avg;
          return a > 0 ? Math.round((1 - b / a) * 100) + '%' : '—';
        })() : '—'} sub={stats.seasons.length >= 2 ? `${stats.seasons[0].season}→${stats.seasons[stats.seasons.length - 1].season}` : '需 ≥2 赛季'} color={C.orange} /></Card>
      </div>

      {/* 各职业小计 */}
      <Card>
        <SectionTitle sub="累计产量与金额（金额只计已定价条目）">各职业小计</SectionTitle>
        <div style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fit, minmax(140px, 1fr))', gap: 10 }}>
          {PROFS.map((p) => {
            const s = stats.prof[p.id];
            return (
              <div key={p.id} className="ui-card" style={{ padding: 10, display: 'flex', flexDirection: 'column', gap: 4 }}>
                <div style={{ fontSize: 14, fontWeight: 600, color: C.txt }}>
                  {p.icon} {p.name}{p.vital ? <Tag color={C.blue} title="受元气上限约束">元气</Tag> : null}
                </div>
                <div style={{ fontSize: 12, color: C.dim }}>产量 {fmt(s.qty)} · {s.count} 笔</div>
                <div style={{ fontSize: 16, fontWeight: 700, color: C.cyan }}>¥{fmt(s.value)}</div>
              </div>
            );
          })}
        </div>
      </Card>

      {/* 登记入口 */}
      <Card>
        <SectionTitle sub="填产出数量与单价（单价可留空，只记产量）。赛季用于贬值曲线">登记一笔产出</SectionTitle>
        <div style={{ display: 'flex', gap: 8, alignItems: 'center', flexWrap: 'wrap' }}>
          <select className="re-sel" value={profession} onChange={(e) => setProfession(e.target.value as Profession)} style={inp}>
            {PROFS.map((p) => (<option key={p.id} value={p.id}>{p.icon} {p.name}</option>))}
          </select>
          <input type="date" value={date} onChange={(e) => setDate(e.target.value)} style={inp} />
          <input value={item} onChange={(e) => setItem(e.target.value)} placeholder="产出物（可空）" style={{ ...inp, width: 140 }} />
          <input value={qty} onChange={(e) => setQty(e.target.value)} placeholder="数量" inputMode="decimal" style={{ ...inp, width: 90 }} />
          <input value={price} onChange={(e) => setPrice(e.target.value)} placeholder="单价¥（可空）" inputMode="decimal" style={{ ...inp, width: 100 }} />
          <input value={season} onChange={(e) => setSeason(e.target.value)} placeholder="赛季" style={{ ...inp, width: 70 }} />
          <Btn kind="primary" onClick={add} disabled={busy}>登记</Btn>
        </div>
        <div style={{ fontSize: 11.5, color: C.dim2, marginTop: 8, lineHeight: 1.7 }}>
          例：钓鱼 龙虾 ×50，单价 ¥0.8 → 记 ¥40。单价随市价波动，建议按「物价台账」里该物品的近期价填。
        </div>
      </Card>

      {/* 周收益趋势 + 平滑曲线 */}
      <Card>
        <SectionTitle sub="按周聚合总收益。曲线点不够时会提示还差几个点，绝不画假 0 线">周收益趋势</SectionTitle>
        <LineChart data={lineData} color={C.cyan} yLabel="¥/周" />
        <div style={{ marginTop: 6, fontSize: 12, color: C.dim2 }}>
          原始周收益波动大 —— 下面这条 4 周移动平均把单周尖峰磨平，更接近「稳定收入」。
        </div>
        <div style={{ marginTop: 10 }}>
          <LineChart data={maData} color={C.purple} yLabel="¥/周(平滑)" h={130} />
        </div>
      </Card>

      {/* 赛季贬值曲线 */}
      <Card>
        <SectionTitle sub="每个赛季的平均周收益。若逐赛季走低，就是「赛季贬值」的量化证据">赛季贬值曲线</SectionTitle>
        {stats.seasons.length === 0 ? (
          <Empty icon="📉" title="还没有跨赛季数据" desc="给记录填上赛季（如 S3 / S4），累计 ≥2 个赛季后这里会画出贬值曲线。" />
        ) : (
          <BarChart data={seasonData} color={C.orange} h={160} />
        )}
      </Card>

      {/* 元气约束 */}
      <Card>
        <SectionTitle sub="为什么生活职业收益有天花板">产能约束</SectionTitle>
        <Note kind="info">{VITAL_NOTE}</Note>
      </Card>

      {/* 最近记录 */}
      <Card>
        <SectionTitle sub="最近登记的产出（点删除可移除）">最近记录</SectionTitle>
        {recent.length === 0 ? (
          <Empty icon="📋" title="还没有记录" desc="在上面登记第一笔产出，统计会立刻出数。" />
        ) : (
          <div style={{ display: 'flex', flexDirection: 'column' }}>
            {recent.map((e) => {
              const p = PROFS.find((x) => x.id === e.profession);
              return (
                <div key={e.id} style={{ display: 'flex', alignItems: 'center', gap: 8, padding: '8px 0', borderTop: `1px solid ${C.line}`, fontSize: 12.5 }}>
                  <span style={{ width: 64, color: C.dim }}>{e.date}</span>
                  <span style={{ width: 56, color: C.txt }}>{p?.icon} {p?.name}</span>
                  <span style={{ flex: 1, color: C.txt, overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>{e.item} ×{fmt(e.qty)}</span>
                  <span style={{ width: 90, textAlign: 'right', color: e.unitPrice > 0 ? C.cyan : C.dim2 }}>
                    {e.unitPrice > 0 ? '¥' + fmt(valueOf(e)) : '未定价'}
                  </span>
                  {e.season && <Tag color={C.dim2}>{e.season}</Tag>}
                  <Btn kind="danger" onClick={() => del(e.id)} title="删除">删</Btn>
                </div>
              );
            })}
          </div>
        )}
      </Card>

      <Note kind="info">
        本台账存在<b>本机</b>（localStorage），不进数据库备份。数据是你「边搬边填」的轻量记录，
        与「打卡栏」（只记完成态）互补。下一版本计划把它与后端收益真源打通、并加入自动按市价回填单价。
      </Note>
    </div>
  );
}
