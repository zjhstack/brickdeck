// 图标组件 —— 把 icons/ 目录里的图套到界面上
//
// ★ 最重要的设计：**加载失败必须优雅降级**。
//   icons/ 是独立目录，用户可能没放进项目根、可能改名、可能只放了部分。
//   如果这时渲染出浏览器的"碎图"图标，界面就毁了 —— 比没有图标还难看。
//   所以：onError 时把自己整个隐藏，回退到原本的纯文字/符号。
//
// ★ 为什么用 <img> 而不是 CSS background：
//   <img> 有 onError，能捕获失败；CSS background 加载失败是静默的，
//   你只会看到一片空白，还不知道为什么。
//
// ⚠️ 本组件纯展示，不涉及任何游戏操作。

import { useState } from 'react';

type Props = {
  /** 文件名（不含扩展名），如 overview / main / warning */
  name: string;
  /** 子目录：tabs（板块）| action（操作状态） */
  dir?: 'tabs' | 'action';
  /** 显示尺寸 px */
  size?: number;
  /** 圆形裁切（操作类图标用圆形更好看） */
  round?: boolean;
  /** 兜底文字：图片加载不出来时显示它 */
  fallback?: string;
  title?: string;
  className?: string;
};

export function Icon({
  name, dir = 'tabs', size = 18, round = false,
  fallback = '', title, className = '',
}: Props) {
  const [bad, setBad] = useState(false);

  // 加载失败 → 彻底隐藏，不留碎图
  if (bad) {
    return fallback
      ? <span className={`ic-fb ${className}`} title={title}
          style={{ fontSize: size }}>{fallback}</span>
      : null;
  }

  return (
    <img
      className={`ic-img ${className}`}
      src={`icons/${dir}/${name}.jpg`}
      alt={title ?? name}
      title={title}
      width={size}
      height={size}
      loading="eager"
      decoding="async"
      onError={() => setBad(true)}
      style={{
        width: size, height: size,
        borderRadius: round ? '50%' : Math.max(3, Math.round(size / 5)),
        objectFit: 'cover',
        flexShrink: 0,
        display: 'block',
      }}
    />
  );
}

/**
 * 探测图标目录是否可用。
 * 只在「图标」开关打开时调一次，用来告诉用户"图标没生效是因为缺文件"，
 * 而不是让他对着纯文字页签纳闷。
 */
export function probeIcons(): Promise<boolean> {
  return new Promise((res) => {
    const im = new Image();
    im.onload = () => res(true);
    im.onerror = () => res(false);
    im.src = 'icons/tabs/overview.jpg';
  });
}
