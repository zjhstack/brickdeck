// Phase 2 导入式自动打卡 —— 丢一个导出文件 / 粘一段文本 → 预览 → 点一次确认落库
//
// ⚠️ 本组件只做"解析预览 + 把命中映射成 Target 交给父组件"，绝不自己写账。
//   落库由 ChecklistPanel 的 writeBatch（即后端 record_completion_batch）统一完成。
//   这仍是记账：用户点了确认才落库，本组件不替用户判断任务做没做。
//
// ★ 双入口：① 本地文件（file.text() 本地读取，不走网络 → 不触发 CSP）
//           ② 粘贴文本框。原生拖拽落文件加分项（不引入新依赖）。

import { useMemo, useRef, useState, type DragEvent } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { Btn, Card, Empty, Note, Tag } from '../../design/ui';
import { C } from '../../design/tokens';
import { toast } from '../../design/toast';

type MatchedTarget = {
  template_id: number;
  account_id: number;
  character_id: number;
  character_name: string;
  task_name: string;
};

type CheckinImportPreview = {
  matched: MatchedTarget[];
  unknown_characters: string[];
  unknown_tasks: string[];
  skipped_lines: string[];
  total_lines: number;
};

/** 与后端 BatchTarget 对齐 */
export type ImportTarget = {
  template_id: number;
  account_id: number;
  character_id: number | null;
};

