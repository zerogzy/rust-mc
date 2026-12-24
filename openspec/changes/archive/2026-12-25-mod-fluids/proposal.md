# Proposal

## Why

游戏里能在世界里流的只有水和岩浆，两种写死在代码里：流动、桶、玩家在里面怎么动、网格和着色器都按"是不是岩浆"分两支。模组带自己的流体（糖浆、原油、熔化的金属）时没有地方登记，兼容桥也没法把 jar 里的 `FluidType`、`BaseFlowingFluid`、`LiquidBlock`、`BucketItem` 接进来。这是三天冲刺第三波的一块，范围照第三波范围的 `mod-fluids` 小节。

## What Changes

- 流体的注册，名字和默认值照 NeoForge 26.3：
  - `FluidType`（`Registrar::fluid_type`）：`FluidType.Properties` 的全部属性都能登记、查得到；这次起作用的是 `isWaterLike`、`canSwim`、`canPushEntity`、`motionScale`、`move` 和桶的两个声音，其余只登记。
  - 流体（`Registrar::fluid`）：一次登记源和流动两种，照 `BaseFlowingFluid.Properties`：每格降几级、流速、找坡看多远、爆炸抗性；能不能生成新的源照 `FluidType.canConvertToSource`。
  - 流体方块（`Registrar::fluid_block`，照 `LiquidBlock`）和桶（`Registrar::bucket`，照 `BucketItem`）。
- 世界里的流动：现有水和岩浆的那份代码改成按流体查表，登记的流体走同一份。水和岩浆的行为不变。
- 桶：模组流体的桶能倒出来，空桶能把源舀回来；发射器里的空桶也能舀。
- 玩家：在模组流体里按 `FluidType` 走：像水的走水的移动、能疾跑游泳；写了 `move` 的走它自己的；两样都没有的照 NeoForge 26.3 在里面动不了。会被水流推。
- 客户端：`register_fluid_model`（照 `RegisterFluidModelsEvent`）登记静止、流动、隔玻璃三张贴图和颜色，贴图从 jar 读，网格、半透明、动画走水的那条路；远景也用它自己的贴图和颜色。
- 存档：模组流体就是普通的方块状态，存档格式不变，旧存档照样读。
- 试点：没有试点 jar，用测试模组 `rmc_test_fluid`（`crates/modtest`）登记三种流体；视图 `--ui-test fluids:show` 截图，`fluids-play:*` 走真实输入倒出来、舀回去、走进去。

## Capabilities

### New Capabilities

- `mod-fluids`：流体类型、流体、流体方块、桶的登记，世界里的流动，玩家在模组流体里的移动，客户端贴图和着色，存档。

### Modified Capabilities

（没有。照 `docs/冲刺.md` 的例外 6，不改已有能力的规格。）

## Impact

- `crates/world`：新文件 `blocks/fluids.rs`（流体表和登记）；`State` 加一个字节的流体编号（结构体大小不变）；`mesh.rs` 的流体面带上编号。
- `crates/sim`：`fluid.rs` 按编号查表；新文件 `hooks/fluid.rs`（登记接口）、`player/fluids.rs`（在模组流体里的移动）；`player.rs`、`uses.rs`、`redstone.rs`、`collide.rs` 和其余看"是不是岩浆"的地方。
- `crates/modapi`：导出类型，新文件 `client/fluid.rs`。
- `crates/assets/src/bake.rs`、`crates/gfx/shaders/terrain.wgsl`、`crates/client`（`interact.rs`、`main.rs` 加几行，新文件 `modfluids.rs`、`fluid_play.rs`）。
- `crates/modtest` 加 `testfluid.rs`；client 正式依赖 modtest，只有 `--ui-test fluids*` 时才装进去。
- 性能：流动、网格每格多查一次表。验收照例外 3 欠着，收尾对照一次。
- 不做：流体相遇生成方块（`FluidInteractionRegistry`）、流体存取能力、和科技模块储罐打通（`crates/sim/src/tech/fluid.rs` 不动）。
