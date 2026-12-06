// T-CORE-13 更新弹窗
//
// ★ 行为：
//   全新安装 → 弹「欢迎 + 当前版本功能总览」
//   版本升级 → 弹「两个版本之间的全部更新」
//   同版本   → 不弹
//   每个版本只弹一次（看过写入 changelog_seen）

import { useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
// ★ v4.63.0 T-UI-20：分组逻辑抽到 updateGrouping.ts（可被单测直接调用）。
//   原先只在 UpdateDialog 内部按 7 个已知 category 遍历，词表外的条目会被静默丢弃。
import { groupEntries, type Entry } from './updateGrouping';

interface Notice {
  kind: string; version: string; channel: string; codename: string | null;
  released_at: number; summary: string; upgrade_note: string | null;
  is_major: boolean; entries: Entry[]; skipped_versions: string[];
}

export function UpdateDialog({ onClose }: { onClose: () => void }) {
  const [n, setN] = useState<Notice | null>(null);
  const [loading, setLoading] = useState(true);

  useEffect(() => {
    (async () => {
      try {
        const r = await invoke<Notice | null>('check_update_notice');
        setN(r);
        if (!r) onClose();
      } catch (e) {
        // 更新通知属于**后台自动检查**：离线或服务端不可用时应静默关掉弹窗。
        //   这里故意不弹 toast，否则每次开软件都可能被一条「检查更新失败」打扰。
        console.error(e);
        onClose();
      } finally { setLoading(false); }
    })();
  }, []);

  const close = async () => {
    if (n) {
      try { await invoke('mark_update_seen', { version: n.version }); }
      catch (e) {
        // 「已读」没记上只是下次还会再弹一次，不影响使用 —— 不为它打断关闭流程
        console.error(e);
      }
    }
    onClose();
  };

  if (loading) return null;
  if (!n) return null;

  // ★ 已知 7 类按语义顺序在前；词表外的分类中性兜底追加在后，一条都不丢
  const grouped = groupEntries(n.entries);

  return (
    <div className="ud-mask">
      <div className="ud">
        <div className="ud-hd">
          <div className="ud-logo">◈</div>
          <div className="ud-titles">
            <div className="ud-title">
              {n.kind === 'fresh' ? '欢迎使用 BrickDeck' : `已更新到 v${n.version}`}
              <span className={`ud-ver ${n.is_major ? 'major' : ''}`}>
                v{n.version} · {n.channel}
              </span>
            </div>
            <div className="ud-codename">
              {n.codename ? `「${n.codename}」 ` : ''}{n.summary}
            </div>
          </div>
        </div>

        {n.kind === 'upgraded' && n.skipped_versions.length > 1 && (
          <div className="ud-skip">
            本次跨越 {n.skipped_versions.length} 个版本：
            {n.skipped_versions.join(' → ')}
          </div>
        )}

        {n.upgrade_note && (
          <div className="ud-note">
            <b>升级注意</b> · {n.upgrade_note}
          </div>
        )}

        <div className="ud-body">
          {grouped.map(g => (
            <div key={g.cat} className="ud-group">
              <div className="ud-gh">
                <span className={`bd ${g.css}`}>
                  {g.icon} {g.label}
                </span>
              </div>
              {g.items.map((e, i) => (
                <div key={i} className="ud-item">
                  <div className="ud-it">
                    {n.skipped_versions.length > 1 && (
                      <span className="ud-iv">v{e.version}</span>
                    )}
                    <span className="ud-iname">{e.title}</span>
                    {e.module && <span className="bd bd-gray">{e.module}</span>}
                  </div>
                  {e.detail && <div className="ud-idetail">{e.detail}</div>}
                </div>
              ))}
            </div>
          ))}
        </div>

        <div className="ud-foot">
          <span className="ud-hint">此说明每个版本只显示一次</span>
          <button className="ud-btn" onClick={close}>开始使用</button>
        </div>
      </div>
    </div>
  );
}
