// 页签级 / 全局错误边界
//
// ★ 为什么必须有它（v4.3.1 真实事故）：
//   在此之前项目里**一个 ErrorBoundary 都没有**。于是任何一个面板里的
//   一行运行时错误（例如把后端返回的计数当数组 `.map()`），React 会卸载**整棵树**：
//     · 内容全部消失（用户描述："内容几乎不可见"）
//     · 所有按钮与菜单失去响应（DOM 已经没了，点什么都不会有反应）
//     · `brickdeck.prefs.v1` 里还记着那个页签 → 重启自动回到同一个坑
//   "一个组件写错，全软件陪葬"是不可接受的爆炸半径。
//
// ★ 边界放在**页签粒度**（App.tsx 里 key={tab}）：崩了只坏当前页，
//   侧栏、顶栏、其他页签照常可用，用户能立刻自己走出去。

import { Component, type ErrorInfo, type ReactNode } from 'react';
import { Btn } from './ui';
import { recordCrash, resetUiState } from './crashGuard';

interface Props {
  children: ReactNode;
  /** 当前页签名，用于记录"是哪个页崩的"，并让下次启动绕开它 */
  tab?: string;
  /** 页签标题，展示给人看 */
  title?: string;
  /** 回到今日总览（由 App 注入） */
  onGoHome?: () => void;
}

interface State {
  err: Error | null;
}

export class ErrorBoundary extends Component<Props, State> {
  state: State = { err: null };

  static getDerivedStateFromError(err: Error): State {
    return { err };
  }

  componentDidCatch(err: Error, info: ErrorInfo) {
    // 记下来：下次启动不再自动恢复这个页签（见 design/crashGuard.ts）
    recordCrash(this.props.tab ?? 'unknown', err);
    // 控制台留全量堆栈，便于排查；界面只给人看一行摘要
    console.error('[BrickDeck] 页签渲染失败', this.props.tab, err, info?.componentStack);
  }

  private reset = () => {
    this.setState({ err: null });
  };

  private hardReset = () => {
    resetUiState();
    window.location.reload();
  };

  render() {
    const { err } = this.state;
    if (!err) return this.props.children;

    const where = this.props.title ?? this.props.tab ?? '当前页面';
    return (
      <div className="ui-card">
        <div className="eb" role="alert">
          <div className="eb-icon">⚠</div>
          <div className="eb-title">「{where}」这一页出错了</div>
          <div className="eb-desc">
            问题被限制在这一页，其他页签仍可正常使用。本软件不会因为一处错误而丢失数据 ——
            你的账本与打卡记录都在本地数据库里，没有被动过。
          </div>
          <pre className="eb-msg">{err.message || String(err)}</pre>
          <div className="eb-acts">
            <Btn kind="primary" onClick={this.reset}>
              重试这一页
            </Btn>
            {this.props.onGoHome && (
              <Btn onClick={this.props.onGoHome}>回到今日总览</Btn>
            )}
            <Btn kind="danger" onClick={this.hardReset} title="只清界面偏好与崩溃记录，不动数据库">
              重置界面状态并重启
            </Btn>
          </div>
          <div className="eb-note">
            「重置界面状态」只清除页签偏好 / 崩溃记录，**不会动**你的账本、打卡与收益数据。
          </div>
        </div>
      </div>
    );
  }
}
