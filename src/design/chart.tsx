// 图表 —— 纯 SVG 手绘，零依赖
//
// ★ 为什么不用图表库：
//   1. 本项目至今 Rust 未真正编译过（T-WIN-03），能少一个依赖就少一个风险
//   2. 需要的图很简单：折线、柱状、迷你图
//   3. 手写 SVG 完全可控，且离线可用
//
// ★ 一个刻意的设计：**空数据不画假线**。
//   没有历史数据时显示"还不够画出趋势"，而不是画一条 0 值的线——
//   0 值线会被误读成"收益是 0"，那是假数据。

import { fmt, fmtGold } from './tokens';

export type Pt = { x: number; y: number; label?: string };

// ── 折线图 ──────────────────────────────────────────
export function LineChart({
  data,
  h = 150,
  color = '#22D3EE',
  fmtY = (v: number) => fmt(v),
  yLabel,
  minPts = 3,
  refY,
  refLabel,
}: {
  data: Pt[];
  h?: number;
  color?: string;
  fmtY?: (v: number) => string;
  yLabel?: string;
  minPts?: number;
  /**
   * 可选水平参考线（v3.2.0，回本基线用）。
   *
   * ★ 传了就**参与 Y 轴定域**：不这样的话，基线远高于曲线时参考线会跑到画布外，
   *   而把曲线压在底部反而更诚实——"离回本还差得远"本来就该看起来差得远。
   * ★ 不传时行为与改动前**完全一致**（老调用点零影响）。
   */
  refY?: number;
  refLabel?: string;
}) {
  if (data.length < minPts) {
    return (
      <div className="chart-empty">
        还差 {minPts - data.length} 个数据点才能画出趋势
        <div className="chart-empty-s">
          继续记录，{minPts} 天后这里会出现曲线。现在显示成一条线会把「没数据」误读成「收益为 0」。
        </div>
      </div>
    );
  }

  const W = 100; // viewBox 宽度，用百分比
  const H = h;
  const pad = { l: 44, r: 10, t: 12, b: 22 };
  const iw = W * 6 - pad.l - pad.r; // 实际按 600 宽算
  const ih = H - pad.t - pad.b;

  const ys = data.map((d) => d.y);
  const all = refY == null ? ys : [...ys, refY];
  const maxY = Math.max(...all);
  const minY = Math.min(...all);
  // 全相等时给个范围，避免除零
  const span = maxY - minY || Math.abs(maxY) || 1;
  const lo = minY - span * 0.15;
  const hi = maxY + span * 0.15;

  const px = (i: number) => pad.l + (data.length === 1 ? iw / 2 : (i / (data.length - 1)) * iw);
  const py = (v: number) => pad.t + ih - ((v - lo) / (hi - lo)) * ih;

  const path = data.map((d, i) => `${i === 0 ? 'M' : 'L'}${px(i).toFixed(1)},${py(d.y).toFixed(1)}`).join(' ');
  const area = `${path} L${px(data.length - 1).toFixed(1)},${pad.t + ih} L${px(0).toFixed(1)},${pad.t + ih} Z`;

  const gid = 'g' + Math.random().toString(36).slice(2, 8);

  return (
    <svg viewBox={`0 0 ${W * 6} ${H}`} className="chart" style={{ height: h }}>
      <defs>
        <linearGradient id={gid} x1="0" y1="0" x2="0" y2="1">
          <stop offset="0%" stopColor={color} stopOpacity=".28" />
          <stop offset="100%" stopColor={color} stopOpacity="0" />
        </linearGradient>
      </defs>

      {/* 网格 + Y 轴刻度 */}
      {[0, 0.25, 0.5, 0.75, 1].map((t) => {
        const v = lo + (hi - lo) * (1 - t);
        const y = pad.t + ih * t;
        return (
          <g key={t}>
            <line x1={pad.l} y1={y} x2={W * 6 - pad.r} y2={y} stroke="rgba(255,255,255,.06)" />
            <text x={pad.l - 6} y={y + 3.5} textAnchor="end" className="chart-ax">
              {fmtY(v)}
            </text>
          </g>
        );
      })}

      <path d={area} fill={`url(#${gid})`} />
      <path d={path} fill="none" stroke={color} strokeWidth="2" strokeLinejoin="round" />

      {/* 水平参考线（回本基线）：虚线 + 右端标签，避免与曲线混淆 */}
      {refY != null && (
        <g>
          <line
            x1={pad.l}
            y1={py(refY)}
            x2={W * 6 - pad.r}
            y2={py(refY)}
            stroke="#FB923C"
            strokeWidth="1.2"
            strokeDasharray="6 4"
            opacity=".85"
          />
          <text
            x={W * 6 - pad.r}
            y={py(refY) - 4}
            textAnchor="end"
            className="chart-ax"
            fill="#FB923C"
          >
            {refLabel || `参考 ${fmtY(refY)}`}
          </text>
        </g>
      )}

      {data.map((d, i) => (
        <circle key={i} cx={px(i)} cy={py(d.y)} r="2.6" fill={color}>
          <title>{`${d.label || ''} ${fmtY(d.y)}`}</title>
        </circle>
      ))}

      {/* X 轴标签（首末 + 中间） */}
      {data.map((d, i) => {
        if (!d.label) return null;
        const show = i === 0 || i === data.length - 1 || i === Math.floor(data.length / 2);
        if (!show) return null;
        return (
          <text key={'x' + i} x={px(i)} y={H - 6} textAnchor="middle" className="chart-ax">
            {d.label}
          </text>
        );
      })}

      {yLabel && (
        <text x={pad.l} y={pad.t - 2} className="chart-ax" opacity=".6">
          {yLabel}
        </text>
      )}
    </svg>
  );
}

