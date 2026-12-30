package rmc.bridge;

import java.lang.reflect.Constructor;
import java.lang.reflect.Modifier;
import java.util.Arrays;
import java.util.HashMap;
import java.util.IdentityHashMap;
import java.util.List;
import java.util.Map;
import java.util.Optional;
import net.minecraft.core.registries.Registries;
import net.minecraft.resources.Identifier;
import net.minecraft.resources.ResourceKey;
import net.minecraft.world.item.BlockItem;
import net.minecraft.world.item.DyeItem;
import net.minecraft.world.item.Item;
import net.minecraft.world.item.Items;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.block.state.properties.Property;
import net.minecraft.world.phys.shapes.Shapes;
import net.minecraft.world.phys.shapes.VoxelShape;

/**
 * 引擎的编号和 Java 对象互查（design.md D6 第 2 条）。同一个编号总是同一个对象。
 *
 * <p>原版方块的壳：状态的 index 就是引擎里的偏移。模组的方块：index 照 26.3（取值按声明的顺序），引擎把默认值排到第一个，
 * 所以两边要换算。
 */
public final class Ids {
    private Ids() {}

    /** 一个方块两边的对应。 */
    private static final class Binding {
        final Block block;
        final int base;
        /** 模组方块每个属性的步长、取值个数、默认值的位置；原版的壳是 null。 */
        final int[] strides;
        final int[] sizes;
        final int[] defaults;

        Binding(Block block, int base, int[] sizes, int[] defaults) {
            this.block = block;
            this.base = base;
            this.sizes = sizes;
            this.defaults = defaults;
            this.strides = sizes == null ? null : strides(sizes);
        }

        int toEngine(int index) {
            return this.sizes == null ? index : Ids.toEngine(index, this.strides, this.sizes, this.defaults);
        }

        int toJava(int offset) {
            if (this.sizes == null) {
                return offset;
            }
            int out = 0;
            for (int i = 0; i < this.sizes.length; i++) {
                int at = offset / this.strides[i] % this.sizes[i];
                int d = this.defaults[i];
                out += (at == 0 ? d : at <= d ? at - 1 : at) * this.strides[i];
            }
            return out;
        }
    }

    static int[] strides(int[] sizes) {
        int[] s = new int[sizes.length];
        int n = 1;
        for (int i = sizes.length - 1; i >= 0; i--) {
            s[i] = n;
            n *= sizes[i];
        }
        return s;
    }

    /** 26.3 的状态序号 → 引擎里的偏移：每个属性的默认值挪到第一个，其余顺序不变。 */
    static int toEngine(int index, int[] strides, int[] sizes, int[] defaults) {
        int out = 0;
        for (int i = 0; i < sizes.length; i++) {
            int at = index / strides[i] % sizes[i];
            int d = defaults[i];
            out += (at == d ? 0 : at < d ? at + 1 : at) * strides[i];
        }
        return out;
    }

    private static volatile Binding[] bindings = new Binding[0];
    private static volatile BlockState[] states = new BlockState[0];
    private static final Map<Integer, Item> ITEMS = new HashMap<>();
    private static final Map<Item, Integer> ITEM_IDS = new IdentityHashMap<>();

    // ---- 方块 ----

    public static Block block(String id) {
        int i = Native.blockByName(id);
        if (i < 0) {
            throw new IllegalArgumentException("引擎里没有方块 " + id);
        }
        return block(i);
    }

    public static Block block(int index) {
        return binding(index).block;
    }

    private static Binding binding(int index) {
        Binding[] all = bindings;
        Binding b = index < all.length ? all[index] : null;
        return b != null ? b : make(index);
    }

    private static synchronized Binding make(int index) {
        if (index < bindings.length && bindings[index] != null) {
            return bindings[index];
        }
        VanillaDef d = new VanillaDef(index);
        int base = Native.blockInts(index)[0];
        return put(index, new Binding(shell(d), base, null, null));
    }

    private static synchronized Binding put(int index, Binding b) {
        Binding[] all = index < bindings.length ? bindings : Arrays.copyOf(bindings, Math.max(index + 1, bindings.length * 2));
        all[index] = b;
        bindings = all;
        return b;
    }

