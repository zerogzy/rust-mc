# 权威逻辑搬进不依赖图形的 crate，交互先接动作枚举

## Why

`authority-split` 把权威状态收进了 `client` 里的 `game::Game`，但它还和图形代码在同一个 crate 里，服务端用不了；交互的代码把准星、按键和挖掘进度、吃东西混在一个结构里直接改世界。联机的下一步要一个不带图形的 crate，和一条"本地只发动作、权威一侧处理"的路。这是 `联机拆分清单.md` ② 的第一块，玩家看不到变化。

## What Changes

- 新 crate `crates/game`：`Game` 和它用到的类型搬进去，依赖里没有 `gfx`、`audio`、`winit`、`egui`、`client`。
- 新的动作枚举 `Action`，名字和字段照 26.3 的上行包。`interact` 拆成两半：准星、按键、点击次数、右键间隔留在 `client`，只产生动作；挖掘进度、吃东西、打和用的结果归 `game`，处理动作。
- 动作当场处理，位置就是现在直接调用的位置，一刻里的先后和结果不变。
- 面团、烤串、口袋电脑的样子改成从本地一侧的副本读，不再经全局量。
- `curio.rs`、`warborn.rs` 的数据和画图分开，数据那半搬走。

不变的：玩法、画面、存档格式、枪。

和范围（`第五波范围.md`）不同的地方：
- `backpack/work.rs`、`cc_jobs.rs` 直接搬。范围说老模块先不搬，但这两个文件不碰图形，`Game` 和交互又直接调它们，搬比做过渡口子简单。`backpack` 的界面和 `guns`、`effortless`、`warborn` 的画图、`essentials` 的界面照范围留下。
- `gui::PACKS`、指南针和时钟这一块不动：前者是界面读容器内容，归容器那一块；后者本来就是本地一侧算、本地一侧读。

## Capabilities

### New Capabilities

无。

### Modified Capabilities
- `game-authority`：加两条需求：权威逻辑在不依赖图形的 crate 里；交互由动作驱动。

## Impact

- 新 crate `crates/game`；`crates/client` 的 `interact.rs`、`camera.rs`、`inventory.rs`、`curio.rs`、`warborn.rs`、`hooks.rs`、`game/`、`backpack/work.rs`、`cc_jobs.rs`，和引用它们的文件、测试。`client` 里留同名的再导出，别的会话的代码不用跟着改路径。
- 不加外部依赖。
- 现有测试只改路径和构造参数，断言不改。
