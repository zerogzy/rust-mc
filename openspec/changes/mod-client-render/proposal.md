# Proposal

## Why

模组现在往世界里什么都画不了：第一人称的手、玩家模型上的东西、手臂的姿势都是客户端里写死的调用。Carry On 的老移植因此散在 `carry.rs`、`hand.rs`、`camera.rs`、`player_model.rs` 四个文件里。

这是三天冲刺（`docs/冲刺.md`，截止 2026-12-26 06:36）客户端线的第 2 段：做出世界里渲染这一半的扩展点，把 Carry On 的画法搬成模组跑通，并让它注册的按键真的管用。

## What Changes

- 画手之前的事件：第一人称每只手要画之前触发，模组能取消原来的手、自己画，照 NeoForge `RenderHandEvent`。
- 世界画图接口：给模组画方块模型、物品模型、实体，带模型矩阵和光照，照 26.3 的 `SubmitNodeCollector` 那几种提交。
- 玩家模型的层：模组给玩家模型加一层，画模型的时候调用，照 NeoForge `EntityRenderersEvent.AddLayers` 和 26.3 `RenderLayer.submit`。
- 玩家模型姿势的后处理：姿势算完以后模组能改各部位的角度。NeoForge 没有这个事件，这是 Mixin 注入点 `HumanoidModel#setupAnim` 末尾的手工移植。
- 渲染时能读的玩家状态：潜行、游泳、滑翔这几个姿势标志，照 26.3 `HumanoidRenderState` 的字段名；加上玩家的数据附件。
- 试点 `mods/carryon`（Carry On 2.12.4，26.3 版）的客户端部分：
  - 第一人称不画手、把抱着的东西画在胸前；第三人称在玩家模型上加一层画它；两条手臂摆成往前端着。照 jar 的字节码移植。`crates/client` 里的老写法（`carry.rs` 整个文件、手和相机里的分支、姿势里的分支）删掉。
  - 注册按键 `key.carry.desc`（默认和潜行同一个键）。搬起的条件从"潜行"改成照 jar 的写法：这个键绑着时看它按没按着，解绑时才看潜行。
  - 不装这个模组时搬不起来。
- 搬起、放下、搬着时的各种限制这些逻辑**不迁**，原样留在引擎里（`sim/src/haul.rs`、`interact.rs` 等）。模组的画法通过一个标了"遗留"的接口读"现在搬着什么"。

不做（见 design.md 的 Non-Goals，实施时逐条记进 `debt.md`）：把搬运的逻辑迁成模组；实体渲染器和方块实体渲染器的注册；世界渲染各阶段的事件；物品的自定义渲染；物品栏里的小人、真实第一人称的身体、影子上画模组的层；Carry On 的模型覆盖和脚本；性能验收。

## Capabilities

### New Capabilities

- `client-render-extensions`：模组在世界里画东西的扩展点。画手之前的事件；世界画图接口；玩家模型的层；玩家模型姿势的后处理；渲染时能读的玩家状态。
- `carryon`：试点模组 Carry On 的客户端部分：按键和搬起的条件、第一人称的画法、第三人称的层、手臂姿势、在模组列表里、不装时搬不起来。

### Modified Capabilities

没有。冲刺里新接口只放进新的能力目录（`docs/冲刺.md` 临时例外第 6 条）；第 1 段新建的 `client-extensions` 不改。

## Impact

- 代码：`crates/modapi`（新文件 `client/render.rs`）、`crates/client`（`hand.rs`、`camera.rs` 的 `entity_vertices`、`player_model.rs`、新文件 `modworld.rs`、删 `carry.rs`、`interact.rs` 里搬起的条件、`main.rs` 的测试视图）、新 crate `mods/carryon`、`crates/modlist`（加一个模组）、`crates/modtest`（记录用的世界画图实现）。
- 玩家能感知的变化：搬起的条件改成看 Carry On 的按键（默认键和潜行相同，默认设置下操作不变）；不装 `carryon` 时搬不起来。画面照 26.3 的 jar，和现在对不上的地方以 jar 为准，收尾说明里列出来。
- 存档：不动。
- 运行文件：`run/mods/` 要放 Carry On 的 jar（读语言文件），jar 不进仓库。
- 和 sim 线（`mod-interaction-events`）同时改的文件：`crates/client/src/interact.rs`、`crates/modlist/src/lib.rs`、`crates/modapi/src/client.rs`。本变更在这三个文件里各只改几行。
- 性能：每帧画手和画玩家模型时多几次调用。冲刺里不按规格的线验收，只在收尾对照一次。
- 流程：照 `docs/冲刺.md` 的临时例外（审查一轮、全量测试过了不等确认直接合回 main）。
