// 本地 MV 契约守卫（v4.97.0 · B3）
//
// ★ 守的是什么：
//   B3 把「本机视频文件导入 + 本地播放」接进一个新页签。三个最容易踩、
//   且踩了**不报错**的坑：
//   ① 视频字节走 IPC / base64 —— Tauri v2 的 invoke 载荷 JSON.stringify
//      会把 Uint8Array 展开成数字数组，几百 MB 视频必炸内存（界面直接卡死）；
//   ② 「取不到视频库」被画成「还没有导入视频」—— 故障伪装成空结果；
//   ③ 时长/清晰度造假 —— duration_secs 是 NULL 时显示 0 秒，或虚构多档清晰度。
//   下面每条断言各钉住一个风险。测试只读源码文本（与 musicCharts 同模式），
//   ⚠️ 断言文本里绝不出现 invoke('命令名' 形式（后端参数键守卫会扫测试源码，
//     把字符串里的调用当成真实调用点判红 —— v4.96.0 实测踩过）。

import { describe, expect, it } from 'vitest';

const SOURCES = import.meta.glob('../../**/*.{ts,tsx}', {
  query: '?raw',
  import: 'default',
  eager: true,
}) as Record<string, string>;

function srcOf(name: string): string {
  for (const [path, src] of Object.entries(SOURCES)) {
    if (path.endsWith(name)) return src;
  }
  throw new Error(`找不到 ${name}，契约测试静默匹配到空集等于全空转`);
}

const PANEL = srcOf('MvPanel.tsx');

describe('MV：字节永远不过 IPC（走 dialog 路径 + asset 协议）', () => {
  it('六条视频命令全部接上线', () => {
    // ⚠️ 只断言命令名，不写 invoke('...') 完整字面量
    for (const cmd of [
      'list_videos',
      'import_video_path',
      'remove_video',
      'update_video',
      'get_video_path',
      'set_video_progress',
    ]) {
      expect(PANEL, `命令 ${cmd} 没接上线（孤儿命令）`).toContain(`'${cmd}'`);
    }
  });

  it('导入走系统文件框取路径，不读字节', () => {
    // 🔴 守坑①：绝不允许 arrayBuffer / FileReader / data URL 传字节
    expect(PANEL).toContain("await open({");
    expect(PANEL).toContain('multiple: true');
    expect(PANEL).toContain('filters: [{ name:');
    expect(PANEL).not.toContain('arrayBuffer');
    expect(PANEL).not.toContain('FileReader');
    expect(PANEL).not.toContain('get_music_track_data');
  });

  it('播放走 convertFileSrc（asset 协议直读盘），不走 base64', () => {
    expect(PANEL).toContain('convertFileSrc(abs)');
    expect(PANEL).not.toContain('data:video');
    expect(PANEL).not.toContain('readAsDataURL');
  });

  it('导入失败逐条列原因，不走 toast 一闪而过', () => {
    expect(PANEL).toContain('setImportFails(fails)');
    expect(PANEL).toContain('原因：{f.why}');
    // 用户取消选择（null）不是错误，不弹提示
    expect(PANEL).toContain('if (picked == null) return;');
  });
});

describe('MV：取不到就必须显示取不到，绝不伪装成空库', () => {
  it('读取失败走 LoadFailed（带原因 + 重试），不清成空列表', () => {
    expect(PANEL).toContain('setListErr(');
    expect(PANEL).toContain('<LoadFailed what="视频库" err={listErr} onRetry={');
    // 🔴 守坑②：失败时不允许把 items 置成合法空结果就算完
    expect(PANEL).toContain('// 🔴 读取失败 ≠ 没有视频');
  });

  it('三态分开：加载中 / 读取失败 / 合法空', () => {
    expect(PANEL).toContain('items === null && listErr ===');
    expect(PANEL).toContain('listErr !== \'\'');
    expect(PANEL).toContain('items.length === 0 &&');
  });

  it('合法空态带下一步（导入指引），不是一句"没有视频"', () => {
    expect(PANEL).toContain('还没有导入视频');
    expect(PANEL).toContain('点右上角「＋ 导入视频」');
  });

  it('播放时文件被外部删了 → 明确说"取不到"，不黑屏装播', () => {
    expect(PANEL).toContain('视频文件取不到');
    expect(PANEL).toContain("invoke<string>('get_video_path', { id: item.id })");
  });
});

