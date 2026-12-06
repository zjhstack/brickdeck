// 自校准进度 —— 回答"这个任务还要记几次才能自动填值"
//
// ★ 为什么要有这一页：
//   自校准是整个产品的核心闭环 ——
//     完成任务 → 填真实值 → 攒够 3 次 → 下次自动用你自己的均值
//   但这个闭环有个门槛：样本不足 3 次时**不降级到估算**，而是留空让你手填。
//   你不知道还差几次，就不知道什么时候能"熬出头"。
//   把进度显式摆出来，"再记 2 次就能自动填"和"不知道要记多少次"
//   是完全不同的体验。
//
// ★ 数字全部来自后端真实计数（COUNT + rolling_average 判定），
//   前端不做任何推算。任何"估计还差几次"的算法都会给出错误承诺。
//
// ⚠️ 本组件只读数据，不涉及任何游戏操作。

import { useCallback, useEffect, useMemo, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { Bar, Btn, Empty, Note, SectionTitle, Skeleton, Stat, Tag } from '../../design/ui';
import { C } from '../../design/tokens';

type CalibRow = {
  template_id: number;
  task_code: string;
  name: string;
  cycle: string;
  item_code: string;
  samples: number;
  uses_rolling: boolean;
  need_more: number;
  avg: number | null;
};

type Summary = {
  total: number;
  ready: number;
  in_progress: number;
  untouched: number;
  remaining: number;
};

const CYCLE_CN: Record<string, string> = {
  daily: '每日', weekly: '每周', monthly: '每月', seasonal: '赛季',
};

/** 启用滚动均值所需的最少样本数。必须和 Rust 的 MIN_SAMPLES 一致。 */
const MIN_SAMPLES = 3;

export function CalibrationPanel({ gameId, gameName }: { gameId: number; gameName: string }) {
  const [rows, setRows] = useState<CalibRow[]>([]);
  const [sum, setSum] = useState<Summary | null>(null);
  const [loading, setLoading] = useState(true);
  const [err, setErr] = useState<string | null>(null);
  const [filter, setFilter] = useState<'all' | 'todo' | 'ready'>('todo');

  const load = useCallback(async () => {
    setLoading(true);
    setErr(null);
    try {
      const r = await invoke<{ rows: CalibRow[]; summary: Summary }>(
        'calibration_progress', { gameId },
      );
      setRows(r.rows ?? []);
      setSum(r.summary ?? null);
    } catch (e) {
      setErr(String(e));
    }
    setLoading(false);
  }, [gameId]);

  useEffect(() => { load(); }, [load]);

  const shown = useMemo(() => {
    if (filter === 'todo') return rows.filter((r) => !r.uses_rolling);
    if (filter === 'ready') return rows.filter((r) => r.uses_rolling);
    return rows;
  }, [rows, filter]);


  return (
    <div className="tb-wrap">
      <SectionTitle
        sub={`${gameName} · 攒够 ${MIN_SAMPLES} 次观测后，下次完成会自动填入你自己的均值`}
        right={<Btn onClick={load}>刷新</Btn>}
      >
        自校准进度
      </SectionTitle>

      {loading ? (
        <Skeleton h={180} />
      ) : err ? (
        <div className="tb-err">读取失败：{err}</div>
      ) : rows.length === 0 ? (
        <Empty
          title="这个游戏还没有任务模板"
          desc="去「任务模板」页新建几条日常，完成后就能开始攒样本了。"
        />
      ) : (
        <>
          <div className="tr-stats">
            <Stat label="任务总数" value={String(sum?.total ?? 0)} />
            <Stat label="已启用均值" value={String(sum?.ready ?? 0)} color={C.green} />
            <Stat label="攒样中" value={String(sum?.in_progress ?? 0)} color={C.orange} />
            <Stat label="还差观测" value={String(sum?.remaining ?? 0)} color={C.cyan} />
          </div>

          <div className="ck-prog">
            <Bar value={sum?.ready ?? 0} max={Math.max(1, sum?.total ?? 1)} color={C.green} h={6} />
          </div>

          {sum && sum.remaining > 0 && (
            <div className="cb-cta">
              <b>还差 {sum.remaining} 次观测</b>，这个游戏的所有任务就都能自动填值了。
              {sum.untouched > 0 && (
                <span> 其中 {sum.untouched} 个任务一次都没记过。</span>
              )}
            </div>
          )}

          {sum && sum.ready === sum.total && (
            <div className="cb-done">
              <b>全部启用</b> —— 这个游戏的每个任务都在用你自己的滚动均值了。
            </div>
          )}

          <div className="cd-filter">
            {([['todo', '待攒样'], ['ready', '已启用'], ['all', '全部']] as const).map(
              ([k, l]) => (
                <Btn key={k} onClick={() => setFilter(k)} kind={filter === k ? 'primary' : 'plain'}>
                  {l}
                </Btn>
              ),
            )}
          </div>

          {shown.length === 0 ? (
            <Empty
              icon="🎉"
              title={filter === 'todo' ? '全部攒够了' : '没有符合条件的任务'}
              desc={filter === 'todo' ? '所有任务都在用你自己的均值了。' : '换个筛选看看。'}
            />
          ) : (
            <div className="cb-list">
              {shown.map((r) => (
                <div key={r.template_id} className={r.uses_rolling ? 'cb-i done' : 'cb-i'}>
                  <div className="cb-i-hd">
                    <span className="cb-i-n">{r.name}</span>
                    <Tag>{CYCLE_CN[r.cycle] ?? r.cycle}</Tag>
                    {r.uses_rolling ? (
                      <span className="cb-i-ok">已用均值</span>
                    ) : (
                      <span className="cb-i-need">还差 {r.need_more} 次</span>
                    )}
                  </div>

                  <div className="cb-i-bar">
                    {/* ★ 进度条不超过 3 格。max 用 MIN_SAMPLES，
                        这样"2/3"看起来就是"快了"，而不是一条细线 */}
                    <Bar
                      value={Math.min(r.samples, MIN_SAMPLES)}
                      max={MIN_SAMPLES}
                      color={r.uses_rolling ? C.green : C.cyan}
                      h={5}
                    />
                    <span className="cb-i-c">
                      {r.samples}/{MIN_SAMPLES}
                      {r.samples > MIN_SAMPLES && `（共 ${r.samples} 条）`}
                    </span>
                  </div>

                  <div className="cb-i-ft">
                    {r.avg !== null ? (
                      <span>当前均值 <b>{r.avg}</b>{r.item_code ? ` · ${r.item_code}` : ''}</span>
                    ) : r.item_code ? (
                      <span className="cb-dim">产出项 {r.item_code} · 暂无均值</span>
                    ) : (
                      <span className="cb-dim">未设产出项，无法自动填值</span>
                    )}
                  </div>
                </div>
              ))}
            </div>
          )}

          <Note kind="info">
            <b>怎么用最快</b>：切到「今日打卡」，逐个完成任务并填入真实产出。
            每完成一次记一条，攒够 {MIN_SAMPLES} 条后，
            下次再完成这个任务时，系统会自动填入<b>你自己的滚动均值</b>，
            不用再手填 —— 而且会越来越准。
          </Note>

          <Note>
            <b>为什么不足 {MIN_SAMPLES} 次时不给估算值</b>：
            样本太少算出来的均值不可信，用它自动填等于用假数据冒充你的实测。
            宁可留空让你手填，也不给错误承诺。
          </Note>
        </>
      )}
    </div>
  );
}
