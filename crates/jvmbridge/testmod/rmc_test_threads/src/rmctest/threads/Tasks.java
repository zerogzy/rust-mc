package rmctest.threads;

import java.util.ArrayList;
import java.util.List;
import java.util.concurrent.RejectedExecutionException;
import java.util.stream.IntStream;
import net.minecraft.client.Minecraft;
import net.minecraft.core.BlockPos;
import net.minecraft.server.MinecraftServer;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.world.effect.MobEffectInstance;
import net.minecraft.world.effect.MobEffects;
import net.minecraft.world.entity.player.Player;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.Blocks;

/** 任务队列的那几个场景，一种原版方块一个，右键它就做。 */
final class Tasks {
    private Tasks() {}

    static void click(Block b, BlockPos pos, Player player) {
        MinecraftServer server = ServerLevel.INSTANCE.getServer();
        if (b == Blocks.IRON_BLOCK) {
            order(server);
        } else if (b == Blocks.EMERALD_BLOCK) {
            hundred(server);
        } else if (b == Blocks.BRICKS) {
            fails(server);
        } else if (b == Blocks.GRANITE) {
            stone(server, pos.above(), player);
        } else if (b == Blocks.REDSTONE_BLOCK) {
            late(server);
        } else if (b == Blocks.DIORITE) {
            stopped(server);
        } else if (b == Blocks.OAK_PLANKS) {
            client();
        } else if (b == Blocks.ANDESITE) {
            noClient();
        } else if (b == Blocks.SAND) {
            swallowed(server);
        } else if (b == Blocks.GLASS) {
            ThreadsMod.say("time " + server.overworld().getGameTime());
        }
    }

    /** 交一个抛异常的，不看结果；再按 26.3 的 TaskScheduler 交一个，说 "scheduled <结果>"。 */
    private static void swallowed(MinecraftServer server) {
        own(() -> {
            server.submit((Runnable) () -> {
                throw new IllegalStateException("rmc-test-swallowed");
            });
            server.<String>scheduleWithResult(f -> f.complete("ok")).thenAccept(r -> ThreadsMod.say("scheduled " + r));
        });
    }

    /** 在自己的线程上做，做完才返回。 */
    private static void own(Runnable what) {
        Thread t = new Thread(what, "rmc-test-own");
        t.start();
        ThreadsMod.join(t);
    }

    /** 当场和排队：a、a2、after，以后才是 b。 */
    private static void order(MinecraftServer server) {
        server.execute(() -> {
            ThreadsMod.say("a");
            server.execute(() -> ThreadsMod.say("b"));
            ThreadsMod.say("a2");
        });
        ThreadsMod.say("after");
    }

    /** 别的线程交 100 个，最后一个说："hundred <在服务端线程上的有几个> <是不是正好 0 到 99>"。 */
    private static void hundred(MinecraftServer server) {
        List<Integer> got = new ArrayList<>();
        int[] here = {0};
        own(() -> {
            for (int i = 0; i < 100; i++) {
                int n = i;
                server.execute(() -> {
                    got.add(n);
                    here[0] += server.isSameThread() ? 1 : 0;
                });
            }
            server.execute(() -> ThreadsMod.say("hundred " + here[0] + " " + got.equals(IntStream.range(0, 100).boxed().toList())));
        });
        ThreadsMod.say("handed " + got.size());
    }

    /** 前一个抛异常，后一个说 next。 */
    private static void fails(MinecraftServer server) {
        own(() -> {
            server.execute(() -> {
                throw new IllegalStateException("rmc-test-boom");
            });
            server.execute(() -> ThreadsMod.say("next"));
        });
    }

    /** 任务里在 pos 放石头，马上读："stone <放之前> <放之后>"，再给点的人加速度。 */
    private static void stone(MinecraftServer server, BlockPos pos, Player player) {
        own(() -> server.execute(() -> {
            ServerLevel level = server.overworld();
            boolean before = level.getBlockState(pos).is(Blocks.STONE);
            level.setBlockAndUpdate(pos, Blocks.STONE.defaultBlockState());
            ThreadsMod.say("stone " + before + " " + level.getBlockState(pos).is(Blocks.STONE));
            player.addEffect(new MobEffectInstance(MobEffects.SPEED, 200, 0));
        }));
    }

    /** 说排进来以后过了几刻才办："late <几刻>"。 */
    private static void late(MinecraftServer server) {
        int then = server.getTickCount();
        own(() -> server.execute(() -> ThreadsMod.say("late " + (server.getTickCount() - then))));
    }

    /** 自己的线程等到服务器停了再交："stopped <是不是当场在这条线程上执行的> <executeIfPossible 抛了什么>"。 */
    private static void stopped(MinecraftServer server) {
        new Thread(() -> {
            long end = System.nanoTime() + 20_000_000_000L;
            while (!server.isStopped() && System.nanoTime() < end) {
                Thread.onSpinWait();
            }
            Thread[] ran = {null};
            server.execute(() -> ran[0] = Thread.currentThread());
            String thrown = "ok";
            try {
                server.executeIfPossible(() -> ThreadsMod.say("不该执行"));
            } catch (RejectedExecutionException e) {
                thrown = e.getClass().getSimpleName();
            }
            ThreadsMod.say("stopped " + (ran[0] == Thread.currentThread()) + " " + thrown);
        }, "rmc-test-own").start();
    }

    /** 交三个给客户端："client <第几个> <在不在客户端线程上>"，交完说 handed。 */
    private static void client() {
        for (int i = 1; i <= 3; i++) {
            int n = i;
            Minecraft.getInstance().execute(() -> ThreadsMod.say("client " + n + " " + Minecraft.getInstance().isSameThread()));
        }
        ThreadsMod.say("handed");
    }

    /** 专用服务器上没有 Minecraft。 */
    private static void noClient() {
        try {
            Minecraft.getInstance();
            ThreadsMod.say("minecraft ok");
        } catch (NoClassDefFoundError e) {
            ThreadsMod.say("minecraft " + e.getClass().getSimpleName());
        }
    }
}