// ── 多折线图（按账号叠加对比） ───────────────────────
// ★ 与 LineChart 同源：零依赖 SVG、空数据不画假线。
//   每条序列的 values 与 xLabels 等长对齐；`null` = 该账号当天无记录 → 折线在该处**断点**，绝不补 0。
export type MultiSeries = { label: string; color: string; values: (number | null)[] };

export function MultiLineChart({
  series,
  xLabels,
  h = 200,
  fmtY = (v: number) => fmt(v),
  yLabel,
  minPts = 3,
  refY,
  refLabel,
}: {
  /** 每条序列：标签 + 颜色 + 与 xLabels 等长的数值（null = 断点） */
  series: MultiSeries[];
  /** 共享 X 轴标签（日期短格式） */
  xLabels: string[];
  h?: number;
  fmtY?: (v: number) => string;
  yLabel?: string;
  /** 日期轴不足此点数时留白（与 LineChart minPts 一致） */
  minPts?: number;
  /** 可选水平参考线（如回本基线） */
  refY?: number;
  refLabel?: string;
}) {
  const n = xLabels.length;
  // 至少有一条非 null 才算"有数据可画"
  const active = series.filter((s) => s.values.some((v) => v != null));

  if (n < minPts) {
    return (
      <div className="chart-empty">
        还差 {minPts - n} 个数据点才能画出分账号趋势
        <div className="chart-empty-s">
          每个账号都至少需要 {minPts} 天记录。现在硬画一条线会把「没数据」误读成「收益为 0」。
        </div>
      </div>
    );
  }
  if (active.length === 0) {
    return (
      <div className="chart-empty">
        这个区间还没有任何账号的星元记录
        <div className="chart-empty-s">
          先在下方「手动录入」给某个账号记几天，或粘贴 CSV/JSON 导入，攒够 {minPts} 天这里就会出现分账号曲线。
        </div>
      </div>
    );
  }

  const W = 100; // viewBox 宽度基准，实际按 600 算
  const H = h;
  const pad = { l: 46, r: 10, t: 12, b: 22 };
  const iw = W * 6 - pad.l - pad.r;
  const ih = H - pad.t - pad.b;

  // Y 轴定域：取所有非 null 值 + 可选参考线
  const all: number[] = [];
  for (const s of active) for (const v of s.values) if (v != null) all.push(v);
  if (refY != null) all.push(refY);
  const maxY = Math.max(...all);
  const minY = Math.min(...all);
  const span = maxY - minY || Math.abs(maxY) || 1;
  const lo = minY - span * 0.15;
  const hi = maxY + span * 0.15;

  const px = (i: number) => pad.l + (n === 1 ? iw / 2 : (i / (n - 1)) * iw);
  const py = (v: number) => pad.t + ih - ((v - lo) / (hi - lo)) * ih;

  // 每条序列：null 处断线（重新起笔 M），避免把断点连成 0
  const paths = active.map((s) => {
    let d = '';
    let pen = false;
    s.values.forEach((v, i) => {
      if (v == null) {
        pen = false;
        return;
      }
      d += `${pen ? 'L' : 'M'}${px(i).toFixed(1)},${py(v).toFixed(1)} `;
      pen = true;
    });
    return { d: d.trim(), color: s.color };
  });

  return (
    <svg viewBox={`0 0 ${W * 6} ${H}`} className="chart" style={{ height: h }}>
      {/* 网格 + Y 轴刻度 */}
      {[0, 0.25, 0.5, 0.75, 1].map((t) => {
        const v = lo + (hi - lo) * (1 - t);
        const y = pad.t + ih * t;
        return (
          <g key={t}>
            <line x1={pad.l} y1={y} x2={W * 6 - pad.r} y2={y} stroke="rgba(255,255,255,.06)" />
            <text x={pad.l - 6} y={y + 3.5} textAnchor="end" className="chart-ax">
              {fmtY(v)}
            </text>
          </g>
        );
      })}

      {/* 水平参考线（回本基线等）：虚线 + 右端标签 */}
      {refY != null && (
        <g>
          <line
            x1={pad.l}
            y1={py(refY)}
            x2={W * 6 - pad.r}
            y2={py(refY)}
            stroke="#FB923C"
            strokeWidth="1.2"
            strokeDasharray="6 4"
            opacity=".85"
          />
          <text
            x={W * 6 - pad.r}
            y={py(refY) - 4}
            textAnchor="end"
            className="chart-ax"
            fill="#FB923C"
          >
            {refLabel || `参考 ${fmtY(refY)}`}
          </text>
        </g>
      )}

      {paths.map((p, si) => (
        <path key={si} d={p.d} fill="none" stroke={p.color} strokeWidth="2" strokeLinejoin="round" strokeLinecap="round" />
      ))}

      {/* 数据点（每条序列的非 null 处，带悬停提示） */}
      {active.map((s, si) =>
        s.values.map((v, i) =>
          v == null ? null : (
            <circle key={`${si}-${i}`} cx={px(i)} cy={py(v)} r="2.4" fill={s.color}>
              <title>{`${s.label} ${xLabels[i] || ''} ${fmtY(v)}`}</title>
            </circle>
          ),
        ),
      )}

      {/* X 轴标签（首末 + 中间） */}
      {xLabels.map((lab, i) => {
        if (!lab) return null;
        const show = i === 0 || i === n - 1 || i === Math.floor(n / 2);
        if (!show) return null;
        return (
          <text key={'x' + i} x={px(i)} y={H - 6} textAnchor="middle" className="chart-ax">
            {lab}
          </text>
        );
      })}

      {yLabel && (
        <text x={pad.l} y={pad.t - 2} className="chart-ax" opacity=".6">
          {yLabel}
        </text>
      )}
    </svg>
  );
}

