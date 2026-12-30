package rmc.bridge;

import java.util.HashMap;
import java.util.Map;
import java.util.Set;
import java.util.concurrent.CompletableFuture;
import java.util.concurrent.CompletionException;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.atomic.AtomicLong;
import java.util.function.Supplier;
import net.minecraft.core.BlockPos;
import net.minecraft.server.MinecraftServer;

/**
 * 模组自己的线程碰服务端的世界（openspec 变更 bridge-threading，design.md D4）：交给服务端线程在两刻之间办，等到办完。
 * 读方块一次拿一整个区段，存在这条线程手里，这一刻里不再等。
 */
public final class Far {
    private Far() {}

    /** 每条线程最多留几个区段，一个 16 KB。 */
    private static final int KEEP = 64;

    /** 模组改一次方块、打开一个世界加一：别的线程手里的区段作废。引擎自己改的不算，那些到下一刻才看得到。 */
    private static final AtomicLong EDITS = new AtomicLong();

    /** 一条线程手里的区段，是第 tick 刻、改到第 edits 次时的。 */
    private static final class Sections {
        final Map<Long, int[]> held = new HashMap<>();
        int tick = -1;
        long edits = -1;

        void refresh() {
            int now = MinecraftServer.INSTANCE.getTickCount();
            long changes = EDITS.get();
            if (now != this.tick || changes != this.edits) {
                this.held.clear();
                this.tick = now;
                this.edits = changes;
            }
        }
    }

    private static final ThreadLocal<Sections> MINE = ThreadLocal.withInitial(Sections::new);

    /**
     * 现在是不是要绕一道：开着世界，这条线程不是走刻的那条，也不在引擎的回调里。客户端线程也一样：它拿的是自己那把锁（D9）。
     * 只有它画生物的时候不行（照旧报错）：那时拿着生物的锁，等服务端线程会互相等住。
     */
    public static boolean away() {
        MinecraftServer server = MinecraftServer.INSTANCE;
        return !server.isSameThread() && server.getRunningThread() != null && !server.isStopped() && !Native.inside() && !sharing();
    }

    private static boolean sharing() {
        Side side = Side.now();
        return side.client() && side.sharing;
    }

    /** 服务端线程上改了方块，或者打开了世界。 */
    public static void changed() {
        EDITS.incrementAndGet();
    }

    // ---- 等服务端线程 ----

    /** 等着的一件，给 {@link Watch} 看。 */
    static final class Request {
        final Thread from = Thread.currentThread();
        final String what;
        final long since = System.nanoTime();
        final CompletableFuture<?> done;
        volatile boolean reported;

        Request(String what, CompletableFuture<?> done) {
            this.what = what;
            this.done = done;
        }
    }

    static final Set<Request> WAITING = ConcurrentHashMap.newKeySet();

    /** 交给服务端线程办，等到结果。世界关了的话抛 IllegalStateException。 */
    public static <T> T ask(String what, Supplier<T> job) {
        CompletableFuture<T> done = new CompletableFuture<>();
        Request r = new Request(what, done);
        WAITING.add(r);
        Watch.start();
        try {
            // 直接排队，不用 submit：世界正好关了时它会在这条线程上当场办
            MinecraftServer server = MinecraftServer.INSTANCE;
            server.schedule(server.wrapRunnable(() -> {
                try {
                    done.complete(job.get());
                } catch (Throwable t) {
                    done.completeExceptionally(t);
                }
            }));
            // 先登记再看：不是这里看见，就是 stopped() 看见
            if (server.isStopped()) {
                done.completeExceptionally(gone());
            }
            return done.join();
        } catch (CompletionException e) {
            if (e.getCause() instanceof RuntimeException cause) {
                throw cause;
            }
            if (e.getCause() instanceof Error cause) {
                throw cause;
            }
            throw e;
        } finally {
            WAITING.remove(r);
        }
    }

    private static IllegalStateException gone() {
        return new IllegalStateException("世界已经关了");
    }

    /** 世界关了，没有人再办：都放开。 */
    static void stopped() {
        WAITING.forEach(r -> r.done.completeExceptionally(gone()));
    }

    // ---- 方块 ----

    private static long key(int x, int y, int z) {
        return BlockPos.asLong(x >> 4, y >> 4, z >> 4);
    }

    private static int cell(int x, int y, int z) {
        return (y & 15) << 8 | (z & 15) << 4 | x & 15;
    }

    /** 方块状态的编号。 */
    public static int block(int x, int y, int z) {
        Sections mine = MINE.get();
        mine.refresh();
        int[] section = mine.held.get(key(x, y, z));
        if (section == null) {
            section = ask("getBlockState " + x + " " + y + " " + z, () -> Native.section(x >> 4, y >> 4, z >> 4));
            if (mine.held.size() >= KEEP) {
                mine.held.clear();
            }
            mine.held.put(key(x, y, z), section);
        }
        return section[cell(x, y, z)];
    }

    /** 换一格方块。自己手里的那一份只换这一格，不用重拿。 */
    public static boolean change(String what, BlockPos pos, Supplier<Boolean> job) {
        Sections mine = MINE.get();
        mine.refresh();
        int x = pos.getX();
        int y = pos.getY();
        int z = pos.getZ();
        long[] edits = new long[2];
        int[] now = new int[1];
        boolean done = ask(what + " " + x + " " + y + " " + z, () -> {
            edits[0] = EDITS.get();
            boolean ok = job.get();
            edits[1] = EDITS.get();
            now[0] = Native.getBlock(x, y, z);
            return ok;
        });
        // 从上次看到现在只有这一件改过，手里的才接着用；这期间过了一刻的话下次读时会重拿
        if (mine.edits == edits[0]) {
            mine.edits = edits[1];
            int[] section = mine.held.get(key(x, y, z));
            if (section != null) {
                section[cell(x, y, z)] = now[0];
            }
        }
        return done;
    }
}
