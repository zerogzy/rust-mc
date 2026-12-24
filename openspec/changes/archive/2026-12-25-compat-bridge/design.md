# Design

## Context

- 模组接口在 `crates/sim/src/hooks`、`crates/sim/src/behavior.rs`（`BlockBehaviour` trait）和 `crates/world/src/blocks/builder.rs`（注册表的建法），模组列表在 `crates/modlist`，读 jar 在 `crates/modjar`。手工移植的窗户在 `mods/mcwwindows`，是对照的基准。
- 引擎里原版方块的行为按类链的名字派发：`Block::class` 是 `TrapDoorBlock>HorizontalDirectionalBlock>Block>BlockBehaviour` 这样的串，`level::kind`、`Edits::placement`、`Edits::update_shape` 逐段比名字。模组方块的类链以 `ModBlock` 开头，走 `Kind::Mod`。
- 26.3 的模组 jar 类文件版本是 69，要 Java 25。`run/mods/` 里的 jar 是不可信的数据，但用户放进去就是要跑它：桥不做沙箱（NeoForge 也没有）。
- 两个会话一起做：主会话在 `change/compat-bridge`，帮手在 `change/compat-bridge-java`。边界在 D4。

## Goals / Non-Goals

**Goals:** `docs/冲刺.md`「第二波」`compat-bridge` 小节的三条；没有要跑 Java 的 jar 时开销是 0；形状不进 JVM。

**Non-Goals:** 带 Mixin 的 jar；Java 写的渲染器和界面；物品行为、事件、方块实体、菜单、实体；联机；沙箱。遇到的逐条记 `debt.md`。

## Decisions

### D1 只有编号过边界

Java 和 Rust 之间只传整数、浮点、字符串和它们的数组。方块状态是引擎的状态编号，方块是方块下标，物品是背包编号，坐标是三个 int。Rust 不持有 Java 对象，Java 的 `BlockState`、`Level` 只是编号的壳，数据留在 Rust。这样两边的生命周期互不相干，也不用建全局引用。

方向一律用 26.3 `Direction.get3DDataValue()`（DOWN 0、UP 1、NORTH 2、SOUTH 3、WEST 4、EAST 5），由 Rust 换成 `sim::place` 的编号。

### D2 挑 jar 和启动顺序

`client::hooks::load` 改成：

1. `Jars::scan`。
2. `jvmbridge::load(&mut jars, 模组列表的 id, 选项)`：对每个不在列表里的 jar，有 `[[mixins]]`、`META-INF/MANIFEST.MF` 的 `MixinConfigs` 或根目录的 `*.mixins.json` 的写警告拿掉；找常量池里有 `Lnet/neoforged/fml/common/Mod;` 的类，没有的留给 `Jars::check` 照旧写"还没有移植"；剩下的就是要跑 Java 的。一个都没有就返回空。否则找 Java、启动 JVM、逐个跑模组的构造和注册的"收集"阶段（D6），失败的写错误、拿掉。返回收集成功的 `Vec<&'static ModDef>`。
3. `jars.check(列表 id + 桥的 id)`、`modjar::install`、`modlist::start_with(only, 桥的模组, env)`。桥的模组排在列表后面，按 jar 文件名的顺序；它们的 `ModDef::init` 是同一个函数，用新加的 `Registrar::mod_id()` 认出是哪个，把收集好的内容注册进去。

"收集"要查原版方块（`ofFullCopy(Blocks.X)`），这时全局注册表还没装，所以整段包在 `world::blocks::during_init` 里。

和 `mod-loading` 现在的行为不同的地方：不在列表里的 jar 以前一律写警告不读；现在先由桥试，桥装不了的才写警告不读。`--mods` 不带某个有移植版的模组时，它的 jar 会走桥（窗户的对照就靠这个）；Spooky Foods、家具这类桥还跑不了的，写一条错误跳过，不影响启动。要和以前完全一样就给 `--no-java`。

### D3 找 Java、JVM 参数