// ── 柱状图 ──────────────────────────────────────────
export function BarChart({
  data,
  h = 150,
  color = '#A78BFA',
  fmtY = (v: number) => fmt(v),
}: {
  data: Pt[];
  h?: number;
  color?: string;
  fmtY?: (v: number) => string;
}) {
  if (data.length === 0) {
    return <div className="chart-empty">暂无数据</div>;
  }
  const W = 600;
  const pad = { l: 44, r: 10, t: 12, b: 22 };
  const iw = W - pad.l - pad.r;
  const ih = h - pad.t - pad.b;

  const maxY = Math.max(...data.map((d) => d.y), 1);
  const bw = (iw / data.length) * 0.62;
  const gap = iw / data.length;

  return (
    <svg viewBox={`0 0 ${W} ${h}`} className="chart" style={{ height: h }}>
      {[0, 0.5, 1].map((t) => {
        const y = pad.t + ih * t;
        return (
          <g key={t}>
            <line x1={pad.l} y1={y} x2={W - pad.r} y2={y} stroke="rgba(255,255,255,.06)" />
            <text x={pad.l - 6} y={y + 3.5} textAnchor="end" className="chart-ax">
              {fmtY(maxY * (1 - t))}
            </text>
          </g>
        );
      })}
      {data.map((d, i) => {
        const bh = (d.y / maxY) * ih;
        const x = pad.l + i * gap + (gap - bw) / 2;
        return (
          <g key={i}>
            <rect x={x} y={pad.t + ih - bh} width={bw} height={Math.max(bh, 1)} rx="2" fill={color} opacity=".82">
              <title>{`${d.label || ''} ${fmtY(d.y)}`}</title>
            </rect>
            {d.label && (
              <text x={x + bw / 2} y={h - 6} textAnchor="middle" className="chart-ax">
                {d.label}
              </text>
            )}
          </g>
        );
      })}
    </svg>
  );
}

