package rmc.bridge;

import java.util.ArrayList;
import java.util.Arrays;
import java.util.HashMap;
import java.util.IdentityHashMap;
import java.util.List;
import java.util.Map;
import java.util.TreeSet;
import net.minecraft.core.BlockPos;
import net.minecraft.network.chat.Component;
import net.minecraft.network.chat.contents.TranslatableContents;
import net.minecraft.sounds.SoundEvent;
import net.minecraft.tags.FluidTags;
import net.minecraft.world.food.FoodProperties;
import net.minecraft.world.inventory.MenuType;
import net.minecraft.world.item.BlockItem;
import net.minecraft.world.item.CreativeModeTab;
import net.minecraft.world.item.Item;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.item.ItemUseAnimation;
import net.minecraft.world.item.SpawnEggItem;
import net.minecraft.world.item.component.Consumable;
import net.minecraft.world.level.EmptyBlockGetter;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.DoorBlock;
import net.minecraft.world.level.block.FaceAttachedHorizontalDirectionalBlock;
import net.minecraft.world.level.block.FenceGateBlock;
import net.minecraft.world.level.block.LanternBlock;
import net.minecraft.world.level.block.Mirror;
import net.minecraft.world.level.block.RotatedPillarBlock;
import net.minecraft.world.level.block.Rotation;
import net.minecraft.world.level.block.SoundType;
import net.minecraft.world.level.block.TrapDoorBlock;
import net.minecraft.world.level.block.state.BlockBehaviour;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.block.state.properties.BlockSetType;
import net.minecraft.world.level.block.state.properties.Property;
import net.minecraft.world.level.material.FluidState;
import net.minecraft.world.phys.shapes.VoxelShape;

/** 一个模组收集好的内容，换成了引擎要的数组（design.md D7）。 */
final class Commit {
    /** 引擎会回调的方法，位置就是 overrides 里的位。 */
    private static final List<String> CALLED = List.of(
            "useItemOn", "useWithoutItem", "getStateForPlacement", "setPlacedBy", "updateShape",
            "neighborChanged", "onPlace", "affectNeighborsAfterRemoval", "randomTick", "tick", "canSurvive", "fallOn", "playerWillDestroy");
    /** CALLED 后面的一位：给信号的方法里任何一个。引擎问不问类链是原版类的方块看它。 */
    private static final int SIGNAL = 1 << 13;
    /** 引擎不认得、桥自己看的位从 16 起，和 Rust 的 block.rs 一一对应。getAnalogOutputSignal 旧的三个参数的写法 26.3 不会调，不算重写。 */
    private static final int ANALOG = 1 << 16;
    private static final int CAN_BE_REPLACED = 1 << 17;
    private static final int STEP_ON = 1 << 18;
    private static final int ANIMATE_TICK = 1 << 19;
    private static final int GET_SIGNAL = 1 << 20;
    private static final int GET_DIRECT_SIGNAL = 1 << 21;
    private static final int ENTITY_INSIDE = 1 << 22;
    /** 自己没重写 canSurvive，但有一个原版类重写了（灯笼、贴着墙的那些）。 */
    private static final int INHERITED_SURVIVE = 1 << 23;

    /** 每个状态几个数，和 Rust 的 register.rs 一致。 */
    private static final int PER_STATE = 14;

    /** 引擎不会调的方法，模组重写了就在日志里说一声。 */
    private static final List<String> IGNORED = List.of(
            "attack", "skipRendering", "shouldRedstoneWireConnectTo");

    private record Def(String path, Block block, String chain, int overrides, String[] names, String[][] values, int[] sizes, int[] defaults,
            float[] nums, int[] ints, String[] strings, int[] states, float[][] shapes) {}

    private record Tab(String path, String title, Item icon, List<Item> items) {}

    private final List<Def> blocks = new ArrayList<>();
    private final Map<String, Item> items;
    private final List<Tab> tabs = new ArrayList<>();

    private final BlockEntityDefs blockEntities;
    private final Map<String, MenuType<?>> menus;

    private Commit(Map<String, Item> items, BlockEntityDefs blockEntities, Map<String, MenuType<?>> menus) {
        this.items = items;
        this.blockEntities = blockEntities;
        this.menus = menus;
    }

