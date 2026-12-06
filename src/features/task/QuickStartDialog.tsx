// 快速开始：记下第一笔数据（v4.51.0）
//
// ★ 为什么要有这个对话框
//
// 真库实测：accounts 25 / characters 39 / task_templates 99（全齐），
// 而 task_completions **0 行** —— 结构搭好了，第一笔数据一直进不来。
// 从「打开软件」到「产生第一条记录」之间隔着七个动作
// （选游戏 → 选周期 → 找角色 → 找模板 → 填产出 → 确认 → 明白为什么值得填），
// 全靠用户自己在空白页面上猜。v4.42.0 的引导卡只给了跳转链接，落在的还是同一片空白。
//
// ★ 三条界面纪律
//
// 1. **绝不替用户填数字。**
//    产出数量这一栏，用户不填就是不填 —— 不给默认值、不放「示例」按钮、
//    不因为「留空太麻烦」就悄悄写个 0 进去。软件替他造的数据，
//    就是一份看起来很真的假账。
//
// 2. **推荐必须说清「为什么推荐它」。**
//    每个候选都带一句 `why`（后端用真实计数算的），不是随便挑个默认选中。
//
// 3. **成功提示只说真实变化。**
//    「解锁了哪些功能」是后端落库前后现算的差集，不是写死的恭喜语。
//    说多了用户点进去发现没亮，从此不信这个软件。
//
// ★ v4.52.0：加「导入式打卡」第二入口
//
// 为什么不新写导入功能：导入式打卡早就有了（`ImportDropzone`，拖文件 / 粘文本 →
// 预览 → 一次确认落库），只是入口藏在「打卡」页里一个不显眼的按钮后面 ——
// 而新用户根本不会先去打卡页。这不是「缺功能」，是「有功能但发现不了」。
// 所以这里只做接线：一行说明 + 一个游戏选择 + 原组件本体。
//
// ★ 接线时踩到的真问题（不是设计洁癖，是会让人记错账的坑）：
//   `ImportDropzone` 内部的 textarea / 预览结果是**组件本地 state**，父组件换 gameId
//   时它**不会**自动清空 —— 于是会出现「切到 B 游戏，屏幕上还挂着 A 游戏的预览」，
//   用户点「一次确认落库」，记进的是 A 游戏的任务。
//   → 用 `key={impGameId}` 强制重挂载，把上一个对象的输入彻底清掉。
//   这与 v4.51.0「切换候选时清空数量」是同一条纪律的两个实例。

