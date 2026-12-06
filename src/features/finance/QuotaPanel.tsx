// DNF 非等价交易额度计算器
//
// ★ 为什么单独做一页：
//   DNF 官方对「非等价交易」按账号最高名望给每月额度，超限会触发收益制裁。
//   这是**确定性规则**——不管账号规模多大、历史有没有被封，超额就是超额。
//   用户 80 个角色里名望最高的那个决定了整账号的额度档位。
//
// ⚠️ 本页只做「按官方口径算给你看」，不提供任何规避建议。
//
// ★ 2026-09-18 定性修正：
//   此前注释写"DNF 是七款游戏里风险最高的一款（critical）"，
//   那是基于"多账号=单设备多开"的**默认假设**。
//   用户实际已搬砖 6~7 年零处罚，说明其行为特征未触发官方画像模型。
//   规模不是判罚依据，行为才是。故本页定位从"风险告警"改为"额度管理"。
//   额度规则本身不变，仍须严格按官方口径计算。

import { useState } from 'react';
import { invoke } from '@tauri-apps/api/core';

interface QuotaStatus {
  highest_fame: number;
  monthly_quota: number;
  used: number;
  remaining: number;
  usage_rate: number;
  alert_level: string;
  effective_from: string;
  source_url: string;
}

const LEVEL: Record<string, { cls: string; text: string; tip: string }> = {
  none:     { cls: 'bd-ok',   text: '安全', tip: '额度充足，正常使用。' },
  warn:     { cls: 'bd-warn', text: '注意', tip: '已用 80%。接近额度，留意后续交易。' },
  high:     { cls: 'bd-warn', text: '警告', tip: '已用 90%。继续交易可能触发制裁。' },
  critical: { cls: 'bd-red',  text: '严重', tip: '已用 95% 以上。强烈建议本月停止相关交易。' },
};

/**
 * ★ v4.44.0：还没输入 / 还没算出来时的状态。
 *
 * 旧版是 `const lv = r ? (LEVEL[r.alert_level] ?? LEVEL.none) : LEVEL.none;`
 * —— `r` 为 null（**一次都没算过**）时直接取 `LEVEL.none` = 绿色「安全」。
 * 页面上于是挂着一条"额度充足，正常使用"，实际是**连名望都没填**。
 *
 * 这比未知状态兜底更隐蔽：`?? LEVEL.none` 只在 `r` 存在时才可能兜底，
 * 而 `r === null` 那条路是**每次打开页面都走**的（§8.12 第三种形态）。
 */
const NOT_COMPUTED = { cls: 'bd-gray', text: '未计算', tip: '填入名望与已用金币后点「计算」，这里才会给出额度档位。' };

const yi = (n: number) => (n / 1e8).toFixed(2);

export function QuotaPanel() {
  const [fame, setFame] = useState('');
  const [used, setUsed] = useState('');
  const [r, setR] = useState<QuotaStatus | null>(null);
  const [err, setErr] = useState<string | null>(null);

  const calc = async () => {
    const f = Number(fame);
    const u = Number(used);
    if (!Number.isFinite(f) || !Number.isFinite(u)) {
      setErr('请输入有效数字');
      return;
    }
    setErr(null);
    try {
      setR(await invoke<QuotaStatus>('dnf_quota_status', { highestFame: f, used: u }));
    } catch (e) { setErr(String(e)); }
  };

  /* ★ v4.44.0：没算过 → 显示「未计算」，不许显示绿色「安全」；
     算过了但等级认不出 → 兜底到「未计算」也不许兜底到「安全」。 */
  const lv = r ? (LEVEL[r.alert_level] ?? NOT_COMPUTED) : NOT_COMPUTED;

  return (
    <div className="hb">
      <div className="hb-bar">
        <div className="hb-sum">
          按官方口径计算非等价交易额度
        </div>
      </div>

      <div className="tb-panel">
        <div className="tb-row">
          <label className="tb-field">
            最高名望角色
            <input
              className="tb-in"
              style={{ width: 130 }}
              placeholder="如 33249"
              value={fame}
              onChange={(e) => setFame(e.target.value)}
            />
          </label>
          <label className="tb-field">
            本月已用（金币）
            <input
              className="tb-in"
              style={{ width: 160 }}
              placeholder="如 300000000"
              value={used}
              onChange={(e) => setUsed(e.target.value)}
            />
          </label>
          <button className="tb-btn primary" onClick={calc}>计算</button>
        </div>
        <div className="tb-hint">
          名望取你<b>所有角色里最高的那个</b>——它决定整账号的额度档位。
        </div>
      </div>

      {err && <div className="tb-err">{err}</div>}

      {r && (
        <div className="hb-grid">
          <div className={`hb-card ${r.alert_level === 'critical' ? 'critical' : r.alert_level}`}>
            <div className="hb-hd">
              <span className="hb-g">DNF</span>
              <span className="hb-n">额度状态</span>
              <span className={`bd ${lv.cls}`}>{lv.text}</span>
            </div>

            <div className="hb-metrics">
              <div className="hb-m">
                <span className="hb-mv">{yi(r.monthly_quota)}亿</span>
                <span className="hb-ml">月额度</span>
              </div>
              <div className="hb-m">
                <span className="hb-mv">{yi(r.used)}亿</span>
                <span className="hb-ml">已用</span>
              </div>
              <div className="hb-m">
                <span className="hb-mv">{yi(r.remaining)}亿</span>
                <span className="hb-ml">剩余</span>
              </div>
              <div className="hb-m">
                <span className="hb-mv">{(r.usage_rate * 100).toFixed(0)}%</span>
                <span className="hb-ml">使用率</span>
              </div>
            </div>

            <div className="hb-quota">
              <div className="hb-qbar">
                <div
                  className="hb-qfill"
                  style={{ width: `${Math.min(100, r.usage_rate * 100).toFixed(0)}%` }}
                />
              </div>
            </div>

            <div className="hb-why" style={{ marginTop: 8 }}>{lv.tip}</div>

            <div className="hb-src">
              生效自 {r.effective_from}
              {r.source_url && (
                <>
                  {' · '}
                  <a href={r.source_url} target="_blank" rel="noreferrer">官方出处</a>
                </>
              )}
            </div>
          </div>
        </div>
      )}

      <div className="tb-hint" style={{ marginTop: 12 }}>
        ⚠️ 额度档位与规则会随版本调整，请以游戏内与官网最新公告为准。
        本页仅按已录入的官方口径计算，<b>不构成任何规避建议</b>。
        额度是确定性规则，与实际收益核算相关，请如实记录。
      </div>
    </div>
  );
}