    static Commit prepare(String modId, ModLoading.Content c) {
        Commit out = new Commit(c.items(), BlockEntityDefs.prepare(modId, c), c.menus());
        TreeSet<String> ignored = new TreeSet<>();
        c.blocks().forEach((path, block) -> {
            out.blocks.add(block(path, block));
            for (String m : IGNORED) {
                if (overridden(block.getClass(), m)) {
                    ignored.add(m);
                }
            }
        });
        if (!ignored.isEmpty()) {
            Native.log(0, "模组 " + modId + " 的方块重写了引擎还不会调的方法：" + String.join("、", ignored));
        }
        TreeSet<String> ignoredItems = new TreeSet<>();
        for (Item item : c.items().values()) {
            ITEM_IGNORED.stream().filter(m -> overridden(item.getClass(), m)).forEach(ignoredItems::add);
        }
        if (!ignoredItems.isEmpty()) {
            Native.log(0, "模组 " + modId + " 的物品重写了引擎还不会调的方法：" + String.join("、", ignoredItems));
        }
        c.tabs().forEach((path, tab) -> {
            List<Item> list = new ArrayList<>();
            tab.displayItemsGenerator.accept(new CreativeModeTab.ItemDisplayParameters(true), new CreativeModeTab.Output() {
                @Override
                public void accept(ItemStack stack, CreativeModeTab.TabVisibility visibility) {
                    if (stack.getCount() != 1) {
                        throw new IllegalArgumentException("Stack size must be exactly 1");
                    }
                    list.add(stack.getItem());
                }
            });
            out.tabs.add(new Tab(path, title(tab.displayName), tab.iconGenerator.get().getItem(), list));
        });
        return out;
    }

    /** 翻译键；写死的文字就是它自己。 */
    static String title(Component c) {
        return c.getContents() instanceof TranslatableContents t ? t.getKey() : c.getString();
    }

    private static Def block(String path, Block block) {
        BlockBehaviour.Properties p = block.properties;
        BlockState def = block.defaultBlockState();
        List<Property<?>> props = new ArrayList<>(block.stateDefinition.getProperties());
        int n = props.size();
        String[] names = new String[n];
        String[][] values = new String[n][];
        int[] sizes = new int[n];
        int[] defaults = new int[n];
        for (int i = 0; i < n; i++) {
            names[i] = props.get(i).getName();
            values[i] = values(props.get(i));
            sizes[i] = values[i].length;
            defaults[i] = position(def, props.get(i));
        }

        // 每个状态算一次，按引擎的顺序放
        List<BlockState> all = block.stateDefinition.getPossibleStates();
        int[] strides = Ids.strides(sizes);
        int[] states = new int[all.size() * PER_STATE];
        ShapeTable shapes = new ShapeTable();
        for (int i = 0; i < all.size(); i++) {
            BlockState s = all.get(i);
            int own = Ids.toEngine(i, strides, sizes, defaults);
            int at = own * PER_STATE;
            states[at] = shapes.add(s.getShape(EmptyBlockGetter.INSTANCE, BlockPos.ZERO));
            states[at + 1] = shapes.add(s.getCollisionShape(EmptyBlockGetter.INSTANCE, BlockPos.ZERO));
            states[at + 2] = shapes.add(s.getOcclusionShape());
            states[at + 3] = s.getLightDampening();
            states[at + 4] = s.getLightEmission();
            FluidState f = s.getFluidState();
            states[at + 5] = f.isEmpty() ? 0 : f.is(FluidTags.LAVA) ? 2 : 1;
            BlockState[] turned = {s.rotate(Rotation.CLOCKWISE_90), s.rotate(Rotation.CLOCKWISE_180), s.rotate(Rotation.COUNTERCLOCKWISE_90),
                    s.mirror(Mirror.LEFT_RIGHT), s.mirror(Mirror.FRONT_BACK)};
            for (int k = 0; k < turned.length; k++) {
                // 换成了别的方块的，引擎这边没法表示，当成不变
                states[at + 6 + k] = turned[k].getBlock() == block ? Ids.toEngine(turned[k].index, strides, sizes, defaults) : own;
            }
            states[at + 11] = flag(s.hasAnalogOutputSignal());
            states[at + 12] = flag(s.isSignalSource());
            states[at + 13] = flag(s.useShapeForLightOcclusion());
        }

        SoundType sound = p.soundType;
        String open = "";
        String close = "";
        boolean byHand = true;
        BlockSetType type = block instanceof TrapDoorBlock t ? t.type : block instanceof DoorBlock d ? d.type : null;
        if (type != null) {
            byHand = type.canOpenByHand();
            open = name(block instanceof DoorBlock ? type.doorOpen() : type.trapdoorOpen());
            close = name(block instanceof DoorBlock ? type.doorClose() : type.trapdoorClose());
        } else if (block instanceof FenceGateBlock g) {
            open = name(g.type.fenceGateOpen());
            close = name(g.type.fenceGateClose());
        }
        int overrides = 0;
        // 引擎按准确的类名派发，不认得这几类的子类：放下时朝哪边、靠着的没了就掉，都用桥里原版类自己写的那份
        boolean falls = block instanceof LanternBlock || block instanceof FaceAttachedHorizontalDirectionalBlock;
        boolean places = falls || block instanceof RotatedPillarBlock;
        for (int i = 0; i < CALLED.size(); i++) {
            String called = CALLED.get(i);
            if (overridden(block.getClass(), called) || falls && called.equals("updateShape") || places && called.equals("getStateForPlacement")) {
                overrides |= 1 << i;
            }
        }
        overrides |= extra(block.getClass());
        if (overridden(block.getClass(), "getAnalogOutputSignal", 4)) {
            overrides |= ANALOG;
        }
        return new Def(path, block, chain(block.getClass()), overrides, names, values, sizes, defaults,
                new float[] {p.destroyTime, p.explosionResistance, p.friction, p.speedFactor, p.jumpFactor, sound.volume, sound.pitch},
                new int[] {p.mapColor.apply(def).id, flag(p.requiresCorrectToolForDrops), flag(p.canOcclude), flag(p.hasCollision),
                        flag(p.isRandomlyTicking), flag(p.ignitedByLava), flag(byHand), flag(p.replaceable)},
                new String[] {p.instrument, def.getPistonPushReaction().name(), name(sound.getBreakSound()), name(sound.getStepSound()),
                        name(sound.getPlaceSound()), name(sound.getHitSound()), open, close},
                states, shapes.list.toArray(new float[0][]));
    }