import { useCallback, useEffect, useMemo, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { Btn, Card, Modal, Note, Tag } from '../../design/ui';
import { C, SEM } from '../../design/tokens';
import { ImportDropzone } from './ImportDropzone';
import { batchToast, type BatchResult } from './batchResult';

type Suggest = {
  template_id: number;
  task_code: string;
  task_name: string;
  cycle: string;
  cycle_label: string;
  scope: string;
  account_id: number;
  account_label: string;
  character_id: number | null;
  character_name: string | null;
  game_id: number;
  game_name: string;
  done_this_cycle: boolean;
  why: string;
};

type Plan = {
  cycle: string;
  candidates: Suggest[];
  already_done: Suggest[];
  recordable: boolean;
  blocked_reason: string;
  existing_completions: number;
};

type RecordOutcome = {
  completion_uuid: string;
  samples: number;
  is_outlier: boolean;
  completions_now: number;
  newly_unlocked: string[];
};

type Props = {
  cycle: string;
  onClose: () => void;
  onRecorded: () => void;
};

export function QuickStartDialog({ cycle, onClose, onRecorded }: Props) {
  const [plan, setPlan] = useState<Plan | null>(null);
  const [loading, setLoading] = useState(true);
  const [loadErr, setLoadErr] = useState<string | null>(null);

  // 选中的候选
  const [pickedId, setPickedId] = useState<number | null>(null);
  // ★ 用户自己填的产出数量。**初值恒为空字符串** —— 不给默认、不给示例。
  const [qty, setQty] = useState('');
  const [itemCode, setItemCode] = useState('coin');
  const [saving, setSaving] = useState(false);
  const [saveErr, setSaveErr] = useState<string | null>(null);
  const [done, setDone] = useState<RecordOutcome | null>(null);

  // ── 导入式打卡（v4.52.0：接现成的 ImportDropzone，不新写导入功能） ──
  const [impOpen, setImpOpen] = useState(false);
  /** 导入按**单个游戏**解析（ImportDropzone 的既有约定），而候选是跨游戏的 → 必须让用户选一款 */
  const [impGameId, setImpGameId] = useState<number | null>(null);
  const [impBusy, setImpBusy] = useState(false);
  /** 导入落库后的真实结果（用 batchToast 渲染，与打卡页同一份口径） */
  const [impResult, setImpResult] = useState<string | null>(null);
  const [impErr, setImpErr] = useState<string | null>(null);

  /** 候选里出现过的游戏（去重）。导入解析要按游戏走，所以只能从这些里选 */
  const impGames = useMemo(() => {
    const m = new Map<number, string>();
    for (const c of plan?.candidates ?? []) m.set(c.game_id, c.game_name);
    for (const c of plan?.already_done ?? []) m.set(c.game_id, c.game_name);
    return [...m.entries()].map(([id, name]) => ({ id, name }));
  }, [plan]);

  // 候选加载完自动选第一款（只是选中游戏，不代填任何数据）
  useEffect(() => {
    if (impGameId === null && impGames.length > 0) setImpGameId(impGames[0].id);
  }, [impGames, impGameId]);

  /**
   * 导入确认 → 落库。
   *
   * ★ 走后端 `record_completion_batch`（与打卡页**同一条**链路、同一套幂等与跳过规则），
   *   不自己拼 SQL、不另写一套写入。落库后重新拉一次 plan，让「库里已有 N 条」变成真数字。
   */
  const submitImport = useCallback(
    async (targets: { template_id: number; account_id: number; character_id: number | null }[]) => {
      if (targets.length === 0 || impGameId === null) return;
      setImpBusy(true);
      setImpErr(null);
      setImpResult(null);
      try {
        const r = await invoke<BatchResult>('record_completion_batch', {
          req: { cycle, targets },
        });
        setImpResult(batchToast(r, '导入打卡'));
        // ★ 落库后必须重拉：成功页里那句「完成记录现在 N 条」是 plan 现算的，
        //   不重拉就会显示落库前的旧数字 —— 那正是「界面在说谎」。
        const p = await invoke<Plan>('quickstart_plan', { cycle });
        setPlan(p);
        onRecorded();
      } catch (e) {
        setImpErr(String(e));
      }
      setImpBusy(false);
    },
    [cycle, impGameId, onRecorded],
  );

  const load = useCallback(async () => {
    setLoading(true);
    setLoadErr(null);
    try {
      const p = await invoke<Plan>('quickstart_plan', { cycle });
      setPlan(p);
      // 默认选中第一条未打过的候选 —— 但绝不因为「选中了」就替他填数量。
      setPickedId(p.candidates.length > 0 ? p.candidates[0].template_id : null);
    } catch (e) {
      // ★ 失败不是「没有内容」，必须留在主区域并给重试
      setLoadErr(String(e));
      setPlan(null);
    }
    setLoading(false);
  }, [cycle]);

  useEffect(() => {
    void load();
  }, [load]);

  const picked = useMemo(
    () => plan?.candidates.find((c) => c.template_id === pickedId) ?? null,
    [plan, pickedId],
  );

  // ★ 切换候选时把数量清空：上一个任务的数字不能被顺手带到下一个任务上。
  //   这是本项目反复踩过的「界面在说谎」—— 界面上那个数不属于你以为的那条记录。
  useEffect(() => {
    setQty('');
    setSaveErr(null);
  }, [pickedId]);

  const submit = async () => {
    if (!picked) return;
    const n = Number(qty.trim());
    // ★ 前端也拦一道，但**后端才是权威** —— 前端拦只是省一次往返，不是安全边界。
    if (!qty.trim() || !Number.isFinite(n) || n <= 0) {
      setSaveErr('填一下你实际打到的数量。这一栏只能填真实数字，软件不替你猜。');
      return;
    }
    setSaving(true);
    setSaveErr(null);
    try {
      const r = await invoke<RecordOutcome>('quickstart_record', {
        req: {
          template_id: picked.template_id,
          account_id: picked.account_id,
          character_id: picked.character_id,
          cycle: picked.cycle,
          qty: Math.trunc(n),
          item_code: itemCode.trim() || 'coin',
          note: null,
        },
      });
      setDone(r);
      onRecorded();
    } catch (e) {
      setSaveErr(String(e));
    }
    setSaving(false);
  };

  // ── 成功页 ──
  if (done) {
    return (
      <Modal title="记下了" onClose={onClose} width={520}>
        <Note kind="ok">
          第一笔已经存进库里：完成记录现在 <b>{done.completions_now}</b> 条
          {done.samples > 0 && <>，顺带产生了 {done.samples} 条产出观测样本</>}。
        </Note>

        {/* ★ 只列真实变就绪的域。清单为空就直说"这次没有功能域变可用"，
            不用"恭喜解锁 5 项"这种提前写死的宣传语糊弄过去。 */}
        {done.newly_unlocked.length > 0 ? (
          <>
            <div style={{ fontSize: 12, color: SEM.muted, margin: '12px 0 6px' }}>
              下面这几块<b>刚刚</b>从「用不了」变成「能用了」（这是落库前后现算的，不是预告）：
            </div>
            <div style={{ display: 'flex', gap: 6, flexWrap: 'wrap' }}>
              {done.newly_unlocked.map((n) => (
                <Tag key={n} color={C.green}>
                  {n}
                </Tag>
              ))}
            </div>
          </>
        ) : (
          <Note kind="info">
            这一笔没有让任何功能域变成可用 —— 这很正常。
            收益、汇率、ROI 那几块各自还缺别的东西，去「功能就绪度」页能看清每块还差什么。
          </Note>
        )}

        {done.is_outlier && (
          <Note kind="warn">
            这个数量和历史样本差得比较多，已标记为待核对。去「异常」页能改。
          </Note>
        )}

        <div style={{ marginTop: 14, textAlign: 'right' }}>
          <Btn kind="primary" onClick={onClose}>
            知道了
          </Btn>
        </div>
      </Modal>
    );
  }

  // ── 加载中 ──
  if (loading) {
    return (
      <Modal title="记第一笔" onClose={onClose} width={560}>
        <div className="tb-loading" role="status">
          正在看你今天能记哪一条…
        </div>
      </Modal>
    );
  }

  // ── 加载失败 ──
  if (loadErr || !plan) {
    return (
      <Modal title="记第一笔" onClose={onClose} width={560}>
        <Note kind="bad">
          没能读出今天的候选任务：<br />
          <code style={{ fontSize: 11 }}>{loadErr ?? '命令没有返回数据'}</code>
        </Note>
        <div style={{ marginTop: 12, display: 'flex', gap: 8, justifyContent: 'flex-end' }}>
          <Btn onClick={() => void load()}>重试</Btn>
          <Btn kind="plain" onClick={onClose}>
            关掉
          </Btn>
        </div>
      </Modal>
    );
  }

  // ── 一款能开工的游戏都没有 ──
  if (!plan.recordable) {
    return (
      <Modal title="记第一笔" onClose={onClose} width={560}>
        <Note kind="warn">{plan.blocked_reason}</Note>
        <Note kind="info">
          这一步需要<b>一款已经在角色名录里、且本周期有任务模板</b>的游戏。
          没有它就不是「还没记」，是「没法记」—— 两者的区别就在下面这句话里。
        </Note>
        <div style={{ marginTop: 12, textAlign: 'right' }}>
          <Btn onClick={onClose}>知道了</Btn>
        </div>
      </Modal>
    );
  }

  return (
    <Modal
      title="记第一笔"
      onClose={onClose}
      width={620}
      footer={
        <>
          <span style={{ fontSize: 11, color: SEM.muted, flex: 1 }}>
            {impOpen
              ? '导入只做预览 + 记账：确认之后才会落库，已记过的会自动跳过'
              : '只会写入你自己填的数字，软件不会替你补任何一条记录'}
          </span>
          <Btn onClick={onClose}>取消</Btn>
          {/* ★ 导入面板展开时藏掉「记下这一笔」：那一刻用户操作的是导入表单，
              挂着一个属于另一条路径的提交按钮只会让人犹豫该不该点它。 */}
          {!impOpen && (
            <Btn kind="primary" onClick={() => void submit()} disabled={saving || !picked}>
              {saving ? '写入中…' : '记下这一笔'}
            </Btn>
          )}
        </>
      }
    >
      {plan.existing_completions > 0 && (
        <Note kind="info">
          库里已经有 <b>{plan.existing_completions}</b> 条完成记录了 —— 这次是补一笔新的。
        </Note>
      )}

      {/* ── 第二入口：导入式打卡（现成功能接线，非新写） ── */}
      <div style={{ margin: '10px 0 4px' }}>
        {!impOpen ? (
          <Btn kind="plain" onClick={() => setImpOpen(true)}>
            我手上已有记录，导入一批（拖文件 / 粘文本）
          </Btn>
        ) : (
          <>
            <div style={{ display: 'flex', alignItems: 'center', gap: 8, marginBottom: 6 }}>
              <span style={{ fontSize: 12, color: SEM.muted }}>导入哪款游戏：</span>
              <select
                value={impGameId ?? ''}
                onChange={(e) => setImpGameId(Number(e.target.value))}
                style={{
                  padding: '4px 8px',
                  background: C.card,
                  border: `1px solid ${C.line}`,
                  borderRadius: 6,
                  color: C.txt,
                }}
              >
                {impGames.map((g) => (
                  <option key={g.id} value={g.id}>
                    {g.name}
                  </option>
                ))}
              </select>
              <Btn kind="plain" onClick={() => setImpOpen(false)}>
                收起
              </Btn>
            </div>

            {/* ★ key={impGameId}：换游戏时强制重挂载，把上一个游戏的
                文本框与预览彻底清空。不加这个，屏幕上会挂着 A 游戏的预览，
                而落库记进的是 B 游戏 —— 记错账且不报错。 */}
            {impGameId !== null && (
              <ImportDropzone
                key={impGameId}
                gameId={impGameId}
                cycle={cycle}
                disabled={impBusy}
                onConfirm={(targets) => void submitImport(targets)}
                onClose={() => setImpOpen(false)}
              />
            )}

            {impBusy && (
              <div className="tb-loading" role="status" style={{ marginTop: 8 }}>
                正在落库…
              </div>
            )}
            {impResult && (
              <Note kind="ok">
                <div style={{ marginTop: 4 }}>{impResult}</div>
              </Note>
            )}
            {impErr && (
              <Note kind="bad">
                <div style={{ marginTop: 4 }}>{impErr}</div>
              </Note>
            )}
          </>
        )}
      </div>

      {impOpen && (
        <div style={{ fontSize: 11, color: SEM.muted, margin: '6px 0 10px' }}>
          导入只做<b>预览 + 记账</b>：贴入或拖入游戏里导出的「角色 + 今天刷了什么」，
          看清命中了哪些再点确认。已记过的会自动跳过，不会重复记。
        </div>
      )}

      {impOpen && <hr style={{ border: 'none', borderTop: `1px solid ${C.line}`, margin: '10px 0' }} />}

      {!impOpen && (
        <>
      <div style={{ fontSize: 12, color: SEM.muted, margin: '10px 0 6px' }}>
        选一条<b>今天还没打过</b>的任务（{plan.cycle === 'daily' ? '每日' : plan.cycle}周期）：
      </div>

      {/* 候选列表：只列未打过的；已打过的折叠在下面 */}
      <div style={{ maxHeight: 220, overflowY: 'auto', marginBottom: 8 }}>
        {plan.candidates.map((c) => (
          <Card
            key={`${c.template_id}-${c.account_id}-${c.character_id ?? 0}`}
            style={{
              marginBottom: 6,
              borderColor: pickedId === c.template_id ? C.cyan : undefined,
              background: pickedId === c.template_id ? C.card2 : undefined,
            }}
            onClick={() => setPickedId(c.template_id)}
          >
            <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
              <span style={{ fontSize: 13 }}>
                {pickedId === c.template_id ? '◉' : '○'} <b>{c.task_name}</b>
              </span>
              <Tag color={C.cyan}>{c.game_name}</Tag>
              <span style={{ fontSize: 11, color: SEM.muted }}>
                {c.account_label}
                {c.character_name ? ` / ${c.character_name}` : '（账号级）'}
              </span>
            </div>
            {/* ★ 纪律 2：推荐理由必须显示出来，不能只是个默认选中 */}
            <div style={{ fontSize: 11, color: SEM.muted, marginTop: 3 }}>{c.why}</div>
          </Card>
        ))}
      </div>

      {plan.already_done.length > 0 && (
        <details style={{ fontSize: 11, color: SEM.muted, marginBottom: 10 }}>
          <summary style={{ cursor: 'pointer' }}>
            这一周期已经打过 {plan.already_done.length} 条（不推荐重复记）
          </summary>
          <ul style={{ margin: '6px 0 0', paddingLeft: 18 }}>
            {plan.already_done.slice(0, 12).map((c) => (
              <li key={`d-${c.template_id}-${c.account_id}-${c.character_id ?? 0}`}>
                {c.task_name} · {c.account_label}
                {c.character_name ? ` / ${c.character_name}` : ''}
              </li>
            ))}
          </ul>
        </details>
      )}

      {/* ── 产出输入 ── */}
      <div
        style={{
          borderTop: `1px solid ${C.line}`,
          paddingTop: 12,
          marginTop: 4,
        }}
      >
        {picked && (
          <div style={{ fontSize: 12, marginBottom: 8 }}>
            正在记：<b>{picked.task_name}</b> · {picked.game_name} ·{' '}
            {picked.account_label}
            {picked.character_name ? ` / ${picked.character_name}` : '（账号级）'}
          </div>
        )}

        <div style={{ display: 'flex', gap: 10, alignItems: 'flex-end', flexWrap: 'wrap' }}>
          <label style={{ fontSize: 12 }}>
            <div style={{ color: SEM.muted, marginBottom: 3 }}>实际产出数量（必填）</div>
            <input
              type="number"
              min={1}
              step={1}
              value={qty}
              placeholder="你这次实际打到多少"
              onChange={(e) => setQty(e.target.value)}
              style={{
                width: 200,
                padding: '6px 8px',
                background: C.card,
                border: `1px solid ${C.line}`,
                borderRadius: 6,
                color: C.txt,
              }}
            />
          </label>

          <label style={{ fontSize: 12 }}>
            <div style={{ color: SEM.muted, marginBottom: 3 }}>产出物品代码</div>
            <input
              type="text"
              value={itemCode}
              onChange={(e) => setItemCode(e.target.value)}
              style={{
                width: 140,
                padding: '6px 8px',
                background: C.card,
                border: `1px solid ${C.line}`,
                borderRadius: 6,
                color: C.txt,
              }}
            />
          </label>
        </div>

        <div style={{ fontSize: 11, color: SEM.muted, marginTop: 6 }}>
          物品代码一般就是游戏里的货币名（银两 / 金币 / coin）。填错了以后在「打卡」页也能改。
        </div>

        {saveErr && (
          <Note kind="bad">
            <div style={{ marginTop: 4 }}>{saveErr}</div>
          </Note>
        )}
      </div>
        </>
      )}
    </Modal>
  );
}