找的顺序：环境变量 `RMC_JAVA_HOME` → `run/java-home.txt`（一行，Java 目录的绝对路径；不进仓库）→ `run/jre/` → `JAVA_HOME`。每一处看 `release` 文件的 `JAVA_VERSION`，大版本不到 25 的跳过并记下来，最后找不到时的错误里列出找过的位置和各自的版本。不改系统的环境变量，不搜全盘。

`jvm.dll` 用 `libloading` 从 `<目录>/bin/server/jvm.dll` 装入，调 `JNI_CreateJavaVM`；其余用 `jni` 0.21（已经在 `Cargo.lock` 里，不开 `invocation` 特性，那个特性要再拉依赖）。

参数固定：`-Xms8m -Xmx64m -Xss512k -XX:+UseSerialGC -XX:TieredStopAtLevel=1 -XX:ReservedCodeCacheSize=16m -XX:-UsePerfData -XX:+DisableAttachMechanism -Xrs -Xshare:auto --enable-native-access=ALL-UNNAMED`，`-XX:ErrorFile` 指到系统临时目录。`-Xrs` 让 JVM 不接管控制台信号。实际数字在 Java 25 上重量，记进 `bench.md`。

JVM 一个进程只能建一次、不销毁。调用线程第一次回调时附加成守护线程，之后一直附着。

### D4 源码的归属和类的装载

- `crates/jvmbridge/java/net/**`：同名类，**帮手会话写**。
- `crates/jvmbridge/java/rmc/bridge/**`：桥本身，**主会话写**。
- `crates/jvmbridge/testmod/`：自己写的测试模组，**主会话写**（场景测试要用什么由主会话定）。
- `crates/jvmbridge/java-tools/`（或 `tools/` 下）的链接检查工具：**帮手会话写**。

`build.rs` 用找到的 JDK 25（顺序同 D3，去掉 `run/jre`）的 `javac --release 25 -encoding UTF-8 -proc:none -parameters` 编 `java/`，把全部 `.class` 压成一个 zip 嵌进程序；测试模组（`testmod/<名字>/` 各一个）编成 `<名字>.jar` 放在 `OUT_DIR` 下的一个目录，目录用 `env!("RMC_TEST_MOD_DIR")` 给测试。没有 JDK 25 时嵌一个空的，给 `cargo:warning`，照样编过；运行时遇到要跑 Java 的 jar 报"这份程序编的时候没有 JDK 25"。javac 报错时编译失败。

类不落盘：用 JNI `DefineClass` 定义 `rmc.bridge.Loader`（只依赖 JDK 的 `ClassLoader`），它的 `findClass` 调自己的本地方法 `static native byte[] bytes(String name)`（它由系统装载器定义，看不到经它装入的 `Native`，所以这一个方法只能放在它自己身上），Rust 先查嵌进去的 zip，再查走桥的 jar。桥和全部模组在同一个装载器里（NeoForge 每个模组一个模块，这里不分）。模组 jar 里 `net/minecraft/`、`net/neoforged/`、`rmc/`、`java/` 开头的类不认。

### D5 Java 调 Rust 的本地方法类

只有这一个，`crates/jvmbridge/java/rmc/bridge/Native.java`（`Loader` 取类字节的那个方法除外，见 D4，帮手用不到）。帮手写的类要 Rust 配合时只调它；不够用时告诉主会话加，不另开本地方法类。

