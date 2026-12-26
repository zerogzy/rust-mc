package rmc.bridge;

import java.util.ArrayList;
import java.util.HashMap;
import java.util.HashSet;
import java.util.List;
import java.util.Map;
import java.util.Set;
import net.minecraft.core.BlockPos;
import net.minecraft.resources.Identifier;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.world.Container;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.level.Level;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.EntityBlock;
import net.minecraft.world.level.block.entity.BlockEntity;
import net.minecraft.world.level.block.entity.BlockEntityTicker;
import net.minecraft.world.level.block.entity.BlockEntityType;
import net.minecraft.world.level.block.state.BlockState;
import net.rmc.Json;

/**
 * 方块实体的 Java 副本（compat-bridge-3 design.md D3）：引擎是主，一次回调里第一次碰到时抄进来，最外层的回调结束时
 * 把变了的写回去。
 */
public final class BlockEntities {
    private BlockEntities() {}

    /** beRead 开头的编号，后面每格几个数。 */
    private static final int HEAD = 1;
    private static final int PER_SLOT = 6;

    private static final class Entry {
        final BlockEntity be;
        final int number;
        /** 上一次和引擎对上时的格子，beRead 的原样。 */
        int[] seen;
        boolean dirty;
        boolean touched;

        Entry(BlockEntity be, int number) {
            this.be = be;
            this.number = number;
        }
    }

    private static final Map<BlockPos, Entry> CACHE = new HashMap<>();
    /** 这次回调里碰过的。 */
    private static final List<Entry> TOUCHED = new ArrayList<>();
    private static int depth;
    private static int limit = 4096;

    // ---- 一次回调 ----

    /** 能写世界的回调开始；要和 leave 成对，放在 try/finally 里。 */
    static void enter() {
        depth++;
    }

    static void leave() {
        try {
            if (depth == 1 && !TOUCHED.isEmpty()) {
                try {
                    flush();
                } finally {
                    // 模组的 getItem 抛了异常也要清：还算碰过的话，下一次回调拿到的是旧格子
                    TOUCHED.forEach(e -> e.touched = false);
                    TOUCHED.clear();
                }
            }
        } finally {
            depth--;
        }
    }

    /**
     * 变了的写回引擎。写回会通知比较器，可能嵌套着跑到别的 Java 方块、又碰到同一个方块实体；所以写完再比一遍，
     * 到没有差别为止，期间一直算碰过的，不会从引擎重抄。
     */
    private static void flush() {
        for (int pass = 0; pass < 8; pass++) {
            boolean wrote = false;
            // 边写边可能多出新碰到的，按下标走
            for (int i = 0; i < TOUCHED.size(); i++) {
                wrote |= flush(TOUCHED.get(i));
            }
            if (!wrote) {
                return;
            }
        }
        Native.log(1, "兼容桥：方块实体的改动来回触发，写了 8 遍还没停，剩下的下次再写");
    }

    private static boolean flush(Entry e) {
        BlockEntity be = e.be;
        if (be.isRemoved()) {
            return false;
        }
        BlockPos p = be.getBlockPos();
        boolean wrote = false;
        int n = slots(e.seen);
        for (int i = 0; i < n; i++) {
            int[] now = be.rmcItem(i).rmcNumbers();
            int at = HEAD + i * PER_SLOT;
            if (!same(now, 0, e.seen, at)) {
                System.arraycopy(now, 0, e.seen, at, PER_SLOT);
                Native.beSlot(p.getX(), p.getY(), p.getZ(), i, now[0], now[1], now[2], now[3], now[4], now[5]);
                wrote = true;
            }
        }
        if (e.dirty) {
            e.dirty = false;
            Json.Output out = new Json.Output();
            try {
                be.saveCustomOnly(out);
            } catch (Throwable t) {
                failed(be.getBlockState(), "saveAdditional", t);
                return wrote;
            }
            if (be instanceof Container) {
                // 格子引擎自己存
                out.discard("Items");
            }
            Native.beSave(p.getX(), p.getY(), p.getZ(), Json.write(out.map));
            wrote = true;
        }
        return wrote;
    }

    /** Java 里换方块之前：先把改动写回去，不然引擎拆方块时会把没清掉的格子再撒一遍。 */
    public static void beforeChange() {
        if (!TOUCHED.isEmpty()) {
            flush();
        }
    }

    /** 换完方块以后：拆掉了的作废，还在的再和引擎对一次。 */
    public static void afterChange() {
        for (Entry e : List.copyOf(TOUCHED)) {
            BlockPos p = e.be.getBlockPos();
            int[] now = Native.beRead(p.getX(), p.getY(), p.getZ());
            if (now == null || now[0] != e.number) {
                drop(e);
                TOUCHED.remove(e);
            } else {
                read(e, now);
            }
        }
    }

    // ---- 取 ----

    /** Level.getBlockEntity。没有、不是走桥的方块、这种回调里读不了时是 null。 */
    public static BlockEntity get(BlockPos where) {
        Entry e = CACHE.get(where);
        if (e != null && e.touched) {
            return e.be;
        }
        if (depth == 0 && e != null && Menus.moving()) {
            // Shift 点击时没有世界，格子已经由菜单抄进来了
            return e.be;
        }
        int[] now = Native.beRead(where.getX(), where.getY(), where.getZ());
        if (now == null) {
            return null;
        }
        if (e == null || e.number != now[0]) {
            if (e != null) {
                drop(e);
            }
            e = create(where.immutable(), now[0]);
            if (e == null) {
                return null;
            }
        }
        read(e, now);
        if (depth > 0) {
            e.touched = true;
            TOUCHED.add(e);
        }
        return e.be;
    }

