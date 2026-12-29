package rmctest.threads;

import java.util.Set;
import java.util.TreeSet;
import java.util.concurrent.CompletableFuture;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.CountDownLatch;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.atomic.AtomicInteger;
import java.util.concurrent.locks.LockSupport;
import net.minecraft.core.BlockPos;
import net.minecraft.core.registries.Registries;
import net.minecraft.util.Util;
import net.minecraft.world.InteractionResult;
import net.minecraft.world.entity.player.Player;
import net.minecraft.world.level.Level;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.Blocks;
import net.minecraft.world.level.block.EntityBlock;
import net.minecraft.world.level.block.entity.BlockEntity;
import net.minecraft.world.level.block.entity.BlockEntityType;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.phys.BlockHitResult;
import net.neoforged.bus.api.IEventBus;
import net.neoforged.neoforge.registries.DeferredBlock;
import net.neoforged.neoforge.registries.DeferredHolder;
import net.neoforged.neoforge.registries.DeferredRegister;

/** 别的线程碰世界、后台线程池的那几个场景，一个场景一种方块，右键它就做（在 RightClickBlock 的监听里）。 */
final class Worlds {
    private Worlds() {}

    private static final DeferredRegister.Blocks BLOCKS = DeferredRegister.createBlocks("rmc_test_threads");
    private static final DeferredRegister<BlockEntityType<?>> BLOCK_ENTITIES = DeferredRegister.create(Registries.BLOCK_ENTITY_TYPE, "rmc_test_threads");

    private static final DeferredBlock<Block> READ = BLOCKS.registerBlock("read", Block::new);
    private static final DeferredBlock<Block> CHURN = BLOCKS.registerBlock("churn", Block::new);
    private static final DeferredBlock<Block> ORE = BLOCKS.registerBlock("ore", Block::new);
    private static final DeferredBlock<Block> STUCK = BLOCKS.registerBlock("stuck", Block::new);
    private static final DeferredBlock<Block> FILL = BLOCKS.registerBlock("fill", Block::new);
    private static final DeferredBlock<Block> KEEP = BLOCKS.registerBlock("keep", Block::new);
    private static final DeferredBlock<Block> POOL = BLOCKS.registerBlock("pool", Block::new);
    private static final DeferredBlock<ShelfBlock> SHELF = BLOCKS.registerBlock("shelf", ShelfBlock::new);
    private static final DeferredHolder<BlockEntityType<?>, BlockEntityType<Shelf>> SHELF_BE =
            BLOCK_ENTITIES.register("shelf", () -> new BlockEntityType<>(Shelf::new, Set.of(SHELF.get())));

    static void register(IEventBus modBus) {
        BLOCKS.register(modBus);
        BLOCK_ENTITIES.register(modBus);
    }

    static void click(Block b, Level level, BlockPos pos) {
        if (b == READ.get()) {
            read(level, pos.above());
        } else if (b == CHURN.get()) {
            churn(level, pos);
        } else if (b == ORE.get()) {
            ore(level, pos.offset(16, 0, 16));
        } else if (b == STUCK.get()) {
            stuck(level, pos);
        } else if (b == POOL.get()) {
            pool();
        } else if (b == FILL.get()) {
            fill();
        } else if (b == KEEP.get()) {
            BlockPos above = pos.above();
            LASTING.execute(() -> {
                String got;
                try {
                    got = "" + level.getBlockState(above).is(Blocks.GOLD_BLOCK);
                } catch (IllegalStateException e) {
                    got = e.getMessage();
                }
                ThreadsMod.say("keep " + got);
            });
        }
    }

    /** 换了世界还是同一条线程，KEEP 用它读上面那格是不是金块："keep true"；抛了 IllegalStateException 说它的信息。 */
    private static final ExecutorService LASTING = Executors.newSingleThreadExecutor(task -> {
        Thread t = new Thread(task, "rmc-test-lasting");
        t.setDaemon(true);
        return t;
    });

    /** 后台线程池里读 pos 是不是金块："read true"。 */
    private static void read(Level level, BlockPos pos) {
        CompletableFuture.supplyAsync(() -> level.getBlockState(pos).is(Blocks.GOLD_BLOCK), Util.backgroundExecutor())
                .whenComplete((gold, e) -> ThreadsMod.say("read " + (e == null ? gold : e)));
    }

    /**
     * 4 条线程，各在 pos 东边隔 4 格的一列上从下往上放石头、读、放空气、读，各 250 次；全做完时最后一条说
     * "churn <做了几次> <读错几次> <抛了几个异常>"。
     */
    private static void churn(Level level, BlockPos pos) {
        AtomicInteger left = new AtomicInteger(4);
        AtomicInteger did = new AtomicInteger();
        AtomicInteger wrong = new AtomicInteger();
        AtomicInteger thrown = new AtomicInteger();
        for (int k = 0; k < 4; k++) {
            int column = 4 + k * 4;
            new Thread(() -> {
                try {
                    for (int i = 0; i < 250; i++) {
                        BlockPos at = pos.offset(column, 1 + i % 10, 0);
                        level.setBlockAndUpdate(at, Blocks.STONE.defaultBlockState());
                        if (!level.getBlockState(at).is(Blocks.STONE)) {
                            wrong.incrementAndGet();
                        }
                        level.setBlockAndUpdate(at, Blocks.AIR.defaultBlockState());
                        if (!level.getBlockState(at).isAir()) {
                            wrong.incrementAndGet();
                        }
                        did.incrementAndGet();
                    }
                } catch (RuntimeException e) {
                    thrown.incrementAndGet();
                }
                if (left.decrementAndGet() == 0) {
                    ThreadsMod.say("churn " + did + " " + wrong + " " + thrown);
                }
            }, "rmc-test-churn-" + k).start();
        }
    }