```java
package rmc.bridge;

/** Java 调 Rust 的唯一入口。编号的含义见 design.md D1。没有特别说明的，在世界回调之外调读写世界的方法会抛 IllegalStateException。 */
public final class Native {
    private Native() {}

    // ---- 日志 ----
    /** level：0 信息，1 警告，2 错误。 */
    public static native void log(int level, String message);

    // ---- 查注册表（收集阶段和游戏里都能调） ----
    /** 方块 id（`minecraft:stone`）的方块下标，没有是 -1。 */
    public static native int blockByName(String id);
    /** 状态编号属于哪个方块。 */
    public static native int blockOf(int state);
    /** [完整 id, 类链, 音色, 活塞反应(PushReaction 的名字), 破坏声, 踩声, 放声, 敲声, 属性名1, "值1,值2,…", 属性名2, …]，值按引擎的顺序（第一个是默认值）。 */
    public static native String[] blockDef(int block);
    /** [第一个状态, 状态数, 要对的工具 0/1, 挡视线 0/1, 有碰撞 0/1, 随机刻 0/1, 岩浆点燃 0/1, 默认状态的发光]。状态编号 = 第一个状态 + Σ 值的位置 × 步长，最后一个属性步长是 1。 */
    public static native int[] blockInts(int block);
    /** [硬度, 抗爆, 摩擦, 速度, 跳跃, 声音音量, 声音音调]。 */
    public static native float[] blockNums(int block);
    /** 状态的形状，每 6 个数一个盒子（0..1）。kind：0 轮廓，1 碰撞。 */
    public static native float[] stateShape(int state, int kind);
    /** isFaceSturdy。support：0 FULL，1 CENTER，2 RIGID。 */
    public static native boolean faceSturdy(int state, int dir, int support);
    /** 方块有没有标签（`minecraft:walls`）。收集阶段还没有模组 jar 的标签。 */
    public static native boolean blockTag(int block, String tag);
    /** 物品 id 的编号，没有是 -1。 */
    public static native int itemByName(String id);
    /** 物品的完整 id。 */
    public static native String itemName(int item);
    /** [最多叠几个, 耐久, 放下去的方块下标或 -1]。 */
    public static native int[] itemInts(int item);
    public static native boolean itemTag(int item, String tag);
    /** 方块对应的物品编号，没有是 -1（Block.asItem）。 */
    public static native int itemOfBlock(int block);

    // ---- 注册（只有 rmc.bridge.Commit 调） ----
    static native int[] registerBlock(String path, String chain, int overrides, String[] propNames, String[][] propValues, int[] defaults,
            float[] nums, int[] ints, String[] strings, int[] states, float[][] shapes);
    static native int registerItem(String path, int block, int maxStack, int durability, boolean blockDescription);
    static native void registerTab(String path, String title, int icon, int[] items);

    // ---- 世界（只在回调里） ----
    public static native int getBlock(int x, int y, int z);
    /** Level.setBlock。只读的回调（updateShape、getStateForPlacement）里返回 false，写一条警告。 */
    public static native boolean setBlock(int x, int y, int z, int state, int flags);
    /** Level.destroyBlock。 */
    public static native boolean destroyBlock(int x, int y, int z, boolean drop);
    public static native void scheduleTick(int x, int y, int z, int delay);
    public static native void playSound(double x, double y, double z, String sound, float volume, float pitch);
    public static native void popResource(int x, int y, int z, int item, int count);
    public static native boolean hasNeighborSignal(int x, int y, int z);
    /** Level.isRainingAt。 */
    public static native boolean isRainingAt(int x, int y, int z);
    /** Level.levelEvent：只做 2001（方块碎裂的声音和碎屑，data 是状态编号），别的类型什么都不做。 */
    public static native void levelEvent(int type, int x, int y, int z, int data);
    public static native long gameTime();
    public static native int nextInt(int bound);
    public static native float nextFloat();

    // ---- 做这件事的玩家（右键的两个回调里） ----
    /** [物品编号或 -1, 数量, 已经磨损多少]。hand：0 主手，1 副手；拿不到的那只手是 [-1, 0, 0]。 */
    public static native int[] held(int hand);
    /** Player.setItemInHand。item 是 -1 或 count 是 0 时清空。 */
    public static native void setHeld(int hand, int item, int count, int damage);
    /** 用掉手里的 count 个（ItemStack.shrink）；创造模式也照减，要不要减由 Java 判断。 */
    public static native void shrinkHeld(int hand, int count);
    /** ItemStack.hurtAndBreak；创造模式不磨损。 */
    public static native void hurtHeld(int hand, int amount);
    /** Inventory.placeItemBackInInventory。 */
    public static native void give(int item, int count);
    public static native boolean creative();
    public static native boolean sneaking();

    // ---- super：引擎里原版类的行为（D8） ----
    /** 返回值同 Callbacks.useItemOn。withItem 为真是 useItemOn，假是 useWithoutItem。用的是当前这次右键的参数。 */
    public static native int superUse(int state, int x, int y, int z, boolean withItem);
    /** getStateForPlacement：用当前这次放置的参数，放不了是 -1。 */
    public static native int superPlacement(int block);
    public static native int superUpdateShape(int state, int x, int y, int z, int dir, int neighbor);
    public static native void superNeighborChanged(int state, int x, int y, int z);
    public static native void superOnPlace(int state, int x, int y, int z, int old);
    public static native void superTick(int state, int x, int y, int z);
    public static native void superRandomTick(int state, int x, int y, int z);
}
```

