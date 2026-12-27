# 提案：better-animals-plus-mod

## Why

用户 2026-12-26 定：不是原版 26.3 的东西搬出底层，做成模组。Better Animals Plus 的十二种动物还编在引擎里（种类编号、数值、模型、物品、配方），`old-mods-off` 只是默认不启用。

## What Changes

- 新模组 `mods/betteranimalsplus`：鹿、驯鹿、瞪羚、野猪、棕熊、黑熊、野狼、郊狼、獾、松鼠、雉鸡、火鸡，和它们的肉、皮毛、鹿角、蛋、刷怪蛋；类型、数值、模型、贴图、掉落、配方、自然生成的名单都在模组里。默认不装，写进 `--mods` 才有。
- **BREAKING**：引擎原有的种类从 23 种减到 11 种，模组类型的编号从 11 往上排。物品和动物的名字从短名变成 `betteranimalsplus:…`，旧存档里的这些动物读不出来（开发阶段允许，会写警告）。
- 模组接口补三样：实体类能登记一份 `Wild`，走引擎自带的动物行为；群系修改器能问是哪个气候带；渲染器能加一层发亮的眼睛（原版 `EyesLayer`）。
- 引擎里写死的十二种的名字（谁怕人、谁打人、谁能骑、谁掉什么）去掉，换成种类自己带的数据。
- 原版狐狸不再猎雉鸡，原版狼不再吃鹿肉、雉鸡肉：引擎不认得模组的东西，照原版。
- 电脑雷达和命令里农夫琐事2 的动物从 `betteranimals:` 改成 `farmers_dislikes:`，模组类型报全名。

## Capabilities

### New Capabilities

- `better-animals-plus`：装上时多出来的十二种动物。

### Modified Capabilities

- `entity-types`：原有种类的个数、编号、名单；新增 `Wild`。
- `mod-worldgen`、`waddles`：寒冷带原有的从 5 项变成 2 项；「名单删空」改用寒冷带。
- `mod-entity-ai`：说明走引擎自带行为的类型不经过 Goal 选择器。
- `entity-rendering`：新增发亮的眼睛；对照用的鹿换成老鼠。

## Impact

`mods/betteranimalsplus`（新）、`crates/sim/src/mob/*`、`crates/sim/src/hooks/{entity,worldgen}.rs`、`crates/modapi`、`crates/client/src/{mobs,modmobs,main}.rs`、`crates/client/data/mobs.*`、`crates/world/{src/extra.rs,data/legacy_ids.tsv}`、`crates/assets`（`extra.bin` 删掉）、`crates/modlist`、`tools/生物导出`。
