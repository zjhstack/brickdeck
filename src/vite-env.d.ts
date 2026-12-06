/// <reference types="vite/client" />

// ══════════════════════════════════════════════════════════════
// ★ 这个文件为什么必须存在（v2.14.0 补）：
//   `npm run build` 的第一步是 `tsc --noEmit`，而 tsc 的 include 是整个 src。
//   契约测试 useLatestAsync.contract.test.ts 需要读到源码字符串，
//   如果它用 node:fs/node:path 去读文件，就会引入 @types/node 依赖 ——
//   本项目刻意没装 @types/node（前端不需要它）。
//
//   改成用 Vite 的 `?raw` 与 `import.meta.glob` 读源码后，
//   编译期类型就由 vite/client 提供：这里引一下，tsc 才认识
//   `import x from './a.ts?raw'` 和 `import.meta.glob(...)`。
//
//   删掉这行会让 tsc 报 TS2307，进而 `npm run build` 直接失败。
// ══════════════════════════════════════════════════════════════
