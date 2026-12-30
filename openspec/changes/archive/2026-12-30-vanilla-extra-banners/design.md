# 设计

对照的源文件（`reference/原版源码-26.3/net/minecraft/`）：`world/level/block/{AbstractBannerBlock,BannerBlock,WallBannerBlock}`、`world/level/block/entity/{BannerBlockEntity,BannerPattern,BannerPatternLayers}`、`world/item/BannerItem`、`world/item/crafting/BannerDuplicateRecipe`、`core/cauldron/CauldronInteractions.bannerInteraction`、`world/level/saveddata/maps/{MapBanner,MapItemSavedData}`、`world/item/MapItem.useOn`、`world/entity/raid/Raid.getBannerComponentPatch`、`client/renderer/blockentity/BannerRenderer`、`client/renderer/special/BannerSpecialRenderer`、`client/model/object/banner/*`。

## D1 方块实体挂在底层的方块上

旗帜方块由底层注册，模组手里没有它们的 `BlockKey`。`Registrar` 加 `existing_block(id)`：按完整 id 取已经注册的方块的键，没有这个方块时启动失败，报错带 id。

类型用 `BlockEntityType::new(…, 9, …).not_container().synced_data().copies_components()`。原版旗帜没有格子；引擎的格子数最少 9，`not_container` 以后漏斗碰不到，9 个空格子不进存档。不为它放宽格子数的规则。

`Level::drops` 里照组件掉落现在只对 `Kind::Mod` 的方块生效，改成看方块实体类型的 `copies_components`，不看方块是谁注册的。中键同样。

## D2 旧存档

原版读区块时给没有数据的旗帜建一个空的方块实体（`LevelChunk` 按方块状态补）。引擎只画有记录的方块实体，所以没有记录的旗帜看不见。两种来路：

- 改过的格子（玩家放的、旧存档里的）：`Level::adopt` 读档时已经按 `has_entity_at` 补，把类型表的判断从只看 `Kind::Mod` 放宽到原版的普通方块就行。
- 生成的结构里的（掠夺者前哨站、末地城，以后的村庄）：不在改过的格子里，`adopt` 走不到。画的那一侧遇到只由渲染器画、又没有记录的方块，用默认数据画；服务端要用到时由 `Edits::entity` 现建。结构模板里旗帜自带的图案由村庄那条线读模板的方块实体数据时给。

## D3 画法

`BlockEntityType::renders_block()`：这种方块不画烘好的模型，只由渲染器画（对应原版 `RenderShape.INVISIBLE` 加 `BlockEntityRenderer`）。区块网格里跳过它；选中框、破坏粒子、地图颜色照旧。原版 64 格以外不画方块实体，这里一样。

旗杆、横杆、旗面三个盒子照 `BannerModel`、`BannerFlagModel`，64×64 贴图。旗面的转角 `(-0.0125 + 0.01 × cos(2π × phase)) × π`，`phase = (floorMod(x×7 + y×9 + z×13 + 世界时间, 100) + 部分刻) / 100`。物品里的 `phase` 是 0。

图案层和旗面在同一个位置，原版靠先后次序和"深度相等也画"带透明度叠上去。图案贴图有半透明的像素（边缘多是 191/255，渐变从 0 到 255 都有），引擎的不透明那一遍只会整个画或整个丢；半透明那一遍能按次序叠，但光照走另一套，一面旗最多要画 18 遍。所以把叠好的一面旗合成一张 64×64 的贴图：

- 合成在 CPU 上做，照原版的混合：`banner_base`，再乘底色叠 `base`，再按次序乘颜色叠各层，最多 16 层；在 sRGB 数值上按透明度混合，结果不透明。
- 合成的图放在界面图集里的固定格子（告示牌的字也是从那里画到世界里的）。格子最多 256 个，按（底图、底色、各层）查，不够时换掉最久没用的。一帧里不同的旗超过 256 种时，多出来的只画底色。
- 模组接口：`WorldGraphics::face_layered(四边形, 底图, 各层)`，层是登记过的贴图加颜色。物品用 `register_special_model(物品, 函数)`（对应 `SpecialModelRenderer`）：给一叠物品，返回带叠层贴图的四边形，摆法用这种物品原来的。手里、地上、头上、物品栏图标都走它。

挖掘时的裂纹引擎只画在区块网格上，方块实体画的方块都没有裂纹，旗帜照这个现状，记进 `debt.md`。

## D4 图案表

世界里用的贴图要在启动时登记，那时还没读资源，所以图案的名字写成代码里的一张表，用读 jar 的测试对着 `banner_pattern/*.json` 核对（名字、`asset_id`、`translation_key`）。规则层不依赖图案存不存在：层里存图案 id 和颜色名。表里没有的图案（数据包加的）不画那一层，别的层照画，记进 `debt.md`。

## D5 地图标记

`Map` 加一串旗帜标记（位置、颜色、名字），存档里是可选字段。右键的规则照 `toggleBanner`：图内 63 像素以内；已经有一样的就去掉；标记到 256 个不再加。拿在手里画图时照 `checkBanners` 去掉已经不在的。

## D6 性能

200 面旗在视野里时，和同一处换成底层静止旗帜比帧时间。规格不写线，数字记进 `bench.md`；慢超过 0.5 毫秒时查原因。
