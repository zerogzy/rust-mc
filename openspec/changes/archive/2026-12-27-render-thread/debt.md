# 留下的事

- **对焦快慢随帧率变，照原样留着**：这是 Derivative 自己的公式（`program/Post/Temporal.vert:70`，`exp(-0.1 / (frameTime * FOCUSING_SPEED))`），`shaders/derivative_dof.wgsl` 照抄，在 Iris 上也一样；帧间隔短于约 17 ms 时，帧率越高每秒对焦越慢。光影包用的 `centerDepthSmooth`（`crates/gfx/src/pack/mod.rs`）按时间衰减，和 Iris 的 `CenterDepthSampler` 一致。渲染和逻辑并行后帧率变高，所以 `interaction-play:carry` 改前 4 次截图都清楚、改后 4 次都偏糊；两边都带 `--vsync` 各跑 3 次，图一样。规划会话 2026-12-27 11:25 定：公式在 Derivative 自己的着色器里就不改。
- **复制粘贴、真的输入法没在窗口里试过**：检查时剪贴板里是用户的非文字内容，不去动它；输入法的组字消息没法从别的进程送进去。查过源码：剪贴板跟着 egui-winit 的 `State` 在逻辑线程上，输入法的开关和候选框位置由 winit 转到窗口线程做；打字的事件（`Ime::Commit`）在单元测试里走过转发。
- 变异检查只做了 tasks.md 5.1 的三处。`front.rs` 没做变异，靠场景测试和 debug 客户端的窗口检查。
- 枪在世界里的特效是 CPU 投影好的，补视角时不跟着转，差几个像素、一帧（design.md D5）。
