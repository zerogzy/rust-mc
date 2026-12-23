# Design

## Context

模组接口现在有：模组定义和加载（`ModDef`、`Registrar`）、事件、方块和物品注册、方块行为（`BlockBehaviour`）、附件、从 jar 读资源。缺两样：

- 物品只有属性（`ItemProps`：最多叠多少、耐久），没有行为。食物数值是按物品短名查的固定表（`sim::vitals::food`），模组物品查不到，吃不了。
- 方块实体（`sim::level::BlockEntity`）只有原版方块有：`has_entity`、`slots`、`fresh` 按 `Kind` 判断，`Kind::Mod` 一律没有。模组方块行为的右键只能返回“做了”或“没做”，打不开界面。

本变更是三天冲刺里 sim 线的第 1 段，例外规则见 `docs/冲刺.md`。范围是试点模组用得到的部分，不求把 `Item`、`BlockEntity` 的接口做全。客户端线（`mod-client-ui`）同时在另一个 worktree 里做。

对照的原版 26.3 类和方法（`reference/原版源码-26.3`）：

- 物品：`Item.finishUsingItem`、`Item.Properties.food`、`Item.Properties.usingConvertsTo`、`FoodProperties`（`nutrition`、`saturationModifier`、`canAlwaysEat`）、`Consumable`（`consumeSeconds`、`onConsume`）、`UseRemainder.convertIntoRemainder`、`FoodData.eat`、`Player.canEat`。
- 方块实体：`BlockEntityType`（`validBlocks`）、`EntityBlock.newBlockEntity`、`LevelChunk.setBlockState`（建和移除）、`BlockEntity.saveAdditional`、`loadAdditional`、`BlockEntity.preRemoveSideEffects`、`Containers.dropContents`、`BaseContainerBlockEntity`（`getContainerSize`、`getDefaultName`）、`ContainerOpenersCounter`（`onOpen`、`onClose`）。
- 容器界面：`ChestMenu`（`threeRows` 等）、`Player.openMenu`。

试点模组的事实都是从 jar 的字节码读出来的（`javap`，只读不执行）：

- Spooky Foods 1.0.3：32 个类，没有 Mixin。14 个物品各有一个 `Item` 子类，构造函数里写食物数值，`finishUsingItem` 里先调 `super` 再调一个过程类。
- Macaw's Furniture 3.4.2：57 个类，没有 Mixin，776 个方块、21 个方块类。柜台一族是 `Counter`（只有朝向和形状）、`StorageCounter`、`CupboardCounter`（都实现 `EntityBlock`，方块实体是 `StorageTileEntity`，27 格，菜单是 `ChestMenu.threeRows`）。

## Goals / Non-Goals

**Goals:**

- 模组物品能带食物数值、吃完换成的物品、吃完时的行为，名字和语义照 26.3。
- 模组方块能带有格子的方块实体：随存档、方块没了掉出来、右键打开现有的箱子界面、开关有回调。
- 两个试点模组照 jar 的实际行为移植：Spooky Foods 的 14 种食物，Macaw's Furniture 的 96 个柜台。
- 存档格式不变。
- 新代码尽量放新文件，少碰客户端线同时在改的文件。

**Non-Goals（没做的，收尾时逐条抄进 `debt.md`）：**