    private static int flag(boolean b) {
        return b ? 1 : 0;
    }

    /** 声音名，minecraft 的只写路径（和引擎的表一样）。 */
    private static String name(SoundEvent s) {
        String n = s.location().toString();
        return n.startsWith("minecraft:") ? n.substring("minecraft:".length()) : n;
    }

    private static <T extends Comparable<T>> String[] values(Property<T> p) {
        return p.getPossibleValues().stream().map(p::getName).toArray(String[]::new);
    }

    private static <T extends Comparable<T>> int position(BlockState s, Property<T> p) {
        return p.getPossibleValues().indexOf(s.getValue(p));
    }

    /** 从模组的类往上，第一个声明了这个方法的类不是原版的，就是重写了。 */
    static boolean overridden(Class<?> c, String method) {
        return overridden(c, method, -1);
    }

    /** CALLED 和比较器以外的那些位（openspec 变更 bridge-hooks，design.md D1）。 */
    private static int extra(Class<?> c) {
        int out = 0;
        if (overridden(c, "getSignal") || overridden(c, "ownSignal")) {
            out |= SIGNAL | GET_SIGNAL;
        }
        if (overridden(c, "getDirectSignal")) {
            out |= SIGNAL | GET_DIRECT_SIGNAL;
        }
        if (overridden(c, "canBeReplaced")) {
            out |= CAN_BE_REPLACED;
        }
        if (overridden(c, "stepOn")) {
            out |= STEP_ON;
        }
        if (overridden(c, "animateTick")) {
            out |= ANIMATE_TICK;
        }
        if (overridden(c, "entityInside")) {
            out |= ENTITY_INSIDE;
        }
        return !overridden(c, "canSurvive") && vanillaSurvive(c) ? out | INHERITED_SURVIVE : out;
    }

    /** 有没有 BlockBehaviour 以外的原版类写了 canSurvive。 */
    private static boolean vanillaSurvive(Class<?> c) {
        for (; c != null && c != BlockBehaviour.class; c = c.getSuperclass()) {
            if (Arrays.stream(c.getDeclaredMethods()).anyMatch(m -> m.getName().equals("canSurvive"))) {
                return true;
            }
        }
        return false;
    }

    /** params 是参数个数，-1 不看。 */
    private static boolean overridden(Class<?> c, String method, int params) {
        for (; c != null && !c.getName().startsWith("net.minecraft."); c = c.getSuperclass()) {
            if (Arrays.stream(c.getDeclaredMethods()).anyMatch(
                    m -> m.getName().equals(method) && !m.isBridge() && !m.isSynthetic() && (params < 0 || m.getParameterCount() == params))) {
                return true;
            }
        }
        return false;
    }

    /** 从第一个原版类开始的类链，用 > 隔开。 */
    private static String chain(Class<?> c) {
        List<String> out = new ArrayList<>();
        for (; c != null && c != Object.class; c = c.getSuperclass()) {
            if (c.getName().startsWith("net.minecraft.")) {
                out.add(c.getSimpleName());
            }
        }
        return String.join(">", out);
    }

    /** 去重的形状表。 */
    private static final class ShapeTable {
        final List<float[]> list = new ArrayList<>();
        private final Map<VoxelShape, Integer> seen = new IdentityHashMap<>();
        private final Map<List<Float>, Integer> index = new HashMap<>();

