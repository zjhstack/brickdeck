// 数据完整性复核 + 模板近空引导（v4.6.0 / M-A 数据完整性 · 候选 6/7 数据诚实）
//
// ⚠️ 只查询、只报告，绝不改用户数据。数据来自后端 data_integrity / template_gaps。

import { useCallback, useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { Btn, Card, LoadFailed, Note, SectionTitle, Stat, Tag } from '../../design/ui';
import { C, SEM, fmt } from '../../design/tokens';
import { useLatestAsync } from '../../design/useLatestAsync';

type IntegrityCheck = {
  code: string;
  title: string;
  status: string; // ok | warn | fail | info
  detail: string;
  count: number;
};
type IntegrityReport = {
  generated_at: number;
  checks: IntegrityCheck[];
  ok: number;
  warn: number;
  fail: number;
  /** ★ v4.50.0：第四种状态「没评出来 / 仅说明」的条数。以前后端不给这个数，
   *  于是 8 项检查里 4 项 info 在概览上完全消失（ok+warn+fail 只等于 4）。 */
  info: number;
  /** 检查项总数（后端给，前端不自己数 checks.length，免得两处漂移） */
  total: number;
};
type TemplateGap = {
  game_code: string;
  game_name: string;
  template_count: number;
  official_count: number;
  near_empty: boolean;
  guidance: string;
};

function statusColor(status: string): string {
  if (status === 'fail') return C.red;
  if (status === 'warn') return C.orange;
  if (status === 'ok') return C.green;
  return C.blue; // info
}
const STATUS_LABEL: Record<string, string> = { ok: '正常', warn: '留意', fail: '异常', info: '说明' };

export function IntegrityBoard() {
  const [rep, setRep] = useState<IntegrityReport | null>(null);
  const [gaps, setGaps] = useState<TemplateGap[] | null>(null);
  const [loading, setLoading] = useState(true);
  // ★ v4.46.0：加载失败要留在主区域显示（不再是只闪一下的 toast）
  const [err, setErr] = useState<string | null>(null);

  const run = useLatestAsync();

  const load = useCallback(async () => {
    setLoading(true);
    setErr(null);
    const r = await run(() => invoke<IntegrityReport>('data_integrity'), setRep);
    const g = await run(() => invoke<TemplateGap[]>('template_gaps'), setGaps);
    // ★ v4.46.0：失败**不只靠 toast**。toast 一闪而过，主区域会永久显示
    //   「没有可体检的内容」并把责任推给用户的数据库（真库是好的）。
    //   这里把失败状态留下来，交给下面的 LoadFailed 如实显示 + 给重试。
    if (r === 'error') setErr('data_integrity 命令没有返回数据。');
    else if (g === 'error') setErr('template_gaps 命令没有返回数据。');
    setLoading(false);
  }, [run]);

  useEffect(() => { load(); }, [load]);

  if (loading) {
    return (
      <div className="tb-wrap">
        <SectionTitle>数据完整性</SectionTitle>
        <div className="tb-loading" role="status">加载中…</div>
      </div>
    );
  }

  if (!rep) {
    // ★ v4.46.0：这不是"没有可体检的内容"，是**读取失败**。
    //   旧文案「稍后重试，或检查数据库是否正常」把责任推给用户的数据库，
    //   而真库好好的 —— 用户会去查一个没坏的东西。
    return (
      <div className="tb-wrap">
        <SectionTitle>数据完整性</SectionTitle>
        <LoadFailed what="数据完整性体检" err={err} onRetry={() => { setRep(null); void load(); }} />
      </div>
    );
  }

  const nearEmptyCount = (gaps ?? []).filter((g) => g.near_empty).length;

  return (
    <div className="tb-wrap">
      <SectionTitle
        sub="只查询、只报告，绝不改你的数据"
        right={<Btn onClick={load}>刷新</Btn>}
      >
        数据完整性
      </SectionTitle>

      <Note kind="warn">
        <b>这是体检报告，不是修复工具。</b> 发现异常项只会告诉你「哪里可能错了」，
        需要你到对应页面核对或修正。BrickDeck 不替你改数。
      </Note>

      <div className="tr-stats">
        {/* ★ v4.50.0：total 用后端给的数，并当场核对「四个格子加起来等不等于总数」。
            以前概览只有 正常/留意/异常 三格，而真实库是 8 项里 4 项处于「说明（未评）」，
            三个数加起来是 4 —— 概览与列表对不上，且没有任何数字提示还有 4 项没评出来。
            这与 v4.41.0「数据健康分 100」是同一个病：**没评出来被显示成没问题**。 */}
        <Stat label="体检项" value={fmt(rep.total ?? rep.checks.length)} color={C.cyan} />
        <Stat label="正常 / 留意" value={`${rep.ok} / ${rep.warn}`} color={rep.warn > 0 ? C.orange : C.green} />
        <Stat label="异常" value={fmt(rep.fail)} color={rep.fail > 0 ? C.red : C.green} />
        {/* ★ 「说明」这一格**绝不显示绿色** —— 它是「我没评出来」，不是「我查过，没问题」。 */}
        <Stat
          label="说明（未评）"
          value={fmt(rep.info ?? 0)}
          color={(rep.info ?? 0) > 0 ? C.blue : SEM.muted}
        />
      </div>

      {/* ★ 没评出来的项必须被念出来，不能只在列表里躺着。 */}
      {(rep.info ?? 0) > 0 && (
        <Note kind="info">
          有 <b>{rep.info}</b> 项体检<b>没能给出结论</b>（状态为「说明」），多数是因为<b>相关数据表还是空的</b>。
          这不等于「这些地方没问题」—— 要它们变成「正常」，得先让对应的数据进来（比如先打几次卡、先录一笔价）。
          下面列表里带蓝色「说明」标签的就是这几项。
        </Note>
      )}

      <SectionTitle>一致性体检</SectionTitle>
      {/* ★ v4.47.0：删掉死分支。
          `rep.checks` 是 core/integrity.rs 里**无条件 push** 的固定项
          （8 处 checks.push，覆盖 I01~I08），**永远不可能为空** ——
          原来那个 `<Empty title="暂无可体检的项目" />` 是不可达的死代码，
          而且它一旦可达就会说"没有可体检的项目"，等于宣称体检没东西可做。 */}
      {rep.checks.map((c, i) => (
          <Card key={i} style={{ marginBottom: 8 }}>
            <div className="pr-hd">
              <span className="pr-hd-n">
                <span style={{ color: C.blue, marginRight: 6, fontSize: 12 }}>{c.code}</span>
                {c.title}
              </span>
              <Tag color={statusColor(c.status)}>{STATUS_LABEL[c.status] ?? c.status}</Tag>
            </div>
          <div className="pr-h-note" style={{ whiteSpace: 'normal' }}>{c.detail}</div>
        </Card>
      ))}

      <SectionTitle>模板近空引导（数据诚实）</SectionTitle>
      {/* ★ v4.47.0：同样删掉死分支。
          `template_gaps` 的 SQL 是 `FROM games g LEFT JOIN task_templates t`，
          **每款游戏必出一行**（哪怕模板数为 0），真库 21 款 ⇒ 至少 21 行。
          `gaps === null` 才是真异常，那属于加载失败，由上面的 LoadFailed 兜。 */}
      {gaps && gaps.length > 0 && (
        <>
          <div className="qa-foot" style={{ marginTop: 4, marginBottom: 8 }}>
            共 {gaps.length} 款游戏，其中 {nearEmptyCount} 款任务模板偏少或为空——
            界面如实显示「还没有数据」，不编攻略充数，请自建模板。
          </div>
          {gaps.map((g, i) => (
            <Card key={i} style={{ marginBottom: 8, borderLeft: g.near_empty ? `3px solid ${C.orange}` : undefined }}>
              <div className="pr-hd">
                <span className="pr-hd-n">
                  {g.game_name}（{g.game_code}）· {fmt(g.template_count)} 条模板
                </span>
                {g.near_empty && <Tag color={C.orange}>近空</Tag>}
              </div>
              <div className="pr-h-note" style={{ whiteSpace: 'normal' }}>{g.guidance}</div>
            </Card>
          ))}
        </>
      )}
    </div>
  );
}
