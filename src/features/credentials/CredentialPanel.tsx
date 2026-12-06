// 加密账号凭证管理面板（v4.59.0）
// ══════════════════════════════════════════════════════════════════
// ★ 需求：集中管理各游戏账号密码、加密存储、严禁明文、≥6 组、可动态扩容。
//
// ★ 安全分层（与后端口径一致，且更严）：
//   1. 列表只回脱敏视图（账号掩码 + 密码恒打码），明文密码绝不随列表流出；
//   2. 看明文 / 复制必须主动点「显示 / 复制」（走独立的 credential_reveal）；
//   3. 明文用完即弃，不长期持有；不写日志、不进备份、不进 AI；
//   4. 落库是 DPAPI 密文 BLOB，磁盘上没有任何明文 password 列。
//
// ★ 存储位置：%LOCALAPPDATA%\BrickDeck\brickdeck.db 里的 credentials 表（密文）。
//   与授权码（secrets.json 明文）不同，这里从设计上就是加密的。

import { useCallback, useEffect, useMemo, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { useLatestAsync } from '../../design/useLatestAsync';
import { toast } from '../../design/toast';
import { Btn, Card, Empty, LoadFailed, Note, SectionTitle, Tag } from '../../design/ui';

interface CredentialView {
  id: number;
  game_code: string;
  /** 用户备注名（明文、非凭证、不打码） */
  label: string;
  account_masked: string;
  password_masked: string;
  has_password: boolean;
  created_at: string;
  updated_at: string;
}

interface CredentialReveal {
  id: number;
  game_code: string;
  label: string;
  account: string;
  password: string;
}

const inputStyle: React.CSSProperties = {
  width: '100%',
  boxSizing: 'border-box',
  padding: '8px 10px',
  borderRadius: 8,
  border: '1px solid var(--bd, #2a3346)',
  background: 'var(--input-bg, #0f1626)',
  color: 'var(--fg, #e6edf6)',
  fontSize: 13,
  outline: 'none',
};

const fieldLabel: React.CSSProperties = {
  display: 'block',
  fontSize: 12,
  opacity: 0.75,
  margin: '10px 0 4px',
};

export function CredentialPanel() {
  const [list, setList] = useState<CredentialView[]>([]);
  const [loading, setLoading] = useState(true);
  const [err, setErr] = useState<string | null>(null);
  const [filter, setFilter] = useState(''); // 空 = 全部游戏
  const [busy, setBusy] = useState<number | null>(null);

  // 新增 / 编辑草稿
  const [draft, setDraft] = useState({ game_code: '', label: '', account: '', password: '' });
  const [editingId, setEditingId] = useState<number | null>(null);
  const [origKey, setOrigKey] = useState<{ game_code: string; label: string } | null>(null);

  // 明文暂存（id -> {account, password}），用完即弃
  const [revealed, setRevealed] = useState<Record<number, CredentialReveal>>({});

  const run = useLatestAsync();

  const load = useCallback(async () => {
    setLoading(true);
    setErr(null);
    const res = await run(() => invoke<CredentialView[]>('credential_list', { gameCode: '' }), setList);
    if (res === 'stale') return;
    if (res === 'error') setErr('credential_list 命令没有返回数据。');
    setLoading(false);
  }, [run]);

  useEffect(() => {
    void load();
  }, [load]);

  const games = useMemo(() => {
    const s = new Set(list.map((c) => c.game_code));
    return [...s].sort();
  }, [list]);

  const shown = useMemo(
    () => (filter ? list.filter((c) => c.game_code === filter) : list),
    [list, filter],
  );

  // ── 新增 / 编辑保存 ──
  const save = async () => {
    const gc = draft.game_code.trim();
    const lb = draft.label.trim();
    const acc = draft.account.trim();
    const pw = draft.password;
    if (!gc) {
      toast.warn('请填写游戏代号（如 zsx / dfo）');
      return;
    }
    if (!/^[A-Za-z0-9_]+$/.test(gc)) {
      toast.warn('游戏代号只能包含字母、数字、下划线');
      return;
    }
    if (!acc) {
      toast.warn('账号不能为空');
      return;
    }
    if (!pw) {
      toast.warn('密码不能为空');
      return;
    }
    setBusy(-1);
    try {
      const saved = await invoke<CredentialView[]>('credential_save', {
        req: { game_code: gc, label: lb, account: acc, password: pw },
      });
      setList(saved);
      // ★ 编辑且改了唯一键（游戏 / 备注名）→ 旧行已成孤儿，删掉
      if (editingId !== null && origKey && (gc !== origKey.game_code || lb !== origKey.label)) {
        await invoke<CredentialView[]>('credential_delete', { id: editingId });
        setList(await invoke<CredentialView[]>('credential_list', { gameCode: '' }));
      }
      setDraft({ game_code: '', label: '', account: '', password: '' });
      setEditingId(null);
      setOrigKey(null);
      toast.ok(editingId !== null ? '凭证已更新' : '凭证已保存（已加密）');
    } catch (e) {
      toast.err(String(e));
    }
    setBusy(null);
  };

  const startEdit = async (c: CredentialView) => {
    try {
      const full = await invoke<CredentialReveal>('credential_reveal', { id: c.id });
      setDraft({ game_code: full.game_code, label: full.label, account: full.account, password: full.password });
      setEditingId(c.id);
      setOrigKey({ game_code: full.game_code, label: full.label });
      setRevealed((r) => ({ ...r, [c.id]: full }));
    } catch (e) {
      toast.err(String(e));
    }
  };

  const cancelEdit = () => {
    setDraft({ game_code: '', label: '', account: '', password: '' });
    setEditingId(null);
    setOrigKey(null);
  };

  const remove = async (id: number) => {
    const c = list.find((x) => x.id === id);
    if (!c) return;
    if (!confirm(`确定删除「${c.game_code} / ${c.label || '未命名'}」这条凭证吗？\n\n删除后不可恢复（没有备份）。`)) {
      return;
    }
    setBusy(id);
    try {
      const saved = await invoke<CredentialView[]>('credential_delete', { id });
      setList(saved);
      setRevealed((r) => {
        const n = { ...r };
        delete n[id];
        return n;
      });
      if (editingId === id) cancelEdit();
      toast.ok('已删除');
    } catch (e) {
      toast.err(String(e));
    }
    setBusy(null);
  };

  const toggleReveal = async (c: CredentialView) => {
    if (revealed[c.id]) {
      setRevealed((r) => {
        const n = { ...r };
        delete n[c.id];
        return n;
      });
      return;
    }
    setBusy(c.id);
    try {
      const full = await invoke<CredentialReveal>('credential_reveal', { id: c.id });
      setRevealed((r) => ({ ...r, [c.id]: full }));
    } catch (e) {
      toast.err(String(e));
    }
    setBusy(null);
  };

  const copyText = async (text: string, what: string) => {
    if (!text) return;
    try {
      await navigator.clipboard.writeText(text);
      toast.ok(`${what}已复制到剪贴板`);
    } catch {
      toast.err('复制失败：系统剪贴板不可用');
    }
  };

  return (
    <div className="cred-wrap">
      <SectionTitle
        sub="集中管理各游戏的账号密码，落库即加密（Windows DPAPI 密文），磁盘上无明文。"
      >
        加密账号凭证
      </SectionTitle>

      <Note kind="warn">
        ⚠ 凭证以 <b>密文</b> 存放在 <code>%LOCALAPPDATA%\BrickDeck\brickdeck.db</code>，
        由当前 Windows 用户账户密钥保护（DPAPI）。任何能读你磁盘的人若没有你的登录凭据也解不开。
        明文只在你点击「显示 / 复制」时短暂取回、用完即弃；不写日志、不进备份、不进 AI。
      </Note>

      {/* ── 新增 / 编辑表单 ── */}
      <Card pad={16} style={{ marginBottom: 14 }}>
        <div style={{ fontWeight: 600, marginBottom: 4 }}>
          {editingId !== null ? '编辑凭证' : '新增凭证'}
        </div>
        <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 12 }}>
          <div>
            <label style={fieldLabel}>游戏代号 *（如 zsx / dfo）</label>
            <input
              style={inputStyle}
              value={draft.game_code}
              placeholder="zsx"
              maxLength={16}
              onChange={(e) => setDraft((d) => ({ ...d, game_code: e.target.value }))}
            />
          </div>
          <div>
            <label style={fieldLabel}>备注名（便于区分，可留空）</label>
            <input
              style={inputStyle}
              value={draft.label}
              placeholder="大号-青云"
              maxLength={48}
              onChange={(e) => setDraft((d) => ({ ...d, label: e.target.value }))}
            />
          </div>
          <div>
            <label style={fieldLabel}>登录账号 *</label>
            <input
              style={inputStyle}
              value={draft.account}
              placeholder="登录账号"
              maxLength={128}
              onChange={(e) => setDraft((d) => ({ ...d, account: e.target.value }))}
              onKeyDown={(e) => { if (e.key === 'Enter') void save(); }}
            />
          </div>
          <div>
            <label style={fieldLabel}>密码 *</label>
            <input
              style={inputStyle}
              type="password"
              value={draft.password}
              placeholder={editingId !== null ? '留空则保持原密码' : '密码'}
              maxLength={256}
              onChange={(e) => setDraft((d) => ({ ...d, password: e.target.value }))}
              onKeyDown={(e) => { if (e.key === 'Enter') void save(); }}
            />
          </div>
        </div>
        <div style={{ marginTop: 12, display: 'flex', gap: 8 }}>
          <Btn kind="primary" disabled={busy === -1} onClick={() => void save()}>
            {editingId !== null ? '保存修改' : '保存（加密）'}
          </Btn>
          {editingId !== null && (
            <Btn kind="ghost" onClick={cancelEdit}>
              取消编辑
            </Btn>
          )}
        </div>
      </Card>

      {/* ── 列表 ── */}
      <div style={{ display: 'flex', alignItems: 'center', gap: 10, margin: '4px 0 12px' }}>
        <span style={{ fontSize: 13, opacity: 0.8 }}>共 {list.length} 条</span>
        {games.length > 0 && (
          <select
            value={filter}
            onChange={(e) => setFilter(e.target.value)}
            style={{ ...inputStyle, width: 'auto', padding: '6px 10px' }}
          >
            <option value="">全部游戏</option>
            {games.map((g) => (
              <option key={g} value={g}>
                {g}
              </option>
            ))}
          </select>
        )}
      </div>

      {loading && <div style={{ opacity: 0.6, padding: 16 }}>读取中…</div>}
      {!loading && err && <LoadFailed what="凭证列表" err={err} onRetry={() => void load()} />}
      {!loading && !err && shown.length === 0 && (
        <Empty
          icon="🔐"
          title="还没有任何凭证"
          desc="在上方表单填好游戏、账号、密码，点「保存（加密）」即可。表结构无槽位上限，想存多少组就存多少组。"
        />
      )}

      <div className="cred-grid">
        {shown.map((c) => {
          const full = revealed[c.id];
          return (
            <Card key={c.id} pad={14} style={{ marginBottom: 12 }}>
              <div style={{ display: 'flex', alignItems: 'center', gap: 8, marginBottom: 8 }}>
                <Tag color="#22D3EE">{c.game_code}</Tag>
                <b style={{ fontSize: 14 }}>{c.label || '未命名'}</b>
                {!c.has_password && <Tag color="#F59E0B">无密码</Tag>}
              </div>

              <div style={{ fontSize: 12, opacity: 0.7, marginBottom: 2 }}>账号</div>
              <div style={{ fontFamily: 'monospace', fontSize: 13, wordBreak: 'break-all' }}>
                {full ? full.account : c.account_masked || '—'}
              </div>

              <div style={{ fontSize: 12, opacity: 0.7, margin: '8px 0 2px' }}>密码</div>
              <div style={{ fontFamily: 'monospace', fontSize: 13, wordBreak: 'break-all' }}>
                {full ? full.password : c.password_masked || '—'}
              </div>

              <div style={{ display: 'flex', gap: 8, marginTop: 12, flexWrap: 'wrap' }}>
                <Btn kind="ghost" disabled={busy === c.id} onClick={() => void toggleReveal(c)} title="显示 / 隐藏明文">
                  {full ? '隐藏' : '显示'}
                </Btn>
                <Btn
                  kind="ghost"
                  disabled={!full}
                  onClick={() => void copyText(full?.account ?? '', '账号')}
                  title="复制账号"
                >
                  复制账号
                </Btn>
                <Btn
                  kind="ghost"
                  disabled={!full}
                  onClick={() => void copyText(full?.password ?? '', '密码')}
                  title="复制密码"
                >
                  复制密码
                </Btn>
                <Btn kind="ghost" disabled={busy === c.id} onClick={() => void startEdit(c)} title="编辑这条凭证">
                  编辑
                </Btn>
                <Btn kind="danger" disabled={busy === c.id} onClick={() => void remove(c.id)} title="删除这条凭证">
                  删除
                </Btn>
              </div>
            </Card>
          );
        })}
      </div>
    </div>
  );
}
