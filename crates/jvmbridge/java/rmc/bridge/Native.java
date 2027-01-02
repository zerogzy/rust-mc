package rmc.bridge;

/**
 * Java 调 Rust 的唯一入口（openspec 变更 compat-bridge，design.md D5）。两边只传编号、数字、字符串和它们的数组：
 * 方块状态是引擎的状态编号，方块是方块下标，物品是背包编号；方向是 Direction.get3DDataValue()。
 * 读写世界的方法只能在世界的回调里调，别处调抛 IllegalStateException。
 */
public final class Native {
    private Native() {}

    // ---- 日志 ----
    /** level：0 信息，1 警告，2 错误。 */
    public static native void log(int level, String message);

    // ---- 任务（openspec 变更 bridge-threading） ----
    /** 有任务排进了客户端或服务端的队列。哪条线程都能调。 */
    static native void queued(boolean client);

    // ---- 每刻（openspec 变更 bridge-threading） ----
    /** 每刻事件里的这一个有监听了，编号见 Events.TICKS。 */
    static native void tickWanted(int bit);

    /** 服务端走到第几刻，打开世界时是 0。哪条线程都能调。 */
    public static native int serverTicks();

    // ---- 网络包（openspec 变更 bridge-payloads） ----
    /** flow：0 发往服务端，1 发往客户端，2 两个方向。返回编号，从 0 起挨着排。 */
    static native int registerPayload(String name, String version, boolean optional, int flow);

    /** to：收件人，见 Payloads；who：给哪个玩家或者除了哪个，是他的编号；r 是附近的距离。 */
    static native void sendPayload(int kind, int to, int who, byte[] bytes, double x, double y, double z, double r);

    // ---- 查注册表（收集阶段和游戏里都能调） ----
    /** 方块 id（minecraft:stone）的方块下标，没有是 -1。 */
    public static native int blockByName(String id);

    /** 状态编号属于哪个方块。 */
    public static native int blockOf(int state);

    /**
     * [完整 id, 类链, 音色, 活塞反应(PushReaction 的名字), 破坏声, 踩声, 放声, 敲声, 属性名1, "值1,值2,…", 属性名2, …]，
     * 值按引擎的顺序（第一个是默认值）。
     */
    public static native String[] blockDef(int block);

    /**
     * [第一个状态, 状态数, 要对的工具 0/1, 挡视线 0/1, 有碰撞 0/1, 随机刻 0/1, 岩浆点燃 0/1, 默认状态的发光]。
     * 状态编号 = 第一个状态 + Σ 值的位置 × 步长，最后一个属性步长是 1。
     */
    public static native int[] blockInts(int block);

    /** [硬度, 抗爆, 摩擦, 速度, 跳跃, 声音音量, 声音音调]。 */
    public static native float[] blockNums(int block);

    /** 状态的形状，每 6 个数一个盒子（0..1）。kind：0 轮廓，1 碰撞。 */
    public static native float[] stateShape(int state, int kind);

    /** isFaceSturdy。support：0 FULL，1 CENTER，2 RIGID。 */
    public static native boolean faceSturdy(int state, int dir, int support);

    /** 方块有没有标签（minecraft:walls）。收集阶段还没有模组 jar 的标签。 */
    public static native boolean blockTag(int block, String tag);

    /** 物品 id 的编号，没有是 -1。 */
    public static native int itemByName(String id);

    /** 装着的药水的 id；装不了药水的物品是 null，没有指名药水的是空串。 */
    public static native String potion(int item, int data);

    /** 带着 data 的物品换成药水 id 以后的句柄；引擎没有这种药水是 -1。 */
    public static native int withPotion(int item, int data, String id);

    /** 不再用这个句柄了，times 是一共收到过几次（ItemData）。 */
    static native void dropData(int data, long times);

    /** 物品的完整 id。 */
    public static native String itemName(int item);

    /** [最多叠几个, 耐久, 放下去的方块下标或 -1]。 */
    public static native int[] itemInts(int item);

    public static native boolean itemTag(int item, String tag);

    /** 方块对应的物品编号，没有是 -1（Block.asItem）。 */
    public static native int itemOfBlock(int block);

    // ---- 注册（只有 rmc.bridge.Commit 调） ----
    /** 返回 [方块下标, 第一个状态]，注册不上是 null。各数组的内容见 design.md D5。 */
    static native int[] registerBlock(String path, String chain, int overrides, String[] propNames, String[][] propValues, int[] defaults,
            float[] nums, int[] ints, String[] strings, int[] states, float[][] shapes);

