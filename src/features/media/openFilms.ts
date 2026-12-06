// ★ v4.154.0 → v4.157.0：开放电影/样片（Blender Foundation · MDN · 官方/授权镜像）
//
// 为什么能接：
//   · `media.w3.org` 是 W3C 官方测试媒体域；三个 MP4 于 2026-11-24 逐个 curl 实测
//     HTTP 200 且返回 video/mp4 真字节（不是空壳清单）。
//   · v4.156 新增两处授权镜像，2026-11-25 逐个实测：
//     - unified-streaming demo：Tears of Steel HLS，master/子列表/分片三级 200/206
//       （分片 video/MP2T 真字节）；原片 Blender Mango 项目 CC BY 3.0，
//       授权 https://mango.blender.org/about/。
//     - test-videos.co.uk：站点 About 明示原片 CC BY 3.0（Blender Peach/Durian），
//       360/720/1080 多档 MP4 实测 206 video/mp4；元数据从 mvhd/tkhd 原子解析。
//   · 授权出处：Sintel → https://durian.blender.org/about/
//               Big Buck Bunny → https://peach.blender.org/about/
//               Tears of Steel → https://mango.blender.org/about/
//
// 红线：静态条目只给官方/授权原址，在线播放；不下载、不缓存视频字节、不 re-host。
// HLS 演示流只作**点播**，不冒充直播频道；授权不明的 Google demo 片（angel-one）不接。
// 不在这里放封面图 —— 官方没有给可稳定直链的封面，不画假封面。

import type { MediaVariant } from './mediaApi';

export interface OpenFilm {
  id: string;
  title: string;
  subtitle: string;
  description: string;
  duration_sec: number;
  width: number;
  height: number;
  license: string;
  page_url: string;
  variants: MediaVariant[];
}

