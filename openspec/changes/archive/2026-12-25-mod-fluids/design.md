# Design

## Context

- 方块状态 `world::blocks::State` 有一个字节 `fluid`：低 4 位是量（1..8），16 下落、32 源、64 水、128 岩浆，8 位用满。
- 流动在 `crates/sim/src/fluid.rs`，到处用 `lava: bool` 分两支；桶按物品名分支（`uses.rs` 的 `use_bucket`、`client/interact.rs`、发射器）。
- 玩家：`Player::update_fluids` 记 `water`、`lava`、`eye_water`、`eye_lava`。
- 网格：流体面的第一个字里 16..19、25..30 位没用；层号写死在 `terrain.wgsl`。

对照的代码：`reference/原版源码-26.3` 的 `FlowingFluid`、`WaterFluid`、`LavaFluid`、`LiquidBlock`、`BucketItem`、`EntityFluidInteraction`、`LivingEntity.travelInFluid`；`reference/NeoForge-26.3` 的 `FluidType`、`BaseFlowingFluid`、`RegisterFluidModelsEvent`、`FluidModel`，以及 `Entity`、`LivingEntity`、`Player`、`LocalPlayer`、`BucketItem`、`FlowingFluid` 的补丁。

读到的几条不显眼的事实：

- 26.3 的 `FluidType.move` 默认返回 false；`isWaterLike` 为真走水的移动，否则**没有任何移动**（`LivingEntity.travelInFluid` 三支都不进，连重力都没有）。`isWaterLike` 默认是假，所以全用默认值的流体，玩家脚踩进去就动不了，但按跳跃仍然攒向上的速度。源码注释写明是有意的。
- 要不要走流体的移动，看脚所在那一格的流体；身体蹭到、脚那格不是流体时还是空中的移动。
- 倒出来的声音：`FluidType` 的 `BUCKET_EMPTY`，没有时是 `item.bucket.empty`。舀的声音：`BUCKET_FILL`，没有时不出声。
- 没有桶的流体，空桶点它的源：源被拿掉，手里还是空桶（`LiquidBlock.pickupBlock` 先换成空气，再返回空的物品）。
- 模组的桶放进发射器不会倒出来，当普通物品吐出去：`DispenseItemBehavior` 只给原版的桶登记了，模组要自己登记。发射器里的空桶能舀任何 `BucketPickup`。
- 能不能被别的流体顶掉（`BaseFlowingFluid.canBeReplacedWith`）：从上往下来、而且不是同一种。水：从上往下来、而且不是水。岩浆：高度够 4/9、来的是水。

## Goals / Non-Goals

**Goals:** proposal 列的每一样；水和岩浆的行为一刻不变；存档格式不变。

**Non-Goals（收尾时抄进 `debt.md`）：**

1. 流体相遇生成方块、流体存取能力、和科技储罐打通。
2. `FluidType` 里只登记不起作用的：密度、粘度、温度、亮度（方块的亮度由方块属性定，原版也是）、稀有度、`canDrown`、`canExtinguish`、`fallDistanceModifier`、`supportsBoating`、`canHydrate`、寻路类型、滴水石锥。
3. 生物、掉落物、船在模组流体里照空气算。
4. 眼睛在模组流体里的雾和屏幕叠加（`IClientFluidTypeExtensions`）。
5. 颜色只能是一个固定值，不能按位置算（`FluidTintSource` 的 `colorInWorld`）；`neoforge:fluid_container` 桶模型。
6. 流体标签、`getStateForPlacement` 按位置改流体。

## Decisions

### D1 流体编号和流体表

`State` 加一个字段 `liquid: u8`：0 没有、1 水、2 岩浆、3 起是模组流体，按登记顺序。`State.fluid` 的低 6 位照旧，模组流体的 64、128 两位都是 0，所以现有的 `State::water()`、`State::lava()` 对它都是假，没改到的地方把它当"有流体、不是水也不是岩浆"。结构体原来有 1 字节空隙，大小仍是 28 字节。

`Registry.fluids: Vec<FluidDef>` 按编号查。0 是空的，1、2 是水和岩浆，数值照原版（水：降 1、5 刻、看 4 格、能成源；岩浆：降 2、30 刻、看 2 格、不能）。流动代码只看这张表，加两处水和岩浆专有的：岩浆往上涨慢 4 倍、岩浆落到水上变石头。

模组流体最多 253 种，超出时登记报错。

### D2 登记接口

```rust
let ty = r.fluid_type("syrup", FluidTypeProps::of().can_swim(false).movement(slow));
let syrup = r.fluid("syrup", "flowing_syrup", ty, FluidProps::of().level_decrease_per_block(2).tick_rate(10));
let block = r.fluid_block("syrup", syrup, BlockProps::liquid());
let bucket = r.bucket("syrup_bucket", syrup, ItemProps::of().stacks_to(1));
```