`registerBlock` 的参数由 `Commit` 拼，帮手不用管：`nums` = [硬度, 抗爆, 摩擦, 速度, 跳跃, 音量, 音调]；`ints` = [地图颜色, 要对的工具, canOcclude, hasCollision, 随机刻, 岩浆点燃, 手能不能打开]；`strings` = [音色, 活塞反应, 破坏声, 踩声, 放声, 敲声, 打开声, 关上声]；`states` 按引擎的状态顺序（每个属性的默认值挪到第一个）每个 11 个数 [轮廓, 碰撞, 遮挡 在 shapes 里的下标, 挡光或 -1, 发光, 流体 0/1/2, 转 90°、180°、270° 后的状态, 南北翻、东西翻后的状态]（后五个是从这个方块第一个状态数起的偏移，照 Java 的 `rotate`、`mirror` 在注册时算好，引擎旋转、镜像时查表，不进 JVM）。返回 [方块下标, 第一个状态的编号]，失败是 null。

右键以外的回调里 `held` 是 [-1, 0, 0]、`creative` 和 `sneaking` 按能不能拿到玩家给，不抛异常。

### D6 `net.*` 和 `rmc.bridge` 之间的约定（帮手照这一节写）

主会话写的 `rmc.bridge` 只经过下面这些碰 `net.*`，帮手要保证它们在；除此之外类的内部怎么写由帮手定，签名和语义照 26.3 源码、NeoForge 源码。

1. **字段放宽**：`BlockBehaviour.Properties`、`Item.Properties`、`BlockBehaviour.properties`、`Block.stateDefinition`、`CreativeModeTab` 的字段用原版的名字，一律写成 `public`（模组只经过方法用它们，放宽不影响链接）。原版里是 `public`/`protected` 的方法不放窄。
2. **编号**：主会话提供 `rmc.bridge.Ids`：
   - `static Block block(String id)` / `Block block(int index)`：原版方块的壳，同一个方块总是同一个对象；`Blocks.X` 写成 `Ids.block("minecraft:x")`。走桥的模组方块查到的是模组自己的对象。
   - `static BlockState state(int id)`：编号对应的状态，同一个编号总是同一个对象（模组会用 `==` 比）。
   - `static int id(BlockState s)`、`static Item item(String id)` / `item(int id)`、`static int id(Item i)`。
   `Level.getBlockState(pos)` 写成 `Ids.state(Native.getBlock(x, y, z))`，`setBlock` 用 `Ids.id(state)`。
