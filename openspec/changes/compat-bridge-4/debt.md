# compat-bridge-4 欠的

做的时候知道、这次没做的。每条写清现在是什么样、碰到会怎样。

## 行为上和原版或规格有出入的

- **群系修改器读不出来时写的是警告，不是错误。** 规格「群系修改器」写"写一条带文件名或类型名的错误"。json 缺字段或 `modify` 抛异常时这一份确实不生效、日志里有一条带文件名和类型名的话，但级别是引擎 `sim/src/hooks/entity.rs` 里现成的警告（移植版的修改器也走这条）。要改成错误得动引擎那一处，会连带改移植版的行为，这次没动。
- **Goal 的回调里读不到亮度。** `getRawBrightness` 在落脚点打分和生成规则里是引擎的值，在 Goal 的回调（`canUse`、`tick` 等）里是 0：引擎的 Goal 回调手里没有亮度。Waddles 不在 Goal 里读亮度。
- **继承原版 Goal 只重写 `canUse` 的，继续条件走的是引擎那条自己的。** 原版里没重写 `canContinueToUse` 的 Goal 默认回头调 `canUse`（会走到模组重写的那个）；这里没重写的方法直接走引擎那条，引擎那条有自己的继续条件时不会再问模组的 `canUse`。Waddles 的 `EntityAIExtinguishFire` 继承 `PanicGoal`，`PanicGoal` 自己重写了 `canContinueToUse`，所以不受影响。
- **没重写 `getWalkTargetValue` 的类型一律照 `Animal` 打分。** 不是 `Animal` 的生物（直接继承 `PathfinderMob` 的怪物）原版是 0 分或按暗处打分，这里也照 `Animal`。Waddles 是 `Animal`。
- **`getWalkTargetValue` 在原型上调，不是在那一只上调。** 引擎打分时不带是哪一只。重写里用到这一只自己的字段的模组会拿到原型的值。Waddles 的重写只看方块。
- **同一个类型登记多次生成位置规则，只用第一条。** NeoForge 可以用 `AND`、`OR`、`REPLACE` 叠加别的模组的规则；这里只认本模组给自己类型登记的第一条。
- **画的时候才建的副本，里面的值是初始的。** 还没走过一刻的生物（刚放出来的那一帧、测试视图里按住不动的）在画它时建副本，这时还没有哪次回调往副本里填过位置、朝向、是不是幼年；模组的 `extractRenderState` 从实体上读这些会读到初始值。引擎填的渲染状态（幼年、走路动画、头的角度）不受影响。Waddles 的渲染器只读自己的 `rotationFlipper` 字段。- **走桥的类型眼高总是"写了的"。** `Mobs.register` 总把 `dims.eyeHeight()` 交给引擎；模组没写 `eyeHeight` 时原版按高度的 0.85 算，Java 的 `EntityDimensions` 也这么算，数值一样，只是引擎那边记成了"显式给的"。
- **渲染线程和模拟线程会同时碰同一个副本。** 每帧的 `extractRenderState` 读副本的字段，模拟线程的 `aiStep` 在写。和原版客户端读实体字段是一回事（原版也不加锁），读到的可能是这一刻改了一半的值。
- **`SynchedEntityData` 只在 Java 副本里。** `define`、`get`、`set` 能用，值不进引擎、不存档、不同步；要存的模组自己在 `addAdditionalSaveData` 里写（Waddles 没有同步数据）。

## 只认一部分的

- **属性**：引擎有的八个（最大生命、移动速度、跟随范围、引诱范围、攻击伤害、护甲、护甲韧性、击退抗性）。别的只留名字，不起作用。`createLivingAttributes` 只列最大生命和移动速度，和引擎的起点一样；模组问 `hasAttribute(ARMOR)` 会得到假。
- **Goal**：规格列的十二个原版类对到引擎的；别的原版 Goal 类登记成只有名字的一条、写警告。`PathNavigation`、`LookControl`、`JumpControl` 只有 Waddles 和测试模组用到的方法。
- **引擎不调的重写**：`getBreedOffspring`、`finalizeSpawn`、`mobInteract`、`tick`、`customServerAiStep`、`travel`、`hurtServer`、`die` 等，模组重写了只在启动时写一条警告。繁殖生出来的是引擎按同一种类造的幼年，不问 `getBreedOffspring`。
- **群系修改器的小 Codec**：只会读，不会写；`IntProvider` 只认 `constant`、`uniform` 和单个整数；`MobSpawnSettings` 不分生物类别（都进这个类型自己的类别）；`BiomeModifier` 只跑 `ADD` 阶段、只看 `addSpawn`；`HolderSet<Biome>` 只认标签写法和群系名的列表，`neoforge:any` 这类对象写法不认。
- **物品页事件**：`BuildCreativeModeTabContentsEvent` 只对刷怪蛋那一页发。往别的原版页加物品的模组加不进去。
- **`ModList`、`FMLLoader`**：只有按 id 找容器、是不是装了某个模组；版本、文件信息没有。
- **声音**：叫声的名字和 jar 的 `sounds.json` 对上了（Waddles 的四个叫声和移植版一样），没有另外验证每个声音文件在走桥时放得出来——放声音走的是引擎现成的那条路，和移植版是同一段代码。

## 测试上

- 子代理 A 写的两个 Java 自测（`BiomeModifiersSelfTest` 等）没进仓库；群系修改器由 `scenario_compat_bridge_mob_spawn.rs` 和 `jar_compat_bridge_waddles.rs` 的「生成」守着。
- 规格「每帧」里"副本还没建的那只这一帧不画"、「声音」里"声音文件照 jar 的 `sounds.json` 找"两句没有单独的场景，也没有单独的测试。
- 「放出来」（拿刷怪蛋对着地面右键）在 jvmbridge 的场景测试里测的是它用的两步（蛋对到哪个种类、在那一格上放一只）；真右键在试玩视图 `bridge-play:penguin-egg` 里看。
- `jar_compat_bridge_waddles.rs` 里 Goal 第 1 条：移植版是引擎自带条件的逃跑，走桥是包着逃跑的壳（`CustomWith`）。测试按壳里包着的那条来比种类和速度，"带条件"对的是"重写了方法"；条件本身两边都是函数，比不了，行为由「带条件的逃跑」那个测试比。
