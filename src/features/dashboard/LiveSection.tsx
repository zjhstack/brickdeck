// 进行中作战区 —— 原「驾驶舱」页签的**独占内容**
//
// ★ v4.61.0：原 DashboardPanel 与「今日总览」同调 `overview_cmd`、核算口径一致，
//   两页签职责重叠。合并时只保留驾驶舱**独有**的三块：
//     ① 进行中会话（含去计时入口）
//     ② 下一项待办（含去打卡入口）
//     ③ 智能建议（含依据与置信度）
//   重复的「今日净收益大数字 / 健康进度条」不再渲染，由首页自身负责展示。
//
// ★ 这里的「核算口径」明细是驾驶舱独有的可展开说明，随卡片一起迁过来，
//   因为它解释的就是首页顶部那个净收益数字是怎么算出来的。
//
// ⚠️ 全部为只读查询，不产生任何游戏操作。

import { invoke } from '@tauri-apps/api/core';
import { useCallback, useEffect, useRef, useState } from 'react';
import { Card, Empty, Note, SectionTitle, Skeleton, Tag } from '../../design/ui';
import { usePoll } from '../../design/usePoll';

const todayStr = () => {
  const d = new Date();
  const p = (n: number) => String(n).padStart(2, '0');
  return `${d.getFullYear()}-${p(d.getMonth() + 1)}-${p(d.getDate())}`;
};

const dur = (min: number) => {
  if (!min || min <= 0) return '0 分钟';
  const h = Math.floor(min / 60);
  const m = min % 60;
  return h > 0 ? `${h} 小时 ${m} 分` : `${m} 分`;
};

const CONF_LABEL: Record<string, string> = {
  high: '高置信度',
  medium: '中置信度',
  low: '低置信度',
};

interface Props {
  gameId: number;
  accountId: number;
  /** 来自 `overview_cmd` 的运行中会话。由首页传入 —— 本组件不再自己调 overview_cmd，
   *  避免合并后同一个命令在一屏内被请求两次。 */
  running?: { account: string; started_at: number; elapsed_min: number } | null;
  onGo?: (k: string) => void;
}

export function LiveSection({ gameId, accountId, running = null, onGo }: Props) {
  const [session, setSession] = useState<any>(null);
  const [tasks, setTasks] = useState<any[]>([]);
  const [sug, setSug] = useState<any>(null);
  // ★ v4.145.0：实时区取不到 ≠ 没有数据。失败态显式提示，且保留上一次成功数据（不假空）。
  const [err, setErr] = useState<string | null>(null);

  // ★ 卸载（切走页签）后不再 setState：
  //   这三个 invoke 都是 await，切页签时若还有在途请求，回来时会往已卸载的组件写状态。
  //   定时器本身已由下面的 useEffect 清理，但**在途的那一次**必须自己拦掉。
  const alive = useRef(true);
  useEffect(() => () => { alive.current = false; }, []);

  const load = useCallback(async () => {
    const results = await Promise.allSettled([
      invoke<any>('get_current_session'),
      invoke<any[]>('list_tasks', { gameId, accountId, characterId: null }),
      invoke<any>('get_today_suggestion', { today: todayStr(), gameId, accountId }),
    ]);
    if (!alive.current) return;
    const failed = results.filter((r) => r.status === 'rejected');
    setErr(failed.length ? `实时数据部分取不到（${failed.length}/3），显示的是上次结果` : null);
    // ★ 只在成功时覆盖对应字段；失败则保留旧值，绝不把"取不到"画成空会话/空待办。
    if (results[0].status === 'fulfilled') setSession(results[0].value ?? null);
    if (results[1].status === 'fulfilled') setTasks(results[1].value || []);
    if (results[2].status === 'fulfilled') setSug(results[2].value);
  }, [gameId, accountId]);

  // 只读轮询：30s 刷新一次（中央调度器统一驱动，页面隐藏时自动暂停）
  usePoll('livesection-load', load, { intervalMs: 30000, immediate: true });

  const liveAccount = session?.account_label ?? running?.account ?? '—';
  const elapsedMin = session?.elapsed_min ?? (running ? Math.floor(running.elapsed_min || 0) : 0);

  const dailyLeft = tasks.filter((t: any) => t.cycle === 'daily' && !t.completed);
  const nextTodo = dailyLeft[0];

  return (
    <Card pad={16}>
      <SectionTitle sub="当前游戏上下文下的实时状态">进行中作战区</SectionTitle>

      {err && <Note kind="warn">{err}；稍后自动重试。</Note>}

      <div className="dash-row">
        {/* 进行中会话 */}
        <div className="live-item">
          <div className="live-item-t">进行中</div>
          {liveAccount && (session || running) ? (
            <div className="dash-running">
              <div className="dash-running-acct">{liveAccount}</div>
              <div className="dash-running-time">已 {dur(elapsedMin)}</div>
              {onGo && (
                <button className="dash-link" type="button" onClick={() => onGo('session')}>
                  去计时 →
                </button>
              )}
            </div>
          ) : (
            <Empty icon="⏱" title="当前没有进行中的场次" desc="点底部「补记」开始计时" />
          )}
        </div>

        {/* 下一项待办 */}
        <div className="live-item">
          <div className="live-item-t">下一项待办</div>
          {nextTodo ? (
            <div className="dash-todo">
              <div className="dash-todo-name">
                {nextTodo.name ?? nextTodo.label ?? '未命名任务'}
              </div>
              {onGo && (
                <button className="dash-link" type="button" onClick={() => onGo('check')}>
                  去打卡 →
                </button>
              )}
            </div>
          ) : (
            <Empty icon="✓" title="今日待办已清空" desc="可以收摊或做周期任务" />
          )}
          {dailyLeft.length > 1 && (
            <div className="dash-todo-more">另有 {dailyLeft.length - 1} 项待办</div>
          )}
        </div>
      </div>

      {/* 智能建议 */}
      <div className="live-sug">
        <div className="live-item-t">
          智能建议
          <Tag>{sug ? CONF_LABEL[sug.confidence] ?? '—' : '—'}</Tag>
        </div>
        {sug ? (
          <>
            <div className="dash-sug-text">{sug.text}</div>
            <details className="dash-sug-basis">
              <summary>依据</summary>
              <ul>
                {(sug.basis || []).map((b: string, i: number) => (
                  <li key={i}>{b}</li>
                ))}
              </ul>
            </details>
          </>
        ) : (
          <Skeleton rows={2} />
        )}
        <Note kind="info">
          本地规则生成，离线可用；不联网、不调用任何外部服务。
        </Note>
      </div>
    </Card>
  );
}
