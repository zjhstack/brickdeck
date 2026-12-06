// 通用 UI 组件 —— 消除 17 个页面里重复手写的卡片/空态/骨架
//
// 这些都是纯展示组件，无状态、无副作用，可安全复用。

import { memo } from 'react';
import type { ReactNode } from 'react';

// ★ v4.73.4：纯展示组件加 memo。这些组件无回调、无状态，props 不变时
//   父组件（含 App 顶层 tick / 各面板）重渲染应当直接跳过，避免 51 个页签里
//   大量 Stat/Bar/SectionTitle 跟着无意义重渲染。带回调的（Card/Btn/Tag/Modal）
//   不放 memo —— 回调不稳定时 memo 等于没写。

// ── 卡片 ────────────────────────────────────────────
export function Card({
  children,
  pad = 16,
  glow,
  onClick,
  style,
}: {
  children: ReactNode;
  pad?: number;
  glow?: string;
  onClick?: () => void;
  style?: React.CSSProperties;
}) {
  return (
    <div
      className={onClick ? 'ui-card ui-card-clk' : 'ui-card'}
      onClick={onClick}
      style={{
        padding: pad,
        cursor: onClick ? 'pointer' : undefined,
        boxShadow: glow ? `0 0 0 1px ${glow}55, 0 8px 28px -12px ${glow}` : undefined,
        ...style,
      }}
    >
      {children}
    </div>
  );
}

// ── 分区标题 ─────────────────────────────────────────
export const SectionTitle = memo(function SectionTitle({
  children,
  sub,
  right,
}: {
  children: ReactNode;
  sub?: ReactNode;
  right?: ReactNode;
}) {
  return (
    <div className="ui-sec">
      <div>
        <div className="ui-sec-t">{children}</div>
        {sub && <div className="ui-sec-s">{sub}</div>}
      </div>
      {right && <div className="ui-sec-r">{right}</div>}
    </div>
  );
});

// ── 统计块 ──────────────────────────────────────────
export const Stat = memo(function Stat({
  label,
  value,
  sub,
  color,
  big,
}: {
  label: string;
  value: ReactNode;
  sub?: ReactNode;
  color?: string;
  big?: boolean;
}) {
  return (
    <div className="ui-stat">
      <div className="ui-stat-l">{label}</div>
      <div
        className={big ? 'ui-stat-v big' : 'ui-stat-v'}
        style={color ? { color } : undefined}
      >
        {value}
      </div>
      {sub && <div className="ui-stat-s">{sub}</div>}
    </div>
  );
});

// ── 空状态 ──────────────────────────────────────────
// 统一空态：此前各页写法不一，有的连说明都没有
export const Empty = memo(function Empty({
  icon = '◌',
  title,
  desc,
  action,
}: {
  icon?: string;
  title: string;
  desc?: ReactNode;
  action?: ReactNode;
}) {
  return (
    <div className="ui-empty">
      <div className="ui-empty-i">{icon}</div>
      <div className="ui-empty-t">{title}</div>
      {desc && <div className="ui-empty-d">{desc}</div>}
      {action && <div className="ui-empty-a">{action}</div>}
    </div>
  );
});

// ── 加载失败（★ v4.46.0）─────────────────────────────────
/**
 * ★ 加载失败**不是空态**。
 *
 * 背景：`IntegrityBoard` / `RiskBoard` / `PayoutGuide` 三处曾共用一个复制粘贴的
 * `<Empty title="没有可 X 的内容" desc="稍后重试，或检查数据库是否正常。" />`，
 * 而它们的触发条件是 `!rep` / `!data` —— 也就是**命令失败或还没加载完**。
 *
 * 两处错：
 * 1. **把加载失败说成"没内容"** —— 用户以为体检/评估/提示本身没东西可给。
 * 2. **把责任推给用户的数据库**（"检查数据库是否正常"）——
 *    真库好好的，用户会去查一个没坏的东西，白白浪费时间。
 *
 * 现在统一用本组件：说清是"读取失败"、原样展示错误、给一个可点的重试。
 */
export function LoadFailed({
  what,
  err,
  onRetry,
}: {
  /** 读的是什么，例如「数据完整性体检」「风险总览」 */
  what: string;
  /** 原始错误，原样展示便于判断是命令报错还是数据库暂不可用 */
  err?: string | null;
  onRetry?: () => void;
}) {
  return (
    <div className="tb-loading tb-nospin" role="alert">
      <div className="tb-err-t">{what}读取失败</div>
      {err && <div className="tb-err-m">{err}</div>}
      {!err && <div className="tb-err-m">后端命令没有返回数据，数据库本身可能没问题。</div>}
      {onRetry && (
        <Btn kind="primary" onClick={onRetry}>
          重试
        </Btn>
      )}
    </div>
  );
}

// ── 加载骨架（行） ─────────────────────────────────────
export const Skeleton = memo(function Skeleton({ rows = 3, h = 14 }: { rows?: number; h?: number }) {
  return (
    <div className="ui-sk">
      {Array.from({ length: rows }).map((_, i) => (
        <div key={i} className="ui-sk-r" style={{ height: h, width: `${100 - i * 8}%` }} />
      ))}
    </div>
  );
});

