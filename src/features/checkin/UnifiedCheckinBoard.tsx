// 统一可配置「打卡栏」面板（v4.124.0）
//
// ★ 与后端 core::checkin_board 的约定（集中配置 + 板块覆盖）：
//   · 配置真源是数据库 checkin_field_defs / checkin_task_defs，
//     全局默认 = game_id IS NULL 的行；某游戏覆盖/新增 = game_id = 该游戏 id 的行。
//   · 顶部「游戏」下拉里有一个「🌐 全局默认」选项（gameId = null），
//     在那里改 = 改所有游戏继承的模板（集中配置）；选具体游戏改 = 只对该游戏生效（覆盖）。
//   · 每个游戏的打卡栏默认就预生成「角色名」「角色账号」两个必填输入项（系统标准字段，builtin）。
//   · 提交记录带 game_id 归属（后端 submit_checkin 强校验），列表里能明确区分来源板块。
//
// ⚠️ 本面板只做本地台账录入与展示，不向任何游戏发送输入、不读内存、不注入。

import { useCallback, useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { SectionTitle, Btn, Modal, Note, LoadFailed, Tag } from '../../design/ui';
import { toast } from '../../design/toast';
import { useSortable, sortableCls } from '../../design/useSortable';

type Field = {
  id: number;
  game_id: number | null;
  field_key: string;
  label: string;
  placeholder: string | null;
  required: boolean;
  input_type: string;
  sort_order: number;
  builtin: boolean;
  disabled: boolean;
};

type Task = {
  id: number;
  game_id: number | null;
  task_code: string;
  name: string;
  description: string | null;
  sort_order: number;
  builtin: boolean;
  disabled: boolean;
};

type DoneItem = { id: number; task_code: unknown; name: unknown };
type Submission = {
  id: number;
  game_id: number | null;
  game_name: string | null;
  character_name: string;
  character_account: string;
  tasks_done: DoneItem[];
  tasks_done_count: number;
  note: string | null;
  created_at: number;
};

type Game = { id: number; code: string; name_cn: string };

export function UnifiedCheckinBoard({ gameId, gameName }: { gameId?: number; gameName?: string }) {
  const [games, setGames] = useState<Game[]>([]);
  const [sel, setSel] = useState<number | null>(gameId ?? null);
  const [board, setBoard] = useState<{ fields: Field[]; tasks: Task[] }>({ fields: [], tasks: [] });
  const [subs, setSubs] = useState<Submission[]>([]);
  const [loading, setLoading] = useState(true);
  const [err, setErr] = useState<string | null>(null);

  // 表单：按 field_key 存值
  const [form, setForm] = useState<Record<string, string>>({});
  const [checked, setChecked] = useState<Set<number>>(new Set());
  const [note, setNote] = useState('');
  const [submitting, setSubmitting] = useState(false);

  // 排序模式
  const [sortTasks, setSortTasks] = useState(false);
  const [sortFields, setSortFields] = useState(false);

  // 编辑弹窗
  const [editingTask, setEditingTask] = useState<Task | null>(null);
  const [editingField, setEditingField] = useState<Field | null>(null);
  const [showAddTask, setShowAddTask] = useState(false);
  const [showAddField, setShowAddField] = useState(false);

  const load = useCallback(async () => {
    setLoading(true);
    setErr(null);
    try {
      const gs = await invoke<Game[]>('list_games');
      setGames(gs);
      const b = await invoke<{ fields: Field[]; tasks: Task[] }>('get_checkin_board', { gameId: sel });
      setBoard(b);
      // 重置表单默认值（清空，不保留上次录入——角色名/账号每次都该重新填）
      const f: Record<string, string> = {};
      b.fields.forEach((x) => { f[x.field_key] = ''; });
      setForm(f);
      setChecked(new Set());
      setNote('');
      const s = await invoke<Submission[]>('list_checkin_submissions', { gameId: sel, limit: 200 });
      setSubs(s);
    } catch (e) {
      setErr(e instanceof Error ? e.message : String(e));
    } finally {
      setLoading(false);
    }
  }, [sel]);

  useEffect(() => { void load(); }, [load]);

  // ── 任务拖拽排序 ──
  const tasksSrt = useSortable({
    items: board.tasks,
    enabled: sortTasks && board.tasks.length >= 2,
    onMove: (a, b) => {
      if (a === b) return;
      const next = [...board.tasks];
      const [m] = next.splice(a, 1);
      next.splice(b, 0, m);
      setBoard((p) => ({ ...p, tasks: next }));
      void persistTaskOrder(next);
    },
  });

  // ── 字段拖拽排序 ──
  const fieldsSrt = useSortable({
    items: board.fields,
    enabled: sortFields && board.fields.length >= 2,
    onMove: (a, b) => {
      if (a === b) return;
      const next = [...board.fields];
      const [m] = next.splice(a, 1);
      next.splice(b, 0, m);
      setBoard((p) => ({ ...p, fields: next }));
      void persistFieldOrder(next);
    },
  });

  const persistTaskOrder = useCallback(async (order: Task[]) => {
    try {
      await invoke('reorder_checkin_tasks', { gameId: sel, ids: order.map((t) => t.id) });
      toast.ok('任务顺序已保存');
    } catch (e) {
      toast.err(`排序失败：${e instanceof Error ? e.message : String(e)}`);
      void load();
    }
  }, [sel, load]);

  const persistFieldOrder = useCallback(async (order: Field[]) => {
    try {
      await invoke('reorder_checkin_fields', { gameId: sel, ids: order.map((f) => f.id) });
      toast.ok('字段顺序已保存');
    } catch (e) {
      toast.err(`排序失败：${e instanceof Error ? e.message : String(e)}`);
      void load();
    }
  }, [sel, load]);

  const toggleTask = useCallback((id: number) => {
    setChecked((p) => {
      const n = new Set(p);
      if (n.has(id)) n.delete(id); else n.add(id);
      return n;
    });
  }, []);

  const onFieldChange = useCallback((key: string, val: string) => {
    setForm((p) => ({ ...p, [key]: val }));
  }, []);

  // ── 提交打卡 ──
  const onSubmit = useCallback(async () => {
    if (sel == null) {
      toast.warn('请先选择一个具体游戏板块再提交（提交记录需要归属到板块）');
      return;
    }
    // 前端先按必填做一层即时提示（后端会再校验一次）
    for (const f of board.fields) {
      if (f.required && !(form[f.field_key] ?? '').trim()) {
        toast.err(`「${f.label}」为必填项`);
        return;
      }
    }
    setSubmitting(true);
    try {
      const req = {
        game_id: sel,
        character_name: (form['char_name'] ?? '').trim(),
        character_account: (form['char_account'] ?? '').trim(),
        field_values: board.fields
          .filter((f) => f.field_key !== 'char_name' && f.field_key !== 'char_account')
          .reduce<Record<string, string>>((acc, f) => {
            acc[f.field_key] = (form[f.field_key] ?? '').trim();
            return acc;
          }, {}),
        tasks_done: [...checked],
        note: note.trim() || null,
      };
      const id = await invoke<number>('submit_checkin', { req });
      toast.ok(`已提交打卡（记录 #${id}）`);
      const s = await invoke<Submission[]>('list_checkin_submissions', { gameId: sel, limit: 200 });
      setSubs(s);
      const f: Record<string, string> = {};
      board.fields.forEach((x) => { f[x.field_key] = ''; });
      setForm(f);
      setChecked(new Set());
      setNote('');
    } catch (e) {
      toast.err(`提交失败：${e instanceof Error ? e.message : String(e)}`);
    } finally {
      setSubmitting(false);
    }
  }, [sel, board.fields, form, checked, note]);

  // ── 字段增改删 ──
  const saveField = useCallback(async (vals: { id?: number; field_key: string; label: string; placeholder: string; required: boolean }) => {
    try {
      await invoke('save_checkin_field', {
        req: {
          id: vals.id ?? null,
          game_id: sel,
          field_key: vals.field_key,
          label: vals.label,
          placeholder: vals.placeholder || null,
          required: vals.required,
          input_type: 'text',
          sort_order: 0,
        },
      });
      toast.ok('字段已保存');
      setEditingField(null);
      setShowAddField(false);
      void load();
    } catch (e) {
      toast.err(`保存失败：${e instanceof Error ? e.message : String(e)}`);
    }
  }, [sel, load]);

  const delField = useCallback(async (f: Field) => {
    try {
      await invoke('delete_checkin_field', { id: f.id, gameId: sel });
      toast.ok(f.builtin ? '已在该板块隐藏此默认字段' : '已删除字段');
      void load();
    } catch (e) {
      toast.err(`删除失败：${e instanceof Error ? e.message : String(e)}`);
    }
  }, [sel, load]);

  // ── 任务增改删 ──
  const saveTask = useCallback(async (vals: { id?: number; task_code: string; name: string; description: string }) => {
    try {
      await invoke('save_checkin_task', {
        req: {
          id: vals.id ?? null,
          game_id: sel,
          task_code: vals.task_code,
          name: vals.name,
          description: vals.description || null,
          sort_order: 0,
        },
      });
      toast.ok('任务已保存');
      setEditingTask(null);
      setShowAddTask(false);
      void load();
    } catch (e) {
      toast.err(`保存失败：${e instanceof Error ? e.message : String(e)}`);
    }
  }, [sel, load]);

  const delTask = useCallback(async (t: Task) => {
    try {
      await invoke('delete_checkin_task', { id: t.id, gameId: sel });
      toast.ok(t.builtin ? '已在该板块隐藏此默认任务' : '已删除任务');
      void load();
    } catch (e) {
      toast.err(`删除失败：${e instanceof Error ? e.message : String(e)}`);
    }
  }, [sel, load]);

  const selLabel = sel == null ? '🌐 全局默认（作用于所有游戏）' : (games.find((g) => g.id === sel)?.name_cn ?? gameName ?? `游戏#${sel}`);

  if (loading) return <div className="tb-loading">加载打卡栏…</div>;
  if (err) return <LoadFailed what="统一打卡栏" err={err} onRetry={() => void load()} />;

  return (
    <div className="tb-wrap">
      <SectionTitle
        sub="所有游戏板块共用一套可配置打卡栏：字段与任务集中在数据库配置，全局默认可被单游戏覆盖。"
        right={
          <div style={{ display: 'flex', gap: 8, alignItems: 'center' }}>
            <select
              className="tb-in"
              style={{ width: 220 }}
              value={sel == null ? '__global__' : String(sel)}
              onChange={(e) => setSel(e.target.value === '__global__' ? null : Number(e.target.value))}
              title="选择游戏板块或全局默认"
            >
              <option value="__global__">🌐 全局默认（作用于所有游戏）</option>
              {games.map((g) => (
                <option key={g.id} value={String(g.id)}>{g.name_cn}</option>
              ))}
            </select>
          </div>
        }
      >
        统一打卡栏
      </SectionTitle>

      <Note kind="info">
        当前配置作用对象：<b>{selLabel}</b>。
        {sel == null
          ? ' 在这里的修改会作为模板被所有游戏继承；想只改某一款游戏，请在上方选择具体游戏。'
          : ' 这里的修改只对该游戏生效（覆盖全局默认）；不改动其它游戏与全局模板。'}
      </Note>

      {/* ── 标准字段录入区 ── */}
      <div className="cibar-card">
        <div className="cibar-card-hd">
          <span>打卡录入</span>
          <Btn kind="ghost" onClick={() => setSortFields((v) => !v)}>
            {sortFields ? '完成字段排序' : '排序字段'}
          </Btn>
          <Btn kind="ghost" onClick={() => { setEditingField(null); setShowAddField(true); }}>添加字段</Btn>
        </div>
        <div className="cibar-fields">
          {board.fields.map((f, i) => {
            const cls = sortableCls(fieldsSrt, i, 'cibar-field', 'srt-over-before', 'srt-over-after', 'srt-over-no');
            return (
              <div
                key={f.id}
                className={cls}
                {...(sortFields ? fieldsSrt.attrs(i) : {})}
              >
                {sortFields && <span className="cibar-handle" title="拖动排序">⠿</span>}
                <label className="cibar-label">
                  {f.label}
                  {f.required && <span className="cibar-req">*</span>}
                  {f.builtin && <Tag color="#22D3EE" title="系统标准字段">标准</Tag>}
                </label>
                <input
                  className="tb-in"
                  placeholder={f.placeholder ?? ''}
                  value={form[f.field_key] ?? ''}
                  disabled={sel == null && false}
                  onChange={(e) => onFieldChange(f.field_key, e.target.value)}
                />
                <div className="cibar-field-ops">
                  {!sortFields && (
                    <>
                      <button className="cibar-mini" type="button" onClick={() => setEditingField(f)}>改</button>
                      <button className="cibar-mini danger" type="button" onClick={() => void delField(f)}>
                        {f.builtin ? '隐藏' : '删'}
                      </button>
                    </>
                  )}
                </div>
              </div>
            );
          })}
          {board.fields.length === 0 && <div className="cibar-hint">该板块暂无字段，点「添加字段」开始。</div>}
        </div>
      </div>

      {/* ── 任务勾选清单 ── */}
      <div className="cibar-card">
        <div className="cibar-card-hd">
          <span>今日任务清单（勾选已完成）</span>
          <Btn kind="ghost" onClick={() => setSortTasks((v) => !v)}>
            {sortTasks ? '完成排序' : '排序任务'}
          </Btn>
          <Btn kind="ghost" onClick={() => { setEditingTask(null); setShowAddTask(true); }}>添加任务</Btn>
        </div>
        <div className="cibar-tasks">
          {board.tasks.map((t, i) => {
            const cls = sortableCls(tasksSrt, i, 'cibar-task', 'srt-over-before', 'srt-over-after', 'srt-over-no');
            const isOn = checked.has(t.id);
            return (
              <div
                key={t.id}
                className={cls}
                {...(sortTasks ? tasksSrt.attrs(i) : {})}
              >
                {sortTasks && <span className="cibar-handle" title="拖动排序">⠿</span>}
                <label className="cibar-task-main">
                  <input type="checkbox" checked={isOn} onChange={() => toggleTask(t.id)} />
                  <span className={isOn ? 'cibar-task-name done' : 'cibar-task-name'}>{t.name}</span>
                  {t.builtin && <Tag color="#22D3EE" title="全局默认任务">默认</Tag>}
                </label>
                {t.description && <div className="cibar-task-desc">{t.description}</div>}
                {!sortTasks && (
                  <div className="cibar-task-ops">
                    <button className="cibar-mini" type="button" onClick={() => setEditingTask(t)}>改</button>
                    <button className="cibar-mini danger" type="button" onClick={() => void delTask(t)}>
                      {t.builtin ? '隐藏' : '删'}
                    </button>
                  </div>
                )}
              </div>
            );
          })}
          {board.tasks.length === 0 && <div className="cibar-hint">暂无任务，点「添加任务」添加。</div>}
        </div>
      </div>

      {/* ── 提交 ── */}
      <div className="cibar-submit">
        {sel == null && <Note kind="warn">提交需要归属到具体游戏板块，请先在右上角选择一款游戏。</Note>}
        <input
          className="tb-in cibar-note-in"
          type="text"
          maxLength={200}
          placeholder="备注（可选）：本次打卡的补充说明"
          value={note}
          onChange={(e) => setNote(e.target.value)}
          disabled={sel == null}
        />
        <Btn kind="primary" onClick={() => void onSubmit()} disabled={submitting || sel == null}>
          {submitting ? '提交中…' : '提交打卡'}
        </Btn>
      </div>

      {/* ── 提交记录（带板块归属）── */}
      <div className="cibar-card">
        <div className="cibar-card-hd">
          <span>打卡记录（带板块归属）</span>
          <Tag>{subs.length} 条</Tag>
        </div>
        {subs.length === 0 ? (
          <div className="cibar-hint">还没有提交记录。</div>
        ) : (
          <div className="cibar-sub-table">
            <div className="cibar-sub-row cibar-sub-head">
              <span>板块</span><span>角色</span><span>账号</span><span>完成任务</span><span>时间</span><span>备注</span>
            </div>
            {subs.map((s) => (
              <div className="cibar-sub-row" key={s.id}>
                <span className="cibar-sub-game">{s.game_name ?? `游戏#${s.game_id}`}</span>
                <span>{s.character_name}</span>
                <span>{s.character_account}</span>
                <span className="cibar-sub-tasks">
                  {s.tasks_done_count > 0
                    ? s.tasks_done.map((d) => (typeof d.name === 'string' ? d.name : String(d.task_code))).join('、')
                    : '—'}
                </span>
                <span className="cibar-sub-time">{fmtTime(s.created_at)}</span>
                <span className="cibar-sub-note" title={s.note ?? ''}>{s.note ? s.note : '—'}</span>
              </div>
            ))}
          </div>
        )}
      </div>

      {/* ── 添加/编辑 字段弹窗 ── */}
      {(showAddField || editingField) && (
        <FieldEditor
          field={editingField}
          onClose={() => { setShowAddField(false); setEditingField(null); }}
          onSave={saveField}
        />
      )}

      {/* ── 添加/编辑 任务弹窗 ── */}
      {(showAddTask || editingTask) && (
        <TaskEditor
          task={editingTask}
          onClose={() => { setShowAddTask(false); setEditingTask(null); }}
          onSave={saveTask}
        />
      )}
    </div>
  );
}

function fmtTime(ms: number): string {
  if (!ms) return '—';
  const d = new Date(ms);
  const p = (n: number) => String(n).padStart(2, '0');
  return `${d.getFullYear()}-${p(d.getMonth() + 1)}-${p(d.getDate())} ${p(d.getHours())}:${p(d.getMinutes())}`;
}

// ── 字段编辑器 ──
function FieldEditor({
  field, onClose, onSave,
}: {
  field: Field | null;
  onClose: () => void;
  onSave: (v: { id?: number; field_key: string; label: string; placeholder: string; required: boolean }) => void;
}) {
  const [label, setLabel] = useState(field?.label ?? '');
  const [placeholder, setPlaceholder] = useState(field?.placeholder ?? '');
  const [required, setRequired] = useState(field?.required ?? false);
  const proposedKey = (label.trim() || 'custom').replace(/\s+/g, '_').toLowerCase();
  const fieldKey = field?.field_key ?? proposedKey;

  const save = () => {
    if (!label.trim()) { toast.warn('请填写字段标签'); return; }
    onSave({ id: field?.id, field_key: fieldKey, label: label.trim(), placeholder: placeholder.trim(), required });
  };

  return (
    <Modal title={field ? `编辑字段（${field.builtin ? '系统标准字段' : '自定义'}）` : '添加字段'} onClose={onClose}>
      <div className="cibar-form">
        <label className="cibar-form-row">
          <span>标签 *</span>
          <input className="tb-in" value={label} onChange={(e) => setLabel(e.target.value)} placeholder="如：角色名" />
        </label>
        <label className="cibar-form-row">
          <span>占位提示</span>
          <input className="tb-in" value={placeholder} onChange={(e) => setPlaceholder(e.target.value)} placeholder="输入框内的灰字提示" />
        </label>
        <label className="cibar-form-row cibar-form-inline">
          <input type="checkbox" checked={required} onChange={(e) => setRequired(e.target.checked)} />
          <span>必填（提交时校验非空）</span>
        </label>
        {!field && (
          <div className="cibar-hint">字段键将自动生成为：<code>{fieldKey}</code>（用于存值，无需手填）。</div>
        )}
        {field?.builtin && (
          <Note kind="warn">这是系统标准字段，修改/隐藏只影响当前所选板块（或全局），不会删除全局默认模板。</Note>
        )}
      </div>
      <div className="ui-modal-ft">
        <Btn onClick={onClose}>取消</Btn>
        <Btn kind="primary" onClick={save}>保存</Btn>
      </div>
    </Modal>
  );
}

// ── 任务编辑器 ──
function TaskEditor({
  task, onClose, onSave,
}: {
  task: Task | null;
  onClose: () => void;
  onSave: (v: { id?: number; task_code: string; name: string; description: string }) => void;
}) {
  const [name, setName] = useState(task?.name ?? '');
  const [description, setDescription] = useState(task?.description ?? '');
  const proposedCode = (name.trim() || 'task').replace(/\s+/g, '_').toLowerCase();
  const taskCode = task?.task_code ?? proposedCode;

  const save = () => {
    if (!name.trim()) { toast.warn('请填写任务名称'); return; }
    onSave({ id: task?.id, task_code: taskCode, name: name.trim(), description: description.trim() });
  };

  return (
    <Modal title={task ? `编辑任务（${task.builtin ? '默认任务' : '自定义'}）` : '添加任务'} onClose={onClose}>
      <div className="cibar-form">
        <label className="cibar-form-row">
          <span>名称 *</span>
          <input className="tb-in" value={name} onChange={(e) => setName(e.target.value)} placeholder="如：师门日常" />
        </label>
        <label className="cibar-form-row">
          <span>说明</span>
          <textarea className="tb-textarea" value={description} onChange={(e) => setDescription(e.target.value)} placeholder="可选，描述这个任务的内容" />
        </label>
        {!task && (
          <div className="cibar-hint">任务码将自动生成为：<code>{taskCode}</code></div>
        )}
        {task?.builtin && (
          <Note kind="warn">这是默认任务，修改/隐藏只影响当前所选板块（或全局），不会删除全局默认模板。</Note>
        )}
      </div>
      <div className="ui-modal-ft">
        <Btn onClick={onClose}>取消</Btn>
        <Btn kind="primary" onClick={save}>保存</Btn>
      </div>
    </Modal>
  );
}
