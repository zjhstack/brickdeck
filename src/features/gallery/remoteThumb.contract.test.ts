// 远程图缩略图契约守卫（v4.136.0 · A8）
//
// ★ 守的是什么（全都是「不报错、只是功能永远不发生」的坑）：
//   ① 把跨域 URL 直接画进 canvas —— 被 taint，toBlob 抛 SecurityError，
//      A8 会退化成「写了代码但一张缩略图也生成不了」；
//   ② 顺手把远程原图也落盘 —— 违背「原图仍走网络、不落本机」口径，磁盘悄悄涨到 GB 级；
//   ③ 取图失败就拦住保存 —— 防盗链/超时的图一张都存不进来，比没有 A8 更糟；
//   ④ 后台自动批量抓 —— 开个面板就打爆图床 / 泄漏访问行为，用户完全看不见；
//   ⑤ 网格不再读缩略图 —— 后端落了盘，界面却永远回源拉大图，等于白做。
// 测试只读源码文本（与 musicCharts / stationVolume / bundleTransfer 同模式），
// 命令名一律不写 invoke('...' 完整字面量（后端「前端 invoke 参数键」守卫会误扫）。

import { describe, expect, it } from 'vitest';

const SOURCES = import.meta.glob('../../**/*.{ts,tsx}', {
  query: '?raw',
  import: 'default',
  eager: true,
}) as Record<string, string>;
const RUST = import.meta.glob('../../../src-tauri/src/**/*.rs', {
  query: '?raw',
  import: 'default',
  eager: true,
}) as Record<string, string>;

function srcOf(map: Record<string, string>, name: string): string {
  for (const [path, src] of Object.entries(map)) {
    if (path.endsWith(name)) return src;
  }
  throw new Error(`找不到 ${name}，契约测试静默匹配到空集等于全空转`);
}

const PANEL = srcOf(SOURCES, 'GalleryPanel.tsx');
const GALLERY_RS = srcOf(RUST, 'core/gallery.rs');
const IPC_RS = srcOf(RUST, 'ipc/gallery.rs');
const LIB_RS = srcOf(RUST, 'lib.rs');

/** 只看「保存网络图」这个函数体，防止别处的同名片段让断言假绿 */
const ADD_BODY = PANEL.slice(
  PANEL.indexOf('const addUrl = useCallback('),
  PANEL.indexOf('const fillRemoteThumbs'),
);
/** 只看「待补清单查询」这段，用来证明它不会顺手抓图 */
const QUERY_BODY = PANEL.slice(
  PANEL.indexOf('const loadThumbTargets'),
  PANEL.indexOf('const addUrl'),
);

