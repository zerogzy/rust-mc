package rmc.bridge;

import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.concurrent.ConcurrentHashMap;
import net.minecraft.client.multiplayer.ClientLevel;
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
 *
 * 两边各有一份（openspec 变更 bridge-threading，design.md D9）。客户端的只在预测时有：每次回调都整个重抄，改了不写回，和原版一样
 * 只是自己看看。
 */
public final class BlockEntities {
    private final Side side;

    BlockEntities(Side side) {
        this.side = side;
    }

    /** beRead 开头的编号，后面每格几个数。 */
    private static final int HEAD = 1;
    private static final int PER_SLOT = 5;

    private static final class Entry {
        final BlockEntity be;
        final int number;
        /** 上一次和引擎对上时的格子，beRead 的原样。 */
        int[] seen;
        /** seen 里的句柄。拿着它们，号码才一直有效。 */
        ItemData[] data;
        boolean dirty;
        boolean touched;

        Entry(BlockEntity be, int number) {
            this.be = be;
            this.number = number;
        }
    }

    private final Map<BlockPos, Entry> cache = new HashMap<>();
    /** 这次回调里碰过的。 */
    private final List<Entry> touched = new ArrayList<>();
    private int depth;
    private int limit = 4096;

    // ---- 一次回调 ----

    /** 能写世界的回调开始；要和 leave 成对，放在 try/finally 里。 */
    void enter() {
        this.depth++;
    }

    void leave() {
        try {
            if (this.depth == 1 && !this.touched.isEmpty()) {
                try {
                    flush();
                } finally {
                    // 模组的 getItem 抛了异常也要清：还算碰过的话，下一次回调拿到的是旧格子
                    this.touched.forEach(e -> e.touched = false);
                    this.touched.clear();
                    if (this.side.client()) {
                        this.cache.clear();
                    }
                }
            }
        } finally {
            this.depth--;
        }
    }