export const OPEN_FILMS: OpenFilm[] = [
  {
    id: 'sintel-trailer',
    title: 'Sintel · 官方预告片',
    subtitle: 'Blender Foundation · Durian Open Movie',
    description:
      '《Sintel》是 Blender Foundation 的开放电影，CC BY 3.0。本条为官方预告片，通过 W3C 测试媒体镜像在线播放；完整署名见原项目 About 页。',
    duration_sec: 52.21,
    width: 854,
    height: 480,
    license: 'CC BY 3.0 · Blender Foundation',
    page_url: 'https://durian.blender.org/about/',
    variants: [
      {
        label: 'MP4 · 854×480',
        url: 'https://media.w3.org/2010/05/sintel/trailer.mp4',
        container: 'mp4',
        width: 854,
        height: 480,
        bitrate: 0,
        note: '官方镜像原始 MP4；实测 200 / video/mp4 / 4,372,373 字节 / 52.21 秒。',
      },
      {
        label: 'WebM · 854×480',
        url: 'https://media.w3.org/2010/05/sintel/trailer.webm',
        container: 'webm',
        width: 854,
        height: 480,
        bitrate: 0,
        note: '同片 WebM 备选；实测 200 / video/webm / 3,091,780 字节。解码失败会自动回退 MP4。',
      },
    ],
  },
  {
    id: 'bbb-trailer',
    title: 'Big Buck Bunny · 官方预告片',
    subtitle: 'Blender Foundation · Peach Open Movie',
    description:
      '《Big Buck Bunny》是 Blender Foundation 的开放电影，CC BY 3.0。本条为官方预告片，通过 W3C 测试媒体镜像在线播放；完整署名见原项目 About 页。',
    duration_sec: 33,
    width: 853,
    height: 480,
    license: 'CC BY 3.0 · Blender Foundation',
    page_url: 'https://peach.blender.org/about/',
    variants: [
      {
        label: 'MP4 · 853×480',
        url: 'https://media.w3.org/2010/05/bunny/trailer.mp4',
        container: 'mp4',
        width: 853,
        height: 480,
        bitrate: 0,
        note: '官方镜像原始 MP4；实测 200 / video/mp4 / 11,053,871 字节 / 33.00 秒。',
      },
    ],
  },
  {
    id: 'bbb-full',
    title: 'Big Buck Bunny · 正片',
    subtitle: 'Blender Foundation · Peach Open Movie',
    description:
      '《Big Buck Bunny》正片，CC BY 3.0。W3C 镜像实测 HTTP 200；文件约 249 MB，首次起播需等待缓冲，只在线播放、不下载、不缓存字节。完整署名见原项目 About 页。',
    duration_sec: 596.48,
    width: 853,
    height: 480,
    license: 'CC BY 3.0 · Blender Foundation',
    page_url: 'https://peach.blender.org/about/',
    variants: [
      {
        label: 'MP4 · 853×480',
        url: 'https://media.w3.org/2010/05/bunny/movie.mp4',
        container: 'mp4',
        width: 853,
        height: 480,
        bitrate: 0,
        note: '官方镜像原始 MP4；实测 200 / video/mp4 / 249,224,577 字节 / 596.48 秒。',
      },
    ],
  },

  // ── v4.156 新增：Tears of Steel 正片（HLS 演示流，只作点播，非直播）──────────
  {
    id: 'tears-of-steel',
    title: 'Tears of Steel · 正片（科幻）',
    subtitle: 'Blender Foundation · Mango Open Movie · CC BY 3.0',
    description:
      '《Tears of Steel》是 Blender Foundation 的科幻开放电影（12 分钟，2012），CC BY 3.0。经 Unified Streaming 官方演示服务器以 HLS 提供，master 实测 5 档（224×100 → 1680×750），分片实测 206 video/MP2T 真字节。只作点播；完整署名保留片尾字幕。',
    duration_sec: 734,
    width: 1680,
    height: 750,
    license: 'CC BY 3.0 · Blender Foundation（Mango）',
    page_url: 'https://mango.blender.org/about/',
    variants: [
      {
        label: 'HLS · master（自动 5 档）',
        url: 'https://demo.unified-streaming.com/k8s/features/stable/video/tears-of-steel/tears-of-steel.ism/.m3u8',
        container: 'hls',
        width: 1680,
        height: 750,
        bitrate: 2468000,
       
        note: 'master.m3u8 实测 200，5 档 RESOLUTION；子列表 200，分片 206 video/MP2T。交给 hls.js 自适应，不把子列表当档位。',
      },
    ],
  },

  // ── v4.156 新增：test-videos.co.uk 授权镜像（多分辨率，10 秒样片）───────────
  {
    id: 'bbb-multi-resolution',
    title: 'Big Buck Bunny · 多分辨率样片',
    subtitle: 'Blender Foundation · Peach · CC BY 3.0（test-videos.co.uk 镜像）',
    description:
      '《Big Buck Bunny》10 秒多分辨率样片（360/720/1080），来自 test-videos.co.uk 镜像；站点 About 明示原片 CC BY 3.0。用于快速验证不同档位解码，实测 206 video/mp4，分辨率从 tkhd 原子解析。',
    duration_sec: 10,
    width: 1920,
    height: 1080,
    license: 'CC BY 3.0 · Blender Foundation（test-videos.co.uk 镜像）',
    page_url: 'https://test-videos.co.uk/bigbuckbunny/',
    variants: [
      {
        label: 'MP4 · 640×360',
        url: 'https://test-videos.co.uk/vids/bigbuckbunny/mp4/h264/360/Big_Buck_Bunny_360_10s_1MB.mp4',
        container: 'mp4', width: 640, height: 360, bitrate: 0,
        note: '实测 206 video/mp4；tkhd 解析 640×360 / 10.00 秒。',
      },
      {
        label: 'MP4 · 1280×720',
        url: 'https://test-videos.co.uk/vids/bigbuckbunny/mp4/h264/720/Big_Buck_Bunny_720_10s_1MB.mp4',
        container: 'mp4', width: 1280, height: 720, bitrate: 0,
        note: '实测 206 video/mp4；tkhd 解析 1280×720 / 10.00 秒。',
      },
      {
        label: 'MP4 · 1920×1080',
        url: 'https://test-videos.co.uk/vids/bigbuckbunny/mp4/h264/1080/Big_Buck_Bunny_1080_10s_1MB.mp4',
        container: 'mp4', width: 1920, height: 1080, bitrate: 0,
        note: '实测 206 video/mp4；tkhd 解析 1920×1080 / 10.00 秒。',
      },
    ],
  },
  {
    id: 'sintel-720-sample',
    title: 'Sintel · 720p 样片',
    subtitle: 'Blender Foundation · Durian · CC BY 3.0（test-videos.co.uk 镜像）',
    description:
      '《Sintel》10 秒 720p 样片，来自 test-videos.co.uk 镜像；站点 About 明示原片 CC BY 3.0。实测 206 video/mp4，tkhd 解析 1280×720 / 10.00 秒。',
    duration_sec: 10,
    width: 1280,
    height: 720,
    license: 'CC BY 3.0 · Blender Foundation（test-videos.co.uk 镜像）',
    page_url: 'https://test-videos.co.uk/sintel/',
    variants: [
      {
        label: 'MP4 · 1280×720',
        url: 'https://test-videos.co.uk/vids/sintel/mp4/h264/720/Sintel_720_10s_1MB.mp4',
        container: 'mp4', width: 1280, height: 720, bitrate: 0,
        note: '实测 206 video/mp4；tkhd 解析 1280×720 / 10.00 秒。',
      },
    ],
  },
  {
    id: 'jellyfish-360-sample',
    title: '水母 · 动效短片（360p）',
    subtitle: 'test-videos.co.uk · CC BY 3.0 声明站点',
    description:
      '10 秒水母动效短片，来自 test-videos.co.uk；站点 About 明示素材 CC BY 3.0。实测 206 video/mp4，tkhd 解析 640×360 / 10.01 秒。归类「科普」用于动效展示，不是自然纪录片。',
    duration_sec: 10.01,
    width: 640,
    height: 360,
    license: 'CC BY 3.0 · test-videos.co.uk',
    page_url: 'https://test-videos.co.uk/jellyfish/',
    variants: [
      {
        label: 'MP4 · 640×360',
        url: 'https://test-videos.co.uk/vids/jellyfish/mp4/h264/360/Jellyfish_360_10s_1MB.mp4',
        container: 'mp4', width: 640, height: 360, bitrate: 0,
        note: '实测 206 video/mp4；tkhd 解析 640×360 / 10.01 秒。',
      },
    ],
  },

  // ── v4.157 新增：MDN shared-assets 开放样片（CC0 / CC BY 3.0）────────────
  // 2026-11-29 实测：全部返回 206 Partial Content + Accept-Ranges: bytes；
  // 授权出处 https://github.com/mdn/shared-assets（README 明示 CC0 或宽松许可）。
  {
    id: 'mdn-flower',
    title: 'CC0 样片：花朵（MDN）',
    subtitle: 'MDN shared-assets · CC0',
    description:
      'MDN 官方共享素材的花朵短片，CC0。实测 206 video/mp4，960×540 / 5.05 秒；只在线播放原址，不下载、不缓存视频字节。',
    duration_sec: 5.05,
    width: 960,
    height: 540,
    license: 'CC0 · MDN shared-assets',
    page_url: 'https://github.com/mdn/shared-assets',
    variants: [
      {
        label: 'MP4 · 960×540',
        url: 'https://mdn.github.io/shared-assets/videos/flower.mp4',
        container: 'mp4', width: 960, height: 540, bitrate: 0,
        note: '实测 206 video/mp4 / Accept-Ranges: bytes / 1,128,375 字节。',
      },
      {
        label: 'WebM · 960×540',
        url: 'https://mdn.github.io/shared-assets/videos/flower.webm',
        container: 'webm', width: 960, height: 540, bitrate: 0,
        note: '同片 WebM 备选；实测 206 video/webm / 554,058 字节。解码失败自动回退 MP4。',
      },
    ],
  },
  {
    id: 'mdn-friday',
    title: 'CC0 样片：Friday（MDN）',
    subtitle: 'MDN shared-assets · CC0',
    description:
      'MDN 官方共享素材的 Friday 短片，CC0。实测 206 video/mp4，640×480 / 6.17 秒；只在线播放原址。',
    duration_sec: 6.17,
    width: 640,
    height: 480,
    license: 'CC0 · MDN shared-assets',
    page_url: 'https://github.com/mdn/shared-assets',
    variants: [
      {
        label: 'MP4 · 640×480',
        url: 'https://mdn.github.io/shared-assets/videos/friday.mp4',
        container: 'mp4', width: 640, height: 480, bitrate: 0,
        note: '实测 206 video/mp4 / Accept-Ranges: bytes / 515,198 字节。',
      },
    ],
  },
  {
    id: 'mdn-sintel-short',
    title: 'Sintel 短片（MDN · CC BY 3.0）',
    subtitle: 'Blender Foundation · Durian · MDN 镜像',
    description:
      '《Sintel》短片，CC BY 3.0，MDN shared-assets 镜像。实测 206 video/mp4，720×306 / 120.00 秒；保留 Blender 署名。',
    duration_sec: 120,
    width: 720,
    height: 306,
    license: 'CC BY 3.0 · Blender Foundation（MDN 镜像）',
    page_url: 'https://durian.blender.org/about/',
    variants: [
      {
        label: 'MP4 · 720×306',
        url: 'https://mdn.github.io/shared-assets/videos/sintel-short.mp4',
        container: 'mp4', width: 720, height: 306, bitrate: 0,
        note: '实测 206 video/mp4 / Accept-Ranges: bytes / 22,306,323 字节。',
      },
    ],
  },
  {
    id: 'mdn-tos-battle',
    title: 'Tears of Steel 战斗片段（MDN · CC BY 3.0）',
    subtitle: 'Blender Foundation · Mango · MDN 镜像',
    description:
      '《Tears of Steel》战斗片段，CC BY 3.0，MDN shared-assets 镜像。实测 206 video/mp4，798×332 / 70.54 秒；保留 Blender 署名。',
    duration_sec: 70.54,
    width: 798,
    height: 332,
    license: 'CC BY 3.0 · Blender Foundation（MDN 镜像）',
    page_url: 'https://mango.blender.org/about/',
    variants: [
      {
        label: 'MP4 · 798×332',
        url: 'https://mdn.github.io/shared-assets/videos/tears-of-steel-battle-clip-medium.mp4',
        container: 'mp4', width: 798, height: 332, bitrate: 0,
        note: '实测 206 video/mp4 / Accept-Ranges: bytes / 15,256,787 字节。',
      },
    ],
  },
];
