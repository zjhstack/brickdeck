# BrickDeck 搬砖驾驶舱

Windows 本地优先桌面应用，为多游戏搬砖玩家提供收益核算、行情比价、日程排程、风险预警的决策支持。

**方向盘永远在人手里。本产品不操作游戏，只帮人想清楚。**

## 这是什么

- **本地优先**：数据全部存在本机 SQLite（SQLCipher 加密），不联网、不上传。
- **只读感知**：只做分析与提醒，绝不代替玩家做任何操作。
- **零 AI 也可用**：AI 是可选插件，不是地基；低配电脑有性能模式。

## 双子产品分离（重要）

BrickDeck 与单机自动化工具是**两个完全独立的产品**：独立仓库、独立进程、独立安装目录、独立数据库、**零 IPC、零引用、零共存证据**。

原因：反作弊不只扫描"是否操作游戏"，也扫描运行进程、已加载模块、同目录文件与依赖。任何关联都可能被判定为"存在自动化能力"。

**本仓库不得出现任何输入模拟代码，也不得出现任何指向单机工具的路径、进程名或 IPC 端点。**

姊妹应用 [CheckDeck](https://github.com/zjhstack/checkdeck)（搬砖打卡本）同为独立仓库，与本项目数据互不干扰。

## 六条红线（速记）

1. 绝不产生游戏输入
2. 绝不触碰游戏进程
3. 绝不绕过任何安全机制
4. 绝不提供批量账号经营
5. AI 只能是插件，不能是地基
6. 绝不承诺收益

## 红线扫描

```bash
bash scripts/redline_check.sh
```

命中任何禁用模式即退出码 1，禁止合入。

## 技术栈

Tauri 2 (Rust) + React 18 + TypeScript + Tailwind + SQLite(SQLCipher) + ECharts · Windows 10/11 x64

## 三档性能

Lite (<60MB, 零 AI) · Standard (<150MB, +OCR) · Pro (250-500MB, +YOLO)
**三档功能清单完全一致。**

## 构建与开发

前置要求：Node.js 18+、Rust stable（含 MSVC 工具链）、Windows 10/11。

```bash
npm install
npm run tauri dev      # 开发调试
npm run tauri build    # 出包（msi / nsis）
npm test               # 前端契约测试（vitest）
cargo test             # Rust 测试（在 src-tauri/ 下）
```

## 目录速览

```
src/               React 前端（features/ 按业务域分模块）
src-tauri/src/     Rust 后端（core/ 业务核心 · ipc/ 命令层 · data/ DAO 与迁移）
data/              前端静态数据（api_spec / items / presets / rules / tasks）
scripts/           建库种子与工程脚本（redline_check 等）
```

数据库迁移以 `include_str!` 形式编译进二进制（`src-tauri/src/data/migrations/`），
首次启动按序执行，之后依据版本号幂等跳过。

## License

[MIT](LICENSE)
