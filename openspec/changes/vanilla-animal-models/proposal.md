# 提案：vanilla-animal-models

## Why

用户 2026-12-26 定：不是原版 26.3 的东西移出底层，不装就是原版。牛、猪、羊、鸡、狼、狐狸、猫现在画的是 Better Animal Models 的模型和贴图，还编在程序里，默认的游戏里看到的不是原版动物。

## What Changes

- 没装 `betteranimalmodels` 时，这七种动物的成体、幼体照原版 26.3 的模型、动作和贴图画：羊毛、染色羊的底毛、狼和猫的项圈、坐下、睡觉、躺下、低头吃草都照原版。
- 贴图从本机的官方 jar 读，选了资源包就用资源包里的，换资源包时动物跟着换。
- `betteranimalmodels` 登记进老模组列表，默认不装；装上还是现在的样子。
- 模组接口：渲染器能在身体外面再画几层、能改整只的摆放（`RenderLayer`、`setupRotations`），模型定义能整个缩放（`MeshTransformer.scaling`）。

## Capabilities

### New Capabilities

- `vanilla-animal-models`：没装换模型的模组时，动物照原版画。

### Modified Capabilities

无。`entity-rendering` 说的"没有模组登记时画法不变"照旧成立：测试里是全装着的，画的仍是 Better Animal Models。

## Impact

- `crates/client`：新文件 `vanilla_mobs.rs`，改 `mobs.rs`、`modmobs.rs`、`packswap.rs`；`crates/gfx` 加 `set_mobs`；`crates/modapi` 的 `client/entity.rs`、`client/model.rs`；`crates/world`、`crates/modlist` 的老模组名单。
- 只影响画面，不影响玩法和存档。