3. **状态**：`BlockState` 有 `public final int index`，是它在 `block.stateDefinition.getPossibleStates()` 里的位置，和 26.3 一样的顺序；状态对象由 `StateDefinition` 建一次，`setValue`、`cycle` 返回表里已有的对象。窗户的状态很多，表按需建：`getPossibleStates()` 被调到才建全。`BlockState` 不存编号，编号由 `Ids` 按 `index` 算（引擎把默认值排到第一个，和 Java 的顺序不同）。
4. **原版方块的壳**：每个壳类（`Block`、`TrapDoorBlock`、`StairBlock`……）除了原版的构造函数，另有一个 `public X(rmc.bridge.VanillaDef d)`，一路传到 `BlockBehaviour(VanillaDef d)`。`VanillaDef` 由主会话写，有 `properties()`（填好的 `BlockBehaviour.Properties`）和 `props()`（属性名和取值，按引擎的顺序）。这样建的方块，`stateDefinition` 照 `props()` 建，不调 `createBlockStateDefinition`；`getValue(p)`、`setValue(p, v)` 按属性名找，值用 `p.getName(v)`、`p.getValue(String)` 换算，所以模组拿 `BlockStateProperties.WATERLOGGED` 问原版状态能问到。`Ids` 按类链从前往后找第一个有壳的类来建。
5. **注册**：`DeferredRegister.register(IEventBus)` 调 `rmc.bridge.ModLoading.add(this)`。`DeferredRegister` 另有 `public String registryName()`（`minecraft:block`）、`public String namespace()`、`public void collect(java.util.function.BiConsumer<String, Object> out)`：按登记的顺序逐个调 supplier、把值填进 `DeferredHolder`，再交给 `out(路径, 对象)`。`ModLoading` 按 `minecraft:sound_event`、`minecraft:block`、`minecraft:item`、`minecraft:creative_mode_tab` 的顺序调；别的注册表有登记的，写一条警告不注册。
6. **模组类的构造**：`ModLoading` 按参数类型给 `IEventBus`、`ModContainer`、`Dist`。`IEventBus.addListener` 收下不触发，第一次写一条警告。
7. **分页**：`CreativeModeTab` 有 `public Component displayName`、`public Supplier<ItemStack> iconGenerator`、`public DisplayItemsGenerator displayItemsGenerator`；`Commit` 自己建 `Output` 收物品。`Component` 有 `getString()`，可翻译的另能取到键（`getContents()` 是 `TranslatableContents`，有 `getKey()`）。
8. **形状**：`VoxelShape` 有 `public float[] rmcBoxes()`：盖住的区域拆成不重叠的盒子，每 6 个数一个（0..1）。原版壳类的 `getShape`、`getCollisionShape` 写成 `Ids.vanillaShape(this, state, kind)`：主会话实现，照类链找引擎里同类的原版方块、按属性名对上状态、返回它的盒子。
9. **回调走公开的包装**：`rmc.bridge.Callbacks` 调的是 `BlockState` 上和原版同名的公开方法（`state.useItemOn(stack, level, player, hand, hit)`、`state.useWithoutItem(level, player, hit)`、`state.updateShape(...)`、`state.onPlace(...)`、`state.tick(...)`、`state.randomTick(...)`、`state.handleNeighborChanged(...)`、`state.affectNeighborsAfterRemoval(...)`、`state.getShape/getCollisionShape/getOcclusionShape/getLightDampening/getLightEmission/getFluidState`）和 `Block.getStateForPlacement(BlockPlaceContext)`、`Block.setPlacedBy(...)`。签名照 26.3。
10. **回调里的对象**：`ServerLevel` 是 `Level` 的子类，有 `public static final ServerLevel INSTANCE`（没有状态，全部方法转给 `Native`；`isClientSide()` 是 `false`）。`Player` 有 `public static final Player INSTANCE`，`getItemInHand(hand)` 返回绑在手上的 `ItemStack`（`public ItemStack(Item, int count, int damage, int hand)`，`hand` 是 -1 表示不绑；绑着的 `shrink`、`hurtAndBreak` 同时调 `Native`）。`BlockPlaceContext` 有 `public BlockPlaceContext(BlockHitResult hit, BlockPos pos, boolean replaceClicked, float yaw, float pitch, boolean sneaking, ItemStack stack)`。
11. **原版壳类的默认实现**：引擎有行为的类（D8 的名单）里，26.3 重写了的 `useItemOn`、`useWithoutItem`、`getStateForPlacement`、`updateShape`、`neighborChanged`、`onPlace`、`tick`、`randomTick` 写成调 `Native.superXxx`；`Block`、`BlockBehaviour` 自己的默认实现照原版直接返回，不调 `Native`。
12. **实现时定下的**：
    - 壳方块的 `BlockState.index` 就是引擎里的偏移（默认状态是 0）；模组方块照 26.3。`Block.rmcIndex()` 查方块下标，没注册是 -1。
    - 抽象的原版类用嵌套类 `Shell`（`HorizontalDirectionalBlock$Shell`）当壳，构造函数同样是 `(VanillaDef)`。
    - 原版物品由 `Ids` 建成 `Item`、`BlockItem`，`minecraft:*_dye` 是 `DyeItem`；`Ids.item(-1)` 是 `Items.AIR`。
    - `Item.Properties` 的字段 `maxStackSize`、`maxDamage`、`blockDescription`；`TrapDoorBlock`、`DoorBlock` 有 `public BlockSetType type`，`FenceGateBlock` 有 `public WoodType type`，注册时取开关的声音；`BlockBehaviour.Properties` 有 `public String instrument`。
    - 右键、放置、放好以后的回调之前，主会话先把 `Player.INSTANCE` 的朝向设好。
    - 含水方块的流体刻由引擎自己排，Java 的 `scheduleTick(pos, Fluid, …)` 不做事。
    - 不属于 D8 名单的原版类调到 `Native.superXxx` 时得到引擎的默认结果。

