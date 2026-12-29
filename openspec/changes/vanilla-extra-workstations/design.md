# 设计

## D1 烟熏炉、高炉就是引擎的熔炉

用 `BlockProps::engine_class`，类链写 `SmokerBlock>AbstractFurnaceBlock>…`、`BlastFurnaceBlock>AbstractFurnaceBlock>…`。放置、走刻、界面、漏斗、比较器、存档、配方书全走引擎现有的 `Kind::Furnace`，不另写一份。比较器读不读得到是注册时写进状态表的，模组方块要自己标 `has_analog_output_signal`，读多少由引擎算。

- 燃料：26.3 `ContextIntProviders.cooking`，方块在 `FAST_FURNACE` 里时燃烧时间除以 2（整数除法），`CookingFuel.speedMultiplier` 是 2。引擎的 `cook_in` 已经把烧炼时间减半，`tick_furnace` 的燃料没有减，补上（`Rules::fuel_in`）。
- 能烧什么：`Rules::smelt_in` 按名字猜，26.3 的高炉配方还有马铠、鹦鹉螺铠（没有耐久），补上；盔甲在 `rules.json` 的烧炼表里没有（导出时引擎还没有盔甲），三条烧成粒的配方把材料写全，没有的物品读的时候略过，熔炉也跟着能烧了；用官方 jar 的 `recipe/` 逐条核对（本机测试）。
- 冒烟和声音：模组写 `animate_tick`，照 `SmokerBlock`、`BlastFurnaceBlock`。`tick_furnace` 里服务端放的 `block.furnace.fire_crackle` 只给熔炉。
- 发光：`get_light_emission`，点着 13。

## D2 其余七种是模组方块

照 26.3 各自的类写 `BlockBehaviour`。数值照 `Blocks.java`，燃料照 `Items.java`（木头的五种 300 刻），着火照 `FireBlock.bootStrap`（只有讲台 30、20）。

- 砂轮的形状：`GrindstoneBlock.makeShapes` 的朝北贴墙一份，按 `Shapes.rotateAttachFace` 转。放在哪都站得住（`canSurvive` 恒真）。
- 讲台：碰撞和轮廓不同；`powered` 时弱信号 15，朝下的强信号 15；拿着东西右键空讲台是 `CONSUME`；主手空着是 `PASS`，轮到副手（`LecternBlock.useItemOn`）。光照按形状挡（`useShapeForLightOcclusion`，`BlockBehaviour` 加这个方法）。标成比较器可读，没有书时读到 0，不会读到它的弱信号。
- 酿造台：发光 1，冒烟；没有瓶子。26.3 里它有方块实体，活塞推不动，这里用 `Push::Block` 达到同样效果，等做药水时再加方块实体。讲台同样。

## D3 掉落和标签

- `sim::loot::official` 现在只读模组补的原版生物的表，加上方块的（`loot_table/blocks/<名字>.json`），模组 jar 里有同名的用 jar 的。读不到官方 jar 时写一条警告，掉方块自己的物品做不到，什么都不掉，和生物一样。
- `Builder::tags` 只在有模组 jar 标签文件时重建。模组往 `minecraft` 里加了方块时也重建：原样写法在 `data/vanilla_tags.json`，里面本来就有这 9 种的名字。

## D4 钟

- `Edits` 里右键的判断换成 `isProperHit`：落地的只有正反两面，单墙、双墙的只有两个侧面，吊着的四面都行。
- 贴墙的钟，邻居变了照 `BellBlock.updateShape` 在单墙、双墙之间换；引擎原来只会整个掉下来。判断双墙那一边还在不在，原版看的是邻居背对钟的那一面，照搬。
- 事件 `BellRing { pos, dir, by_player }`：玩家敲、红石敲都发，只在服务端发（`Level.client_side` 为假）。客户端预测时草稿 `Level` 上照样留下声音和晃动，`Predictor::discard` 会丢掉它们，玩家只听到服务端那一次，和原版一样。NeoForge 没有对应的事件，名字自己起，写在文档注释里。

## D5 没有界面的五种

右键返回 `Consume`：不开界面，也不会把手里的方块放上去（原版右键它们也放不上去，要潜行）。这是暂时的偏差，记在 `debt.md`。

## D6 创造模式物品页

照 `CreativeModeTabs` 进功能方块页，讲台另进红石页。`vanilla_tab_accept` 加 `functional_blocks`、`redstone_blocks` 两个页名，接在页尾（原版插在中间，和前面几个变更的做法一样）。

## D7 测试

- 场景测试在 `mods/vanilla_extra/tests/scenario/workstations.rs`；要官方 jar 的在 `workstations_jar.rs`，加进 `tools/ci/test.ps1` 的清单。
- 贴图、模型读得到：`crates/client/src/scenario_vanilla_extra.rs` 加 `jar_` 开头的。
- 端到端：用现成的 `--ui-test script:`（单人，服务端在自己的线程上），脚本是本目录的 `workstations.json`，不加测试视图。九种都摆上，点着和没点着的炉子各一个，砂轮三种贴法，讲台四个朝向，白天夜里、远近各拍；炉子的冒烟连拍 8 张。
