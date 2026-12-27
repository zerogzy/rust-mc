# 轻松建造搬成模组

## Why

轻松建造（Effortless Structure 3.4.0）不是原版的东西，却写死在引擎里：左右键先问它要不要、设置里有它的 22 个按键、`Game` 里有它的动作和撤销历史、整页界面混在枪的界面枚举里。用户 2026-12-26 定了底层里不是原版的都搬成模组。

## What Changes

- 新模组 `mods/effortless`（id 照原模组 jar）：形状、图案、一批格子怎么做、撤销重做、预览、轮盘、设置和剪贴板界面、图标和译文都搬进去，默认不装。
- 模组接口补它缺的几样，命名照 NeoForge：
  - 左右键按下的事件，能取消（`InputEvent.InteractionKeyMappingTriggered`）；
  - 往世界里提交自己的几何（`SubmitCustomGeometryEvent`）：上色的方块、四边形、字；
  - 命令 `Cmd::Edit`：模组在权威一侧拿着世界和物品栏自己做一批改动；
  - 客户端每刻事件里能读世界、预演放置；放声音、聊天栏加一行；画图接口补透明度、四边形和折行。
- 引擎去掉轻松建造的动作、历史、按键、设置项、界面和图标。
- **BREAKING**：`options.json` 里轻松建造的设置（各模式的选项、随机器预设、存下的结构）不再读，改存在模组自己的文件里。

## Capabilities

### New Capabilities

- `effortless`：轻松建造模组装上以后的样子。

### Modified Capabilities

- `mod-client-events`：加左右键的事件、提交几何的事件、每刻事件里读世界。
- `mod-payloads`：轻松建造的两条消息不再由引擎登记，那条需求搬进 `effortless`。
- `mod-events`：加"模组自己做一批改动"。
- `game-authority`：成片放置不再是引擎的动作，那条需求搬进 `effortless`。

## Impact

- `crates/sim/src/hooks`、`crates/modapi`、`crates/modtest`、`crates/game`（`effortless`、`action`、`state`）、`crates/client`（`effortless`、`camera`、`options`、`guns/ui`、`gui`、`main`）、`crates/modlist`、`crates/world/src/old.rs`。
