# 模型修复补丁（C 做，交给 A 应用）

来源：`research\审查\审查报告.md`。C 没碰 engine 和 `tools\*导出\`，改动都在本目录的副本里，`.patch` 是对原文件的 `diff -u`。
`*_改.*` 是改好后的整份文件；直接覆盖也可以，但只有在原文件之后没再改过时才行。

| 补丁 | 改哪个文件 | 修哪个问题 |
|---|---|---|
| `1_科技导出.patch` | `tools\科技导出\导出.py` | 科技流体桶显示成空桶；沉浸工程 12 种告示牌放下看不见 |
| `2_食物导出.patch` | `tools\食物导出\导出.py` | 玉米片块「吃剩」那格缺模型（紫黑） |
| `3_model.rs.patch` | `crates\assets\src\model.rs` | 模组模型里的 `"shade": false` 引擎不认（共 2809 处），这些面多了一层方向明暗 |
| `4_screen.rs.patch` | `crates\client\src\gui\screen.rs` | 家具页签名显示成 `furniture.itemGroup` |

应用：在 `rust-mc\` 下运行 `patch -p1 --binary < research\修复\N_xxx.patch`。
科技补丁是按你 2026-12-21 21:33 的版本做的，那一版已经删了大部分通用机械。

## 各补丁说明

**1 科技导出**
- **流体桶**：`neoforge:fluid_container` 原来只画空桶。现在照 NeoForge 的 DynamicFluidContainerModel 来画，新加的函数是 `fluid_bucket_model`：
  - 第 0 层是 `item/bucket`；
  - 第 1 层取流体静止贴图的第一帧，按 `neoforge:item/mask/bucket_fluid` 的形状抠出来，存成 `textures/<模型>__fluid.png`；
  - 写物品定义时补上 `tints[1]` 作流体颜色，类型是 constant。
- **流体贴图名**：沉浸工程有两种流体的贴图名和流体名不一样（反编译 IEFluids 查到的），见 `IE_STILL`：
  - `high_power_biodiesel` → `biodiesel_still`
  - `phenolic_resin` → `resin_still`
- **告示牌**：26.3 的告示牌是方块模型。新加的函数是 `ie_sign_state`：
  - 方块状态照原版橡木告示牌；
  - 模型 parent 用原版的 `template_*sign*`；
  - 贴图照食物导出里帆布告示牌那套 SIGN_MAP / HANG_MAP 重排（代码照抄过来）；
  - 立式告示牌另外补编辑界面背景 `gui/signs/<材料>`；吊牌原模组本来就缺这张图，所以不补。

**2 食物导出**
- 玉米乐事模组自己的 bug：引用写成了 `shepherds_pie_block_leftover`，实际文件名是 `..._leftovers`，原版游戏里这格也是紫黑。
- 修法：加了 `MODEL_FIX` 对照表，把引用改到正确的文件名。

**3 model.rs**
- 26.3 删掉了 `"shade"` 字段。Mojang 自己把原版 177 处 `"shade": false` 全部改成了 `shade_direction_override: "up"`（对比 1.21.1 和 26.3 两个 jar 核实过）。
- 修法：引擎读到 `shade: false` 时按同样规则换算成 `up`。只改了 148 行一处。

**4 screen.rs**
- 家具导出写进语言表的键是 `furniture.itemGroup.refurbished_furniture`，但第 99 行查的是 `furniture.itemGroup`。
- 修法：改成前者。改完页签显示「MrCrayfish的家具模组」。

## C 验证过的

- **两个导出脚本**：都在沙盒里先跑原版做基准，再跑改过的版本，然后逐条对比 .bin。
  - 原版的产出和 engine 现有文件逐字节相同。
  - 科技导出：`world/data/tech.bin` 不变。`assets/data/tech.bin` 新增 71 个文件（告示牌模型、贴图、界面背景，流体层贴图），改动 52 个（20 个桶的物品定义和模型、12 个告示牌方块状态）。
  - 食物导出：只改了 `blockstates/nachos_block.json`，「找不到的资源」少了这一条。
- **静态检查**（`tools\模型比对\审查资源.py`）：
  - 科技模组「没有任何几何」从 112 降到 100，少掉的就是 12 块告示牌；
  - 「模型文件缺失」降到 0。
- **预览图**：桶两层叠加并染色后颜色正常；告示牌贴图的排法和原版橡木告示牌一致。
- **两个 .rs 补丁**：只用 rustfmt 解析过语法，**没编译**（C 不能动 engine）。

## 要 A 做的

1. 打 4 个补丁。
2. 重跑 `tools\科技导出\导出.py` 和 `tools\食物导出\导出.py`。
3. 编译。
4. 在游戏里看：
   - 沉浸工程三种木材的告示牌：立式、墙上、悬挂、墙上悬挂四种，放下去能看到，编辑界面背景正常；
   - 创造物品栏里的流体桶有颜色；
   - 带 `shade:false` 的模组方块（比如家具、食物）明暗跟原版一致；
   - 玉米片块吃到最后一格不是紫黑；
   - 家具页签名显示正常。
5. 跑 `cargo test -p assets bake_everything`。

## 顺带发现（不在补丁里，你来决定要不要改）

- `client\src\home\ie.rs:1555` 里的 `fluid_tex()` 是拿流体名直接拼贴图路径的，所以 `high_power_biodiesel`、`phenolic_resin` 在储罐和界面里也找不到贴图。要按上面 `IE_STILL` 的对照表改。
- 下面两条是引擎贴图数组的设计问题，这次没有动：
  - 21 张动画贴图不会动：宽度不是 16，引擎只放第一帧；
  - 20 张大于 64 的贴图被隔点缩小，看着会糊。
