# 提案：farmers-dislikes-mod

## Why

用户 2026-12-26 定：不是原版 26.3 的东西搬出底层，做成模组。农夫琐事2 改的是原版的牛猪羊鸡狼狐、庄稼、桶和鸡蛋，现在写死在引擎的动物行为、方块更新、界面和存档里，靠 `world::old` 的开关在每一处判断装没装。

## What Changes

- 新模组 `mods/farmers_dislikes`：农场动物怕生、要喂、会饿、挤奶、下蛋、拱松露，夜里来偷的狼和狐狸，牧羊；老鼠、麻雀、稻草人；杂草、粪便、饲料槽、鸡笼、摆着的蛋、喂食器、地上的桶、熟肥、镰刀。默认不装，写进 `--mods` 才有。
- **BREAKING**：引擎原有的种类从 11 种减到原版的 8 种，模组类型的编号从 8 往上排；方块、物品、三种动物的名字变成 `farmers_dislikes:…`。旧存档里的这些东西读不出来（开发阶段允许，会写警告）。
- 模组接口补：
  - 给引擎自带行为的动物加行为（每局世界一份状态，跟着存档走），几个固定的时机：每刻、想事情时的四个位置、怕人的距离、右键、生下来、掉落。
  - 原版方块的事件，照 NeoForge 的名字：`BonemealEvent`；另加耕地随机刻、堆肥桶出东西两个原版没有事件的地方（原模组用 mixin）。
- 引擎里这些地方没有模组时照原版走，不再查开关。

## Capabilities

### New Capabilities

- `farmers-dislikes`：装上时的全部玩法。

### Modified Capabilities

- `entity-types`：原有种类 11 → 8，编号、计数、名单跟着变。
- `mod-entity-ai`：新增给原有动物加行为的需求。
- `mod-events`：新增骨粉、耕地随机刻、堆肥桶、吃完喝完的事件。
- `mod-attachments`：生物身上的附件能发给客户端。
- `mod-menus`：界面里能画动物和自己的字。
- `content-registry`：水瓶改由模组登记。
- `game-authority`、`player-data`：说过的提示不再是引擎的存档字段。
- `world-objects-sync`：奶桶变成模组的实体，只剩绳结。
- `vanilla-livestock`：条件从"没装农夫琐事2"改成没有模组改它们时。
- `commands-world-rules`：老鼠、麻雀那几条场景搬进 `farmers-dislikes`。

## Impact

`mods/farmers_dislikes`（新）、`crates/sim/src/{farm.rs,mob/farm.rs,mob/pest.rs}`（搬走）、`crates/sim/src/{mob/*,uses,grow,level,place,redstone,relocate,vitals}.rs`、`crates/world/src/{farm,extra,old,legacy}.rs`、`crates/game`、`crates/client/src/{things,save,mobs,clips,main}.rs`、`crates/client/src/gui`、`crates/client/data/farm`、`crates/assets/data/farm.bin`、`crates/modapi`、`crates/modlist`、`tools/农夫导出`。
