# 船和物理结构搬成模组

## Why

方块搭的船和它的物理内核是项目自己写的，不是原版的东西。用户 2026-12-26 定了做成模组，默认不装。

## What Changes

- 新模组 `mods/physics_structures`：物理线程、地形镜像、测试视图；物理内核 `crates/phys` 整个挪到它的 `phys/`，算法和数值不变。
- 模组接口 `modapi::client::sub_level`：模组登记一批会动的方块（在哪、有哪些、怎么照明），引擎出网格、画、切水面、当灯。原版和 NeoForge 没有对应的东西，名字照 Sable 的 `SubLevel`。画的那一半留在引擎里，没有模组登记时什么都不做。
- 客户端去掉 `--phys-ships`、`--phys-sea`，换成视图 `--ui-test physics_structures:{ships|sea}=<几艘>`；跑分等模组摆好再开始测。
- 玩家看不到变化：现在没有造船的办法，只有上面的视图会放船。

## Capabilities

### New Capabilities

- `physics-structures`：装上以后的船。
- `mod-sub-levels`：模组登记会动的方块。

## Impact

- `crates/phys`（挪走）、`crates/client`、`crates/modapi`、`crates/modlist`；协议和存档不变。
