// ★ v4.91.0 诛仙世界经济面板
//
// 这一页回答一个问题：**每月 42 元月卡，到底搬得回来吗？**
//
// ★ 设计上刻意做的三件事（改之前先看懂，别顺手改掉）：
//
// 1. **只有一个输入是你能决定的**：月卡 42 元/月。
//    战令 68/128、时装 2280 古玉这些**只是背景对照**，界面明说「不计入成本」——
//    否则一看到数字就会被当成"该不该买"的建议，那是替用户拍板。
//
// 2. **月产量必须你自己填**。
//    AI 编不出你的实测产量，编了就是骗人。所以这一栏默认是空的，
//    空态明说「需要你填」，不塞一个看起来很像真的默认值。
//    填过的数存本地（localStorage），下次打开还在。
//
// 3. **来源与置信度逐条可见**。
//    官方 / 媒体 / 自报 / 估算 四档各自带颜色徽标 + 来源名 + 核实日期。
//    本项目已多次踩「SEO farming 文编造金价」，所以这里**不把媒体口径洗成官方口径**。

import { useCallback, useEffect, useMemo, useState } from 'react';
import type { CSSProperties } from 'react';
import { Btn, Card, Note, SectionTitle, Stat, Tag } from '../../design/ui';
import { C } from '../../design/tokens';
import { readLocal, writeLocal } from '../../design/localStore';
import {
  CONF_META,
  CORRECTIONS,
  DIG,
  G_RATE,
  MONTHLY_CARD_DAYS,
  MONTHLY_CARD_PRICE,
  ONE_OFF,
  TBC,
  UNKNOWN,
  WEEKS_PER_MONTH,
  WEEKLY_STABLE,
  YUANQI_TABLE,
  ZSX_GROUPS,
  type Conf,
  type Row,
} from './zsxEconomy';

// ── 本地输入（你填的那两个数）──────────────────────────────────
const K_INPUT = 'brickdeck.zsx.input.v1';

type UserInput = {
  /** 月银两产量，单位「万银两」。null = 还没填 */
  monthlyWan: number | null;
  /** 汇率 元/万银。默认取你自有区间的中值 */
  rate: number;
  /** 备注 */
  note: string;
  /** 参与搬砖的角色数（默认 18 = 你的真实名册） */
  roles: number;
  /** 挖宝产出计法：false = 全账号合计（不乘角色数），true = 每角色各计一份 */
  digPerRole: boolean;
};

const DEF_INPUT: UserInput = {
  monthlyWan: null,
  rate: 0.7,
  note: '',
  roles: 18,
  digPerRole: false,
};

const clampRoles = (n: unknown): number => {
  const v = typeof n === 'number' && Number.isFinite(n) ? Math.floor(n) : DEF_INPUT.roles;
  return Math.max(1, Math.min(200, v));
};

function validateInput(o: unknown): UserInput | null {
  if (typeof o !== 'object' || o === null) return null;
  const r = o as Record<string, unknown>;
  const wan = typeof r.monthlyWan === 'number' && Number.isFinite(r.monthlyWan) && r.monthlyWan > 0
    ? r.monthlyWan
    : null;
  const rate = typeof r.rate === 'number' && Number.isFinite(r.rate) && r.rate > 0 && r.rate < 100
    ? r.rate
    : DEF_INPUT.rate;
  return {
    monthlyWan: wan,
    rate,
    note: typeof r.note === 'string' ? r.note.slice(0, 200) : '',
    roles: clampRoles(r.roles),
    digPerRole: typeof r.digPerRole === 'boolean' ? r.digPerRole : DEF_INPUT.digPerRole,
  };
}

/** 千分位 + 固定小数（银两数量级很大，不格式化看不清） */
function fmt(n: number, d = 0): string {
  if (!Number.isFinite(n)) return '—';
  return n.toLocaleString('zh-CN', { minimumFractionDigits: d, maximumFractionDigits: d });
}

/** 表格单元格统一样式（本页两张表共用，改一处就够） */
const th: CSSProperties = {
  padding: '6px 8px',
  borderBottom: `1px solid ${C.line}`,
  fontWeight: 600,
  whiteSpace: 'nowrap',
};
const td: CSSProperties = {
  padding: '6px 8px',
  borderBottom: `1px solid ${C.line}`,
  color: C.dim,
  verticalAlign: 'top',
};
const inpStyle: CSSProperties = {
  background: 'rgba(255,255,255,.04)',
  border: `1px solid ${C.line}`,
  borderRadius: 8,
  color: C.txt,
  padding: '8px 10px',
};

/** 置信度小徽标（表格里放不下完整 SourceLine，用这一行版） */
function ConfBadge({ conf, name, at }: { conf: Conf; name: string; at: string }) {
  const meta = CONF_META[conf];
  return (
    <span style={{ display: 'inline-flex', gap: 5, alignItems: 'center', flexWrap: 'wrap' }}>
      <Tag color={meta.color} title={meta.desc}>
        {meta.label}
      </Tag>
      <span style={{ fontSize: 11, color: C.dim2 }} title={name}>
        {name.length > 16 ? `${name.slice(0, 16)}…` : name} · {at}
      </span>
    </span>
  );
}