    /** 自己的线程从 from 起读 64×64×64 格，数金块："ore 100"。 */
    private static void ore(Level level, BlockPos from) {
        new Thread(() -> {
            int found = 0;
            for (int i = 0; i < 64 * 64 * 64; i++) {
                if (level.getBlockState(from.offset(i & 63, i >> 12, i >> 6 & 63)).is(Blocks.GOLD_BLOCK)) {
                    found++;
                }
            }
            ThreadsMod.say("ore " + found);
        }, "rmc-test-own").start();
    }

    /** 监听里等后台线程读一格，8 秒："stuck TimeoutException"。 */
    private static void stuck(Level level, BlockPos pos) {
        CompletableFuture<BlockState> f = CompletableFuture.supplyAsync(() -> level.getBlockState(pos), Util.backgroundExecutor());
        String got;
        try {
            got = "" + f.get(8, TimeUnit.SECONDS).getBlock();
        } catch (Exception e) {
            got = e.getClass().getSimpleName();
        }
        ThreadsMod.say("stuck " + got);
        f.thenAccept(s -> ThreadsMod.say("later " + s.is(STUCK.get())));
    }

    /**
     * 往 backgroundExecutor 交 4N 个各睡 100 毫秒的、往 ioPool 交一个，都做完说
     * "pool <没超过 max(N-1, 1) 条> <名字和守护线程不对的>"，都对时后一个是 []。
     */
    private static void pool() {
        int n = Runtime.getRuntime().availableProcessors();
        Set<Thread> seen = ConcurrentHashMap.newKeySet();
        Set<String> bad = ConcurrentHashMap.newKeySet();
        CompletableFuture<?>[] all = new CompletableFuture<?>[4 * n + 1];
        for (int i = 0; i < 4 * n; i++) {
            all[i] = CompletableFuture.runAsync(() -> {
                seen.add(Thread.currentThread());
                check("Worker-Main-", bad);
                try {
                    Thread.sleep(100);
                } catch (InterruptedException e) {
                    throw new IllegalStateException(e);
                }
            }, Util.backgroundExecutor());
        }
        all[4 * n] = CompletableFuture.runAsync(() -> check("IO-Worker-", bad), Util.ioPool());
        CompletableFuture.allOf(all).whenComplete((v, e) ->
                ThreadsMod.say("pool " + (seen.size() <= Math.max(n - 1, 1)) + " " + new TreeSet<>(bad) + (e == null ? "" : " " + e)));
    }

    /** 用不返回的任务占满 backgroundExecutor，每条线程都占住了说 "full"。 */
    private static void fill() {
        int threads = Math.max(Runtime.getRuntime().availableProcessors() - 1, 1);
        CountDownLatch taken = new CountDownLatch(threads);
        for (int i = 0; i < 4 * threads; i++) {
            Util.backgroundExecutor().execute(() -> {
                taken.countDown();
                while (true) {
                    LockSupport.park();
                }
            });
        }
        try {
            ThreadsMod.say(taken.await(30, TimeUnit.SECONDS) ? "full" : "没有占满，还差 " + taken.getCount());
        } catch (InterruptedException e) {
            throw new IllegalStateException(e);
        }
    }

    private static void check(String prefix, Set<String> bad) {
        Thread t = Thread.currentThread();
        if (!t.getName().matches(prefix + "\\d+") || !t.isDaemon()) {
            bad.add(t.getName() + " daemon=" + t.isDaemon());
        }
    }

    static class Shelf extends BlockEntity {
        Shelf(BlockPos pos, BlockState state) {
            super(SHELF_BE.get(), pos, state);
        }
    }

    /** 右键：这个回调和自己的线程先后各问一次方块实体，"shelf own=null here=Shelf"。 */
    static class ShelfBlock extends Block implements EntityBlock {
        ShelfBlock(Properties p) {
            super(p);
        }

        @Override
        public BlockEntity newBlockEntity(BlockPos pos, BlockState state) {
            return new Shelf(pos, state);
        }

        @Override
        protected InteractionResult useWithoutItem(BlockState state, Level level, BlockPos pos, Player player, BlockHitResult hit) {
            // 这边先问：桥手里已经有这个方块实体了，别的线程还是要得到 null
            BlockEntity here = level.getBlockEntity(pos);
            String[] own = {"没有答"};
            Thread t = new Thread(() -> own[0] = "" + level.getBlockEntity(pos), "rmc-test-own");
            t.start();
            ThreadsMod.join(t);
            ThreadsMod.say("shelf own=" + own[0] + " here=" + (here == null ? null : here.getClass().getSimpleName()));
            return InteractionResult.SUCCESS;
        }
    }
}
