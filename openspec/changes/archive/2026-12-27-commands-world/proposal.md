# 改世界的四条命令和世界边界

## Why

用户 2026-12-26 要求三天内把原版指令全部移植完。`clone`、`forceload`、`spreadplayers`、`worldborder` 现在只解析得过，执行到就报错；引擎也还没有世界边界。

## What Changes

- `/clone` 照 26.3 `CloneCommands`：`from`、`to` 维度，`replace`、`masked`、`filtered`，`force`、`move`、`normal`，`strict`；方块实体和等着的计划刻一起复制。
- `/forceload` 照 `ForceLoadCommand`：`add`、`remove`、`remove all`、`query`；强制加载的区块不卸，随机刻和生物照常走，随存档。
- `/spreadplayers` 照 `SpreadPlayersCommand`：散开、`under`、按队伍。
- `/worldborder` 照 `WorldBorderCommand` 的全部子命令，新做世界边界：挡住玩家、生物、掉落物，边界外受伤、不能动方块、不生成生物，出生点收进来，画面上有四面滚动的墙和快到边界时的红边，随存档。

## Capabilities

### New Capabilities
- `commands-world-rules`：`/clone`、`/forceload`、`/spreadplayers`、`/worldborder` 四条命令，和强制加载的区块怎么走刻。
- `world-border`：世界边界的大小怎么变，挡什么、伤害、画面、存档。

### Modified Capabilities

无。

## Impact

- `sim`：新文件 `border.rs`、`commands/cmd/{clone,forceload,spread,worldborder}.rs`；`Level` 加 `border`、`forceloads`；移动、生成、活塞、窒息伤害看边界。
- `game`：宿主接口、动作入口、出生点。
- `client`：存档加两项，画边界的墙和红边，视图 `commands:world`、`commands:border`。
- 联机：边界和强制加载都是权威一侧的状态，复制给客户端的包归联机的变更。