function SourceLine({ r }: { r: Row }) {
  const meta = CONF_META[r.conf];
  return (
    <div style={{ display: 'flex', gap: 6, alignItems: 'center', flexWrap: 'wrap', marginTop: 6 }}>
      <Tag color={meta.color} title={meta.desc}>
        {meta.label}
      </Tag>
      {r.src.url ? (
        <a
          href={r.src.url}
          target="_blank"
          rel="noreferrer"
          style={{ fontSize: 11.5, color: C.dim, textDecoration: 'none' }}
          title={r.src.url}
        >
          {r.src.name}
        </a>
      ) : (
        <span style={{ fontSize: 11.5, color: C.dim2 }}>{r.src.name}（无外链）</span>
      )}
      <span style={{ fontSize: 11.5, color: C.dim2 }}>· 核实 {r.src.checkedAt}</span>
    </div>
  );
}

/**
 * 小计行（稳定项表底部三行共用：已实机确认 / 待实机确认 / 合计）。
 * ★ 刻意分成三行而不是一行合计 —— 把「媒体口径但没在你号上核对过」的数
 *   和「你截图确认过的数」混成一个合计，看着像实证，其实是掺水。
 */
function SubRow({
  label,
  color,
  week,
  rate,
  cell,
  cellBlank,
  big,
}: {
  label: string;
  color: string;
  week: number;
  rate: number;
  cell: CSSProperties;
  cellBlank: CSSProperties;
  big?: boolean;
}) {
  const month = week * WEEKS_PER_MONTH;
  return (
    <tr>
      <td style={{ ...cell, color, fontWeight: big ? 700 : 600 }}>{label}</td>
      <td style={cellBlank} />
      <td style={cellBlank} />
      <td style={cellBlank} />
      <td style={{ ...cell, color: C.txt }}>{fmt(week, 1)} 万</td>
      <td style={{ ...cell, color: C.cyan, fontSize: big ? 13 : 12.5 }}>{fmt(month, 1)} 万</td>
      <td style={{ ...cell, color: C.green, fontSize: big ? 13 : 12.5 }}>
        ¥{fmt(month * rate, 0)}
      </td>
      <td style={cellBlank} />
    </tr>
  );
}

function RowItem({ r }: { r: Row }) {
  return (
    <div
      style={{
        padding: '10px 0',
        borderTop: `1px solid ${C.line}`,
      }}
    >
      <div style={{ display: 'flex', gap: 10, alignItems: 'baseline', flexWrap: 'wrap' }}>
        <div style={{ fontSize: 13.5, fontWeight: 600, color: C.txt, minWidth: 130 }}>{r.k}</div>
        <div style={{ fontSize: 13, color: C.cyan, flex: 1, minWidth: 200 }}>{r.v}</div>
      </div>
      {r.note && (
        <div style={{ fontSize: 12, color: C.dim, marginTop: 5, lineHeight: 1.65 }}>{r.note}</div>
      )}
      <SourceLine r={r} />
    </div>
  );
}

