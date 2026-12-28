# 森罗酒馆（Kaleidoscope Tavern）搬成模组

## Why

森罗酒馆不是原版的东西，酒桶、压榨桶、龙头、葡萄架、雪克杯、酒架、沙发黑板香薰和十二种喝酒的效果写死在引擎里，和另外四个食物模组共用数据文件。用户 2026-12-26 定了底层里不是原版的都搬成模组。剩下的食物模组里它的配方和代码都不牵连别人，先搬它。

## What Changes

- 新模组 `mods/kaleidoscope_tavern`（id 照原模组 jar）：方块、物品、配方、掉落表、效果、粒子、声音、界面和画法都搬进去，默认不装，玩起来和搬之前一样。
- 模组接口补几个口子：物品按住用、松手结算；摔在方块上、扔出去的东西砸到方块；扔出去的物品砸到东西时问物品；效果带属性修饰符；方块在客户端每刻冒粒子。都照 26.3 或 NeoForge 的名字。
- 引擎去掉酒馆的方块种类、十二种效果、喝酒和雪克杯的特例、香薰粒子；扔出去的瓶子改成通用的"扔出去的物品"，联机照旧同步。玩家状态里"在摇、在扔"两位合成"按住用着东西"一位，协议号 42。
- **BREAKING**：旧存档里它的方块和物品读不出来（开发阶段允许）。

## Capabilities

### New Capabilities

- `kaleidoscope-tavern`：装上以后的酿酒、调酒、葡萄、摆设和喝酒的效果。

### Modified Capabilities

- `mod-item-actions`：物品按住用到松手；扔出去的物品砸到东西。
- `mod-block-physics`：摔在方块上、被扔出去的东西砸到。
- `mod-effects`：效果带属性修饰符。
- `mod-client-frame`：染色的模型、按光照的字，方块实体的画法里能画字。
- `net-screens`：「服务端打开页面」里的黑板去掉（REMOVED，加新名字的「服务端打开界面」），写黑板的场景由 `kaleidoscope-tavern`「写字」守着。

## Impact

- `crates/sim`（`food`、`level`、`place`、`redstone`、`uses`、`vitals`、`effect`、`attribute`、`item_behavior`、`behavior`）、`crates/world`（`old`）、`crates/assets`、`crates/game`（`interact`、`show`、`ui`、`wear`）、`crates/server`（`sync/object`）、`crates/client`（`live`、`tavern`、`ambient`、`entities`、`camera`、`hand`、`home/text`、`curio`）、`crates/modapi`、`crates/modlist`、`tools/食物导出`。
