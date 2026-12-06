// 快捷键帮助（? 键）—— 让人知道有快捷键这回事
//
// ★ 为什么需要：
//   Ctrl+K / Ctrl+Q 做完了，但没人告诉你就等于不存在。
//   工具类软件的快捷键 discoverability 是个真问题。
//
// ★ v4.2.0 重做（两个实测问题）：
//
//   1. **全局热键一个都没列。** 本页原来只列了 Ctrl+K / Ctrl+Q / `/` / `?` / Esc，
//      即那五个**只在应用窗口里生效**的键。而 `hotkeys` 表里那五个
//      （默认 F1 开始计时 / F2 结束计时 / F3 快速记一笔 / F4 切换浮窗 /
//        Ctrl+Shift+Q 紧急停止，见 `0008_hotkey_overlay.sql` 种子）
//      —— 它们才是**能穿透到游戏前台**、真正省事的（一边打一边记，不用切回来）。
//      用户看不到它们，等于白做。
//
//   2. **窗口内快捷键的表是第二份。** 判定写在 `App.tsx` 的一串 if 里，
//      展示写在本文件的一个数组里 —— 改一处忘一处必然漂移。
//      已合并为 `design/hotkeys.ts::WINDOW_SHORTCUTS` 一份。
//
//   现在本页由**两个真源**拼成，都不是本文件自己写的：
//     · 窗口内行为 → `WINDOW_SHORTCUTS`（与 App 的判定同源）
//     · 全局热键   → `list_hotkeys` **动态读表**，
//                    所以你在设置里改成什么，这里就显示什么。

import { useEffect, useState } from 'react';
import { Modal } from './ui';
import { WINDOW_SHORTCUTS, loadHotkeys, type HotkeyRow } from './hotkeys';

/** 帮助页里再列几条与快捷键无关、但属于"降低使用门槛"的操作提示 */
const EXTRA: { keys: string[]; desc: string; grp: string }[] = [
  { grp: '命令面板内', keys: ['↑', '↓'], desc: '上下选择' },
  { grp: '命令面板内', keys: ['Enter'], desc: '跳转 / 执行' },
  { grp: '录入', keys: ['Enter'], desc: '连续录入模式下：保存并跳回名字框' },
  // ★ v4.118.0：侧栏新增的三个能力，不写在这里就等于没有（用户不会自己发现）
  { grp: '侧栏导航', keys: ['输入'], desc: '搜索框：空格分词，多个词同时命中才留下（如「任务 模板」）' },
  { grp: '侧栏导航', keys: ['Enter'], desc: '搜索框里回车 = 跳第一个命中项' },
  { grp: '侧栏导航', keys: ['Esc'], desc: '清空搜索词' },
  { grp: '侧栏导航', keys: ['点击分组'], desc: '折叠/展开该分组（▸ 收起 ▾ 展开，状态会记住）' },
  { grp: '侧栏导航', keys: ['最近'], desc: '顶部「最近」组自动记住你最近去过的 6 个页签' },
];

export function ShortcutHelp({ onClose }: { onClose: () => void }) {
  // ★ 全局热键**动态读表**：读不到时保持空数组 + 显式说明，
  //   不退回一份写死的默认键 —— 那样用户会照着一个可能已被改掉的键去按。
  //   `loadHotkeys()` 用 **null** 表示"取不到"，与"表里没有"区分开。
  const [globals, setGlobals] = useState<HotkeyRow[]>([]);
  const [gErr, setGErr] = useState<string | null>(null);

  useEffect(() => {
    void (async () => {
      const rows = await loadHotkeys();
      if (rows === null) { setGErr('读不到热键表'); setGlobals([]); return; }
      setGlobals(rows.filter((r) => r.enabled && r.combo));
      setGErr(null);
    })();
  }, []);

  // 窗口内快捷键（与 App 的判定同源）
  const winRows = WINDOW_SHORTCUTS.map((s) => ({
    keys: s.keys,
    desc: s.desc,
    grp: s.grp,
  }));

  const groups: { grp: string; rows: { keys: string[]; desc: string }[] }[] = [
    { grp: '窗口内', rows: winRows },
    { grp: '全局热键（可在「设置 · 热键」里改）', rows: [] },
    ...EXTRA.reduce<{ grp: string; rows: { keys: string[]; desc: string }[] }[]>((acc, r) => {
      const last = acc[acc.length - 1];
      if (last && last.grp === r.grp) last.rows.push({ keys: r.keys, desc: r.desc });
      else acc.push({ grp: r.grp, rows: [{ keys: r.keys, desc: r.desc }] });
      return acc;
    }, []),
  ];

  return (
    <Modal title="快捷键" onClose={onClose} width={520} footer={null}>
      <div className="sh">
        {groups.map((g) => (
          <div key={g.grp}>
            <div className="sh-g">{g.grp}</div>

            {/* 全局热键这一节的内容来自数据库，见上 */}
            {g.grp.startsWith('全局热键') && (
              gErr ? (
                <div className="sh-note" role="alert">
                  读不到热键表（{gErr}）—— 这是<b>取不到</b>，不是「没有热键」。
                  可去「设置」页确认热键是否已配置。
                </div>
              ) : globals.length === 0 ? (
                <div className="sh-note">
                  当前<b>没有启用中的全局热键</b>。去「设置 · 热键」启用几个：
                  它们能穿透到游戏前台，边打边记不用切窗口。
                </div>
              ) : (
                globals.map((r) => (
                  <div className="sh-row" key={r.action}>
                    <span className="sh-keys">
                      {r.combo.split('+').map((k, j) => (
                        <span key={j}>
                          {j > 0 && <span className="sh-plus">+</span>}
                          <kbd>{k}</kbd>
                        </span>
                      ))}
                    </span>
                    <span className="sh-d">
                      {r.label}
                      {r.description ? <span className="sh-hint"> · {r.description}</span> : null}
                    </span>
                  </div>
                ))
              )
            )}

            {!g.grp.startsWith('全局热键') && g.rows.map((r, i) => (
              <div className="sh-row" key={i}>
                <span className="sh-keys">
                  {r.keys.map((k, j) => (
                    <span key={j}>
                      {j > 0 && <span className="sh-plus">+</span>}
                      <kbd>{k}</kbd>
                    </span>
                  ))}
                </span>
                <span className="sh-d">{r.desc}</span>
              </div>
            ))}
          </div>
        ))}

        <div className="sh-note">
          <b>窗口内</b>的键只在 BrickDeck 窗口里生效；<b>全局热键</b>能穿透到游戏前台。
          两套互不冲突：窗口内的组合一律不带 Shift，与全局热键天然错开。
        </div>

        <div className="sh-note">
          角色名录默认开启<b>连续录入</b>：保存后面板不关，光标自动跳回名字框，
          打完名字直接回车就能存下一个。100 个角色也不用反复点"新增"。
        </div>
      </div>
    </Modal>
  );
}
