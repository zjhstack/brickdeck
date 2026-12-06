// 技能库
//
// ★ 分层设计（红线 R5：业务计算不依赖任何外部 AI 服务）
//
//   第一层  本地规则技能（本页主体）
//           纯本地计算、离线可用、结果确定可复现。
//           断网、没有任何外部服务时，这一层照常工作。
//
//   第二层  MCP 对接（可选）
//           把 BrickDeck 数据以开放协议暴露给 Cursor / Claude 等外部 AI。
//           见 skills/mcp-server/brickdeck_mcp.py
//
// ⚠️ 本页不发起任何网络请求；MCP 服务由外部客户端自行启动。

import { useCallback, useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';

interface Skill {
  skill_id: string;
  name: string;
  description: string | null;
  metric: string;
  op: string;
  value: number;
  severity: string;
  advice: string | null;
  enabled: boolean;
  origin: string;
}

interface Hit {
  skill_id: string;
  name: string;
  severity: string;
  metric: string;
  actual: number | null;
  threshold: number;
  advice: string;
}

const METRIC_LABEL: Record<string, string> = {
  real_hourly_cents: '真实时薪（分/时）',
  today_revenue_cents: '今日收益（分）',
  today_cost_cents: '今日成本（分）',
  today_minutes: '今日活跃分钟',
  today_tasks: '今日完成任务数',
  stale_count: '待核实数据条数',
  outlier_count: '待复核异常值条数',
  character_count: '角色总数',
  // ── v4.7.0 新增指标 ──
  banned_accounts: '封禁账号数',
  warn_accounts: '异常标记账号数',
  active_accounts: '在用账号数',
  template_count: '任务模板条数',
  rate_samples: '汇率样本条数',
  events_soon: '7 天内到期事件数',
  pending_suggestions: '待处理建议条数',
  completions_today: '今日完成记录条数',
};

interface Sugg {
  id: number;
  source: string;
  title: string;
  detail: string | null;
  status: string;
  confidence: string | null;
  created_at: number;
}

const OP_LABEL: Record<string, string> = {
  lt: '低于', gt: '高于', lte: '不高于', gte: '不低于', eq: '等于',
};

const SEV: Record<string, { cls: string; text: string }> = {
  critical: { cls: 'bd-red', text: '严重' },
  warn: { cls: 'bd-warn', text: '注意' },
  info: { cls: 'bd-gray', text: '提示' },
};

function todayStr(): string {
  const d = new Date();
  return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, '0')}-${String(d.getDate()).padStart(2, '0')}`;
}

export function SkillPanel() {
  const [tab, setTab] = useState<'run' | 'manage' | 'sug' | 'mcp'>('run');
  const [skills, setSkills] = useState<Skill[]>([]);
  const [hits, setHits] = useState<Hit[]>([]);
  const [suggs, setSuggs] = useState<Sugg[]>([]);
  const [loading, setLoading] = useState(true);
  const [err, setErr] = useState<string | null>(null);
  const [msg, setMsg] = useState<string | null>(null);

  // 新增/编辑
  const [adding, setAdding] = useState(false);
  const [fId, setFId] = useState('');
  const [fName, setFName] = useState('');
  const [fMetric, setFMetric] = useState('real_hourly_cents');
  const [fOp, setFOp] = useState('lt');
  const [fValue, setFValue] = useState('');
  const [fSev, setFSev] = useState('warn');
  const [fAdvice, setFAdvice] = useState('');

  // 导入导出
  const [jsonText, setJsonText] = useState('');

  const load = useCallback(async () => {
    setLoading(true);
    try {
      const t = todayStr();
      const [s, h] = await Promise.all([
        invoke<Skill[]>('list_skills'),
        invoke<Hit[]>('run_skills', { today: t }),
      ]);
      setSkills(s); setHits(h);
      // 建议闭环：先把当前命中的规则转成待处理建议（幂等），再列出
      await invoke('sync_suggestions', { today: t });
      setSuggs(await invoke<Sugg[]>('list_suggestions'));
    } catch (e) { setErr(String(e)); }
    finally { setLoading(false); }
  }, []);

  useEffect(() => { load(); }, [load]);

  const toggle = async (id: string, on: boolean) => {
    try {
      await invoke('set_skill_enabled', { skillId: id, enabled: !on });
      load();
    } catch (e) { setErr(String(e)); }
  };

  const remove = async (id: string) => {
    try { await invoke('delete_skill', { skillId: id }); load(); }
    catch (e) { setErr(String(e)); }
  };

  const add = async () => {
    if (!fId.trim() || !fName.trim()) { setMsg('技能 ID 与名称必填'); return; }
    try {
      await invoke('upsert_skill', {
        req: {
          skill_id: fId.trim(), name: fName.trim(), description: null,
          metric: fMetric, op: fOp, value: Number(fValue) || 0,
          severity: fSev, advice: fAdvice || null, enabled: true,
        },
      });
      setAdding(false);
      setFId(''); setFName(''); setFValue(''); setFAdvice('');
      setMsg('已保存');
      load();
    } catch (e) { setMsg(`保存失败：${e}`); }
  };

  const doImport = async () => {
    if (!jsonText.trim()) return;
    try {
      const n = await invoke<number>('import_skills_cmd', { json: jsonText });
      setMsg(`导入成功：${n} 个技能`);
      setJsonText('');
      load();
    } catch (e) { setMsg(`导入失败：${e}`); }
  };

  const doExport = async () => {
    try {
      const t = await invoke<string>('export_skills_cmd');
      setJsonText(t);
      setMsg('已导出到下方文本框，可复制分享');
    } catch (e) { setMsg(`导出失败：${e}`); }
  };


  if (loading) return <div className="tb-loading" role="status">加载中…</div>;

  return (
    <div className="hb">
      <div className="af-tabs">
        <button className={tab === 'run' ? 'af-t on' : 'af-t'} onClick={() => setTab('run')}>
          命中结果（{hits.length}）
        </button>
        <button className={tab === 'manage' ? 'af-t on' : 'af-t'} onClick={() => setTab('manage')}>
          技能管理（{skills.length}）
        </button>
        <button className={tab === 'sug' ? 'af-t on' : 'af-t'} onClick={() => setTab('sug')}>
          建议（{suggs.filter((x) => x.status === 'pending').length}）
        </button>
        <button className={tab === 'mcp' ? 'af-t on' : 'af-t'} onClick={() => setTab('mcp')}>
          MCP 对接
        </button>
      </div>

      {err && <div className="tb-err">出错了：{err}</div>}
      {msg && <div className="imp-done">{msg}</div>}

      {tab === 'run' && (
        <>
          <div className="af-warn">
            <b>本地规则，离线可用</b> · 不联网、不花钱、结果可复现 ·
            断网时这一层照常工作
          </div>
          {hits.length === 0 ? (
            <div className="tb-empty">
              <div className="tb-empty-icon">✓</div>
              <div className="tb-empty-title">没有触发任何提醒</div>
              <div className="tb-empty-desc">
                规则会根据你的数据实时判断。数据不足时会跳过而不是误报——
                比如没记录时长就算不出时薪。
              </div>
            </div>
          ) : (
            <div className="hb-grid">
              {hits.map((h) => {
                const s = SEV[h.severity] ?? SEV.info;
                return (
                  <div key={h.skill_id} className={`hb-card ${h.severity}`}>
                    <div className="hb-hd">
                      <span className="hb-n">{h.name}</span>
                      <span className={`bd ${s.cls}`}>{s.text}</span>
                    </div>
                    <div className="hb-metrics">
                      <div className="hb-m">
                        <span className="hb-mv">
                          {h.actual !== null ? fmtMetric(h.metric, h.actual) : '—'}
                        </span>
                        <span className="hb-ml">当前值</span>
                      </div>
                      <div className="hb-m">
                        <span className="hb-mv">{fmtMetric(h.metric, h.threshold)}</span>
                        <span className="hb-ml">你设的门槛</span>
                      </div>
                    </div>
                    <div className="hb-why">{h.advice}</div>
                    <div className="hb-src">
                      指标：{METRIC_LABEL[h.metric] ?? h.metric}
                    </div>
                  </div>
                );
              })}
            </div>
          )}
        </>
      )}

      {/* ★ v4.7.0：建议闭环 —— 规则产出建议，用户逐条拍板，系统绝不自动执行 */}
      {tab === 'sug' && (
        <>
          <div className="af-warn">
            <b>建议只作参考，采纳与否由你决定。</b> 目前全部由本地规则产出（离线可用）；
            采纳或忽略只会记录你的决定，<b>不会自动替你执行任何动作</b>。
          </div>
          {suggs.length === 0 ? (
            <div className="tb-empty">
              <div className="tb-empty-icon">✓</div>
              <div className="tb-empty-title">还没有建议</div>
              <div className="tb-empty-desc">
                规则命中后会自动生成待处理建议。当前没有命中任何规则，也就没有建议。
              </div>
            </div>
          ) : (
            <div className="hb-grid">
              {suggs.map((s) => {
                const pending = s.status === 'pending';
                return (
                  <div key={s.id} className="hb-card" style={{ opacity: pending ? 1 : 0.6 }}>
                    <div className="pr-hd">
                      <span className="pr-hd-n">{s.title}</span>
                      <span className={pending ? 'bd-warn' : 'bd-gray'}>
                        {pending ? '待处理' : s.status === 'accepted' ? '已采纳' : '已忽略'}
                      </span>
                    </div>
                    {s.detail && <div className="hb-why">{s.detail}</div>}
                    <div className="qa-foot" style={{ marginTop: 6 }}>
                      来源：{s.source === 'rule' ? '本地规则' : 'AI'}
                    </div>
                    {pending && (
                      <div className="hb-bar" style={{ marginTop: 6 }}>
                        <button
                          className="af-t"
                          onClick={async () => {
                            try {
                              await invoke('resolve_suggestion', { id: s.id, status: 'accepted' });
                              load();
                            } catch (e) { setErr(String(e)); }
                          }}
                        >
                          采纳
                        </button>
                        <button
                          className="af-t"
                          onClick={async () => {
                            try {
                              await invoke('resolve_suggestion', { id: s.id, status: 'rejected' });
                              load();
                            } catch (e) { setErr(String(e)); }
                          }}
                        >
                          忽略
                        </button>
                      </div>
                    )}
                  </div>
                );
              })}
            </div>
          )}
        </>
      )}

      {tab === 'manage' && (
        <>
          <div className="hb-bar">
            <div className="hb-sum">
              共 <b>{skills.length}</b> 个技能
              <span className="hb-a">内置技能不可删除，只能停用</span>
            </div>
            <div className="hb-filters">
              <button className="hb-f" onClick={() => setAdding(true)}>+ 新增技能</button>
              <button className="hb-f" onClick={doExport}>导出 JSON</button>
            </div>
          </div>

          {adding && (
            <div className="tb-panel">
              <div className="tb-row">
                <label className="tb-field">
                  技能 ID（英文）
                  <input className="tb-in" style={{ width: 130 }} placeholder="my_rule"
                    value={fId} onChange={(e) => setFId(e.target.value)} />
                </label>
                <label className="tb-field">
                  名称
                  <input className="tb-in" style={{ width: 150 }} placeholder="我的规则"
                    value={fName} onChange={(e) => setFName(e.target.value)} />
                </label>
              </div>
              <div className="tb-row" style={{ marginTop: 8 }}>
                <label className="tb-field">
                  监控指标
                  <select className="tb-in" value={fMetric}
                    onChange={(e) => setFMetric(e.target.value)}>
                    {Object.entries(METRIC_LABEL).map(([k, v]) => (
                      <option key={k} value={k}>{v}</option>
                    ))}
                  </select>
                </label>
                <label className="tb-field">
                  条件
                  <select className="tb-in" value={fOp} onChange={(e) => setFOp(e.target.value)}>
                    {Object.entries(OP_LABEL).map(([k, v]) => (
                      <option key={k} value={k}>{v}</option>
                    ))}
                  </select>
                </label>
                <label className="tb-field">
                  门槛值
                  <input className="tb-in" style={{ width: 110 }} placeholder="1500"
                    value={fValue} onChange={(e) => setFValue(e.target.value)} />
                </label>
                <label className="tb-field">
                  级别
                  <select className="tb-in" value={fSev} onChange={(e) => setFSev(e.target.value)}>
                    <option value="info">提示</option>
                    <option value="warn">注意</option>
                    <option value="critical">严重</option>
                  </select>
                </label>
              </div>
              <textarea className="tb-textarea" rows={2} style={{ marginTop: 8 }}
                placeholder="命中时的建议（可选）"
                value={fAdvice} onChange={(e) => setFAdvice(e.target.value)} />
              <div className="tb-row" style={{ marginTop: 8 }}>
                <button className="tb-btn primary" onClick={add}>保存</button>
                <button className="tb-btn" onClick={() => setAdding(false)}>取消</button>
              </div>
            </div>
          )}

          <div className="af-list">
            {skills.map((s) => (
              <div key={s.skill_id} className={`af-card ${s.enabled ? '' : 'off'}`}>
                <div className="af-hd">
                  <span className="af-sname">{s.name}</span>
                  <span className="bd bd-gray">{s.skill_id}</span>
                  <span className={s.origin === 'builtin' ? 'bd bd-ok' : 'bd bd-gray'}>
                    {s.origin === 'builtin' ? '内置'
                      : s.origin === 'community' ? '社区' : '自定义'}
                  </span>
                  <span className={`bd ${(SEV[s.severity] ?? SEV.info).cls}`}>
                    {(SEV[s.severity] ?? SEV.info).text}
                  </span>
                </div>
                <div className="af-note">
                  当 {METRIC_LABEL[s.metric] ?? s.metric} {OP_LABEL[s.op] ?? s.op} {s.value} 时提醒
                </div>
                {s.description && <div className="af-note">{s.description}</div>}
                <div className="af-times">
                  <button className="af-btn sm" onClick={() => toggle(s.skill_id, s.enabled)}>
                    {s.enabled ? '停用' : '启用'}
                  </button>
                  {s.origin !== 'builtin' && (
                    <button className="af-btn ghost sm" onClick={() => remove(s.skill_id)}>删除</button>
                  )}
                </div>
              </div>
            ))}
          </div>

          <div className="tb-panel" style={{ marginTop: 12 }}>
            <div className="tb-hint" style={{ marginBottom: 8 }}>
              社区技能分享：把别人给的 JSON 粘进来导入，或导出自己的分享出去。
              导入前会校验指标与比较符，不认识的直接拒绝。
            </div>
            <div className="tb-row">
              <button className="tb-btn primary" onClick={doImport}
                disabled={!jsonText.trim()}>导入粘贴内容</button>
              <button className="tb-btn" onClick={doExport}>导出为 JSON</button>
            </div>
            <textarea className="tb-textarea" rows={8} style={{ marginTop: 8 }}
              placeholder={'[\n  {\n    "id": "my_rule",\n    "name": "我的规则",\n    "metric": "real_hourly_cents",\n    "op": "lt",\n    "value": 1500,\n    "severity": "warn"\n  }\n]'}
              value={jsonText} onChange={(e) => setJsonText(e.target.value)} />
          </div>
        </>
      )}

      {tab === 'mcp' && (
        <>
          <div className="af-card">
            <div className="af-hd">
              <span className="af-sname">MCP 对接（推荐）</span>
              <span className="bd bd-ok">只读</span>
            </div>
            <div className="af-note">
              用开放协议把 BrickDeck 数据暴露给 Cursor / Claude Desktop 等外部 AI，
              让它们直接读你的数据来回答问题。<b>只暴露查询，不含任何操作能力。</b>
            </div>
            <div className="af-note">
              服务端：<code className="tb-code">skills/mcp-server/brickdeck_mcp.py</code>
            </div>
            <div className="af-note">
              配置示例（Cursor 的 <code className="tb-code">~/.cursor/mcp.json</code>）：
            </div>
            <pre className="af-code">{`{
  "mcpServers": {
    "brickdeck": {
      "command": "python",
      "args": [
        "D:/KF/BrickDeck/skills/mcp-server/brickdeck_mcp.py",
        "--db", "%LOCALAPPDATA%/BrickDeck/brickdeck.db"
      ]
    }
  }
}`}</pre>
            <div className="af-note">
              ⚠️ 请确认那个 Python 脚本里只有查询类工具。
              如果发现任何输入模拟、进程注入相关工具，那不是官方版本。
            </div>
          </div>

          <div className="tb-hint" style={{ marginTop: 10 }}>
            MCP 是开放协议（规范 CC BY 4.0，SDK Apache-2.0），
            生态里的开源服务器可直接对接。使用第三方技能时请自行确认其许可与安全性。
          </div>
        </>
      )}
    </div>
  );
}

function fmtMetric(metric: string, v: number): string {
  if (metric.includes('cents') && metric.includes('hourly')) {
    return `${(v / 100).toFixed(1)} 元/时`;
  }
  if (metric.includes('cents')) return `${(v / 100).toFixed(2)} 元`;
  if (metric === 'today_minutes') return `${v} 分钟`;
  return String(v);
}