export function ZsxEconomyPanel() {
  const [input, setInput] = useState<UserInput>(DEF_INPUT);
  const [wanText, setWanText] = useState('');

  useEffect(() => {
    const v = readLocal(K_INPUT, DEF_INPUT, validateInput);
    setInput(v);
    setWanText(v.monthlyWan === null ? '' : String(v.monthlyWan));
  }, []);

  const persist = useCallback((next: UserInput) => {
    setInput(next);
    writeLocal(K_INPUT, next);
  }, []);

  // ── 回本测算 ────────────────────────────────────────────────
  const calc = useMemo(() => {
    const rate = input.rate;
    const breakEvenWan = rate > 0 ? MONTHLY_CARD_PRICE / rate : NaN;
    if (input.monthlyWan === null) {
      return { breakEvenWan, income: null, net: null, ratio: null };
    }
    const income = input.monthlyWan * rate;
    return {
      breakEvenWan,
      income,
      net: income - MONTHLY_CARD_PRICE,
      ratio: income / MONTHLY_CARD_PRICE,
    };
  }, [input.monthlyWan, input.rate]);

  const filled = input.monthlyWan !== null;

  // ── 月产量测算 ────────────────────────────────────────────────
  const prod = useMemo(() => {
    const roles = input.roles;
    const rate = input.rate;
    // ★ 逐项尊重 scaleByRoles：账号级上限（如每周银两袋 10 个）不随角色数放大。
    //   上一版的 bug 就在这里 —— 把所有项都乘了角色数，三错相乘算出 2350 万/月。
    const sumOf = (list: typeof WEEKLY_STABLE): number =>
      list.reduce((s, x) => s + x.perWeekWan * (x.scaleByRoles ? roles : 1), 0);
    const okList = WEEKLY_STABLE.filter((x) => x.confirmed);
    const tbcList = WEEKLY_STABLE.filter((x) => !x.confirmed);
    const confirmedWeek = sumOf(okList);
    const pendingWeek = sumOf(tbcList);
    const stableWeek = confirmedWeek + pendingWeek;
    const stableBase = WEEKLY_STABLE.reduce((s, x) => s + x.perWeekWan, 0);
    const anyScaled = WEEKLY_STABLE.some((x) => x.scaleByRoles);
    const stableMonth = stableWeek * WEEKS_PER_MONTH;
    // 挖宝默认不随角色数放大（天级材料是全账号级别的稀有掉落）
    const digFactor = input.digPerRole ? roles : 1;
    const digScen = DIG.scenario.map((s) => ({
      ...s,
      week: s.n * DIG.unitWan * digFactor,
      month: s.n * DIG.unitWan * digFactor * WEEKS_PER_MONTH,
    }));
    const mid = digScen.find((s) => s.key === '基准') ?? digScen[1] ?? digScen[0];
    return {
      stableBase,
      stableWeek,
      confirmedWeek,
      pendingWeek,
      okList,
      tbcList,
      stableMonth: stableWeek * WEEKS_PER_MONTH,
      stableYuan: stableWeek * WEEKS_PER_MONTH * rate,
      anyScaled,
      digScen,
      mid,
      totalWeek: stableWeek + mid.week,
      totalMonth: stableMonth + mid.month,
      totalYuan: (stableMonth + mid.month) * rate,
      digOnlyYuan: mid.month * rate,
    };
  }, [input.digPerRole, input.rate, input.roles]);

  /** 记下月产量。空 / 非数字 / 非正数一律视为「清空」——不静默存一个假的 0 */
  const saveWan = useCallback(() => {
    const n = Number(wanText);
    if (!Number.isFinite(n) || n <= 0) {
      setWanText('');
      persist({ ...input, monthlyWan: null });
      return;
    }
    persist({ ...input, monthlyWan: n });
  }, [input, persist, wanText]);

  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
      <SectionTitle
        sub="投入固定为每月 42 元月卡，其余全部联网核实并标注来源与时间；查不到的在页面最下方如实留白，不编数"
        right={
          <div style={{ display: 'flex', gap: 6, flexWrap: 'wrap' }}>
            {(Object.keys(CONF_META) as Conf[]).map((c) => (
              <Tag key={c} color={CONF_META[c].color} title={CONF_META[c].desc}>
                {CONF_META[c].label}
              </Tag>
            ))}
          </div>
        }
      >
        诛仙世界 · 经济数据
      </SectionTitle>

      {/* ── 投入 + 回本 ── */}
      <Card>
        <div style={{ display: 'flex', gap: 22, alignItems: 'center', flexWrap: 'wrap' }}>
          <Stat label="月卡投入" value={`¥${MONTHLY_CARD_PRICE}`} sub="每月，除此之外零充值" big />
          <Stat
            label="折合每天"
            value={`¥${(MONTHLY_CARD_PRICE / MONTHLY_CARD_DAYS).toFixed(2)}`}
            sub={`官方口径按 ${MONTHLY_CARD_DAYS} 天计`}
          />
          <Stat
            label="保本线"
            value={Number.isFinite(calc.breakEvenWan) ? `${fmt(calc.breakEvenWan, 1)} 万` : '—'}
            sub="低于这个月产量，月卡没搬回来"
            color={C.yellow}
          />
          <Stat
            label="月收入"
            value={calc.income === null ? '待填' : `¥${fmt(calc.income, 1)}`}
            sub={calc.income === null ? '填下面的月产量' : `已扣前，未扣电费`}
            color={calc.income === null ? C.dim : C.cyan}
            big
          />
          <Stat
            label="扣掉月卡后"
            value={calc.net === null ? '待填' : `¥${fmt(calc.net, 1)}`}
            sub={calc.net === null ? '' : calc.net >= 0 ? '回本了' : '还没回本'}
            color={calc.net === null ? C.dim : calc.net >= 0 ? C.green : C.red}
            big
          />
        </div>

        <div
          style={{
            display: 'flex',
            gap: 8,
            alignItems: 'center',
            flexWrap: 'wrap',
            marginTop: 14,
            paddingTop: 12,
            borderTop: `1px solid ${C.line}`,
          }}
        >
          <input
            value={wanText}
            onChange={(e) => setWanText(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === 'Enter') saveWan();
            }}
            placeholder="你一个月实际搬多少万银两？（只有你知道）"
            inputMode="decimal"
            style={{
              flex: 1,
              minWidth: 240,
              background: 'rgba(255,255,255,.04)',
              border: `1px solid ${C.line}`,
              borderRadius: 8,
              color: C.txt,
              padding: '8px 10px',
            }}
          />
          <div style={{ display: 'flex', alignItems: 'center', gap: 6 }}>
            <span style={{ fontSize: 12, color: C.dim }}>汇率</span>
            <input
              value={String(input.rate)}
              onChange={(e) => persist({ ...input, rate: Number(e.target.value) || 0 })}
              inputMode="decimal"
              style={{
                width: 74,
                background: 'rgba(255,255,255,.04)',
                border: `1px solid ${C.line}`,
                borderRadius: 8,
                color: C.txt,
                padding: '8px 10px',
              }}
            />
            <span style={{ fontSize: 12, color: C.dim }}>元/万银</span>
          </div>
          <Btn kind="primary" onClick={saveWan}>
            记下
          </Btn>
          <Btn
            kind="ghost"
            onClick={() => {
              persist({ ...input, monthlyWan: Math.round(prod.totalMonth) });
              setWanText(String(Math.round(prod.totalMonth)));
            }}
            title="把下面「月产量测算」的理论满做值填进来"
          >
            用测算填入（满做）
          </Btn>
          <Btn
            kind="ghost"
            onClick={() => {
              persist({ ...input, monthlyWan: Math.round(prod.mid.month) });
              setWanText(String(Math.round(prod.mid.month)));
            }}
            title="只算挖宝 —— 你已自报稳定项基本停了，这个更接近实际"
          >
            用测算填入（仅挖宝）
          </Btn>
          {filled && (
            <Btn kind="ghost" onClick={() => { setWanText(''); persist({ ...input, monthlyWan: null }); }}>
              清空
            </Btn>
          )}
        </div>

        {!filled && (
          <Note kind="warn">
            月产量还空着 —— 这一栏<b>只有你能填</b>。做法：先用「账本快照 → 收益补录」按数量×单价记几天，
            攒够天数就有真实均值；在那之前，上面只显示<b>保本线</b>（这个是算出来的，不依赖你的产量）。
          </Note>
        )}
        {filled && calc.net !== null && calc.net < 0 && (
          <Note kind="bad">
            按你填的 {fmt(input.monthlyWan as number, 1)} 万银两 / 月，月收入 ¥{fmt(calc.income as number, 1)}，
            <b>还不够 42 元月卡</b>。差 {fmt(Math.abs(calc.net), 1)} 元。
          </Note>
        )}
        {filled && calc.net !== null && calc.net >= 0 && calc.ratio !== null && (
          <Note kind="ok">
            月收入 ¥{fmt(calc.income as number, 1)}，是月卡的 <b>{calc.ratio.toFixed(2)} 倍</b>，
            扣掉月卡净得 ¥{fmt(calc.net, 1)}。
          </Note>
        )}
      </Card>

      {/* ── 月产量测算 ── */}
      <Card>
        <div style={{ fontSize: 15, fontWeight: 700, color: C.txt }}>
          月产量测算 · 以「每周任务全部完成」为基准
        </div>
        <div style={{ fontSize: 12, color: C.dim, marginTop: 4, lineHeight: 1.75 }}>
          ★ 周常银两是<b>四条独立的线</b>，不是「各任务逐项加总」：
          <b>银两袋 10 万 + 每周奖励宝箱 10 万 + 修炼进度 3.95 万 + 元气采集 5 万 = 28.95 万/周</b>。
          其中<b>银两袋、修炼进度</b>两条你在实机里确认过（截图），
          其余两条是媒体口径 —— 所以下表<b>分两组显示</b>，不混成一个合计。
          每周合计 ×{WEEKS_PER_MONTH.toFixed(3)} 周/月（365÷12÷7，不是 4 周）→ ×汇率折人民币。
          <b>挖宝单独列在下面</b>，因为它不具备每周稳定性。
        </div>

        <div style={{ display: 'flex', gap: 10, alignItems: 'center', flexWrap: 'wrap', marginTop: 12 }}>
          {prod.anyScaled && (
            <div style={{ display: 'flex', alignItems: 'center', gap: 6 }}>
              <span style={{ fontSize: 12, color: C.dim }}>参与角色</span>
              <input
                value={String(input.roles)}
                onChange={(e) => persist({ ...input, roles: clampRoles(Number(e.target.value)) })}
                inputMode="numeric"
                style={{ ...inpStyle, width: 70 }}
              />
            </div>
          )}
          <Btn
            kind="ghost"
            onClick={() => persist({ ...input, digPerRole: !input.digPerRole })}
            title="天级挖宝材料是全账号级别的稀有掉落，默认不随角色数放大"
          >
            挖宝计法：{input.digPerRole ? '每角色各计一份' : '全账号合计'}
          </Btn>
        </div>

        {/* 稳定项表 */}
        <div style={{ overflowX: 'auto', marginTop: 12 }}>
          <table style={{ width: '100%', borderCollapse: 'collapse', fontSize: 12.5, minWidth: 620 }}>
            <thead>
              <tr style={{ color: C.dim, textAlign: 'left' }}>
                <th style={th}>收入来源（稳定项）</th>
                <th style={th}>确认状态</th>
                <th style={th}>每周基数</th>
                <th style={th}>是否随角色数</th>
                <th style={th}>全账号/周</th>
                <th style={th}>每月（万）</th>
                <th style={th}>折 ¥</th>
                <th style={th}>来源</th>
              </tr>
            </thead>
            <tbody>
              {WEEKLY_STABLE.map((w) => {
                const wk = w.perWeekWan * (w.scaleByRoles ? input.roles : 1);
                return (
                  <tr key={w.k}>
                    <td style={td}>
                      <div style={{ color: C.txt }}>{w.k}</div>
                      <div style={{ fontSize: 11, color: C.dim2 }}>{w.basis}</div>
                      {w.note && (
                        <div style={{ fontSize: 11, color: C.dim2, marginTop: 3, lineHeight: 1.6 }}>
                          {w.note}
                        </div>
                      )}
                    </td>
                    <td style={td}>
                      <Tag color={w.confirmed ? C.green : C.orange}>
                        {w.confirmed ? '已实机确认' : '待实机确认'}
                      </Tag>
                    </td>
                    <td style={td}>{fmt(w.perWeekWan, 2)} 万</td>
                    <td style={{ ...td, color: w.scaleByRoles ? C.dim : C.yellow }}>
                      {w.scaleByRoles ? `×${input.roles} 角色` : '不放大（账号级）'}
                    </td>
                    <td style={{ ...td, color: C.cyan }}>{fmt(wk, 1)} 万</td>
                    <td style={{ ...td, color: C.cyan }}>{fmt(wk * WEEKS_PER_MONTH, 1)} 万</td>
                    <td style={{ ...td, color: C.green }}>
                      ¥{fmt(wk * WEEKS_PER_MONTH * input.rate, 0)}
                    </td>
                    <td style={td}>
                      <ConfBadge conf={w.conf} name={w.src.name} at={w.src.checkedAt} />
                    </td>
                  </tr>
                );
              })}
              <SubRow
                label="小计 · 已实机确认"
                color={C.green}
                week={prod.confirmedWeek}
                rate={input.rate}
                cell={td}
                cellBlank={{ ...td }}
              />
              <SubRow
                label="小计 · 待实机确认（媒体口径，未在你号上核对）"
                color={C.orange}
                week={prod.pendingWeek}
                rate={input.rate}
                cell={td}
                cellBlank={{ ...td }}
              />
              <SubRow
                label="稳定项合计"
                color={C.txt}
                week={prod.stableWeek}
                rate={input.rate}
                cell={{ ...td, fontWeight: 700 }}
                cellBlank={{ ...td, fontWeight: 700 }}
                big
              />
            </tbody>
          </table>
        </div>

        <Note kind="warn">
          ★ <b>银两袋 10 万/周是硬上限</b>（实机截图「每周银两袋 10/10」+ 官方微博
          「大型银两袋 1 万/个、每周可获取 10 次」互相印证）。周常任务做再多，袋子也就 10 个 ——
          所以<b>靠「多刷周常」是刷不出更多银两的</b>，多花的时间要靠挖宝 / 交易行 / 生产去变现。
        </Note>
        <Note kind="bad">
          ⚠️ <b>别套 S2 的旧攻略</b>：2025 年的攻略普遍写「银两袋 6 个 × 2 万 = 12 万/周」，
          官方在 S4 改成了「10 个 × 1 万 = 10 万/周」（个数变多、单袋变少、总量降 2 万）。
          <b>凡是搜到的银两数字都要先确认赛季</b> —— 跨版本套旧数据正是上一版 54 倍偏差的来源之一。
        </Note>

        {/* 待确认项 —— 不计入合计 */}
        <div style={{ marginTop: 12 }}>
          <div style={{ fontSize: 13, fontWeight: 600, color: C.orange }}>
            未计入合计的其它收入（波动太大 / 净收益可能为负 / 绑定不可变现）
          </div>
          <div style={{ fontSize: 11.5, color: C.dim2, marginTop: 3, lineHeight: 1.7 }}>
            这几项不是没查到，而是<b>查到了也不敢进测算</b> ——
            押镖保底 5.76 万/周（72 礼包 × 8 袋·百，你浮层确认）但买货物约 12 万/十轮，
            光靠保底是亏的；其余两项媒体口径跨度能到 5 倍。你自己打完有数了，填进上面的「月产量」栏。
          </div>
          {TBC.map((r, i) => (
            <div key={i} style={{ padding: '8px 0', borderTop: `1px solid ${C.line}` }}>
              <div style={{ display: 'flex', gap: 8, flexWrap: 'wrap' }}>
                <span style={{ fontSize: 13, color: C.txt, minWidth: 150 }}>{r.k}</span>
                <span style={{ fontSize: 12.5, color: C.dim, flex: 1, minWidth: 180 }}>{r.v}</span>
              </div>
              {r.note && (
                <div style={{ fontSize: 12, color: C.dim2, marginTop: 4, lineHeight: 1.7 }}>{r.note}</div>
              )}
              <div style={{ marginTop: 4 }}>
                <ConfBadge conf={r.conf} name={r.src.name} at={r.src.checkedAt} />
              </div>
            </div>
          ))}
        </div>

        {/* 挖宝 */}
        <div style={{ fontSize: 14, fontWeight: 700, color: C.orange, marginTop: 16 }}>
          挖宝（天级材料）· 单独列 · 波动大，不具备每周稳定性
        </div>
        <div style={{ fontSize: 12, color: C.dim, marginTop: 4, lineHeight: 1.75 }}>
          你 2026-10-21 自报：本周实际只挖出 <b>{DIG.actualLow}~{DIG.actualHigh} 个</b>，
          每个约 <b>{DIG.unitWan} 万银两</b>。天级材料产出概率很低，
          所以给<b>三档区间</b>而不是一个点估计 —— 不要拿「基准」当保底。
        </div>
        <div style={{ overflowX: 'auto', marginTop: 10 }}>
          <table style={{ width: '100%', borderCollapse: 'collapse', fontSize: 12.5, minWidth: 560 }}>
            <thead>
              <tr style={{ color: C.dim, textAlign: 'left' }}>
                <th style={th}>档位</th>
                <th style={th}>个/周</th>
                <th style={th}>每周（万）</th>
                <th style={th}>每月（万）</th>
                <th style={th}>折 ¥</th>
                <th style={th}>取值理由</th>
              </tr>
            </thead>
            <tbody>
              {prod.digScen.map((s) => {
                const isMid = s.key === '基准';
                return (
                  <tr key={s.key} style={isMid ? { background: 'rgba(34,211,238,.06)' } : undefined}>
                    <td style={{ ...td, fontWeight: isMid ? 700 : 400, color: isMid ? C.cyan : C.txt }}>
                      {s.key}
                    </td>
                    <td style={td}>{s.n}</td>
                    <td style={td}>{fmt(s.week, 0)} 万</td>
                    <td style={{ ...td, color: C.cyan }}>{fmt(s.month, 0)} 万</td>
                    <td style={{ ...td, color: C.green }}>¥{fmt(s.month * input.rate, 0)}</td>
                    <td style={{ ...td, color: C.dim2 }}>{s.why}</td>
                  </tr>
                );
              })}
            </tbody>
          </table>
        </div>
        <div style={{ marginTop: 8 }}>
          <Note kind="bad">
            风险区间：<b>悲观 ¥{fmt(prod.digScen[0].month * input.rate, 0)} ~ 基准 ¥{fmt(prod.digScen[1].month * input.rate, 0)} ~ 乐观 ¥{fmt(prod.digScen[2].month * input.rate, 0)}</b>（每月）。
            天级材料可能<b>连续多周一个都不出</b>，最坏情况是 0 —— 
            做资金安排请按悲观档，不要按基准档。
          </Note>
        </div>

        {/* 合计 */}
        <div
          style={{
            display: 'flex',
            gap: 20,
            alignItems: 'center',
            flexWrap: 'wrap',
            marginTop: 14,
            paddingTop: 12,
            borderTop: `1px solid ${C.line}`,
          }}
        >
          <Stat
            label="理论满做 · 每月"
            value={`${fmt(prod.totalMonth, 1)} 万`}
            sub={`周常四条线 + 挖宝基准 → ¥${fmt(prod.totalYuan, 0)}`}
            color={C.cyan}
            big
          />
          <Stat
            label="其中挖宝（基准）"
            value={`${fmt(prod.mid.month, 0)} 万`}
            sub={`¥${fmt(prod.digOnlyYuan, 0)} · 占 ${prod.totalMonth > 0 ? ((prod.mid.month / prod.totalMonth) * 100).toFixed(0) : '0'}%`}
            color={C.orange}
          />
          <Stat
            label="其中周常（四条线）"
            value={`${fmt(prod.stableMonth, 1)} 万`}
            sub={`¥${fmt(prod.stableYuan, 0)} · 已确认 ${fmt(prod.confirmedWeek, 0)} + 待确认 ${fmt(prod.pendingWeek, 0)} 万/周`}
            color={C.yellow}
          />
          <Stat
            label="扣掉 42 元月卡"
            value={`¥${fmt(prod.totalYuan - MONTHLY_CARD_PRICE, 0)}`}
            sub={prod.totalYuan - MONTHLY_CARD_PRICE >= 0 ? '按挖宝基准档，回本了' : '按挖宝基准档，还没回本'}
            color={prod.totalYuan - MONTHLY_CARD_PRICE >= 0 ? C.green : C.red}
            big
          />
        </div>

        {/* 不计入的一次性项 */}
        <div style={{ marginTop: 14, paddingTop: 10, borderTop: `1px solid ${C.line}` }}>
          <div style={{ fontSize: 13, fontWeight: 600, color: C.txt }}>
            不计入月产量的一次性 / 赛季性收入
          </div>
          <div style={{ fontSize: 12, color: C.dim2, marginTop: 3, lineHeight: 1.7 }}>
            刻意不摊进月产量 —— 摊进去会让「月产量」看起来比实际稳定得多，而这些钱拿到一次就没了。
          </div>
          {ONE_OFF.map((r, i) => (
            <div key={i} style={{ display: 'flex', gap: 8, marginTop: 8, flexWrap: 'wrap' }}>
              <span style={{ fontSize: 12.5, color: C.txt, minWidth: 130 }}>{r.k}</span>
              <span style={{ fontSize: 12.5, color: C.dim, flex: 1, minWidth: 180 }}>{r.v}</span>
              <ConfBadge conf={r.conf} name={r.src.name} at={r.src.checkedAt} />
            </div>
          ))}
        </div>

        {/* 假设前提 */}
        <div style={{ marginTop: 14, paddingTop: 10, borderTop: `1px solid ${C.line}` }}>
          <div style={{ fontSize: 13, fontWeight: 600, color: C.txt }}>统计口径与假设前提</div>
          <ol style={{ fontSize: 12, color: C.dim, marginTop: 6, paddingLeft: 20, lineHeight: 1.9 }}>
            <li>
              基准情景 = <b>每周任务全部完成</b>。周常银两由<b>四条独立线</b>组成：
              银两袋 10 万 + 奖励宝箱 10 万 + 修炼进度 3.95 万 + 元气采集 5 万 = <b>28.95 万/周</b>。
              <b>不是把各任务的银两逐项加总</b> —— 银两袋有「每周 10 个」的硬上限，做再多也是 10 万。
            </li>
            <li>1 个月 = <b>{WEEKS_PER_MONTH.toFixed(3)} 周</b>（365÷12÷7）。按 4 周算会低估约 8%。</li>
            <li>
              四条线<b>都按账号级处理、不随角色数放大</b>；挖宝默认也不放大（全账号合计，可切换）。
              ⚠️ 「元气周上限 3000」数值已由你的浮层确认（3000/3000），但<b>作用域仍未知</b> ——
              <b>若换号后各自都有 3000/3000，就是角色级，这 5 万/周要乘角色数</b>，请告诉我改。
            </li>
            <li>
              「修炼进度奖励」按你的实机截图计 <b>3.95 万/周</b>（1500+4000+1.0万+2.4万，直接发银两）。
              ⚠️ 它与本库 2026-09-30 冲突决议的「2000 活跃 = 6 万」<b>对不上</b> ——
              实机截图更新更精确，按截图计；若活跃度另有独立的 6 万线，告诉我再加。
            </li>
            <li>汇率取 {input.rate} 元/万银（你的自有区间 0.68~0.71 中值附近，可改）。</li>
            <li><b>帮会阵法补灵按净收益 0 处理</b>（毛收入几千、材料成本也几千，可能为负）。</li>
            <li>
              <b>押镖（烽行险道）不计入</b>：保底是 72 个「烽行货物限定礼包」× 8 个银两袋·百
              = <b>5.76 万/周</b>（你的浮层确认，与 17173 实测保底 57000 吻合）；
              但买货物约 1.2 万/轮、十轮约 12 万 —— 光靠保底是亏的，要靠 S4 已下调的金镖掉落翻正。
            </li>
            <li>不含：交易行倒卖、生产制造售卖、副本装备分解、团队拍卖分红 —— 波动可达 5 倍，无稳定公开数据。</li>
            <li>不含电费、宽带、账号成本等任何非游戏支出。</li>
            <li>
              ★ 本页数字为 <b>S4 赛季（2026-10）</b> 口径。搜到的 2025 年 S2 攻略里
              「银两袋 6 个 × 2 万 = 12 万/周」<b>已过期，未采用</b>。
            </li>
          </ol>
        </div>

        {/* 纠错记录 */}
        <div style={{ marginTop: 14, paddingTop: 10, borderTop: `1px solid ${C.line}` }}>
          <div style={{ fontSize: 13, fontWeight: 600, color: C.red }}>纠错记录（2026-10-21）</div>
          <div style={{ fontSize: 12, color: C.dim2, marginTop: 3, lineHeight: 1.7 }}>
            上一版算出了 2350 万/月 ≈ ¥1645 的荒谬数字。错因留在这里，是为了让下一棒（以及未来的我）
            知道<b>哪些数据曾经错过、为什么错</b> —— 只改数字不改认知，下次还会错。
          </div>
          {CORRECTIONS.map((c, i) => (
            <div key={i} style={{ padding: '8px 0', borderTop: `1px solid ${C.line}` }}>
              <div style={{ fontSize: 13, color: C.txt }}>{c.k}</div>
              <div style={{ fontSize: 12, color: C.red, marginTop: 3 }}>错：{c.wrong}</div>
              <div style={{ fontSize: 12, color: C.green, marginTop: 2 }}>改：{c.now}</div>
              <div style={{ fontSize: 12, color: C.dim, marginTop: 3, lineHeight: 1.7 }}>{c.why}</div>
            </div>
          ))}
        </div>
      </Card>

      {/* ── 各分组 ── */}
      {ZSX_GROUPS.map((g) => (
        <Card key={g.id}>
          <div style={{ fontSize: 15, fontWeight: 700, color: C.txt }}>{g.title}</div>
          {g.sub && (
            <div style={{ fontSize: 12, color: C.dim, marginTop: 4, lineHeight: 1.7 }}>{g.sub}</div>
          )}
          <div style={{ marginTop: 8 }}>
            {g.rows.map((r, i) => (
              <RowItem key={`${g.id}-${i}`} r={r} />
            ))}
          </div>
        </Card>
      ))}

      {/* ── 元气周表 ── */}
      <Card>
        <div style={{ fontSize: 15, fontWeight: 700, color: C.txt }}>元气周表（媒体口径）</div>
        <div style={{ fontSize: 12, color: C.dim, marginTop: 4 }}>
          来源：17173《活力详解》（2025-02-06 核实）。周获取上限 3000，
          下表合计 <b style={{ color: C.cyan }}>{YUANQI_TABLE.reduce((s, x) => s + x.week, 0)}</b> 点
          （不含副本），剩余需靠副本 / PVP 补齐。
        </div>
        <div style={{ overflowX: 'auto', marginTop: 10 }}>
          <table style={{ width: '100%', borderCollapse: 'collapse', fontSize: 12.5 }}>
            <thead>
              <tr style={{ color: C.dim, textAlign: 'left' }}>
                <th style={{ padding: '6px 8px', borderBottom: `1px solid ${C.line}` }}>玩法</th>
                <th style={{ padding: '6px 8px', borderBottom: `1px solid ${C.line}` }}>每次</th>
                <th style={{ padding: '6px 8px', borderBottom: `1px solid ${C.line}` }}>周次数</th>
                <th style={{ padding: '6px 8px', borderBottom: `1px solid ${C.line}` }}>周合计</th>
              </tr>
            </thead>
            <tbody>
              {YUANQI_TABLE.map((x) => (
                <tr key={x.act}>
                  <td style={{ padding: '6px 8px', borderBottom: `1px solid ${C.line}`, color: C.txt }}>
                    {x.act}
                  </td>
                  <td style={{ padding: '6px 8px', borderBottom: `1px solid ${C.line}`, color: C.dim }}>
                    {x.per}
                  </td>
                  <td style={{ padding: '6px 8px', borderBottom: `1px solid ${C.line}`, color: C.dim }}>
                    ×{x.times}
                  </td>
                  <td
                    style={{
                      padding: '6px 8px',
                      borderBottom: `1px solid ${C.line}`,
                      color: C.cyan,
                      fontWeight: 600,
                    }}
                  >
                    {x.week}
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      </Card>

      {/* ── 诚实留白 ── */}
      <Card>
        <div style={{ fontSize: 15, fontWeight: 700, color: C.txt }}>
          九、诚实留白：这些数据查不到
        </div>
        <div style={{ fontSize: 12, color: C.dim, marginTop: 4, lineHeight: 1.7 }}>
          下面每一项都试过联网核实但拿不到可靠依据。<b>宁可空着，也不用别的手游数据冒充</b> ——
          本项目已多次踩过「SEO farming 文编造数据」的坑（见 docs/14 与金价量级守卫）。
        </div>
        <div style={{ marginTop: 8 }}>
          {UNKNOWN.map((u, i) => (
            <div key={i} style={{ padding: '10px 0', borderTop: `1px solid ${C.line}` }}>
              <div style={{ fontSize: 13.5, fontWeight: 600, color: C.orange }}>{u.k}</div>
              <div style={{ fontSize: 12, color: C.dim, marginTop: 4, lineHeight: 1.7 }}>{u.why}</div>
              {u.estimate && (
                <div style={{ fontSize: 12, color: C.purple, marginTop: 4 }}>
                  估算值：{u.estimate}
                </div>
              )}
            </div>
          ))}
        </div>
      </Card>

      <Card>
        <div style={{ fontSize: 13, color: C.dim, lineHeight: 1.8 }}>
          汇率口径见「八、汇率与回本」：{G_RATE.rows[0].v}（{G_RATE.rows[0].src.checkedAt} 核实，
          {G_RATE.rows[0].src.name}）。★ 这个数是你的自有数据，本页不会改它。
        </div>
      </Card>
    </div>
  );
}