    /** 模组的方块注册好了：引擎里是第 index 个，状态从 base 开始。 */
    static void bind(Block block, int index, int base, int[] sizes, int[] defaults) {
        put(index, new Binding(block, base, sizes, defaults));
        block.rmcBind(index);
    }

    private static final Map<String, Optional<Constructor<?>>> SHELLS = new HashMap<>();

    /** 类链里从自己往上第一个有壳的类；抽象类用它的 $Shell。 */
    private static Block shell(VanillaDef d) {
        for (String name : d.chain) {
            Optional<Constructor<?>> c = SHELLS.computeIfAbsent(name, Ids::constructor);
            if (c.isPresent()) {
                try {
                    return (Block) c.get().newInstance(d);
                } catch (ReflectiveOperationException e) {
                    throw new IllegalStateException("建不出 " + d.properties().id + " 的壳 " + name, e);
                }
            }
        }
        return new Block(d);
    }

    private static Optional<Constructor<?>> constructor(String name) {
        try {
            String full = "net.minecraft.world.level.block." + name;
            ClassLoader loader = Ids.class.getClassLoader();
            Class<?> c = Class.forName(full, true, loader);
            if (Modifier.isAbstract(c.getModifiers())) {
                c = Class.forName(full + "$Shell", true, loader);
            }
            Constructor<?> k = c.getDeclaredConstructor(VanillaDef.class);
            k.setAccessible(true);
            return Optional.of(k);
        } catch (ClassNotFoundException | NoSuchMethodException e) {
            return Optional.empty();
        }
    }

    // ---- 状态 ----

    public static BlockState state(int id) {
        BlockState[] all = states;
        BlockState s = id < all.length ? all[id] : null;
        return s != null ? s : makeState(id);
    }

    private static synchronized BlockState makeState(int id) {
        Binding b = binding(Native.blockOf(id));
        BlockState s = b.block.stateDefinition.state(b.toJava(id - b.base));
        BlockState[] all = id < states.length ? states : Arrays.copyOf(states, Math.max(id + 1024, 32768));
        all[id] = s;
        states = all;
        return s;
    }

    public static int id(BlockState state) {
        int block = state.getBlock().rmcIndex();
        if (block < 0) {
            throw new IllegalStateException(state.getBlock().properties.id + " 还没有注册到引擎里");
        }
        Binding b = binding(block);
        return b.base + b.toEngine(state.index);
    }

    // ---- 物品 ----

    public static Item item(String id) {
        if (id.equals("minecraft:air")) {
            return Items.AIR;
        }
        int i = Native.itemByName(id);
        if (i < 0) {
            throw new IllegalArgumentException("引擎里没有物品 " + id);
        }
        return item(i);
    }

    public static Item item(int id) {
        if (id < 0) {
            return Items.AIR;
        }
        synchronized (ITEMS) {
            Item i = ITEMS.get(id);
            if (i == null) {
                String name = Native.itemName(id);
                Item late = LATE.get(name);
                if (late != null) {
                    bindItem(late, id);
                    return late;
                }
                int[] n = Native.itemInts(id);
                Item.Properties p = new Item.Properties().setId(ResourceKey.create(Registries.ITEM, Identifier.parse(name)));
                p = n[1] > 0 ? p.durability(n[1]) : p.stacksTo(n[0]);
                i = n[2] >= 0 ? new BlockItem(block(n[2]), p) : name.startsWith("minecraft:") && name.endsWith("_dye") ? new DyeItem(p) : new Item(p);
                bindItem(i, id);
            }
            return i;
        }
    }

    /** 引擎里不一定有的原版物品：有的模组才登记，而 Items 装载的时候登记还没完。先建好，等引擎里有了再对上，一直是同一个对象。 */
    private static final Map<String, Item> LATE = new HashMap<>();

    public static Item late(String id, Item.Properties p) {
        synchronized (ITEMS) {
            return LATE.computeIfAbsent(id, k -> new Item(p.setId(ResourceKey.create(Registries.ITEM, Identifier.parse(k)))));
        }
    }