1. `Item.use`、`Item.useOn` 和耐久相关的物品行为（`hurtAndBreak` 等）。原版物品的用法仍是 `sim::uses` 里按名字写的那一套。
2. `Item.finishUsingItem` 的完整语义：原版的子类可以在 `super` 之前做事、不调 `super`、换掉返回的物品。这里固定为先做默认结算、再调行为，行为不能换返回的物品。
3. 方块实体的每刻回调（`EntityBlock.getTicker`、`BlockEntityTicker`）。
4. 方块实体里格子以外的自定义数据和它的 `saveAdditional`、`loadAdditional` 回调。要存自定义数据用方块实体上的附件（`mod-attachments`，已经随存档）。
5. 通用的 `MenuType`、`Screen` 注册，自定义界面布局。家具模组自己的 `FurnitureStorageContainer`、`FurnitureStorageScreeen`、`ContainerInit` 没有移植（`StorageTileEntity` 本来也不用它们）。
6. 比较器读模组容器（`hasAnalogOutputSignal`、`getAnalogOutputSignal`）。
7. 漏斗、投掷器等和模组容器对接（NeoForge 的物品能力，家具模组的 `FurnitureCapabilities`）。
8. 容器的自定义名字（铁砧改过名的方块物品放下后界面标题跟着变）。
9. 战利品表给箱子填东西（`RandomizableContainerBlockEntity` 的 `LootTable` 部分）。
10. 家具模组其余 680 个方块：水槽、橱柜、衣柜、抽屉、书架、书桌、桌子、椅子、沙发，以及坐下用的实体 `ChairEntity`、`CouchEntity`。
11. 家具模组物品的燃烧时间（`ItemBlock.getBurnTime` 返回 300）和 `CraftingItem` 的提示文字。
12. Spooky Foods 过程类里药水效果以外的分支：生成生物（`ender_egg` 的末影人、末影螨）、爆炸（`creeper_cake`）、粒子和声音（`sculk_steak` 等），以及引擎的 `Effect` 里没有的效果。
13. Spooky Foods 的合成配方：照现有读 jar 资源的做法能读多少算多少，读不了的记下来。
14. jar 里没移植的方块、物品的资源在启动时引起的警告。
15. 性能验收（逐组跑分、测波动），只在收尾对照一次。
16. 统一审查里没采纳的意见。

## Decisions

### D1 食物数值写在物品属性上

`world::blocks::builder::ItemProps` 加三个方法，照 `Item.Properties`：

- `food(FoodProps)`：`FoodProps { nutrition, saturation_modifier, can_always_eat }`，照 `FoodProperties.Builder` 的 `nutrition`、`saturationModifier`、`alwaysEdible`。
- `consume_seconds(f32)`：照 `Consumable.Builder.consumeSeconds`，不写是 1.6。刻数 = 秒数 × 20 取整。
- `using_converts_to(名字)`：照 `Item.Properties.usingConvertsTo`。名字在所有模组注册完以后再解析，解析不到时启动失败。

`world::blocks::Item` 加对应的字段。`sim::vitals::food` 现在按短名查固定表，改成：先查固定表，查不到再看物品自己带的食物数值。这样原版食物走的路一步不变（规格里“原版食物不受影响”守着它）。

没选的做法：把模组食物也加进固定表。固定表按短名查，模组物品的短名可能和原版重名。

### D2 物品行为是一个 trait，注册时带上

新文件 `crates/sim/src/item_behavior.rs`：

```rust
pub trait ItemBehaviour: Send + Sync + 'static {
    /// 照 26.3 Item.finishUsingItem：吃完、默认结算做完以后调一次。
    fn finish_using_item(&self, c: &mut ItemCtx) {}
}
```

`ItemCtx` 给出：玩家的饥饿值、饱和、身上的效果（只读），玩家位置，`random_float()`，以及交出 `Cmd` 的方法。交出的命令和事件处理器的命令走同一条执行路径，所以药水效果用现有的 `Cmd::Potion`。

`Registrar` 末尾加 `item_with(path, props, behaviour) -> ItemKey`。原来的 `item(path, props)` 不动。行为表按物品下标放，没带行为的是空，吃完时只多一次判空。

以后加 `use_`、`use_on` 时在这个 trait 上加带默认实现的方法，已有的模组不用改。

随机数：`ItemCtx::random_float()` 取世界的随机数（和 `BlockCtx::random_float` 同一个来源）。模组字节码里的 `Math.random()` 一律换成它，测试才能复现。这是有意不照搬的地方。

### D3 吃完的结算顺序

照 `Consumable.onConsume` 加上试点模组 `finishUsingItem` 的写法（先 `super` 再过程类）：

1. 加饥饿值和饱和（`FoodData.eat`）。
2. 数量减 1，换成 `using_converts_to` 的物品（`UseRemainder.convertIntoRemainder`）；创造模式跳过这一步。
3. 调 `finish_using_item`，执行它交出的命令。

