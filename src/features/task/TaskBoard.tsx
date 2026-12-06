// T-TASK-02 每日/每周/每月/赛季 任务看板
// 依据：docs/11_任务模板数据库与数据溯源机制.md §2.2
//
// ★ 关键：任务数为 0 属正常（部分游戏官方无完整清单），必须展示提示而非空白。
//   不得为了「看起来有内容」而显示占位假数据。

import { useEffect, useMemo, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { CompletionDialog } from './CompletionDialog';
import { Btn, Modal } from '../../design/ui';
import { toast } from '../../design/toast';

/** 与后端 earnings::BatchTarget 对齐 */
type Target = { template_id: number; account_id: number; character_id: number | null };
type UndoResult = { removed: number; missing: number; cycle_key: string };
type BatchResult = { written: number; skipped: number; failed: number; no_data: number; need_confirm: number };

export interface TaskView {
  id: number;
  task_code: string;
  name: string;
  cycle: string;
  reset_at: string | null;
  reset_confidence: string;
  confidence: string;
  is_official_task: boolean;
  duration_estimate_min: number | null;
  reward_count: number;
  /** ★ v4.49.3 完成粒度：'character' | 'account'（与后端 TaskView 对齐） */
  completion_scope: string;
  completed: boolean;
  empty_hint: string | null;
  /** ★ v4.73.0：角色级周期上限（与后端 TaskView / 打卡矩阵列头同一解析真源）。
   *  有值 = 该任务本周期可做 N 次（如烽行险道每周 10 次），完成弹窗据此问"这次做几次"。 */
  char_limit_max: number | null;
  char_limit_unit: string | null;
  char_limit_note: string | null;
}

const CYCLE_LABEL: Record<string, string> = {
  daily: '每日',
  weekly: '每周',
  monthly: '每月',
  seasonal: '赛季',
};

const CYCLE_ORDER = ['daily', 'weekly', 'monthly', 'seasonal'];

const CONF_BADGE: Record<string, { text: string; cls: string }> = {
  confirmed: { text: '确定', cls: 'bd-ok' },
  estimate: { text: '估算', cls: 'bd-warn' },
  unconfirmed: { text: '未确认', cls: 'bd-gray' },
};

interface Props {
  gameId: number;
  gameName: string;
  accountId: number;
  characterId?: number;
  /** 该游戏的 task_policy：no_preset / partial_preset / placeholder_only / preset */
  taskPolicy?: string;
  /** ★ 候选5：互跳锚点 —— 跳到打卡矩阵（同一游戏上下文由顶栏共享） */
  onGo?: (tab: string) => void;
}

export function TaskBoard({ gameId, gameName, accountId, characterId, taskPolicy, onGo }: Props) {
  const [tasks, setTasks] = useState<TaskView[]>([]);
  const [loading, setLoading] = useState(true);
  /** ★ v4.3.0：加载失败必须与「官方没有清单」分开。以前 catch 里 setTasks([])，
   *   于是「取不到」被伪装成「暂无预置任务」——两件含义相反的事套同一张脸。 */
  const [err, setErr] = useState<string | null>(null);
  const [active, setActive] = useState<TaskView | null>(null);
  /** 单个/批量操作的进行中标记（键：'u{id}' 撤销单条 / 'b{cycle}' 批量） */
  const [busy, setBusy] = useState<string | null>(null);
  /** ★ 批量操作确认框（红线 R4：影响面大的操作必须显式确认） */
  const [confirm, setConfirm] = useState<{
    cycle: string;
    kind: 'done' | 'undo';
    list: TaskView[];
  } | null>(null);

  // ★ v4.76.4 silent：动后回读不闪加载态。
  //   非 silent 时 `if (loading) return 加载中…` 会把整页换成一行文字 →
  //   滚动容器高度塌陷 → 浏览器把 scrollTop 钳回 0 → 每点一次打卡都跳回顶部。
  const load = async (opts?: { silent?: boolean }) => {
    if (!opts?.silent) { setLoading(true); setErr(null); }
    try {
      const r = await invoke<TaskView[]>('list_tasks', {
        gameId,
        accountId,
        characterId: characterId ?? null,
      });
      setTasks(r);
    } catch (e) {
      // ★ 绝不 setTasks([])：那会让界面显示「这款游戏还没有任务模板」，
      //   而真相是加载失败。用户会以为一切正常，永远查不到问题。
      console.error(e);
      if (!opts?.silent) setErr(String(e));
    } finally {
      if (!opts?.silent) setLoading(false);
    }
  };

  useEffect(() => {
    load();
  }, [gameId, accountId, characterId]);

  /**
   * ★ v4.3.0：手动打勾 / 手动撤销，与**自动完成共用同一条落库路径**。
   *
   * 写：`record_completion_batch`（自动检测 `auto_complete_game` 走的也是它）
   * 撤：`undo_completion_batch`（同一 `batch_cycle_key` 算周期键）
   * → 周期键只有一处真源，不会出现"自动写进去的、手动撤不掉"。
   */
  const targetsOf = (list: TaskView[]): Target[] =>
    list.map((t) => ({
      template_id: t.id,
      account_id: accountId,
      character_id: characterId ?? null,
    }));

  /** 单条撤销：误点一下再点回来，成本远低于"必须去别处改" */
  const undoOne = async (t: TaskView) => {
    setBusy(`u${t.id}`);
    try {
      const r = await invoke<UndoResult>('undo_completion_batch', {
        req: { cycle: t.cycle, targets: targetsOf([t]) },
      });
      if (r.removed === 0) toast.info('这条本来就没有完成记录');
      await load({ silent: true });
    } catch (e) {
      toast.err(`撤销失败：${String(e)}`);
    }
    setBusy(null);
  };

  /** 批量：整组（某周期下所有任务）一次完成 / 一次撤销 */
  const runBatch = async (cycle: string, kind: 'done' | 'undo', list: TaskView[]) => {
    setBusy(`b${cycle}`);
    try {
      if (kind === 'done') {
        const r = await invoke<BatchResult>('record_completion_batch', {
          req: { cycle, targets: targetsOf(list) },
        });
        toast.ok(
          `已记 ${r.written} 项` +
            (r.skipped > 0 ? ` · 跳过 ${r.skipped}（已记过）` : '') +
            (r.failed > 0 ? ` · 失败 ${r.failed}` : '') +
            (r.need_confirm > 0 ? ` · ${r.need_confirm} 项为估算值待核对` : ''),
        );
      } else {
        const r = await invoke<UndoResult>('undo_completion_batch', {
          req: { cycle, targets: targetsOf(list) },
        });
        toast.ok(
          `已撤销 ${r.removed} 项` +
            (r.missing > 0 ? ` · ${r.missing} 项本来就没记过` : ''),
        );
      }
      await load({ silent: true });
    } catch (e) {
      toast.err(`${kind === 'done' ? '批量完成' : '批量撤销'}失败：${String(e)}`);
    }
    setBusy(null);
    setConfirm(null);
  };

  const grouped = useMemo(() => {
    const g: Record<string, TaskView[]> = {};
    for (const c of CYCLE_ORDER) g[c] = [];
    for (const t of tasks) (g[t.cycle] ??= []).push(t);
    return g;
  }, [tasks]);

  if (loading) return <div className="tb-loading" role="status">加载中…</div>;

  // ══════════════════════════════════════════════════════════════════
  // ★ v4.49.3 完成粒度：本页**没有角色选择器**
  //   （App.tsx 里的 <TaskBoard> 不传 characterId），所以本页写下去的一律是
  //   character_id = NULL，也就是**账号级**记录。
  //
  //   对账号级任务这是对的；对角色级任务就不对了 —— 打卡矩阵只认
  //   character_id IS NOT NULL 的记录，于是会出现
  //   「在任务看板打了卡，打开打卡页说没打」，两页互相打脸，而且不报错。
  //
  //   所以本页对角色级任务**不给勾**，只留一个去打卡矩阵的入口。
  //   宁可少一个快捷入口，也不要制造一条谁也看不见的记录。
  // ══════════════════════════════════════════════════════════════════
  const needChar = characterId === undefined;
  const canTick = (t: TaskView) => !(needChar && t.completion_scope !== 'account');
  const blockedN = needChar
    ? tasks.filter((t) => t.completion_scope !== 'account').length
    : 0;

  // ★ 候选5：互跳锚点 —— 从任务看板跳到打卡矩阵（同一游戏上下文由顶栏共享）。
  //   放在渲染最前面，错误态/空态之上也都能跳，不把入口藏进正常列表里。
  const jumpToCheck = onGo ? (
    <div className="tb-row" style={{ marginBottom: 8 }}>
      <Btn kind="plain" onClick={() => onGo('check')} title="跳到打卡矩阵，看同一款游戏的角色 × 任务完成度">
        ➜ 去打卡矩阵
      </Btn>
    </div>
  ) : null;

  const scopeWarn =
    blockedN > 0 ? (
      <div className="tb-scope-warn">
        本页<b>没有选角色</b>，在这里勾选只会记成<b>账号级</b>记录。
        当前有 <b>{blockedN} 条角色级任务</b>（每个角色各需完成一次），
        勾在这里打卡矩阵<b>看不到</b> —— 所以它们在本页不给勾，
        请到<b>打卡矩阵</b>按角色打卡。
      </div>
    ) : null;

  // ★ 独立错误态 + 重试：失败就直说，并给一个按钮，不要求用户去重启软件
  if (err) {
    return (
      <div className="tb-loading tb-nospin" role="alert">
        <div className="tb-err-t">任务加载失败</div>
        <div className="tb-err-m">{err}</div>
        <Btn kind="primary" onClick={() => void load()}>重试</Btn>
      </div>
    );
  }

  // ★ 空态：官方无清单时展示明确说明，绝不显示假数据
  if (tasks.length === 0) {
    const hint =
      taskPolicy === 'no_preset'
        ? '该游戏官方未发布统一的任务清单，因此不预置任何任务。请按游戏内任务面板手动添加。'
        : taskPolicy === 'placeholder_only'
        ? '该游戏尚未上线或规则未公布，仅保留占位，不预置玩法与收益。'
        : '暂无任务模板。请手动添加，或等待官方公布后更新。';
    return (
      <div className="tb-empty">
        <div className="tb-empty-icon">◈</div>
        <div className="tb-empty-title">{gameName} · 暂无预置任务</div>
        <div className="tb-empty-desc">{hint}</div>
        <div className="tb-empty-note">
          这是刻意留空，不是遗漏。宁可空着，也不拿攻略数据充数。
        </div>
        {jumpToCheck}
      </div>
    );
  }

  return (
    <div className="tb">
      {jumpToCheck}
      {scopeWarn}
      {CYCLE_ORDER.map((cycle) => {
        const list = grouped[cycle] ?? [];
        if (list.length === 0) return null;
        const done = list.filter((t) => t.completed).length;
        // ★ v4.49.3：批量只补**本页勾得动**的项（账号级），
        //   并把"另有 N 项角色级任务不在本页处理"如实说出来 ——
        //   否则按钮点下去数量对不上，用户会以为程序漏了几条。
        const undone = list.filter((t) => !t.completed && canTick(t));
        const blockedHere = list.filter((t) => !t.completed && !canTick(t)).length;
        const isBusy = busy === `b${cycle}`;
        return (
          <section key={cycle} className="tb-group">
            <header className="tb-gh">
              <span className="tb-gtitle">{CYCLE_LABEL[cycle] ?? cycle}</span>
              <span className="tb-gcount">
                {done}/{list.length}
              </span>
              {/* ★ 竖向/横向两种批量入口之一：**按周期整组**。
                  另一处（按任务逐个）在每行右侧的勾选框。
                  「全部撤销」必须存在 —— 只能补不能撤时，
                  自动检测误判的勾用户永远改不回来。 */}
              <span className="tb-gact">
                <Btn
                  kind="ghost"
                  disabled={isBusy || undone.length === 0}
                  title={
                    undone.length === 0
                      ? blockedHere > 0
                        ? `本组还剩 ${blockedHere} 项角色级任务，需要到打卡矩阵按角色完成`
                        : `${CYCLE_LABEL[cycle] ?? cycle}任务已全部完成`
                      : `把本组未完成的 ${undone.length} 项一次性标记完成` +
                        (blockedHere > 0 ? `（另有 ${blockedHere} 项角色级任务不在本页处理）` : '')
                  }
                  onClick={() => setConfirm({ cycle, kind: 'done', list: undone })}
                >
                  {isBusy ? '…' : '全部完成'}
                </Btn>
                <Btn
                  kind="ghost"
                  disabled={isBusy || done === 0}
                  title={
                    done === 0
                      ? '本组还没有已完成项'
                      : `撤销本组已完成的 ${done} 项（含自动检测勾上的）`
                  }
                  onClick={() =>
                    setConfirm({
                      cycle,
                      kind: 'undo',
                      list: list.filter((t) => t.completed),
                    })
                  }
                >
                  全部撤销
                </Btn>
              </span>
              {cycle === 'daily' && list[0]?.reset_at && (
                <span className="tb-reset">
                  重置 {list[0].reset_at}
                  {list[0].reset_confidence !== 'confirmed' && (
                    <span className="bd bd-gray">未确认</span>
                  )}
                </span>
              )}
            </header>
            <ul className="tb-list">
              {list.map((t) => {
                const badge = CONF_BADGE[t.confidence] ?? CONF_BADGE.unconfirmed;
                return (
                  <li key={t.id} className={t.completed ? 'tb-item done' : 'tb-item'}>
                    {/* ★ 已完成时**不再禁用**：点一下即撤销。
                        旧版 disabled 的后果是"自动检测勾上了却永远改不回来"。 */}
                    <button
                      className={t.completed ? 'tb-check on' : 'tb-check'}
                      disabled={busy === `u${t.id}` || (!t.completed && !canTick(t))}
                      onClick={() => (t.completed ? void undoOne(t) : setActive(t))}
                      title={
                        t.completed
                          ? '已完成 · 点击撤销'
                          : canTick(t)
                          ? '未完成 · 点击标记完成'
                          : '这是角色级任务：本页没选角色，勾了会记成账号级记录，打卡矩阵里看不到。请去打卡矩阵按角色打卡。'
                      }
                      aria-label={t.completed ? '已完成，点击撤销' : '标记完成'}
                    >
                      {t.completed ? '✓' : ''}
                    </button>
                    <div className="tb-main">
                      <div className="tb-name">
                        {t.name}
                        {!t.is_official_task && <span className="bd bd-gray">非官方</span>}
                        {t.completion_scope === 'account' && (
                          <span className="bd bd-gray" title="每个账号完成一次：不在打卡矩阵里，在打卡页的「账号级日常」区块">
                            账号级
                          </span>
                        )}
                        <span className={`bd ${badge.cls}`}>{badge.text}</span>
                      </div>
                      <div className="tb-meta">
                        {t.duration_estimate_min
                          ? `约 ${t.duration_estimate_min} 分钟`
                          : '耗时未知'}
                        {' · '}
                        产出 {t.reward_count} 项
                      </div>
                    </div>
                  </li>
                );
              })}
            </ul>
          </section>
        );
      })}

      {/* ★ 批量确认（红线 R4）：一次动几十条，必须让用户看清楚范围再点头 */}
      {confirm && (
        <Modal
          title={confirm.kind === 'done' ? '批量标记完成' : '批量撤销完成'}
          width={460}
          onClose={() => setConfirm(null)}
          footer={
            <>
              <Btn onClick={() => setConfirm(null)}>取消</Btn>
              <Btn
                kind={confirm.kind === 'done' ? 'primary' : 'danger'}
                onClick={() => void runBatch(confirm.cycle, confirm.kind, confirm.list)}
              >
                确认{confirm.kind === 'done' ? '完成' : '撤销'} {confirm.list.length} 项
              </Btn>
            </>
          }
        >
          <div className="tb-row">
            {confirm.kind === 'done'
              ? `将把「${CYCLE_LABEL[confirm.cycle] ?? confirm.cycle}」下未完成的 ${confirm.list.length} 项记成完成，产出值由系统按既有规则填入（估算值会留成草稿待核对）。`
              : `将撤销「${CYCLE_LABEL[confirm.cycle] ?? confirm.cycle}」下已完成的 ${confirm.list.length} 项，**包括自动检测勾上的**。撤销后刷新不会自己回来。`}
          </div>
          <ul className="tb-list" style={{ marginTop: 10, maxHeight: 220, overflow: 'auto' }}>
            {confirm.list.map((t) => (
              <li key={t.id} className="tb-item">
                <div className="tb-main">
                  <div className="tb-name">{t.name}</div>
                </div>
              </li>
            ))}
          </ul>
        </Modal>
      )}

      {active && (
        <CompletionDialog
          gameId={gameId}
          templateId={active.id}
          taskName={active.name}
          cycle={active.cycle}
          accountId={accountId}
          characterId={characterId}
          limitMax={active.char_limit_max}
          limitUnit={active.char_limit_unit}
          limitNote={active.char_limit_note}
          onClose={() => setActive(null)}
          onConfirmed={() => {
            setActive(null);
            load({ silent: true });
          }}
        />
      )}
    </div>
  );
}