// ── 迷你图（塞进卡片里） ─────────────────────────────
export function Spark({
  data,
  w = 72,
  h = 22,
  color = '#22D3EE',
}: {
  data: number[];
  w?: number;
  h?: number;
  color?: string;
}) {
  if (data.length < 2) return <span style={{ color: 'var(--dim2)', fontSize: 11 }}>—</span>;
  const max = Math.max(...data);
  const min = Math.min(...data);
  const span = max - min || 1;
  const pts = data.map((v, i) => {
    const x = (i / (data.length - 1)) * (w - 2) + 1;
    const y = h - 2 - ((v - min) / span) * (h - 4);
    return `${x.toFixed(1)},${y.toFixed(1)}`;
  });
  return (
    <svg width={w} height={h} className="spark">
      <polyline points={pts.join(' ')} fill="none" stroke={color} strokeWidth="1.6" strokeLinejoin="round" />
      <circle
        cx={((data.length - 1) / (data.length - 1)) * (w - 2) + 1}
        cy={h - 2 - ((data[data.length - 1] - min) / span) * (h - 4)}
        r="2"
        fill={color}
      />
    </svg>
  );
}

// ── 环形进度 ────────────────────────────────────────
export function Ring({
  value,
  max = 100,
  size = 76,
  color = '#22D3EE',
  label,
  sub,
}: {
  value: number;
  max?: number;
  size?: number;
  color?: string;
  label?: string;
  sub?: string;
}) {
  const p = max > 0 ? Math.max(0, Math.min(1, value / max)) : 0;
  const r = size / 2 - 6;
  const c = 2 * Math.PI * r;
  return (
    <div className="ring-wrap" style={{ width: size }}>
      <svg width={size} height={size}>
        <circle cx={size / 2} cy={size / 2} r={r} fill="none" stroke="rgba(255,255,255,.08)" strokeWidth="6" />
        <circle
          cx={size / 2}
          cy={size / 2}
          r={r}
          fill="none"
          stroke={color}
          strokeWidth="6"
          strokeLinecap="round"
          strokeDasharray={c}
          strokeDashoffset={c * (1 - p)}
          transform={`rotate(-90 ${size / 2} ${size / 2})`}
        />
        {label && (
          <text x={size / 2} y={size / 2 + 2} textAnchor="middle" className="ring-t">
            {label}
          </text>
        )}
      </svg>
      {sub && <div className="ring-s">{sub}</div>}
    </div>
  );
}

// ── 收益专用格式 ─────────────────────────────────────
export const fmtG = fmtGold;