        int add(VoxelShape s) {
            return this.seen.computeIfAbsent(s, k -> {
                float[] b = k.rmcBoxes();
                List<Float> key = new ArrayList<>(b.length);
                for (float f : b) {
                    key.add(f);
                }
                return this.index.computeIfAbsent(key, x -> {
                    this.list.add(b);
                    return this.list.size() - 1;
                });
            });
        }
    }

    /** 引擎会回调的物品方法，位置就是位（Rust 的 item::over）。 */
    private static final List<String> ITEM_CALLED = List.of("finishUsingItem", "use", "useOn", "interactLivingEntity", "appendHoverText",
            "onUseTick", "releaseUsing", "getName");

    /** 引擎不会调的物品方法，模组重写了就在日志里说一声。 */
    private static final List<String> ITEM_IGNORED = List.of(
            "inventoryTick", "hurtEnemy", "postHurtEnemy", "mineBlock", "getUseAnimation", "isFoil",
            "onCraftedBy", "canAttackBlock", "canDestroyBlock", "isCorrectToolForDrops", "getDestroySpeed", "isBarVisible", "getBarWidth", "getBarColor");

    private static int overrides(Item item) {
        int out = 0;
        for (int i = 0; i < ITEM_CALLED.size(); i++) {
            if (overridden(item.getClass(), ITEM_CALLED.get(i))) {
                out |= 1 << i;
            }
        }
        Consumable eat = item.properties.consumable();
        // 吃完的效果在 Java 的 Item.finishUsingItem 里做
        return eat != null && !eat.onConsumeEffects().isEmpty() ? out | 1 : out;
    }

    /** FoodProperties 存的是算好的饱和，引擎要系数：找一个乘回去正好相等的。 */
    static float modifier(FoodProperties f) {
        if (f.nutrition() == 0) {
            if (f.saturation() != 0.0F) {
                Native.log(1, "食物的营养是 0、饱和是 " + f.saturation() + "，引擎里表示不了，饱和算 0");
            }
            return 0.0F;
        }
        float m = f.saturation() / (f.nutrition() * 2.0F);
        for (float x : new float[] {m, Math.nextUp(m), Math.nextDown(m)}) {
            if (f.nutrition() * x * 2.0F == f.saturation()) {
                return x;
            }
        }
        return m;
    }

    /** 注册到引擎里；这一步只有本地方法调用。 */
    /** 顺序照原版的注册表：方块、实体类型、物品，再是其余的。 */
    void commit(Runnable entityTypes) {
        Map<Block, Integer> bases = new IdentityHashMap<>();
        for (Def d : this.blocks) {
            int[] at = Native.registerBlock(
                    d.path, d.chain, d.overrides, d.names, d.values, d.defaults, d.nums, d.ints, d.strings, d.states, d.shapes);
            if (at != null) {
                Ids.bind(d.block, at[0], at[1], d.sizes, d.defaults);
                bases.put(d.block, at[1]);
            }
        }
        entityTypes.run();
        this.items.forEach((path, item) -> {
            int base = -1;
            if (item instanceof BlockItem b) {
                Integer own = bases.get(b.getBlock());
                if (own == null) {
                    Native.log(1, "物品 " + path + " 放下的不是这个模组的方块，兼容桥还不支持，当成普通物品");
                } else {
                    base = own;
                }
            }
            Item.Properties p = item.properties;
            Consumable eat = p.consumable();
            // 只有 Consumable、没有食物数值的：营养 0，随时能吃
            FoodProperties food = p.food != null ? p.food : new FoodProperties(0, 0.0F, true);
            int[] ints = {base, p.maxStackSize, p.maxDamage, flag(p.blockDescription), overrides(item), flag(eat != null),
                    food.nutrition(), flag(food.canAlwaysEat()), flag(eat != null && eat.animation() == ItemUseAnimation.DRINK)};
            float[] nums = {modifier(food), eat == null ? 0.0F : eat.consumeSeconds()};
            // Item.toString 是完整 id
            int id;
            if (item instanceof SpawnEggItem egg) {
                if (egg.rmcType() == null) {
                    Native.log(2, "刷怪蛋 " + path + " 没有用 Item.Properties.spawnEgg 说放出哪种生物，不注册");
                    return;
                }
                id = Native.registerSpawnEgg(path, ints, nums, egg.rmcType().builtInRegistryHolder().key().identifier().toString());
            } else {
                id = Native.registerItem(path, ints, nums, p.convertsTo == null ? "" : p.convertsTo.toString());
            }
            if (id >= 0) {
                Ids.bindItem(item, id);
            }
        });
        this.blockEntities.commit(bases);
        this.menus.keySet().forEach(Native::registerMenu);
        for (Tab t : this.tabs) {
            Native.registerTab(t.path, t.title, Ids.id(t.icon), t.items.stream().mapToInt(Ids::id).toArray());
        }
    }
}