    private static Entry create(BlockPos pos, int number) {
        BlockState state = ServerLevel.INSTANCE.getBlockState(pos);
        BlockEntity be = state.getBlock() instanceof EntityBlock b ? b.newBlockEntity(pos, state) : null;
        if (be == null) {
            return null;
        }
        // 刚放下的没有数据，原版也不调 loadAdditional
        String data = Native.beData(pos.getX(), pos.getY(), pos.getZ());
        if (!data.equals("{}")) {
            try {
                be.loadCustomOnly(new Json.Input(Json.read(data)));
            } catch (Throwable t) {
                // 和原版一样当没有这个方块实体；引擎里的数据留着
                failed(state, "loadAdditional", t);
                return null;
            }
        }
        be.setLevel(ServerLevel.INSTANCE);
        if (CACHE.size() >= limit) {
            sweep();
        }
        Entry e = new Entry(be, number);
        CACHE.put(pos, e);
        return e;
    }

    /** 引擎那边已经没有了的清掉。 */
    private static void sweep() {
        for (Entry e : List.copyOf(CACHE.values())) {
            BlockPos p = e.be.getBlockPos();
            int[] now = e.touched ? null : Native.beRead(p.getX(), p.getY(), p.getZ());
            if (!e.touched && (now == null || now[0] != e.number)) {
                drop(e);
            }
        }
        limit = Math.max(4096, CACHE.size() * 2);
    }

    private static void drop(Entry e) {
        e.be.setRemoved();
        CACHE.remove(e.be.getBlockPos(), e);
    }

    /** 引擎的格子抄进来。没变的那几格不动，模组手里拿着的 ItemStack 还是同一个。 */
    private static void read(Entry e, int[] now) {
        BlockPos p = e.be.getBlockPos();
        BlockState state = ServerLevel.INSTANCE.getBlockState(p);
        if (state != e.be.getBlockState()) {
            e.be.setBlockState(state);
        }
        int n = Math.min(slots(now), e.be.rmcSize());
        for (int i = 0; i < n; i++) {
            int at = HEAD + i * PER_SLOT;
            if (e.seen == null || !same(now, at, e.seen, at)) {
                e.be.rmcSetItem(i, ItemStack.rmcOf(now, at));
            }
        }
        // 引擎的格子可能比 Java 的多（要凑成 9 的倍数），多出来的不管
        e.seen = java.util.Arrays.copyOf(now, HEAD + n * PER_SLOT);
    }

    private static int slots(int[] numbers) {
        return (numbers.length - HEAD) / PER_SLOT;
    }

    private static boolean same(int[] a, int at, int[] b, int bt) {
        // 空格子不看别的数
        if (a[at + 1] <= 0 && b[bt + 1] <= 0) {
            return true;
        }
        for (int k = 0; k < PER_SLOT; k++) {
            if (a[at + k] != b[bt + k]) {
                return false;
            }
        }
        return true;
    }

    private static final Set<String> FAILED = new HashSet<>();

    /** 同一种方块的同一个方法只写一次。 */
    private static void failed(BlockState state, String method, Throwable t) {
        String block = Native.blockDef(Native.blockOf(Ids.id(state)))[0];
        if (FAILED.add(block + " " + method)) {
            Native.log(2, "方块实体 " + block + " 的 " + method + " 出错（同样的错以后不再写）：" + Errors.text(t));
        }
    }

    /** 下次碰到时格子全部从引擎重抄。 */
    static void reread(BlockPos pos) {
        Entry e = CACHE.get(pos);
        if (e != null) {
            e.seen = null;
        }
    }

    /** BlockEntity.setChanged。Shift 点击时没有世界，留到下一次能写的时候。 */
    public static void changed(BlockEntity be) {
        Entry e = CACHE.get(be.getBlockPos());
        if (e != null && e.be == be) {
            e.dirty = true;
        }
    }

    // ---- 引擎调的 ----

    static void tick(int state, int x, int y, int z) {
        BlockEntity be = get(new BlockPos(x, y, z));
        if (be != null) {
            tick(be, Ids.state(state));
        }
    }

    @SuppressWarnings("unchecked")
    private static <T extends BlockEntity> void tick(T be, BlockState state) {
        BlockEntityTicker<T> ticker = ((EntityBlock) state.getBlock()).getTicker(ServerLevel.INSTANCE, state, (BlockEntityType<T>) be.getType());
        if (ticker != null) {
            Level level = ServerLevel.INSTANCE;
            ticker.tick(level, be.getBlockPos(), state, be);
        }
    }

    /** 换世界。 */
    static void clear() {
        CACHE.values().forEach(e -> e.be.setRemoved());
        CACHE.clear();
        TOUCHED.clear();
    }

    /** RegisterCapabilitiesEvent.registerBlockEntity（design.md D4）。 */
    public static void capability(Identifier name, BlockEntityType<?> type) {
        for (Block block : type.getValidBlocks()) {
            if (type.create(BlockPos.ZERO, block.defaultBlockState()) instanceof Container) {
                return;
            }
            break;
        }
        Native.log(1, "模组 " + ModLoading.current() + " 给方块实体 " + type + " 登记了 " + name + "，它不是 Container，兼容桥还不支持，不登记");
    }
}