### D7 收集和注册

`ModLoading.load(jar, modId, 候选类名[])`：装入候选类，读 `@Mod` 的值，构造，收集。收集到的 Java 对象由 `Commit.prepare` 换成 `registerBlock` 等要的数组（形状在这一步对每个状态算一次，去重），这时还没碰 Rust 的注册表，中途抛什么都只丢掉这一个模组。`ModDef::init` 里再调 `Commit.commit(modId)`，这一步只有本地方法调用，失败的由 `Registrar` 记错误（重名之类，和 Rust 模组一样让启动失败）。

重写了哪些方法由 `Commit` 用反射看：从模组的类往上找到声明这个方法的类，包名不是 `net.minecraft` 开头就算重写。按位记进 `overrides`：1 `useItemOn`、2 `useWithoutItem`、4 `getStateForPlacement`、8 `setPlacedBy`、16 `updateShape`、32 `neighborChanged`、64 `onPlace`、128 `affectNeighborsAfterRemoval`、256 `randomTick`、512 `tick`。重写了别的、引擎还不会调的方法（`playerWillDestroy`、`canSurvive`、`entityInside`、`animateTick`、`getSignal`……）不报错，启动时按模组汇总成一条信息日志。

### D8 原版类的行为和 super

`world::blocks::BlockProps` 加 `engine_class(chain)`：类名就是 `chain`，不加 `ModBlock>` 前缀，于是 `level::kind`、`placement`、`update_shape`、`uses`、`redstone` 里按类名派发的代码对它原样生效。哪些类走这条路是 `jvmbridge` 里的一张名单 `ENGINE_CLASSES`：`TrapDoorBlock`、`DoorBlock`、`FenceBlock`、`FenceGateBlock`、`StairBlock`、`SlabBlock`、`WallBlock`、`IronBarsBlock`；类链里没有它们的照旧用 `extends`（`ModBlock>…`，走 `Kind::Mod`）。

`BlockBehaviour` trait 加 `fn overrides(&self) -> u32`（默认 0，只有类链是引擎类的方块用得到）。`Kind::Mod` 的派发不变。类链是原版类的模组方块，在各派发点先问一句：`behavior::any()` 为假直接走原路（没装模组时只多这一次判断，和现在一样）；为真而且这个方块重写了这个方法，才进 `mod_*`。

