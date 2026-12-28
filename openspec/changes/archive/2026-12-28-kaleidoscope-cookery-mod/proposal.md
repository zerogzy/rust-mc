# 森罗厨房和森罗烧烤搬成模组

## Why

炒锅、汤锅、蒸笼、石磨、便当袋、烤架、榨油机、厨具架和十几种效果都不是原版的东西，写死在引擎里。用户 2026-12-26 定了底层里不是原版的都搬成模组。烧烤的油壶、炒锅加热度、调料都长在厨房的方块上，两个一起搬。

## What Changes

- 新模组 `mods/kaleidoscope_cookery` 和 `mods/kaleidoscope_grilling`（id 照原模组 jar，后者依赖前者）：方块、物品、配方、掉落表、效果、界面、画法和粒子都搬进去，默认不装，玩起来照原模组 jar；贴图、模型、文字从导出的模组资源读。两个模组都不依赖农夫乐事，配方里按 `c:` 标签认的材料，装了农夫乐事就又认了。
- 模组接口补几个口子，都照 26.3 或 1.21.1 的名字：右键时伤到人、问饿不饿、舀流体；身子在方块里黏住、碰着就触发；叠放的方块自己定能不能放进来；界面里两叠东西碰到一起；合成后每格剩什么；喝的声音；效果管脚下速度、按下潜行、修饰符加多少、喝牛奶解不解；格子自己看放不放得进；事件里能读世界走了多少刻；两条命令（按伤害种类受伤、设饱和）。
- 使用物品事件：准星指着方块、方块和物品的 `use_on` 都没理会时也触发，照 NeoForge `RightClickItem`。
- 引擎去掉它们的方块种类、`world::food`、`sim::food`、十四种效果、便当袋和厨具架的动作、食物的界面和画法。
- 协议号 44：界面动作和方块实体的更新里少了它们的字段。
- **BREAKING**：旧存档里它们的方块和物品读不出来（开发阶段允许）。

## Capabilities

### New Capabilities

- `kaleidoscope-cookery`：装上以后的厨具、作物、便当袋、桌椅、摆着吃的菜和效果。
- `kaleidoscope-grilling`：装上以后的串、烤架、调料、榨油机、大缸、厨具架和花椒树。

### Modified Capabilities

- `kaleidoscope-drops`：整个去掉，场景分到上面两个能力里。
- `commands-core`：「杀死玩家」原来带着饱腹护盾，挡不住 `/kill` 那一半搬到 `kaleidoscope-cookery` 的「饱腹代偿」。
- `content-registry`：举例换成还在引擎里的物品。
- `net-screens`：「动作的结果只告诉做的人」原来拿串架举例，换成合成书。
- `integrated-server`：「只有权威一侧知道的反馈」原来拿炒锅举例，换成 TNT。
- `multi-player`：「拿刀的是另一个人」原来看厨刀，换成测试模组的铁剑。
- `mod-events`：使用物品事件；「事件里的玩家信息」的草帽换成雕刻南瓜。
- `mod-item-actions`、`mod-effects`、`mod-block-physics`、`mod-menus`：上面补的口子。

## Impact

- `crates/world`、`crates/assets`、`crates/sim`、`crates/game`、`crates/server`、`crates/client`、`crates/protocol`（协议号）、`crates/modapi`、`crates/modlist`、`tools/食物导出`（去掉）、`tools/厨房导出`（新）。
