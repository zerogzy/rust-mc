package rmctest.threads;

import java.util.concurrent.CompletionException;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.atomic.AtomicInteger;
import net.minecraft.client.Minecraft;
import net.minecraft.core.BlockPos;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.world.entity.player.Player;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.Blocks;

/** 两条线程同时在模组里（compat-bridge-threads / 两条线程不互相挡）。右键的方块、发往客户端的数各说做什么。 */
final class Locks {
    private Locks() {}

    /** 最近一次右键的，客户端来读它上面那一格。 */
    private static volatile BlockPos clicked = BlockPos.ZERO;
    private static volatile Player serverPlayer;
    /** 两边各做了几次 {@link #steady}。 */
    private static final AtomicInteger SERVER = new AtomicInteger();
    private static final AtomicInteger CLIENT = new AtomicInteger();

    /** 服务端的监听。 */
    static void click(Block b, BlockPos pos, Player player) {
        clicked = pos.immutable();
        if (b == Blocks.PUMPKIN) {
            sleep("server");
        } else if (b == Blocks.MELON) {
            waitForClient();
        } else if (b == Blocks.HAY_BLOCK) {
            serverPlayer = player;
            steady("server", player);
            SERVER.incrementAndGet();
        } else if (b == Blocks.TERRACOTTA) {
            ThreadsMod.say("steady " + (SERVER.getAndSet(0) >= 100) + " " + (CLIENT.getAndSet(0) >= 100));
        }
    }

    /** 客户端的处理器。 */
    static void client(int what, Player player) {
        switch (what) {
            case 1 -> ThreadsMod.say("quick");
            case 2 -> sleep("client");
            case 3 -> {
                if (player == serverPlayer) {
                    ThreadsMod.say("mixed client has the server's player");
                }
                steady("client", player);
                CLIENT.incrementAndGet();
            }
            case 4 -> ThreadsMod.say("above " + ServerLevel.INSTANCE.getBlockState(clicked.above()).is(Blocks.GOLD_BLOCK));
            default -> throw new IllegalArgumentException("ask " + what);
        }
    }

    private static void sleep(String who) {
        ThreadsMod.say(who + " asleep");
        try {
            Thread.sleep(500);
        } catch (InterruptedException e) {
            throw new IllegalStateException(e);
        }
        ThreadsMod.say(who + " awake");
    }

    /** 等客户端的任务；10 秒还没有就不等了，不然测试停不下来。 */
    private static void waitForClient() {
        Minecraft minecraft = Minecraft.getInstance();
        try {
            ThreadsMod.say("got " + minecraft.submit(() -> "client " + minecraft.isSameThread()).orTimeout(10, TimeUnit.SECONDS).join());
        } catch (CompletionException e) {
            ThreadsMod.say("gave up " + e.getCause().getClass().getSimpleName());
        }
    }

    /** 改自己这边的玩家，让一让别的线程，应还是自己改的那样。对不上时说一句 "mixed …"。 */
    private static void steady(String who, Player player) {
        float mine = who.equals("server") ? 11.0F : 22.0F;
        for (int i = 0; i < 20; i++) {
            player.setYRot(mine);
            Thread.yield();
            if (player.getYRot() != mine) {
                ThreadsMod.say("mixed " + who + " rotation " + player.getYRot());
            }
            if (player.containerMenu != player.inventoryMenu) {
                ThreadsMod.say("mixed " + who + " menu");
            }
        }
    }
}
