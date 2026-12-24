# 欠账

## design.md 的 Non-Goals

- **搬运的逻辑还在引擎里**。现在：搬起、放下、限制、减速、死亡时放下、存档（`CarryData`）都在 `sim/src/haul.rs`、`client/src/interact.rs`、`camera.rs`，模组只有画法。以后：冲刺后作为第一个迁移的老模块迁成 `mods/carryon` 的逻辑（要用的事件和命令由 sim 线的 `mod-interaction-events` 备好），迁完删掉下面「D7 的遗留衔接」三处。
- **实体渲染器、实体模型、方块实体渲染器的注册**（`EntityRenderersEvent.RegisterRenderers`、`RegisterLayerDefinitions`），**给别的实体加层**。现在：模组只能给玩家模型加层、经 `WorldGraphics::entity` 画已有的生物。以后：有模组要时加。
- **`RenderLevelStageEvent` 这类世界渲染各阶段的事件、粒子、物品的自定义渲染（`IClientItemExtensions`）、着色器**。现在：没有。以后：有模组要时加。
- **`RenderHandEvent` 的 `interpolatedPitch`、`swingProgress`、`equipProgress`，`RenderArmEvent`**。现在：画手事件只给手、变换、部分刻、手上的物品、光照、渲染状态。以后：有模组要时补字段。
- **物品栏里的小人（`gui/preview.rs`）、真实第一人称看到的身体（`realcam` 的 `Body::Bound`）、自己的影子上不画模组的层**。现在：这三处不画搬着的东西（和改动前一样）；真实第一人称的身体和影子照样走姿势处理器（手臂跟着搬运变），物品栏小人连姿势处理器也不走。以后：要时给 `preview.rs` 传真的上下文、把层的开关按场合细分。
- **老模块的枪自己画手时不触发画手事件**。现在：拿着老模块的枪时整段跳过 `hands.build`。以后：枪迁成模组时一起改。
- **Carry On 的模型覆盖（`modelOverrides` 默认 3 条）、脚本（`CarryOnScript`）、客户端配置**。现在：配置固定为默认值（`facePlayer` 假、`rotateEntitiesSideways` 假、`renderArms` 真），画的就是方块默认状态 `asItem` 的物品，没有脚本的变换。以后：迁逻辑时一起移植配置文件、模型覆盖和脚本。
- **性能验收**（`docs/冲刺.md` 临时例外第 3 条）。现在：只在 7.7 跑一次 `--bench` 和记录比。以后：冲刺后按 `docs/review-and-testing.md` 的规矩认真对照（每帧画手、画玩家模型多了一次事件分发和渲染状态的现算）。7.7 那一次 p99 帧时间是记录的 1.28 倍（5.47 对 4.28 ms），平均帧 1.05 倍，没到 1.5 倍、没另外对照（`bench.md`）。

## D7 的遗留衔接（逻辑迁成模组以后删）

- **`LocalPlayer::legacy_carry`**：客户端的 `ClientPlayer` 返回 `Inventory.carry`，模组靠它知道搬着什么。以后：改成读模组自己的数据附件 `carryon:carry_on_data`，删掉这个方法。
- **搬起的条件**：`interact.rs` 右键里，搬起之前问"模组列表里有没有 `carryon`"（`Hooks::has_mod`），加"Carry On 的按键按着没有，解绑了看潜行"（`modkeys::carry_key_down`，`main.rs` 每帧写进 `Interact.carry_key`）。以后：搬起的逻辑在模组里，这处判断删掉。
- **按键的状态**：jar 里是客户端每刻发包、服务端存 `keyPressed`；这里单进程，搬起时直接读按键的当前状态。以后：有了客户端到服务端的消息，照 jar 发包。

## 和 jar 对不上又没改的地方

- `doSneakCheck`（不在飞，且按着潜行键或姿势是潜行）用渲染状态的 `is_crouching` 近似；游泳 / 滑翔的 `Pose.SWIMMING`、`Pose.FALL_FLYING` 用 `is_visually_swimming || is_fall_flying` 近似。以后：渲染状态里补"按着潜行键""在飞"和姿势，或者模组能读玩家的姿势。
- `SizeHelper.getEntityWidth/Height` 的配置覆盖表没有移植，用实体自己的宽高。
- 显示场合 `Head`、`OnShelf` 的物品摆法烘焙时没有留，`WorldGraphics::item` 画出来和 `None` 一样。以后：烘焙物品模型时留下这两种摆法。
- `isChest` 的"`ChestBlock` 的子类"按注册表里方块的 `class` 等于 `ChestBlock` 判断，模组自己写的箱子子类认不出来。以后：注册表里有类的继承关系时改。

## 实施中发现但没做的

- `realcam.rs` 334 行算真实相机位置时调 `pose()` 传的是空上下文：只取头的矩阵，Carry On 只改手臂所以没影响；模组改头的姿势时真实相机不跟。以后：给它传真的上下文（要从 `realcam` 拿到物品栏和事件总线）。
- `hooks::load` 只从 `run/mods/` 读 jar，测试"不放 jar 也能启动"只能照它的步骤手工走一遍（`crates/client/src/scenario_carryon.rs`），`hooks::load` 以后改了步骤，这个测试不会跟着变。以后：给 `hooks::load` 加能指定目录的入口。
- 第一人称搬动物时 jar 两只手各画一遍，动物一帧画两次（照搬），多占一只动物的名额。
- 真实相机（`realcam` 的 `Body::Bound`，看得见自己身体的第一人称）搬着动物时：老写法 `carry::beast` 在这种模式下按第三人称的位置画羊，现在这条路径不调层（Non-Goals），羊不画了；搬方块时老写法本来就不画。以后：给 `Body::Bound` 调层时一起补上。
- 搬动物时每帧会克隆一次 `Mob`，`Verts::beasts` 每帧被 `mem::take` 取走后重新分配（7.2 自查）。没搬动物的帧不分配。以后：`Verts` 跨帧复用时连 `beasts` 的容量一起留着。
- 菜单页（按键设置等）没法用 `--ui-test … --out` 截图：截图条件要"已进世界、到第 60 刻"，`in:` 页面一打开就暂停，标题菜单上的页面不进世界（7.6）。按键页里有 Carry On 的分类只由场景测试覆盖。以后：截图条件加一种"菜单打开后第 N 帧"，走 `fix/` 分支。