describe('A8 三个命令都接上、且真的注册了', () => {
  it('前端调用 + IPC 定义 + lib.rs 注册，三处齐全', () => {
    for (const cmd of [
      'fetch_remote_image_data',
      'set_gallery_remote_thumb',
      'list_remote_thumb_targets',
    ]) {
      expect(PANEL).toContain(`'${cmd}'`);
      // ★ v4.151.0：取字节命令改为 async + spawn_blocking，避免 15s 阻塞 UI 主线程
      expect(IPC_RS).toMatch(
        cmd === 'fetch_remote_image_data'
          ? /pub async fn fetch_remote_image_data\(/
          : new RegExp(`pub (?:async )?fn ${cmd}\\(`),
      );
      expect(LIB_RS).toContain(`ipc::gallery::${cmd},`);
    }
  });
});

describe('A8 同源 data URL 才压得出缩略图（根因）', () => {
  it('后端把远程字节包成 data URL 回前端，不落盘', () => {
    expect(GALLERY_RS).toContain(
      'format!("data:{};base64,{}", mime, b64_encode(bytes.as_ref()))',
    );
    expect(GALLERY_RS).toContain('pub fn fetch_remote_image(url: &str) -> Result<String, String>');
  });

  it('前端用同源 data URL 喂给 Image，再画进 canvas 导出 JPEG', () => {
    expect(PANEL).toContain(
      'async function remoteThumbFromDataUrl(dataUrl: string): Promise<number[]>',
    );
    expect(PANEL).toContain('el.src = dataUrl;');
    expect(PANEL).toContain('ctx.drawImage(img, 0, 0, c.width, c.height);');
    expect(PANEL).toContain('return canvasToJpegBytes(c, THUMB_QUALITY);');
  });

  it('复用本地图同一组 400px / 画质常量，全站只有一套标准', () => {
    expect(PANEL).toContain('const THUMB_MAX = 400;');
    expect(PANEL).toContain('Math.min(1, THUMB_MAX / Math.max(img.width, img.height))');
    expect(PANEL).toContain('return canvasToJpegBytes(c, THUMB_QUALITY);');
  });
});

describe('A8 只落缩略图，原图绝不落本机', () => {
  it('新增远程图时 storage_path 仍是 NULL，只多一张 <id>_thumb.jpg', () => {
    expect(GALLERY_RS).toContain(
      'thumb_path = write_thumb(&req.id, req.thumb.as_deref());',
    );
    expect(GALLERY_RS).toContain('fn write_thumb(id: &str, bytes: Option<&[u8]>)');
    expect(GALLERY_RS).toContain('format!("{}_thumb.jpg", id)');
  });

  it('补写接口只准用于远程图，绝不改本地图或回收站里的行', () => {
    expect(GALLERY_RS).toContain('if kind != "remote"');
    expect(GALLERY_RS).toContain('WHERE id=?1 AND deleted_at IS NULL');
    expect(GALLERY_RS).toContain('UPDATE gallery_images SET thumb_path=?1, updated_at=?2');
  });

  it('保存网络图的请求体不带原图字节，只带缩略图', () => {
    expect(ADD_BODY).toContain("kind: 'remote'");
    expect(ADD_BODY).toContain('...(thumb && thumb.length > 0 ? { thumb } : {})');
    expect(ADD_BODY).not.toContain('data: bytes');
    expect(ADD_BODY).not.toContain('storage_path');
  });
});

describe('A8 取图失败如实标注，绝不阻断保存', () => {
  it('失败先记下原因，保存照常发生（顺序钉死）', () => {
    expect(ADD_BODY).toContain('thumbNote = e instanceof Error ? e.message : String(e);');
    expect(ADD_BODY.indexOf('thumbNote = e instanceof Error')).toBeLessThan(
      ADD_BODY.indexOf("kind: 'remote'"),
    );
  });

  it('两种结果用两种文案，不把「缩略图不可用」说成成功', () => {
    expect(ADD_BODY).toContain(
      '已保存网络图（含本地 400px 缩略图；原图仍走网络，不落本机）',
    );
    expect(ADD_BODY).toContain('已按网络图保存（仅存地址；缩略图不可用：${thumbNote}）');
    expect(PANEL).toContain('取不到就如实标注「缩略图不可用」');
  });

  it('逐张串行补齐，每张成功/失败都列出原因', () => {
    expect(PANEL).toContain('for (const t of thumbTargets) {');
    expect(PANEL).toContain('log.push(`⚠️ ${t.name}：缩略图不可用 —— ');
    expect(PANEL).toContain('log.push(`完成：成功 ${ok} 张 / 失败 ${thumbTargets.length - ok} 张`);');
  });
});

describe('A8 只在用户点按钮时才联网，绝不后台自动抓', () => {
  it('待补清单是查出来的真实状态，查询函数里不出现取图命令', () => {
    expect(QUERY_BODY).toContain("'list_remote_thumb_targets'");
    expect(QUERY_BODY).not.toContain("'fetch_remote_image_data'");
    expect(PANEL).toContain('const [thumbTargets, setThumbTargets] = useState<RemoteThumbTarget[]>([])');
  });

  it('按钮是唯一触发口，忙时/零张待补都禁用', () => {
    expect(PANEL).toContain('onClick={() => void fillRemoteThumbs()}');
    expect(PANEL).toContain('disabled={thumbBusy || thumbTargets.length === 0}');
    expect(PANEL).toContain('if (thumbBusy || thumbTargets.length === 0) return;');
  });

  it('界面显示真实待补数量与「不下载原图」口径', () => {
    expect(PANEL).toContain('${thumbTargets.length} 张待补');
    expect(PANEL).toContain('只取字节压成 400px 小图，不下载原图到本机');
  });
});

describe('A8 安全校验：不打内网、不把错误页当图片', () => {
  it('复用全站公网地址校验（SSRF 防护），不是自己另写一套', () => {
    expect(GALLERY_RS).toContain('crate::core::web::is_public_http(url)?;');
  });

  it('魔数判定 + 大小上限，防止 200 OK 的 HTML 错误页被当成图', () => {
    expect(GALLERY_RS).toContain('fn sniff_image_mime(b: &[u8]) -> Option<&\'static str>');
    expect(GALLERY_RS).toContain('sniff_image_mime(bytes.as_ref())');
    expect(GALLERY_RS).toContain('REMOTE_FETCH_MAX_BYTES');
    expect(GALLERY_RS).toContain('远程图片是空的（0 字节）');
  });

  it('待补列表 SQL 只列活跃远程图且缩略图为空（真实状态，不是推测）', () => {
    expect(GALLERY_RS).toContain("WHERE kind='remote' AND deleted_at IS NULL");
    expect(GALLERY_RS).toContain("(thumb_path IS NULL OR thumb_path='')");
  });
});

describe('A8 网格真的用上了缩略图，且失败可回退', () => {
  it('远程图初始仍显示 source_url（首屏不空白），取到缩略图才替换', () => {
    expect(PANEL).toContain("img.kind === 'remote' ? (img.sourceUrl ?? '') : ''");
    expect(PANEL).toContain("if (img.kind !== 'remote') return;");
    expect(PANEL).toContain('thumb: true,');
    expect(PANEL).toContain('if (!cancelled && t) setSrc(t);');
  });

  it('补齐成功后用 thumbTick 让网格重取，不整页重载', () => {
    expect(PANEL).toContain('setThumbTick((v) => v + 1);');
    expect(PANEL).toContain('thumbTick={thumbTick}');
    expect(PANEL).toContain('[img.kind, img.id, thumbTick]');
  });
});

describe('v4.151 原图下载必须有超时回执', () => {
  it('triggerDownload 用 AbortController + 12s 定时器，结束必清理', () => {
    expect(PANEL).toContain('const ctrl = new AbortController();');
    expect(PANEL).toContain('window.setTimeout(() => ctrl.abort(), 12_000)');
    expect(PANEL).toContain('window.clearTimeout(timer)');
    expect(PANEL).toContain('fetch(src, { signal: ctrl.signal })');
  });

  it('超时与其它失败分开报，统一降级新标签', () => {
    expect(PANEL).toContain("ctrl.signal.aborted");
    expect(PANEL).toContain('下载原图超时（12 秒）');
    expect(PANEL).toContain("window.open(src, '_blank', 'noopener')");
  });
});