- NeoForge 里源、流动、方块、桶用 `Supplier` 互相指；这里流体先登记，方块和桶登记时把自己写回流体表。一种流体最多一个方块、一个桶，登记第二个报错。
- 源和流动各有自己的 id，都查得到（`reg().fluid(id)` 返回编号和是不是源）。id 和已有的流体（含 `minecraft:water`、`flowing_water`、`lava`、`flowing_lava`）重名时报错。
- 数值检查照 `FluidType.Properties`：亮度 0..=15、粘度不能为负；另外每格降级 1..=8、流速至少 1 刻、找坡 1..=16（再大时递归的代价没有意义），不合法时报错，报错里有流体 id。
- `BlockProps::liquid()` 是水方块的属性（没有碰撞、硬度 100、活塞推了就没）。方块有 `level` 0..15，形状、挡光、能不能被替换照水的同一个 `level` 抄，发光取 `BlockProps` 的。类名是 `LiquidBlock`，`sim` 里就是 `Kind::Liquid`，放置、爆炸、计划刻走现有的分支。

### D3 流动

`fluid::Fluid` 的 `lava: bool` 换成 `kind: u8`，加 `lava()`、`water()`。字段改名让编译器找出全部使用点，逐个决定模组流体怎么算；不是移动、渲染、桶的地方一律"既不是水也不是岩浆"。同一种流体按编号比。

没有方块的流体倒不出来（原版 `createLegacyBlock` 是空气）。

### D4 桶

`Edits::pour(p, 桶名)` 的名字查不到水、岩浆、细雪时，按物品查流体表。`use_bucket` 和 `client/interact.rs` 对"是某种模组流体的桶"加一支：点到的方块外面那格倒（不能灌进含水方块）。`scoop` 按流体表给桶。发射器只改空桶（不用改代码，`scoop` 就是它用的），模组的桶照原版吐出去。

### D5 玩家

`Player` 加一个小结构 `Soak`：碰到的模组流体（最多记 4 种，一个人的碰撞箱里不会更多）、像水的最深多少、其余的最深多少、眼睛在哪种里、脚那格是哪种。`water`、`lava`、`eye_water`、`eye_lava` 只算真的水和岩浆，溺水、灭火、雾这些都不受影响。

- 在水里（`Entity.isInWater`）= 真水或 `isWaterLike` 的：入水声、清摔落距离、潜行下沉、水的移动。
- 游泳：`canSwim` 的流体和水一样能疾跑游泳；头在外面时不能疾跑。
- `move`：`fn(&mut dyn FluidMover, DVec3, f64) -> bool`，参数是方向和重力，返回真表示自己处理了。`FluidMover` 给速度、`move_relative`、`do_move`、是不是疾跑。登记在 `FluidTypeProps::movement`。
- 推力：每种流体各自累计，按 `motionScale` 乘；`canPushEntity` 为假不推。

只有水和岩浆时，每个判断和改动前逐个相同。

### D6 渲染

- `ClientRegistrar::register_fluid_model(流体, FluidModel { still, flowing, overlay, tint })`。同一种流体登记两次报错。没登记的写警告、画成缺失贴图。
- 贴图加在 `bake` 的 `extra` 后面，不动水和岩浆写死的层号。流动的贴图切成四块，静止的按 16×16 放；别的大小就近缩放到 16 和 32。
- 材质表最前面放模组流体：先每种一项近景的（`base` 静止层、`overlay` 隔玻璃层、`flags` 流动第一块的层号、`tint` 颜色），再每种一项远景的（和远处水面一样当不透明画）。没有模组流体时材质表和以前一样。
- 面的第一个字：编号减 2 放进 16..19 位（低 4 位）和 25..28 位（高 4 位），水和岩浆是 0。着色器看到不是 0 就查材质表。只有水才合并大片静止水面。

### D7 测试流体怎么进客户端

`modtest::testfluid::MOD`（`rmc_test_fluid`）是单独的 `ModDef`，不放进 `modlist::ALL`。client 从 dev-dependency 改成正式依赖 modtest，只有 `--ui-test` 的参数以 `fluids` 开头时，`hooks::load` 才把它加到模组列表最后。平常启动看不到它。

## Risks / Trade-offs

- 默认属性的流体玩家进去动不了：照 26.3 的实际行为，收尾说明里报告。
- 水和岩浆的行为变了没被发现：现有的流体、玩家测试一个不改；另外写一个对照测试，拿改动前的代码算出的一片水和一片岩浆逐刻的状态当基准。
- 网格热路径：多读一个字节、少一次位运算，收尾时和 main 对照。