    static void bindItem(Item item, int id) {
        synchronized (ITEMS) {
            ITEMS.put(id, item);
            ITEM_IDS.put(item, id);
        }
    }

    public static int id(Item item) {
        if (item == Items.AIR) {
            return -1;
        }
        int id = idOrMissing(item);
        if (id < 0) {
            throw new IllegalStateException(item + " 还没有注册到引擎里");
        }
        return id;
    }

    /** 同 id，引擎里没有时是 -1。 */
    public static int idOrMissing(Item item) {
        synchronized (ITEMS) {
            Integer id = ITEM_IDS.get(item);
            if (id != null) {
                return id;
            }
            String name = item.toString();
            int now = LATE.get(name) == item ? Native.itemByName(name) : -1;
            if (now >= 0) {
                bindItem(item, now);
            }
            return now;
        }
    }

    // ---- 原版类的形状 ----

    /** 原版类 → 拿哪个原版方块的形状（同一个类的方块形状都一样的那些）。 */
    private static final Map<String, String> DONORS = Map.ofEntries(
            Map.entry("TrapDoorBlock", "oak_trapdoor"),
            Map.entry("DoorBlock", "oak_door"),
            Map.entry("FenceBlock", "oak_fence"),
            Map.entry("FenceGateBlock", "oak_fence_gate"),
            Map.entry("StairBlock", "oak_stairs"),
            Map.entry("SlabBlock", "oak_slab"),
            Map.entry("WallBlock", "cobblestone_wall"),
            Map.entry("IronBarsBlock", "iron_bars"),
            Map.entry("LanternBlock", "lantern"),
            Map.entry("ChainBlock", "iron_chain"),
            Map.entry("ButtonBlock", "oak_button"),
            Map.entry("LeverBlock", "lever"),
            Map.entry("LadderBlock", "ladder"),
            Map.entry("TorchBlock", "torch"),
            Map.entry("WallTorchBlock", "wall_torch"),
            Map.entry("PressurePlateBlock", "oak_pressure_plate"),
            Map.entry("CarpetBlock", "white_carpet"),
            Map.entry("CampfireBlock", "campfire"));

    private static final Map<Long, VoxelShape> SHAPES = new HashMap<>();

    /** 继承了原版类的方块、没有重写 getShape / getCollisionShape 时的形状。kind：0 轮廓，1 碰撞。 */
    public static VoxelShape vanillaShape(Block block, BlockState state, int kind) {
        int index = block.rmcIndex();
        Binding self = index < 0 || index >= bindings.length ? null : bindings[index];
        if (self != null && self.sizes == null) {
            return shape(id(state), kind);
        }
        for (Class<?> c = block.getClass(); c != Block.class && c != null; c = c.getSuperclass()) {
            String donor = c.getName().startsWith("net.minecraft.") ? DONORS.get(c.getSimpleName()) : null;
            if (donor != null) {
                return shape(id(copy(state, block("minecraft:" + donor).defaultBlockState())), kind);
            }
        }
        return Shapes.block();
    }

    /** to 里和 from 同名的属性都换成 from 的值。 */
    private static BlockState copy(BlockState from, BlockState to) {
        for (Property<?> p : List.copyOf(to.getBlock().stateDefinition.getProperties())) {
            Property<?> q = from.getBlock().stateDefinition.getProperty(p.getName());
            if (q != null) {
                to = with(to, p, name(from, q));
            }
        }
        return to;
    }

    private static <T extends Comparable<T>> String name(BlockState s, Property<T> p) {
        return p.getName(s.getValue(p));
    }

    private static <T extends Comparable<T>> BlockState with(BlockState s, Property<T> p, String value) {
        return p.getValue(value).map(v -> s.setValue(p, v)).orElse(s);
    }

    private static synchronized VoxelShape shape(int state, int kind) {
        return SHAPES.computeIfAbsent((long) state << 1 | kind, k -> {
            float[] b = Native.stateShape(state, kind);
            VoxelShape s = Shapes.empty();
            for (int i = 0; i < b.length; i += 6) {
                s = Shapes.or(s, Shapes.box(b[i], b[i + 1], b[i + 2], b[i + 3], b[i + 4], b[i + 5]));
            }
            return s;
        });
    }
}