export function ImportDropzone({
  gameId,
  cycle,
  disabled,
  onConfirm,
  onClose,
}: {
  gameId: number;
  cycle: string;
  /** 该游戏当前周期没有任务模板 → 禁用导入 */
  disabled: boolean;
  /** 把命中映射后的 Target[] 交回父组件落库 */
  onConfirm: (targets: ImportTarget[]) => void;
  onClose: () => void;
}) {
  const [text, setText] = useState('');
  const [preview, setPreview] = useState<CheckinImportPreview | null>(null);
  const [loading, setLoading] = useState(false);
  const [err, setErr] = useState<string | null>(null);
  const [collapsed, setCollapsed] = useState<Set<string>>(new Set());
  const fileRef = useRef<HTMLInputElement>(null);
  const [isDragging, setIsDragging] = useState(false);

  const runPreview = async () => {
    const t = text.trim();
    if (!t) {
      setErr(null);
      setPreview(null);
      return;
    }
    setLoading(true);
    setErr(null);
    try {
      const r = await invoke<CheckinImportPreview>('import_checkin_preview', {
        gameId,
        cycle,
        text: t,
      });
      setPreview(r);
    } catch (e) {
      // ★ 失败不得伪装成空：独立错误态 + 重试，绝不 setPreview([])
      setErr(String(e));
      setPreview(null);
    } finally {
      setLoading(false);
    }
  };

  const readFile = async (file?: File | null) => {
    if (!file) return;
    try {
      const t = await file.text();
      setText(t);
      // 文件读进来后自动跑一次预览，用户少点一下
      setTimeout(() => {
        void (async () => {
          setLoading(true);
          setErr(null);
          try {
            const r = await invoke<CheckinImportPreview>('import_checkin_preview', {
              gameId,
              cycle,
              text: t,
            });
            setPreview(r);
          } catch (e) {
            setErr(String(e));
            setPreview(null);
          } finally {
            setLoading(false);
          }
        })();
      }, 0);
    } catch (e) {
      setErr('读取文件失败：' + String(e));
    }
  };

  const onDrop = (e: DragEvent) => {
    e.preventDefault();
    setIsDragging(false);
    const f = e.dataTransfer.files?.[0];
    void readFile(f);
  };

  const onConfirmClick = () => {
    if (!preview || preview.matched.length === 0) {
      toast.info('没有可落库的命中项');
      return;
    }
    const targets: ImportTarget[] = preview.matched.map((m) => ({
      template_id: m.template_id,
      account_id: m.account_id,
      character_id: m.character_id,
    }));
    onConfirm(targets);
  };

  // 命中按角色分组，便于折叠查看
  const groups = useMemo(() => {
    if (!preview) return [] as { name: string; items: MatchedTarget[] }[];
    const m = new Map<string, MatchedTarget[]>();
    for (const t of preview.matched) {
      if (!m.has(t.character_name)) m.set(t.character_name, []);
      m.get(t.character_name)!.push(t);
    }
    return [...m.entries()].map(([name, items]) => ({ name, items }));
  }, [preview]);

  if (disabled) {
    return (
      <Card pad={16}>
        <div className="ck-imp-head">
          <span className="ck-imp-title">导入式自动打卡</span>
          <button type="button" className="ck-imp-x" onClick={onClose} title="关闭">
            ✕
          </button>
        </div>
        <Note kind="warn">
          该游戏暂无导入模板，无法使用导入打卡。请先到「任务模板」自建本周期的任务模板，
          或使用逐格打卡。
        </Note>
      </Card>
    );
  }

  const toggle = (name: string) =>
    setCollapsed((s) => {
      const n = new Set(s);
      if (n.has(name)) n.delete(name);
      else n.add(name);
      return n;
    });

  return (
    <Card pad={16}>
      <div className="ck-imp-head">
        <span className="ck-imp-title">导入式自动打卡</span>
        <button type="button" className="ck-imp-x" onClick={onClose} title="关闭">
          ✕
        </button>
      </div>
      <div className="ck-imp-sub">
        把游戏里导出的「角色 + 今天刷的任务」贴进来，或丢一个 .txt/.csv/.log/.json 文件。
        只预览、只记录、不操作游戏——确认后才会落库。
      </div>

      <textarea
        className="ck-imp-area"
        value={text}
        placeholder={'支持三种格式：\n角色名\\t任务1,任务2\n角色名: 任务1 / 任务2\n纯角色名一行（展开该角色全部任务）'}
        onChange={(e) => setText(e.target.value)}
        spellCheck={false}
      />

      <div
        className={isDragging ? 'ck-imp-zone drag' : 'ck-imp-zone'}
        onClick={() => fileRef.current?.click()}
        onDragOver={(e) => {
          e.preventDefault();
          if (!isDragging) setIsDragging(true);
        }}
        onDragLeave={() => setIsDragging(false)}
        onDrop={onDrop}
        title="点击选择文件，或直接把文件拖进来"
      >
        点击选择文件，或把导出文件拖到此处（本地读取，不上传）
        <input
          ref={fileRef}
          type="file"
          accept=".txt,.csv,.log,.json"
          style={{ display: 'none' }}
          onChange={(e) => {
            void readFile(e.target.files?.[0]);
            e.target.value = '';
          }}
        />
      </div>

      <div className="ck-imp-actions">
        <Btn kind="primary" onClick={runPreview} disabled={loading || !text.trim()}>
          {loading ? '解析中…' : '预览'}
        </Btn>
        <Btn
          kind="plain"
          onClick={() => {
            setText('');
            setPreview(null);
            setErr(null);
          }}
          disabled={loading}
        >
          清空
        </Btn>
      </div>

      {/* ★ 失败独立错误态 + 重试，绝不伪装成空 */}
      {err && (
        <div className="ck-imp-err">
          <div className="ck-imp-err-t">解析失败</div>
          <div className="ck-imp-err-m">{err}</div>
          <Btn kind="plain" onClick={runPreview}>
            重试
          </Btn>
        </div>
      )}

      {loading && !err && <div className="ck-imp-hint">正在解析…</div>}

      {preview && !err && (
        <div className="ck-imp-res">
          {/* 统计条 */}
          <div className="ck-imp-stat">
            <span className="ck-imp-stat-on">命中 {preview.matched.length}</span>
            {preview.unknown_characters.length > 0 && (
              <span className="ck-imp-stat-bad">未识别角色 {preview.unknown_characters.length}</span>
            )}
            {preview.unknown_tasks.length > 0 && (
              <span className="ck-imp-stat-bad">未识别任务 {preview.unknown_tasks.length}</span>
            )}
            {preview.skipped_lines.length > 0 && (
              <span className="ck-imp-stat-warn">丢弃行 {preview.skipped_lines.length}</span>
            )}
            <span className="ck-imp-stat-mut">共解析 {preview.total_lines} 行</span>
          </div>

          {/* 命中：按角色折叠 */}
          {groups.length > 0 && (
            <div className="ck-imp-sec">
              <div className="ck-imp-sec-t">命中（{preview.matched.length} 条）</div>
              {groups.map((g) => {
                const open = !collapsed.has(g.name);
                return (
                  <div className="ck-imp-grp" key={g.name}>
                    <button type="button" className="ck-imp-grp-h" onClick={() => toggle(g.name)}>
                      <span className="ck-imp-grp-c">{open ? '▾' : '▸'}</span>
                      <span className="ck-imp-grp-n">{g.name}</span>
                      <span className="ck-imp-grp-cnt">{g.items.length} 项</span>
                    </button>
                    {open && (
                      <div className="ck-imp-tasks">
                        {g.items.map((it, i) => (
                          <Tag key={i} color={C.cyan}>
                            {it.task_name}
                          </Tag>
                        ))}
                      </div>
                    )}
                  </div>
                );
              })}
            </div>
          )}

          {/* 未识别角色：原样列出 */}
          {preview.unknown_characters.length > 0 && (
            <div className="ck-imp-sec">
              <div className="ck-imp-sec-t ck-imp-sec-bad">
                未识别角色（原样返回，请核对名字）
              </div>
              <div className="ck-imp-raw">
                {preview.unknown_characters.map((s, i) => (
                  <code key={i} className="ck-imp-raw-i">
                    {s}
                  </code>
                ))}
              </div>
            </div>
          )}

          {/* 未识别任务：原样列出 */}
          {preview.unknown_tasks.length > 0 && (
            <div className="ck-imp-sec">
              <div className="ck-imp-sec-t ck-imp-sec-bad">
                未识别任务（原样返回，请核对模板名 / code）
              </div>
              <div className="ck-imp-raw">
                {preview.unknown_tasks.map((s, i) => (
                  <code key={i} className="ck-imp-raw-i">
                    {s}
                  </code>
                ))}
              </div>
            </div>
          )}

          {/* 丢弃的行：原样列出 */}
          {preview.skipped_lines.length > 0 && (
            <div className="ck-imp-sec">
              <div className="ck-imp-sec-t ck-imp-sec-warn">丢弃的行（彻底解析不出结构）</div>
              <div className="ck-imp-raw">
                {preview.skipped_lines.map((s, i) => (
                  <code key={i} className="ck-imp-raw-i">
                    {s}
                  </code>
                ))}
              </div>
            </div>
          )}

          <div className="ck-imp-confirm">
            <Btn
              kind="primary"
              onClick={onConfirmClick}
              disabled={preview.matched.length === 0}
              title="把上面的命中项一次性记账落库"
            >
              一次确认落库{preview.matched.length > 0 ? `（${preview.matched.length} 项）` : ''}
            </Btn>
            <span className="ck-imp-confirm-hint">
              只记账：已记过的项会自动跳过（幂等），不会重复记。
            </span>
          </div>
        </div>
      )}

      {!preview && !err && !loading && (
        <Empty
          icon="◌"
          title="还没有预览"
          desc="贴入文本或丢入文件后点「预览」，先看看能命中多少再确认。"
        />
      )}
    </Card>
  );
}