`super`：引擎原来的入口各拆成两层，外层判断要不要进模组的重写，内层是原版类的行为（`use_vanilla`、`vanilla_placement`、`vanilla_shape`、`vanilla_neighbor`）。`Native.superXxx` 经 `BlockCtx`、`BlockView`、`PlaceCtx` 上的 `vanilla_*` 直接调内层。类链里没有引擎类的方块调到它，内层按不认识的方块处理，得到默认结果。`superOnPlace`、`superTick`、`superRandomTick` 不做事：名单里的类没有计划刻和随机刻，写进一格时原版类的那一份引擎已经做了。

开关的声音和手能不能打开：引擎按方块名字猜（`sound_set`、`iron_` 前缀），模组的名字猜不对，所以 `Block` 旁边加一张按方块下标的表 `behavior::door_set(block) -> Option<&DoorSet>`（打开声、关上声、手能不能打开），有就用它。

### D9 回调的上下文

回调期间在线程局部的栈里压一项（可写的 `BlockCtx`、只读的 `BlockView`、放置的 `PlaceCtx` 三种，加这次右键的参数和手），返回时弹出，`Native` 的世界方法从栈顶取。指针只在回调期间有效，出了回调再调就抛 `IllegalStateException`。回调可以嵌套（`setBlock` 引出别的方块的 `onPlace`）：每层各自从栈顶借用，外层的可变借用在进 Java 之前已经交出去，进出都经过同一个裸指针，不同时存在两个可变引用。

`InteractionResult` 的编码：0 `PASS`、1 `SUCCESS`（含 `SUCCESS_SERVER`）、2 `CONSUME`、3 `FAIL`、4 `TRY_WITH_EMPTY_HAND`。

每次回调用 `PushLocalFrame`/`PopLocalFrame` 包住。Java 抛异常：清掉，按"没重写"处理（引擎类走原版分支，别的用 trait 的默认值），按（方块，方法）记一次错误。Rust 的本地方法里 panic 不许穿过 JVM：每个本地方法用 `catch_unwind` 包住，换成 Java 的 `RuntimeException`。

### D10 测试

- `crates/jvmbridge/tests/scenario_compat_bridge.rs`：用测试模组，CI 和本机都跑。没有 JDK 25 编的程序里这些测试直接失败，不跳过。JVM 和全局注册表一个进程只能装一次：共用一份 `LazyLock` 装好的；要不同装法的（不启动 JVM、找不到 Java、坏模组）用子进程重跑自己这个测试程序（环境变量指定场景）。
- `crates/jvmbridge/tests/jar_compat_bridge.rs`：窗户、活板门、小径的原 jar，进 `tools/ci/test.ps1` 的本机清单；找不到 jar 或 Java 25 时失败。窗户的对照：同一段操作脚本在两个子进程里跑（一个装 `mcwwindows` 移植版，一个走桥），各自把结果写成文本，父进程逐行比。
- 端到端：测试视图 `bridge:show`（活板门、小径各摆一排，含打开的和有刻痕的），`bridge-play:trapdoor`、`bridge-play:path`（照 `windows-play` 走真实输入，状态不对时非 0 退出）。
- 回调次数：`jvmbridge::upcalls()` 是一个原子计数，只给测试看。
- CI：两个 job 里只有 `test` 装 Java 25（`actions/setup-java`，钉提交）；`release` 不装，正好守住"没有 JDK 也能编过"。

## Risks / Trade-offs

- 桥的 Java 类缺成员时，JVM 到真正执行那一行才报 `NoSuchMethodError`。→ 试点 jar 用链接检查工具提前查；别的 jar 靠 D9 的出错处理兜底。
- JVM 用结构化异常处理做空指针检查，和进程内采样器、崩溃处理的先后可能互相影响。→ 端到端跑一遍带 Java 模组的展示视图和 `--bench`。
- 引擎的原版类行为和 26.3 有出入的，走桥的模组跟着有出入。不在这里修，记 `debt.md`。
- 两个会话的接缝靠 D5、D6 的约定；对不上时改本文件，单独提交，告诉对方。
