// v4.60.0 交易猫只读市场参考面板
//
// ★ 合规边界（与用户拍板）：
//   本面板是【只读第三方参考价】。行情只来自交易猫开放平台只读 API，
//   **绝不**写入「汇率到手」账本、**绝不**参与净收益到账计算、**绝不**做代买代卖/改价。
//   抓不到就如实说（未配凭证 / 未覆盖 / 调用失败），绝不编价写 0。
//
// ★ 诚实现实：交易猫开放只读行情只覆盖 Steam 饰品（appId=730），
//   国服 21 款网游（诛仙世界 / DNF / 冒险岛 …）在开放平台没有对应 appId，
//   覆盖清单全部如实标「未覆盖」并写明原因。用户若确有其可用 listing，
//   可自行在下方补一条 game_code→appId 映射，但本工具不做任何真实性担保。

import { useCallback, useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { Card, Empty, Note, SectionTitle, Tag } from '../../design/ui';
import { C, fmt } from '../../design/tokens';

interface JymItem {
  title: string;
  subtitle: string | null;
  market_hash: string | null;
  min_price: number | null;
  sale_count: number | null;
  image_url: string | null;
}

interface JymMarketView {
  game_code: string;
  status: string; // ok / no_credential / no_game_map / unavailable
  message: string;
  source: string;
  is_reference_only: boolean;
  app_id: string | null;
  items: JymItem[];
  as_of_ms: number;
}

interface JymCoverage {
  game_code: string;
  game_name: string;
  has_app_id: boolean;
  reason: string;
}

interface JymConfigStatus {
  has_credential: boolean;
  mapped_games: string[];
  coverage_total: number;
  coverage_covered: number;
}

const GAMES: { code: string; name: string }[] = [
  { code: 'zsx', name: '诛仙世界' },
  { code: 'dnf', name: 'DNF 地下城与勇士' },
  { code: 'ms', name: '冒险岛怀旧服' },
  { code: 'aion2', name: '永恒之塔2（国服）' },
  { code: 'poe2', name: '流放之路2' },
  { code: 'tli', name: '火炬之光：无限' },
  { code: 'mhxy', name: '梦幻西游 PC' },
  { code: 'wow', name: '魔兽世界' },
  { code: 'nh', name: '逆水寒' },
  { code: 'jx3', name: '剑网3' },
  { code: 'd4', name: '暗黑破坏神4' },
  { code: 'dhxy2', name: '大话西游2' },
  { code: 'tx3', name: '天下3' },
  { code: 'aion2g', name: '永恒之塔2（全球版）' },
  { code: 'msg', name: '冒险岛国际服(GMS)' },
  { code: 'mscw', name: '冒险岛经典世界(CW)' },
];

function statusTagColor(s: string): string {
  switch (s) {
    case 'ok':
      return C.green;
    case 'no_credential':
    case 'no_game_map':
      return C.dim;
    default:
      return C.red;
  }
}

export function JymMarketPanel() {
  const [coverage, setCoverage] = useState<JymCoverage[]>([]);
  const [cfg, setCfg] = useState<JymConfigStatus | null>(null);
  const [gameCode, setGameCode] = useState('zsx');
  const [view, setView] = useState<JymMarketView | null>(null);
  const [loading, setLoading] = useState(false);
  const [err, setErr] = useState('');

  // 手动补映射的表单态
  const [appId, setAppId] = useState('');
  const [method, setMethod] = useState('');
  const [note, setNote] = useState('');
  const [saving, setSaving] = useState(false);
  const [saveMsg, setSaveMsg] = useState('');

  const loadConfig = useCallback(async () => {
    try {
      setCoverage((await invoke<JymCoverage[]>('jym_coverage')) || []);
    } catch {
      /* 覆盖清单是静态数据，几乎不会失败 */
    }
    try {
      setCfg(await invoke<JymConfigStatus>('jym_config_status'));
    } catch {
      /* 配置状态拿不到不影响行情本体 */
    }
  }, []);

  useEffect(() => {
    void loadConfig();
  }, [loadConfig]);

  const query = useCallback(async () => {
    setLoading(true);
    setErr('');
    try {
      const v = await invoke<JymMarketView>('jym_market_reference', { gameCode });
      setView(v);
    } catch (e) {
      setErr(String(e));
    } finally {
      setLoading(false);
    }
  }, [gameCode]);

  const gameName = (code: string) => GAMES.find((g) => g.code === code)?.name ?? code;

  const saveMap = useCallback(async () => {
    setSaving(true);
    setSaveMsg('');
    try {
      await invoke('jym_set_game_map', {
        gameCode,
        appId: appId.trim(),
        method: method.trim(),
        note: note.trim(),
      });
      setSaveMsg('已保存映射（仅本地记录，真实性请自行核对）');
      await loadConfig();
    } catch (e) {
      setSaveMsg('保存失败：' + String(e));
    } finally {
      setSaving(false);
    }
  }, [gameCode, appId, method, note, loadConfig]);

  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: 8 }}>
      <SectionTitle>交易猫只读市场参考</SectionTitle>
      <Note>
        本面板只把交易猫开放平台的<strong>只读行情</strong>当作第三方参考价。它<strong>绝不</strong>写入
        「汇率到手」账本、<strong>绝不</strong>参与净收益到账计算、<strong>绝不</strong>做代买代卖或改价。
        抓不到就如实写明原因，绝不编价写 0。当前国服 21 款在开放平台无对应 appId，覆盖清单如实标「未覆盖」。
      </Note>

      {/* ── 配置状态 ── */}
      {cfg && (
        <Card>
          <div className="pr-hd" style={{ marginBottom: 6 }}>
            <span className="pr-hd-n">连接器状态</span>
            <Tag color={cfg.has_credential ? C.green : C.red}>
              {cfg.has_credential ? '已配凭证' : '未配凭证'}
            </Tag>
          </div>
          <div style={{ opacity: 0.8, fontSize: 13, lineHeight: 1.7 }}>
            交易猫凭证（app_key / app_secret）：
            {cfg.has_credential ? (
              <span style={{ color: C.green }}> 已配置</span>
            ) : (
              <span style={{ color: C.red }}>
                {' '}
                未配置 —— 在「🔐 账号凭证」新增 game_code=jym 的凭证后即可查询
              </span>
            )}
            <br />
            已手动补的映射：{cfg.mapped_games.length} 条
            {cfg.mapped_games.length > 0 && (
              <span style={{ opacity: 0.7 }}>（{cfg.mapped_games.map(gameName).join('、')}）</span>
            )}
            <br />
            覆盖情况：{cfg.coverage_covered} / {cfg.coverage_total} 款有 appId（默认全为「未覆盖」）
          </div>
        </Card>
      )}

      {/* ── 查询 ── */}
      <Card>
        <div style={{ display: 'flex', flexWrap: 'wrap', alignItems: 'center', gap: 10 }}>
          <label style={{ display: 'inline-flex', alignItems: 'center', gap: 4 }}>
            游戏
            <select
              value={gameCode}
              onChange={(e) => setGameCode(e.target.value)}
              style={{ padding: '2px 6px' }}
            >
              {GAMES.map((g) => (
                <option key={g.code} value={g.code}>
                  {g.name}
                </option>
              ))}
            </select>
          </label>
          <button
            style={{ cursor: 'pointer', padding: '2px 10px' }}
            onClick={() => void query()}
            disabled={loading}
          >
            {loading ? '查询中…' : '查询只读参考'}
          </button>
          <span style={{ marginLeft: 'auto', opacity: 0.7, fontSize: 12 }}>
            仅查公开只读行情，不写任何账本
          </span>
        </div>
        {err && <div style={{ marginTop: 6, color: C.red, fontSize: 12 }}>错误：{err}</div>}
      </Card>

      {/* ── 行情结果（含诚实分支）── */}
      {view && (
        <Card>
          <div className="pr-hd" style={{ marginBottom: 6 }}>
            <span className="pr-hd-n">
              {gameName(view.game_code)} 的参考行情
            </span>
            <Tag color={statusTagColor(view.status)}>{view.status}</Tag>
            {view.is_reference_only && <Tag color={C.dim}>仅供参考 · 不参与到账</Tag>}
          </div>

          {view.status !== 'ok' && (
            <Empty
              title={
                view.status === 'no_credential'
                  ? '还没配交易猫凭证'
                  : view.status === 'no_game_map'
                    ? '该游戏在交易猫无覆盖'
                    : '这次没取到行情'
              }
              desc={view.message}
            />
          )}

          {view.status === 'ok' &&
            (view.items.length === 0 ? (
              <Empty title="接口返回了，但这一页没有可展示的条目" desc={view.message} />
            ) : (
              <div style={{ display: 'flex', flexDirection: 'column', gap: 6 }}>
                {view.items.map((it, i) => (
                  <div
                    key={i}
                    style={{
                      display: 'flex',
                      flexWrap: 'wrap',
                      gap: 12,
                      alignItems: 'center',
                      padding: '6px 0',
                      borderBottom: '1px solid rgba(128,128,128,0.22)',
                    }}
                  >
                    {it.image_url && (
                      <img
                        src={it.image_url}
                        alt={it.title}
                        style={{ width: 36, height: 36, objectFit: 'cover', borderRadius: 4 }}
                        onError={(e) => ((e.currentTarget.style.display = 'none'))}
                      />
                    )}
                    <b style={{ minWidth: 120 }}>{it.title}</b>
                    {it.subtitle && <span style={{ opacity: 0.7 }}>{it.subtitle}</span>}
                    {it.market_hash && (
                      <Tag color={C.dim} title="Steam 饰品市场标识">
                        {it.market_hash}
                      </Tag>
                    )}
                    <span>
                      最低价：
                      <b style={{ color: C.red }}>¥{it.min_price == null ? '—' : fmt(it.min_price)}</b>
                    </span>
                    <span style={{ opacity: 0.75 }}>
                      销量：{it.sale_count == null ? '—' : fmt(it.sale_count)}
                    </span>
                  </div>
                ))}
                <div style={{ opacity: 0.65, fontSize: 12, marginTop: 4 }}>
                  {view.message}（来源 {view.source}
                  {view.app_id ? ` · appId=${view.app_id}` : ''}）
                </div>
              </div>
            ))}
        </Card>
      )}

      {/* ── 21 款覆盖清单（诚实）── */}
      {coverage.length > 0 && (
        <Card>
          <div className="pr-hd" style={{ marginBottom: 6 }}>
            <span className="pr-hd-n">21 款阵容在交易猫的覆盖</span>
            <Tag color={C.dim}>{coverage.length} 款</Tag>
          </div>
          <Note>
            有 appId = 开放平台能查到对应只读行情；无 appId = 平台不收录该作（多为国服网游），
            逐款写明原因。本工具不冒充、不编造。
          </Note>
          {coverage.map((l) => (
            <div
              key={l.game_code}
              style={{
                display: 'flex',
                flexWrap: 'wrap',
                gap: 10,
                alignItems: 'center',
                padding: '4px 0',
                borderBottom: '1px solid rgba(128,128,128,0.18)',
              }}
            >
              <b style={{ minWidth: 150 }}>{l.game_name}</b>
              {l.has_app_id ? (
                <Tag color={C.green}>有 appId</Tag>
              ) : (
                <>
                  <Tag color={C.dim}>未覆盖</Tag>
                  <span style={{ opacity: 0.7, flex: 1, minWidth: 240 }}>{l.reason}</span>
                </>
              )}
            </div>
          ))}
        </Card>
      )}

      {/* ── 手动补映射（仅当用户在交易猫找到可用 listing 时）── */}
      <Card>
        <div className="pr-hd" style={{ marginBottom: 6 }}>
          <span className="pr-hd-n">手动补游戏映射（可选）</span>
        </div>
        <Note>
          如果你在交易猫开放平台确实找到了某游戏的可用只读 listing，可在这里记下
          game_code → appId → method。本工具不做真实性担保，映射仅用于发起只读查询。
        </Note>
        <div style={{ display: 'flex', flexWrap: 'wrap', alignItems: 'center', gap: 8, marginTop: 4 }}>
          <span style={{ opacity: 0.7 }}>{gameName(gameCode)}</span>
          <input
            placeholder="appId"
            value={appId}
            onChange={(e) => setAppId(e.target.value)}
            style={{ width: 120, padding: '2px 6px' }}
          />
          <input
            placeholder="method（可选，留空用默认）"
            value={method}
            onChange={(e) => setMethod(e.target.value)}
            style={{ width: 220, padding: '2px 6px' }}
          />
          <input
            placeholder="备注（可选）"
            value={note}
            onChange={(e) => setNote(e.target.value)}
            style={{ width: 160, padding: '2px 6px' }}
          />
          <button
            style={{ cursor: 'pointer', padding: '2px 10px' }}
            onClick={() => void saveMap()}
            disabled={saving || !appId.trim()}
          >
            {saving ? '保存中…' : '保存映射'}
          </button>
        </div>
        {saveMsg && <div style={{ marginTop: 6, fontSize: 12, color: saveMsg.includes('失败') ? C.red : C.green }}>{saveMsg}</div>}
      </Card>
    </div>
  );
}
