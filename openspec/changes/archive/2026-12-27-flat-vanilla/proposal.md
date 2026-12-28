# 超平坦照原版

## Why

超平坦现在是 59 层石头、3 层泥土、1 层草，草面在 y = 63，世界从 0 到 2047，是项目早期自己定的。用户 2026-12-26 定了改回原版：默认 1 层基岩、2 层泥土、1 层草方块。

## What Changes

- 预设 `minecraft:flat` 照 26.3：维度是 `minecraft:overworld`（−64 到 319），从最低一层往上铺设置里写的层，草面在 y = −61；世界出生点照原版从区块 (0, 0) 找。
- 存档里记下层的设置（写进 `generator`，和别的原版地形一样）。旧的超平坦存档照旧打开，地形不变。
- 原来那片厚平地留作不在新建世界界面列出的预设 `rmc:thick_flat`，给测试和自测视图用（它们的场景都搭在 y = 64 上）。

## Capabilities

### Modified Capabilities

- `world-generator`：超平坦照原版；「现有两种世界不变」里的超平坦换成厚平地（换名字）。
- `world-height`：超平坦的高度改成 −64 到 319；写死 0 到 2047 的场景换成在厚平地上验。
- `vanilla-terrain`：超平坦有了世界出生点。
- `vanilla-features`：「别的预设不受影响」里的超平坦换成厚平地。

## Impact

- `crates/world`：新文件 `flat.rs`，`generator.rs` 加不列出的预设，`terrain_gen.rs` 的平地改叫厚平地。
- `crates/client`：不带 `--world-preset` 的自测世界用 `rmc:thick_flat`。
- 不做：选层的界面和 9 个现成的样式、超平坦里的村庄和要塞、`features`、`lakes`、平原以外的群系（记进 debt.md）。
