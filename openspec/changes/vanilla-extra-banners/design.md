# 设计

对照的源文件（`reference/原版源码-26.3/net/minecraft/`）：`world/level/block/{AbstractBannerBlock,BannerBlock,WallBannerBlock}`、`world/level/block/entity/{BannerBlockEntity,BannerPattern,BannerPatternLayers}`、`world/item/BannerItem`、`world/item/crafting/BannerDuplicateRecipe`、`core/cauldron/CauldronInteractions.bannerInteraction`、`world/level/saveddata/maps/{MapBanner,MapItemSavedData}`、`world/item/MapItem.useOn`、`world/entity/raid/Raid.getBannerComponentPatch`、`client/renderer/blockentity/BannerRenderer`、`client/renderer/special/BannerSpecialRenderer`、`client/model/object/banner/*`。

## D1 方块实体挂在底层的方块上

旗帜方块由底层注册，模组手里没有它们的 `BlockKey`。`Registrar` 加 `existing_block(id)`：按完整 id 取已经注册的方块的键，没有这个方块时启动失败，报错带 id。

类型用 `BlockEntityType::new(…, 9, …).not_container().synced_data().copies_components()`。原版旗帜没有格子；引擎的格子数最少 9，`not_container` 以后漏斗碰不到，9 个空格子不进存档。不为它放宽格子数的规则。

`Level::drops` 里照组件掉落现在只对 `Kind::Mod` 的方块生效，改成看方块实体类型的 `copies_components`，不看方块是谁注册的。中键同样。

## D2 旧存档

原版读区块时给没有数据的旗帜建一个空的方块实体（`LevelChunk` 按方块状态补）。引擎只画有记录的方块实体，所以旧存档里的旗帜不补就看不见。读区块时，类型标了"不画烘好的模型"的方块没有记录的，补一份默认的。别的类型不补，行为不变。

## D3 画法

`BlockEntityType::renders_block()`：这种方块不画烘好的模型，只由渲染器画（对应原版 `RenderShape.INVISIBLE` 加 `BlockEntityRenderer`）。区块网格里跳过它；选中框、破坏粒子、地图颜色照旧。原版 64 格以外不画方块实体，这里一样。

旗杆、横杆、旗面三个盒子照 `BannerModel`、`BannerFlagModel`，64×64 贴图。旗面的转角 `(-0.0125 + 0.01 × cos(2π × phase)) × π`，`phase = (floorMod(x×7 + y×9 + z×13 + 世界时间, 100) + 部分刻) / 100`。物品里的 `phase` 是 0。

图案层和旗面在同一个位置，原版靠先后次序和"深度相等也画"叠上去。引擎的批次不保证次序，做法等读完客户端的画图批次后定：能按次序提交就照原版；不能就把叠好的一面旗合成一张贴图，按（底色、各层）缓存。两种画出来要逐像素一样。定下来后改这一节，再写实现。

## D4 图案表

启动时从官方 jar 读 `banner_pattern/*.json`（`asset_id`、`translation_key`）和 `tags/banner_pattern/**`。规则层不依赖图案存不存在：层里存图案 id 和颜色名。读不到 jar 时表是空的，旗帜只画底色。

## D5 地图标记

`Map` 加一串旗帜标记（位置、颜色、名字），存档里是可选字段。右键的规则照 `toggleBanner`：图内 63 像素以内；已经有一样的就去掉；标记到 256 个不再加。拿在手里画图时照 `checkBanners` 去掉已经不在的。

## D6 性能

200 面旗在视野里时，和同一处换成底层静止旗帜比帧时间。规格不写线，数字记进 `bench.md`；慢超过 0.5 毫秒时查原因。