// ── 加载骨架（格子）★ v4.111.0（C3 空状态 / 骨架屏）──────────
/**
 * 与 `Skeleton`（文字行骨架）分工：画廊网格这类**卡片/图片容器**用格子，
 * 列表用行。两者都复用 `.ui-sk-*` 的微光动画，观感统一。
 *
 * 🔴 使用纪律（与本项目「界面不说谎」一致）：
 *   骨架只能放在**真的在等异步**的位置（等 IPC 回包、等图片字节）。
 *   同步就有数据的地方摆骨架 = 假装在工作，属于界面在骗人。
 */
export const SkeletonGrid = memo(function SkeletonGrid({
  n = 12,
  min = 150,
  h = 110,
}: {
  /** 占位格子数。只是「看起来有多少东西要来」，不代表真实条数（真实条数此刻还不知道） */
  n?: number;
  /** 格子最小宽度，与真实网格的 `minmax` 保持一致才不会跳版 */
  min?: number;
  h?: number;
}) {
  return (
    <div
      className="ui-sk-grid"
      style={{ gridTemplateColumns: `repeat(auto-fill, minmax(${min}px, 1fr))` }}
      aria-busy="true"
      aria-label="正在载入"
    >
      {Array.from({ length: n }).map((_, i) => (
        <div key={i} className="ui-sk-tile" style={{ height: h }} />
      ))}
    </div>
  );
});

/** 单个微光占位块：用于图片位、预览大图等「字节还没到」的位置 */
export const SkeletonBox = memo(function SkeletonBox({
  h = 14,
  w = '100%',
  r = 6,
}: {
  h?: number | string;
  w?: number | string;
  r?: number;
}) {
  return <div className="ui-sk-tile" style={{ height: h, width: w, borderRadius: r }} aria-busy="true" />;
});

// ── 标签 ────────────────────────────────────────────
export function Tag({
  children,
  color,
  solid,
  title,
}: {
  children: ReactNode;
  color?: string;
  solid?: boolean;
  /** 悬停说明。标签本身是短文本（一句话放不下），长解释走这里，
   *  避免为了一句说明把标签撑成一行 —— v4.34.0 金价涨跌「为什么没涨跌」要用。 */
  title?: string;
}) {
  return (
    <span
      className="ui-tag"
      title={title}
      style={
        color
          ? solid
            ? { background: color, color: 'var(--tag-solid-text, #0B0F1A)', borderColor: color }
            : { color, borderColor: `${color}66`, background: `${color}1f` }
          : undefined
      }
    >
      {children}
    </span>
  );
}

// ── 进度条 ──────────────────────────────────────────
export const Bar = memo(function Bar({
  value,
  max = 100,
  color,
  h = 6,
}: {
  value: number;
  max?: number;
  color?: string;
  h?: number;
}) {
  const p = max > 0 ? Math.max(0, Math.min(100, (value / max) * 100)) : 0;
  return (
    <div className="ui-bar" style={{ height: h }}>
      <div
        className="ui-bar-f"
        style={{
          width: `${p}%`,
          background: color || 'var(--accent)',
        }}
      />
    </div>
  );
});

// ── 提示条 ──────────────────────────────────────────
export const Note = memo(function Note({
  kind = 'info',
  children,
}: {
  kind?: 'info' | 'warn' | 'bad' | 'ok';
  children: ReactNode;
}) {
  const icon = kind === 'warn' ? '⚠' : kind === 'bad' ? '⛔' : kind === 'ok' ? '✓' : 'ℹ';
  return (
    <div className={`ui-note ${kind}`}>
      <span className="ui-note-i">{icon}</span>
      <div className="ui-note-b">{children}</div>
    </div>
  );
});

// ── 按钮 ────────────────────────────────────────────
export function Btn({
  children,
  onClick,
  kind = 'plain',
  disabled,
  title,
}: {
  children: ReactNode;
  onClick?: () => void;
  kind?: 'primary' | 'plain' | 'ghost' | 'danger';
  disabled?: boolean;
  title?: string;
}) {
  return (
    <button
      className={`ui-btn ${kind}`}
      onClick={onClick}
      disabled={disabled}
      title={title}
      type="button"
    >
      {children}
    </button>
  );
}

// ── 模态框 ──────────────────────────────────────────
export function Modal({
  title,
  children,
  onClose,
  width = 520,
  footer,
}: {
  title: string;
  children: ReactNode;
  onClose: () => void;
  width?: number;
  footer?: ReactNode;
}) {
  return (
    <div className="ui-modal-bg" onClick={onClose}>
      <div
        className="ui-modal"
        style={{ width }}
        onClick={(e) => e.stopPropagation()}
      >
        <div className="ui-modal-hd">
          <span>{title}</span>
          <button className="ui-modal-x" onClick={onClose} type="button">
            ✕
          </button>
        </div>
        <div className="ui-modal-bd">{children}</div>
        {footer && <div className="ui-modal-ft">{footer}</div>}
      </div>
    </div>
  );
}