    /**
     * 返回背包编号，注册不上是 -1。
     *
     * @param ints 放下的方块的第一个状态或 -1、堆叠数、耐久、名字用不用方块的、重写了哪些方法、能不能吃、营养、随时能吃、是喝的
     * @param nums 饱和系数、吃几秒
     * @param convertsTo 吃完换成的物品的 id，不换是空的
     */
    static native int registerItem(String path, int[] ints, float[] nums, String convertsTo);

    static native void registerTab(String path, String title, int icon, int[] items);

    /** blocks 是带它的方块的第一个状态。 */
    static native void registerBlockEntity(String path, String title, int slots, boolean container, boolean ticker, int[] blocks);

    static native void registerMenu(String path);

    // ---- 世界（只在回调里） ----
    public static native int getBlock(int x, int y, int z);

    /** 一个区段的 4096 格，下标是 y*256 + z*16 + x；坐标是区段的。 */
    static native int[] section(int x, int y, int z);

    /** 这条线程现在是不是在引擎的回调里。哪条线程都可以问。 */
    static native boolean inside();

    /** Level.setBlock。只读的回调（updateShape、getStateForPlacement）里返回 false，写一条警告。 */
    public static native boolean setBlock(int x, int y, int z, int state, int flags);

    /** Level.destroyBlock。 */
    public static native boolean destroyBlock(int x, int y, int z, boolean drop);

    public static native void scheduleTick(int x, int y, int z, int delay);

    public static native void playSound(double x, double y, double z, String sound, float volume, float pitch);

    public static native void popResource(int x, int y, int z, int item, int count, int data);

    public static native boolean hasNeighborSignal(int x, int y, int z);

    /** Level.isRainingAt。 */
    public static native boolean isRainingAt(int x, int y, int z);

    /** Level.levelEvent：只做 2001（方块碎裂的声音和碎屑，data 是状态编号），别的类型什么都不做。 */
    public static native void levelEvent(int type, int x, int y, int z, int data);

    /** 现在的回调是不是客户端先做一遍的预测，见 Sides。 */
    static native boolean clientSide();

    public static native long gameTime();

    public static native int nextInt(int bound);

    public static native float nextFloat();

    // ---- 玩家。who 是他的实体编号（负数）：正在处理的那个现问，别人的是他最近一次的样子，最多晚一刻 ----
    /** [物品编号或 -1, 数量, 已经磨损多少, 数据的句柄]。hand：0 主手，1 副手；拿不到的那只手是 [-1, 0, 0, 0]。 */
    public static native int[] held(int who, int hand);

    // 下面三个只对做这件事的玩家，在右键的两个回调里
    /** Player.setItemInHand。item 是 -1 或 count 是 0 时清空。 */
    public static native void setHeld(int hand, int item, int count, int damage, int data);

    /** 用掉手里的 count 个（ItemStack.shrink）；创造模式也照减，要不要减由 Java 判断。 */
    public static native void shrinkHeld(int hand, int count);

    /** ItemStack.hurtAndBreak；创造模式不磨损。 */
    public static native void hurtHeld(int hand, int amount);

    /** Inventory.placeItemBackInInventory。 */
    public static native void give(int who, int item, int count, int data);

    public static native boolean creative(int who);

    public static native boolean sneaking(int who);

    // ---- 方块实体（compat-bridge-3 design.md D3），只有能写世界的回调里行 ----
    /**
     * 这一格走桥的方块实体：[编号, 每格五个数：物品或 -1、数量、磨损、tag、数据的句柄, …]。编号在方块重放以后会变。
     * 没有、不是走桥的是 null；这种回调里读不了时也是 null，写一条警告。
     */
    public static native int[] beRead(int x, int y, int z);

    /** 存的数据，一个 json 对象；没有时是 "{}"。 */
    static native String beData(int x, int y, int z);

    /** 换掉一格，通知比较器。 */
    static native void beSlot(int x, int y, int z, int slot, int item, int count, int damage, int tag, int data);

    /** 换掉存的数据，通知比较器。 */
    static native void beSave(int x, int y, int z, String json);

    /** 通知比较器。 */
    public static native void beChanged(int x, int y, int z);

    /** 铁砧起的名字，没有是 null。 */
    public static native String blockEntityName(int x, int y, int z);

    /** 句柄 data 里铁砧起的名字，没有是 null。 */
    public static native String titleText(int data);

    // ---- 菜单（compat-bridge-3 design.md D5），只有右键的回调里行，别处返回 false ----
    /** 用引擎的箱子界面打开这一格。 */
    static native boolean openContainer(int x, int y, int z);

    /** 打开注册过的菜单，type 是完整 id。 */
    static native boolean openMenu(int x, int y, int z, String type);

    // ---- 界面（compat-bridge-3 design.md D6），只有 Callbacks.screenPaint 里行；颜色是 ARGB ----
    public static native void guiBlit(
            String texture, int x, int y, float u, float v, int width, int height, int textureWidth, int textureHeight, int color);