吃的流程现在在 `crates/client/src/interact.rs` 的 `eat`。结算部分写成 `item_behavior.rs` 里的函数，`eat` 吃完的地方调它。场景测试要走真实的吃的流程（按住使用键、到时结算），不另写一套只给测试用的结算：只和结算有关的场景放 `crates/sim/tests/scenario_item_behavior.rs`，要走按键和计时的场景放 client 的 `#[cfg(test)]` 模块 `scenario_item_behavior`（用 `crates/client/src/testkit.rs`，和现有的 `scenario_mod_events` 模块同样做法）。

### D4 方块实体类型是“注册表里的一条”，记录复用现有的

新文件 `crates/sim/src/block_entity.rs`：

```rust
pub struct BlockEntityType {
    pub blocks: Vec<BlockKey>,      // 照 BlockEntityType.validBlocks
    pub slots: u8,                  // 9 的倍数，9..=54
    pub title: &'static str,        // 照 getDefaultName 的翻译键
    pub on_open: Option<fn(&mut BlockCtx, IVec3)>,   // 照 ContainerOpenersCounter.onOpen
    pub on_close: Option<fn(&mut BlockCtx, IVec3)>,  // 照 ContainerOpenersCounter.onClose
}
```

`Registrar` 末尾加 `block_entity(path, BlockEntityType)`。全部模组注册完以后检查（格子数、方块重复、方块没注册），不过就启动失败。检查完建一张按方块下标的表，查一个方块属于哪种类型是一次下标访问。

世界里的记录就用现有的 `sim::level::BlockEntity`（`items` 按格子数开）。这是有意不照搬的地方：原版每个方块实体是一个类的实例，`newBlockEntity` 返回它；这里没有 `newBlockEntity` 回调，模组给的是“类型的数据”。原因是现有的存档、掉落、界面都认这一个结构，复用它存档格式就不用变。模组要挂自己的数据用附件。

`level.rs` 里 `has_entity`、`slots`、`fresh` 现在按 `Kind` 判断，对 `Kind::Mod` 加一步查类型表。

### D5 建、移除、掉落走现有的那一段

`level.rs` 写方块的地方已经有“换成别的方块时移除方块实体、`items` 掉出来”的处理（原版箱子在用）。模组方块实体走同一段，不另写。“同一个方块只改属性时留着”照现有箱子的判断。掉落位置照 `Containers.dropContents`（在这一格里随机），现有实现和它不一样的地方不在本变更里改，记进 `debt.md`。

### D6 存档格式不变

`crates/client/src/save.rs` 里方块实体的记录（`items`、`data`、附件等）看起来和方块是哪一类无关，模组方块实体应该直接能存。第 4 组的第一个任务先确认这一点。确认下来要改格式的，停下报告用户（存档不兼容的修改要先问）。

测试两条：存下读回一样；用 main（`de98bc8`）的代码写出来的一份小存档读得出来。旧存档的固定数据在第 4 组开头、还没改存档相关代码时生成，提交进测试数据目录。

### D7 打开容器复用箱子界面

`BlockCtx` 加 `open_container()`（对应 `Player.openMenu`）。`uses.rs` 的 `mod_use` 看到行为调了它，就返回 `Did::Open(Menu::Chest(pos, None))`。不加新的 `Menu` 变体：客户端的箱子界面、放进拿出、快速移动都已经认 `Menu::Chest`。

客户端 `gui/screen.rs` 改两处：排数按方块实体的格子数算（27 是 3 排，54 是 6 排；1、2、4、5 排照 `ContainerScreen` 的画法，从 `generic_54.png` 截出需要的排数）；标题对模组方块实体用类型的翻译键。

### D8 开关回调挂在现有的开关处理上

`uses.rs` 的 `Edits::view` 已经在界面开关时维护 `viewers`。在 `viewers` 从 0 变 1、从 1 变 0 的地方，对模组方块实体调类型的 `on_open`、`on_close`。回调拿到 `BlockCtx`，放声音用现有的 `sound`。

### D9 两个试点模组照 jar 原样移植

结构照 `mods/mcwwindows`：`lib.rs`（`ModDef`、注册）、`table.rs`（从字节码读出来的数据）、行为代码，文件头写来源（模组名、版本、类的路径、改了什么）。资源用 `resources_from_jar`。要读 jar 的测试（覆盖测试）照 `mods/mcwwindows/tests/jar_coverage.rs` 的做法写：找不到 jar 直接失败，同一个提交里加进 `tools/ci/test.ps1` 开头的本机测试清单。