    /**
     * 变了的写回引擎。写回会通知比较器，可能嵌套着跑到别的 Java 方块、又碰到同一个方块实体；所以写完再比一遍，
     * 到没有差别为止，期间一直算碰过的，不会从引擎重抄。
     */
    private void flush() {
        if (this.side.client()) {
            return;
        }
        for (int pass = 0; pass < 8; pass++) {
            boolean wrote = false;
            // 边写边可能多出新碰到的，按下标走
            for (int i = 0; i < this.touched.size(); i++) {
                wrote |= flush(this.touched.get(i));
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
            ItemStack stack = be.rmcItem(i);
            int[] now = stack.rmcNumbers();
            int at = HEAD + i * PER_SLOT;
            if (!same(now, 0, e.seen, at)) {
                System.arraycopy(now, 0, e.seen, at, PER_SLOT);
                Native.beSlot(p.getX(), p.getY(), p.getZ(), i, now[0], now[1], now[2], now[3], now[4]);
                if (now[4] != 0 && e.data == null) {
                    e.data = new ItemData[n];
                }
                if (e.data != null) {
                    e.data[i] = stack.rmcItemData();
                }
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
        BlockEntities here = Side.now().blockEntities;
        if (!here.touched.isEmpty()) {
            here.flush();
        }
    }

    /** 换完方块以后：拆掉了的作废，还在的再和引擎对一次。 */
    public static void afterChange() {
        Side.now().blockEntities.changedBlock();
    }

    private void changedBlock() {
        for (Entry e : List.copyOf(this.touched)) {
            BlockPos p = e.be.getBlockPos();
            int[] now = Native.beRead(p.getX(), p.getY(), p.getZ());
            if (now != null && now.length == 0) continue;
            ItemData[] data = data(now, e);
            if (now == null || now[0] != e.number) {
                drop(e);
            } else {
                read(e, now, data);
            }
        }
    }

    // ---- 取 ----

    private Level level() {
        return this.side.client() ? ClientLevel.INSTANCE : ServerLevel.INSTANCE;
    }

    /** Level.getBlockEntity。没有、不是走桥的方块、这种回调里读不了时是 null。 */
    public static BlockEntity get(BlockPos where) {
        return Side.now().blockEntities.find(where);
    }

    /** ClientLevel.getBlockEntity。两边在同一条线程上时没有客户端自己的那一份，是 null。 */
    public static BlockEntity onClient(BlockPos where) {
        Side side = Side.now();
        return side.client() ? side.blockEntities.find(where) : null;
    }

    private BlockEntity find(BlockPos where) {
        Entry e = this.cache.get(where);
        if (e != null && e.touched) {
            return e.be;
        }
        if (this.side.client()) {
            e = null;
        } else if (this.depth == 0 && e != null && this.side.menus.moving()) {
            // Shift 点击时没有世界，格子已经由菜单抄进来了
            return e.be;
        }
        int[] now = Native.beRead(where.getX(), where.getY(), where.getZ());
        // 空数组表示这次回调没有世界可读，只有 null 才表示确实没有方块实体。
        if (now != null && now.length == 0) return null;
        ItemData[] data = data(now, e);
        if (now == null) {
            if (e != null) {
                drop(e);
            }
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
        read(e, now, data);
        if (this.depth > 0) {
            e.touched = true;
            this.touched.add(e);
        }
        return e.be;
    }

    private Entry create(BlockPos pos, int number) {
        BlockState state = this.level().getBlockState(pos);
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
        be.setLevel(this.level());
        if (this.cache.size() >= this.limit) {
            sweep();
        }
        Entry e = new Entry(be, number);
        this.cache.put(pos, e);
        return e;
    }

    /** 引擎那边已经没有了的清掉。 */
    private void sweep() {
        for (Entry e : List.copyOf(this.cache.values())) {
            BlockPos p = e.be.getBlockPos();
            int[] now = e.touched ? null : Native.beRead(p.getX(), p.getY(), p.getZ());
            if (now != null && now.length == 0) continue;
            data(now, e);
            if (!e.touched && (now == null || now[0] != e.number)) {
                drop(e);
            }
        }
        this.limit = Math.max(4096, this.cache.size() * 2);
    }

    void removed(BlockPos pos) {
        Entry e = this.cache.get(pos);
        if (e != null) {
            drop(e);
        }
    }

    private void drop(Entry e) {
        if (!this.cache.remove(e.be.getBlockPos(), e)) return;
        if (e.touched) {
            this.touched.remove(e);
            e.touched = false;
        }
        e.be.setRemoved();
    }

    /** 引擎的格子抄进来。没变的那几格不动，模组手里拿着的 ItemStack 还是同一个。 */
    private void read(Entry e, int[] now, ItemData[] data) {
        BlockPos p = e.be.getBlockPos();
        BlockState state = this.level().getBlockState(p);
        if (state != e.be.getBlockState()) {
            e.be.setBlockState(state);
        }
        int n = Math.min(slots(now), e.be.rmcSize());
        for (int i = 0; i < n; i++) {
            int at = HEAD + i * PER_SLOT;
            if (e.seen == null || !same(now, at, e.seen, at)) {
                e.be.rmcSetItem(i, ItemStack.rmcOf(now, at, ItemData.at(data, i)));
            }
        }
        // 引擎的格子可能比 Java 的多（要凑成 9 的倍数），多出来的不管
        e.seen = java.util.Arrays.copyOf(now, HEAD + n * PER_SLOT);
        e.data = data;
    }

    /** beRead 给的句柄马上收下；和 e 上一次的一样的不查表。 */
    private static ItemData[] data(int[] now, Entry e) {
        return now == null ? null : ItemData.all(now, HEAD + PER_SLOT - 1, PER_SLOT, e == null ? null : e.data);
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

    private static final Set<String> FAILED = ConcurrentHashMap.newKeySet();

    /** 同一种方块的同一个方法只写一次。 */
    private static void failed(BlockState state, String method, Throwable t) {
        String block = Native.blockDef(Native.blockOf(Ids.id(state)))[0];
        if (FAILED.add(block + " " + method)) {
            Native.log(2, "方块实体 " + block + " 的 " + method + " 出错（同样的错以后不再写）：" + Errors.text(t));
        }
    }

    /** 下次碰到时格子全部从引擎重抄。 */
    void reread(BlockPos pos) {
        Entry e = this.cache.get(pos);
        if (e != null) {
            e.seen = null;
            e.data = null;
        }
    }

    /** BlockEntity.setChanged。Shift 点击时没有世界，留到下一次能写的时候。 */
    public static void changed(BlockEntity be) {
        Entry e = Side.now().blockEntities.cache.get(be.getBlockPos());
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
    void clear() {
        this.cache.values().forEach(e -> e.be.setRemoved());
        this.cache.clear();
        this.touched.clear();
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