    public static native void guiSprite(String sprite, int x, int y, int width, int height, int color);

    public static native void guiFill(int x0, int y0, int x1, int y1, int color);

    /** parts 见 Texts.parts。 */
    public static native void guiText(String[] parts, int x, int y, int color, boolean shadow);

    /** 轮到画格子了。 */
    public static native void guiSlots();

    /** 文字的宽，不在画界面时是 -1。 */
    public static native int guiWidth(String[] parts);

    // ---- 座位（compat-bridge-3 design.md D7） ----
    /** 做这件事的玩家坐到 (x, y, z)，entity 是 Java 实体的编号。不在右键的回调里时返回 false。 */
    public static native boolean ride(int entity, double x, double y, double z);

    /** Java 的实体表里有东西了：从下一刻起每刻调 Callbacks.entitiesTick，直到它说空了。 */
    static native void entityAdded();

    // ---- 命令（compat-bridge-2 design.md D8），引擎在回调做完以后按先后执行 ----
    // who、target 是实体编号：负数是玩家，别的是生物
    /** LivingEntity.addEffect。引擎没有这个效果时返回 false。 */
    public static native boolean addEffect(int target, String effect, int duration, int amplifier, boolean visible, boolean icon);

    public static native boolean removeEffect(int target, String effect);

    /** 去掉玩家身上全部的效果；本来就没有时返回 false。 */
    public static native boolean clearEffects(int who);

    /** 玩家身上这种效果的 [剩几刻, 等级]，没有是 null。 */
    public static native int[] effect(int who, String effect);

    /** 玩家着火几秒。 */
    public static native void fire(int who, int seconds);

    /** 玩家的冻结刻数。 */
    public static native void freeze(int who, int ticks);

    /** 扣玩家的血。 */
    public static native void damage(int who, float amount);

    /** 快捷栏上方的提示。 */
    public static native void message(int who, String text);

    /** Level.explode。interaction 是 Level.ExplosionInteraction 的序号。 */
    public static native void explode(double x, double y, double z, float power, int interaction);

    /** ServerLevel.sendParticles。color 是 0xRRGGBB，-1 是没有。 */
    public static native void particles(
            String particle, int color, double x, double y, double z, int count, double xDist, double yDist, double zDist, double speed);

    /** EntityType.spawn(level, pos, MOB_SUMMONED)。 */
    public static native void spawnMob(String type, int x, int y, int z);

    /** 从世界里拿走一只生物。 */
    public static native void removeMob(int id);

    /**
     * 玩家的 [x, y, z, 血量, 黄心, 饥饿值, 饱和, yaw, pitch, 着火, 冻结, 在地上 0/1]；方块的回调里正在处理的玩家、不在场的、
     * 刚进来还没轮到过的是 null。
     */
    public static native double[] playerNums(int who);

    // ---- 配置（compat-bridge-2 design.md D4） ----
    /** 注册时依次重放一份声明：注释、进分类、退分类、一项，最后 configDone。 */
    public static native void configComment(String text);

    public static native void configPush(String path);

    public static native void configPop();

    /**
     * 声明一项，返回编号。
     *
     * @param kind 见 ModConfigSpec 的常量
     * @param type 0 布尔、1 整数、2 长整数、3 双精度、4 文字
     * @param more 范围的两头，或者允许的值
     * @param checked 有校验函数，引擎用 ModConfigSpec.rmcTest 问
     */
    public static native int configValue(int kind, int type, String path, String[] defaults, String[] more, boolean checked);

    /** type 是 ModConfig.Type 的序号。 */
    static native void configDone(int type, String fileName);

    /** 读完文件以后第 index 项的值，列表是每个元素一段。 */
    public static native String[] configRead(int index);

    // ---- 踩着、碰着方块的实体（openspec 变更 bridge-hooks，design.md D2） ----
    /** 受一次伤，source 是 DamageType 的 msgId；返回伤没伤着；不在 stepOn、entityInside 里时返回 -1、什么都不做。 */
    public static native int hurtTouching(String source, float amount);

    /** 速度；不在这种回调里是 null。 */
    public static native double[] motionTouching();

    public static native boolean setMotionTouching(double x, double y, double z);

    /** 是哪种生物。 */
    static native String typeTouching();

    /** Player.startUsingItem：开始按住用，最多 ticks 刻。只在用物品的回调里有用。 */
    public static native void startUsing(int ticks);

    /** 正在回调的走桥生物：挪到这里；不在它的回调里什么都不做。 */
    public static native void mobSetPos(double x, double y, double z);

    /** 正在回调的走桥生物：照 Entity.move 挪这么多，返回挪完的位置；不在它的回调里是 null。 */
    public static native double[] mobMove(double x, double y, double z);