describe('MV：数字与清晰度不造假', () => {
  it('duration_secs 为 null 显示"未知时长"，绝不显示 0 秒', () => {
    expect(PANEL).toContain("v.duration_secs == null ? '未知时长' : fmtTime(v.duration_secs)");
    expect(PANEL).not.toContain('duration_secs ?? 0');
    expect(PANEL).not.toContain('duration_secs || 0');
    // fmtTime 对 null/NaN 返回 --:-- 而不是 00:00
    expect(PANEL).toContain("if (s == null || !Number.isFinite(s) || s < 0) return '--:--';");
  });

  it('清晰度如实标注单一档，不虚构多档切换入口', () => {
    expect(PANEL).toContain('清晰度：单一清晰度（就是这个文件本身的分辨率，不提供多档切换）');
    expect(PANEL).toContain('来源：本机文件（导入时原样拷贝，未转码）');
    expect(PANEL).not.toContain('清晰度切换');
  });

  it('没有总时长就不画进度条（假进度条 = 界面在说谎）', () => {
    expect(PANEL).toContain('{dur > 0 && (');
  });

  it('续播标记只在真的看过（>5 秒）时出现', () => {
    expect(PANEL).toContain('const watched = v.position_secs > RESUME_MIN_SEC;');
    expect(PANEL).toContain('看到 {fmtTime(v.position_secs)}');
  });
});

describe('MV：续播位置写库（用户资产，不随清浏览器数据丢失）', () => {
  it('set_video_progress 三个键都传（后端 Option 也要显式给）', () => {
    // 参数键由 Rust 守卫双向核对；这里盯住"节流 + pause/ended/卸载强制落盘"
    expect(PANEL).toContain('positionSecs:');
    expect(PANEL).toContain('durationSecs:');
  });

  it('暂停 / 播完 / 卸载都强制回写（不等节流）', () => {
    expect(PANEL).toContain('writeProgress(id, v.currentTime, v.duration, true)');
    expect(PANEL).toContain('writeProgress(id, 0, v.duration, true)');
    // 卸载（切页签）时把最后一次位置落盘
    expect(PANEL).toContain('if (v && id && !v.paused && v.currentTime > 0) {');
  });

  it('换视频前先把上一部的位置落盘', () => {
    expect(PANEL).toContain('if (prevId && prevId !== item.id && v.currentTime > 0) {');
  });

  it('看完了位置归零（下次从头播），不把"看到 12:00"留在结尾', () => {
    expect(PANEL).toContain('patchItem(id, { position_secs: 0,');
  });
});

describe('MV：播放失败分类到人能看懂', () => {
  it('四个 MediaError 码 + 超时 + autoplay 拦截各有措辞', () => {
    expect(PANEL).toContain('视频解码失败');
    expect(PANEL).toContain('视频源无法加载');
    expect(PANEL).toContain('浏览器拦截了自动播放');
    expect(PANEL).toContain('加载超时');
    // 本地文件不谈"直链已失效"—— 那是在骗用户去查不存在的问题
    // ⚠️ 只查**错误文案**，不查注释：文件头注释里合理引用了这个词来说明设计
    expect(PANEL).not.toContain('直链已失效');
    expect(PANEL).not.toContain('请确认这个直链在浏览器里能直接打开');
  });

  it('MKV/FLV/WMV 解不动时给出转码建议，而不是黑屏无声', () => {
    expect(PANEL).toContain('MKV/FLV/WMV 在部分 Windows 上播不了');
    expect(PANEL).toContain('转成 H.264 + MP4');
  });
});

describe('MV：存储口径与上限如实告知', () => {
  it('常驻说明：视频字节不在 .db 备份里，换机要连目录一起复制', () => {
    expect(PANEL).toContain('%LOCALAPPDATA%\\com.brickdeck.app\\video\\');
    expect(PANEL).toContain('备份 .db 不包含视频文件本身');
    expect(PANEL).toContain('把 video\\ 目录连同 .db 一起复制');
  });

  it('导入上限 2 GiB 写在明处', () => {
    expect(PANEL).toContain('单个视频导入上限 2 GiB');
  });

  it('删除只删库内拷贝，明说原文件不受影响', () => {
    expect(PANEL).toContain('你的原文件还在原处，需要可以再导入');
  });
});

describe('MV：连播 / 仅听声音 / 睡眠定时 / 快捷键', () => {
  it('连播是显式开关，关着就停下不偷偷播', () => {
    expect(PANEL).toContain('settingsRef.current.autoNext');
    expect(PANEL).toContain('// 连播：自动接下一部（没开就停在这儿，不偷偷播）');
  });

  it('仅听声音隐藏画面但声音继续（display:none 视频照常出声）', () => {
    expect(PANEL).toContain('仅听声音中');
    expect(PANEL).toContain("settings.audioOnly\n    ? { display: 'none' }");
  });

  it('睡眠定时存截止时间戳（最小化时节流也不跑偏）', () => {
    expect(PANEL).toContain('setSleepDeadline(Date.now() + m * 60_000)');
    expect(PANEL).toContain('sleepDeadline - Date.now()');
  });

  it('快捷键清单写在全屏/连播同一行，用户看得到', () => {
    expect(PANEL).toContain('空格 播放/暂停');
    expect(PANEL).toContain('Ctrl+←/→ 上/下一部');
    expect(PANEL).toContain('M 仅听声音');
  });
});

describe('MV：页签已注册（5 处清单由 check_tabs.cjs 守，这里盯命令面板可达）', () => {
  it('命令面板能搜到 MV', () => {
    const cp = srcOf('CommandPalette.tsx');
    expect(cp).toContain("key: 'mv'");
    expect(cp).toContain('MV');
  });
});
