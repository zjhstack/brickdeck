// BrickDeck 二进制入口
//
// ★ 只做一件事：调用库里的 run()。
//   所有启动逻辑都在 lib.rs —— 不要在这里写第二套。
//
//   历史 bug：曾经这里写了完整的 pub fn run()，但 main() 却调用 brickdeck_lib::run()
//   （当时 lib.rs 里是空函数），结果程序启动后立刻退出，窗口一闪就没，无任何报错。

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    brickdeck_lib::run()
}