    // ---- 物品的 super（compat-bridge-2 design.md D7） ----
    /** 吃完的默认结算：饥饿值、饱和、数量减 1。不在吃完的回调里时返回 false、什么都不做。 */
    public static native boolean superFinish();

    /** 开始吃手上的东西，返回值同 Callbacks.use；不在用物品的回调里时是 0。 */
    public static native int superUseItem();

    /** Success.heldItemTransformedTo：用完以后手上换成它，item 是 -1 时换成空的。 */
    public static native void transformHeld(int item, int count, int damage, int data);

    // ---- super：引擎里原版类的行为（design.md D8） ----
    /** 返回值同 Callbacks.use。withItem 为真是 useItemOn，假是 useWithoutItem。用的是当前这次右键的参数。 */
    public static native int superUse(int state, int x, int y, int z, boolean withItem);

    /** getStateForPlacement：用当前这次放置的参数，放不了是 -1。 */
    public static native int superPlacement(int block);

    public static native int superUpdateShape(int state, int x, int y, int z, int dir, int neighbor);

    public static native void superNeighborChanged(int state, int x, int y, int z);

    public static native void superOnPlace(int state, int x, int y, int z, int old);

    public static native void superTick(int state, int x, int y, int z);

    public static native void superRandomTick(int state, int x, int y, int z);

    // ---- 走桥的生物（compat-bridge-4）----

    /** 引擎里现在有的全部物品的编号。 */
    public static native int[] itemIds();

    /**
     * 注册一种生物。
     *
     * @param category MobCategory 的名字
     * @param nums 宽、高、眼高、跟踪范围、更新间隔、离玩家远也生成、幼年的倍数（0 是没重写）、幼年的眼高、音调乘多少
     * @param goalInts 每条 5 个：选择器（0 行为、1 目标）、优先级、方式（0 引擎的、1 包着引擎的、2 全在 Java）、重写了哪些方法、标志位
     * @param goalTexts 每条 3 个：引擎那条的种类名、类名、文字参数
     * @param goalNums 每条 4 个数
     * @param food isFood 说是的物品
     * @param sounds 平时、幼年平时、受伤、死亡、脚步；没有是空串
     * @param overrides 位：aiStep 1、getWalkTargetValue 2、shouldDropLoot 4、addAdditionalSaveData 8、readAdditionalSaveData 16，后面的见 Mobs.CALLED
     * @return 这种生物在桥这边的下标；没注册上是 -1
     */
    static native int registerMob(String path, String category, float[] nums, String[] attrNames, double[] attrValues, int[] goalInts,
            String[] goalTexts, double[] goalNums, String[] food, String[] sounds, int overrides);

    /** 刷怪蛋：ints、nums 同 registerItem；type 是放出的生物的完整 id。 */
    static native int registerSpawnEgg(String path, int[] ints, float[] nums, String type);

    /** 往引擎已有的物品页里加物品。 */
    static native void tabAccept(String tab, int[] items);

    /** operation：0 AND、1 OR、2 REPLACE。 */
    static native void registerSpawnPlacement(int mob, String placement, String heightmap, int operation);

    /** 群系修改器类型：引擎读到这个 type 的 json 时回调 BiomeModifiers.apply。 */
    static native void registerBiomeModifier(String path);

    static native void registerLayer(String model, String layer);

    static native void registerRenderer(String type);

    /** 正在算的群系在不在这个标签（带 #）或是不是这个群系；不在群系修改器的回调里是 false。 */
    public static native boolean biomeIsIn(String tagOrId);

    /** 包着引擎那条的 Goal：引擎那条的同名方法。不在这种回调里是 false。 */
    public static native boolean mobSuperGoal(int method);

    /** 引擎的落脚点打分：0 Animal、1 Monster。不在落脚点打分的回调里是 0。 */
    public static native float mobSuperWalk(int kind);

    /** 右键生物时引擎的喂食那一半，返回用没用掉。不在 mobInteract 里是 false。 */
    public static native boolean mobSuperInteract();

    /** AgeableMob.finalizeSpawn：一群里第一只以后的，5% 是小的。返回现在是不是小的。 */
    public static native boolean mobSuperFinalizeSpawn();

    // 下面几个只在生物的回调（Goal、aiStep）里有用，别处什么都不做、返回 false
    public static native boolean mobMoveTo(double x, double y, double z, double speed);

    public static native void mobStop();

    public static native boolean mobNavDone();

    public static native void mobSpeed(double speed);

    public static native void mobLookAt(double x, double y, double z);

    public static native void mobJump();

    public static native boolean mobHasTarget();

    /** 天空光 × 16 + 方块光；不在生物的回调里是 0。 */
    public static native int mobLight(int x, int y, int z);
}
