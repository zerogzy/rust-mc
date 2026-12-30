package rmctest.threads;

import com.mojang.blaze3d.systems.RenderSystem;
import java.util.Collections;
import java.util.IdentityHashMap;
import java.util.Set;
import net.minecraft.client.Minecraft;
import net.minecraft.network.RegistryFriendlyByteBuf;
import net.minecraft.network.codec.ByteBufCodecs;
import net.minecraft.network.codec.StreamCodec;
import net.minecraft.network.protocol.common.custom.CustomPacketPayload;
import net.minecraft.resources.Identifier;
import net.minecraft.server.MinecraftServer;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.Blocks;
import net.neoforged.bus.api.EventPriority;
import net.neoforged.bus.api.IEventBus;
import net.neoforged.fml.common.Mod;
import net.neoforged.fml.util.thread.EffectiveSide;
import net.neoforged.neoforge.client.network.event.RegisterClientPayloadHandlersEvent;
import net.neoforged.neoforge.common.NeoForge;
import net.neoforged.neoforge.event.entity.player.PlayerInteractEvent;
import net.neoforged.neoforge.event.tick.ServerTickEvent;
import net.neoforged.neoforge.network.event.RegisterPayloadHandlersEvent;
import org.apache.logging.log4j.LogManager;
import org.apache.logging.log4j.Logger;

/** 兼容桥线程的测试模组（openspec 变更 bridge-threading）。结果都用 {@link #say} 写进日志。 */
@Mod("rmc_test_threads")
public class ThreadsMod {
    private static final Logger LOG = LogManager.getLogger("rmc_test_threads");

    /** 引擎日志里是 "[rmc_test_threads] @@ ..."。 */
    static void say(String text) {
        LOG.warn("@@ " + text);
    }

    /** 发往客户端：0 叫客户端的处理器答一遍 {@link #who}，别的见 {@link Locks#client}。 */
    public record Ask(int n) implements CustomPacketPayload {
        static final CustomPacketPayload.Type<Ask> TYPE = new CustomPacketPayload.Type<>(Identifier.fromNamespaceAndPath("rmc_test_threads", "ask"));
        static final StreamCodec<RegistryFriendlyByteBuf, Ask> CODEC = StreamCodec.composite(ByteBufCodecs.VAR_INT, Ask::n, Ask::new);

        @Override
        public CustomPacketPayload.Type<Ask> type() {
            return TYPE;
        }
    }

    public ThreadsMod(IEventBus modBus) {
        Worlds.register(modBus);
        modBus.addListener((RegisterPayloadHandlersEvent e) -> e.registrar("1").playToClient(Ask.TYPE, Ask.CODEC));
        modBus.addListener((RegisterClientPayloadHandlersEvent e) -> e.register(Ask.TYPE, (p, context) -> {
            if (p.n() == 0) {
                who("client");
            } else {
                Locks.client(p.n(), context.player());
            }
        }));
        IEventBus bus = NeoForge.EVENT_BUS;
        bus.addListener(ThreadsMod::click);
        bus.addListener(ThreadsMod::tick);
        bus.addListener(ThreadsMod::late);
        // 登记的先后和优先级反着来
        bus.addListener(EventPriority.LOWEST, (ServerTickEvent.Post e) -> order += " LOWEST");
        bus.addListener(EventPriority.HIGHEST, (ServerTickEvent.Post e) -> order = "HIGHEST");
    }

    /** 这一刻的 ServerTickEvent.Post 先后轮到了谁。 */
    private static String order = "";

    /** 右键金块：在监听里和自己开的线程里各答一遍；右键钻石块：说见过几条走刻的线程。 */
    private static void click(PlayerInteractEvent.RightClickBlock e) {
        Block b = e.getLevel().getBlockState(e.getPos()).getBlock();
        if (b == Blocks.GOLD_BLOCK) {
            who("server");
            Thread t = new Thread(() -> who("own"), "rmc-test-own");
            t.start();
            join(t);
        } else if (b == Blocks.DIAMOND_BLOCK) {
            sayTicks();
        } else if (b == Blocks.GRAVEL) {
            say("order " + order);
        } else if (!e.getLevel().isClientSide()) {
            Locks.click(b, e.getPos(), e.getEntity());
            Tasks.click(b, e.getPos(), e.getEntity());
            Worlds.click(b, e.getLevel(), e.getPos());
        }
    }

    static void join(Thread t) {
        try {
            t.join(5000);
        } catch (InterruptedException e) {
            throw new IllegalStateException(e);
        }
    }

    /**
     * "who <谁> server=<服务端 isSameThread> running=<getRunningThread 是不是自己> client=<客户端 isSameThread>
     * render=<isOnRenderThread> assert=<assertOnRenderThread 抛了什么> <EffectiveSide> <线程名>"。
     */
    private static void who(String what) {
        MinecraftServer server = ServerLevel.INSTANCE.getServer();
        String thrown = "ok";
        try {
            RenderSystem.assertOnRenderThread();
        } catch (IllegalStateException e) {
            thrown = e.getClass().getSimpleName();
        }
        say("who " + what + " server=" + server.isSameThread() + " running=" + (server.getRunningThread() == Thread.currentThread())
                + " client=" + Minecraft.getInstance().isSameThread() + " render=" + RenderSystem.isOnRenderThread()
                + " assert=" + thrown + " " + EffectiveSide.get() + " " + Thread.currentThread().getName());
    }

    // ---- 走刻的线程 ----

    private static final Set<Thread> SEEN = Collections.newSetFromMap(new IdentityHashMap<>());
    private static int ticks;
    private static int lateTicks;

    private static void tick(ServerTickEvent.Post e) {
        SEEN.add(Thread.currentThread());
        ticks++;
        order += " NORMAL";
    }

    /** 第 50 刻起才记的另一个监听。 */
    private static void late(ServerTickEvent.Post e) {
        if (ticks >= 50) {
            SEEN.add(Thread.currentThread());
            lateTicks++;
        }
    }

    /** "ticks <几刻> late <第二个监听记了几刻> threads <见过几条> running=<是不是 getRunningThread>"，说完从头数。 */
    private static void sayTicks() {
        Thread running = ServerLevel.INSTANCE.getServer().getRunningThread();
        say("ticks " + ticks + " late " + lateTicks + " threads " + SEEN.size() + " running=" + SEEN.contains(running));
        SEEN.clear();
        ticks = 0;
        lateTicks = 0;
    }
}