照搬的地方（包括原模组没起作用的代码）：

- `StorageCounter.tick`、`CupboardCounter.tick` 的参数是 `java.util.Random`，对不上原版的 `tick` 签名，游戏从来不调它。所以不移植，也不给柜台排计划刻。
- `setPlacedBy` 里取了物品的名字但没有用，等于什么都没做，不移植。
- `StorageTileEntity` 的 `openerCountChanged` 是空的，开关不改方块状态。
- `StorageCounter.useItemOn` 拿着自己这种方块时返回 `PASS`，拿着别的柜台时照样打开界面。
- `Counter.getStateForPlacement` 的 `facing` 用玩家朝向，不取反。

Spooky Foods 的 14 个过程类，写规格时只看了 4 个（`ashen_apple`、`ender_egg`、`creeper_cake`、`sculk_steak`）。其余 10 个在第 3 组用 `javap` 读出来写进 `table.rs`。读出来的数值和规格对不上时，先改规格（单独提交）再写代码。

### D10 和客户端线同时改的文件

两条线都会改 `crates/sim/src/hooks/mod.rs`、`crates/modapi/src/lib.rs`、`crates/modlist/src/lib.rs`、`crates/client/src/main.rs`、`crates/client/src/gui/screen.rs`。本变更的规矩：

- 新类型、新逻辑放新文件（`item_behavior.rs`、`block_entity.rs`、两个模组 crate）。
- `Registrar` 只加方法，加在 `impl` 的末尾；`modapi` 的导出加在末尾；`modlist::ALL` 的新项加在末尾。
- `gui/screen.rs`、`interact.rs`、`main.rs` 里只改必须改的那几行，不顺手整理周围的代码。
- 后合回 main 的一方在 merge main 时解决冲突，冲突里两边的新增都留着。

### D11 做不完时怎么砍

组的顺序是 1 准备、2 `item-behavior`、3 `ls-spooky-foods`、4 `block-entity`、5 `mcwfurnitures`、6 收尾。2026-12-24 14:00 还没做完的组整组砍掉，从后往前砍（先砍 5，再砍 4）。砍一组时把对应能力的规格目录从变更里拿掉（单独提交，说明里写依据 `docs/冲刺.md`），已经写了一半的代码不合进来，在 `debt.md` 和收尾说明里写清楚。第 6 组不砍。

## Risks / Trade-offs

- [存档记录可能和方块类别有关，模组方块实体存不进去] → 第 4 组第一个任务先确认；要改格式就停下问用户。
- [吃的流程在 client 里，`testkit.rs` 可能推不动“按住使用键若干刻”] → D3：先看 `testkit.rs` 现有的能力，缺的在测试辅助里补；实在测不到的场景在场景对照表里写明由端到端试玩的哪一步覆盖。
- [引擎的 `Effect` 没有夜视等效果，Spooky Foods 的效果移植不全] → 没有的效果不加，逐条记 `debt.md`；规格里的具体场景只用了引擎已有的效果（抗火、中毒、抗性提升、生命恢复）。
- [jar 里 680 个没移植方块的资源在启动时刷警告，或拖慢启动] → 第 5 组启动一次看日志，条数记 `debt.md`；慢到展示时看得出来才处理。
- [漏斗、比较器不认模组容器，玩家把漏斗接到柜台上没反应] → Non-Goals 第 6、7 条，展示时不演示。
- [箱子界面 1、2、4、5 排没有现成布局] → 试点只用 3 排；其余排数有场景守着，画法照 `ContainerScreen`。
- [和客户端线在 `gui/screen.rs`、`Registrar` 上冲突] → D10；后合回的一方解决。
- [只移植了家具模组 776 个方块里的 96 个，创造模式物品页比原模组少很多] → 展示时说明是试点范围，其余记 `debt.md`。
- [复用现有的方块实体结构，以后要做每刻回调、自定义数据时可能要返工] → 接受。以后按 `BlockEntityType` 加回调字段，世界里的记录不用变。
