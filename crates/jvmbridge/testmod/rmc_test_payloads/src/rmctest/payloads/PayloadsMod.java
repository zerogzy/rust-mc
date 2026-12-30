package rmctest.payloads;

import java.util.concurrent.RejectedExecutionException;
import java.util.concurrent.locks.LockSupport;
import java.util.function.BooleanSupplier;
import net.minecraft.client.Minecraft;
import net.minecraft.core.BlockPos;
import net.minecraft.network.RegistryFriendlyByteBuf;
import net.minecraft.network.codec.ByteBufCodecs;
import net.minecraft.network.codec.StreamCodec;
import net.minecraft.network.protocol.common.custom.CustomPacketPayload;
import net.minecraft.resources.Identifier;
import net.minecraft.server.MinecraftServer;
import net.minecraft.server.level.ServerPlayer;
import net.minecraft.world.entity.player.Player;
import net.minecraft.world.level.Level;
import net.minecraft.world.level.block.Blocks;
import net.neoforged.bus.api.EventPriority;
import net.neoforged.bus.api.IEventBus;
import net.neoforged.fml.common.Mod;
import net.neoforged.fml.event.lifecycle.FMLCommonSetupEvent;
import net.neoforged.fml.util.thread.EffectiveSide;
import net.neoforged.neoforge.client.network.ClientPacketDistributor;
import net.neoforged.neoforge.client.network.event.RegisterClientPayloadHandlersEvent;
import net.neoforged.neoforge.common.NeoForge;
import net.neoforged.neoforge.event.entity.player.PlayerInteractEvent;
import net.neoforged.neoforge.network.PacketDistributor;
import net.neoforged.neoforge.network.event.RegisterPayloadHandlersEvent;
import net.neoforged.neoforge.network.handling.IPayloadContext;
import net.neoforged.neoforge.network.registration.HandlerThread;
import net.neoforged.neoforge.network.registration.PayloadRegistrar;
import org.apache.logging.log4j.LogManager;
import org.apache.logging.log4j.Logger;

/** 兼容桥网络包的测试模组。处理器收到的、登记错时的异常都用 {@link #say} 写进日志，编解码的在 {@link Codecs}。 */
@Mod("rmc_test_payloads")
public class PayloadsMod {
    private static final Logger LOG = LogManager.getLogger("rmc_test_payloads");

    /** 引擎日志里是 "[rmc_test_payloads] @@ ..."。 */
    static void say(String text) {
        LOG.warn("@@ " + text);
    }

    // ---- 包 ----

    private static <T extends CustomPacketPayload> CustomPacketPayload.Type<T> type(String namespace, String path) {
        return new CustomPacketPayload.Type<>(Identifier.fromNamespaceAndPath(namespace, path));
    }

    /** 发往服务端。 */
    public record Ping(int n, String text, BlockPos pos) implements CustomPacketPayload {
        static final CustomPacketPayload.Type<Ping> TYPE = PayloadsMod.type("rmc_test_payloads", "ping");
        static final StreamCodec<RegistryFriendlyByteBuf, Ping> CODEC = StreamCodec.composite(
                ByteBufCodecs.VAR_INT, Ping::n, ByteBufCodecs.STRING_UTF8, Ping::text, BlockPos.STREAM_CODEC, Ping::pos, Ping::new);

        @Override
        public CustomPacketPayload.Type<Ping> type() {
            return TYPE;
        }
    }

    /** 发往客户端，可选的。 */
    public record Pong(int n) implements CustomPacketPayload {
        static final CustomPacketPayload.Type<Pong> TYPE = PayloadsMod.type("rmc_test_payloads", "pong");
        static final StreamCodec<RegistryFriendlyByteBuf, Pong> CODEC = StreamCodec.composite(ByteBufCodecs.VAR_INT, Pong::n, Pong::new);

        @Override
        public CustomPacketPayload.Type<Pong> type() {
            return TYPE;
        }
    }

    /** 两个方向，不用自己的命名空间。 */
    public record Both(int n) implements CustomPacketPayload {
        static final CustomPacketPayload.Type<Both> TYPE = PayloadsMod.type("other_space", "both");
        static final StreamCodec<RegistryFriendlyByteBuf, Both> CODEC = StreamCodec.composite(ByteBufCodecs.VAR_INT, Both::n, Both::new);

        @Override
        public CustomPacketPayload.Type<Both> type() {
            return TYPE;
        }
    }

    /** 发往服务端，内容是 1 时处理器抛异常。 */
    public record Boom(int n) implements CustomPacketPayload {
        static final CustomPacketPayload.Type<Boom> TYPE = PayloadsMod.type("rmc_test_payloads", "boom");
        static final StreamCodec<RegistryFriendlyByteBuf, Boom> CODEC = StreamCodec.composite(ByteBufCodecs.VAR_INT, Boom::n, Boom::new);

        @Override
        public CustomPacketPayload.Type<Boom> type() {
            return TYPE;
        }
    }

    /** 两个方向，处理器都登记在网络线程上，见 {@link #wireAtServer}、{@link #wireAtClient}。 */
    public record Wire(int n, BlockPos pos) implements CustomPacketPayload {
        static final CustomPacketPayload.Type<Wire> TYPE = PayloadsMod.type("rmc_test_payloads", "wire");
        static final StreamCodec<RegistryFriendlyByteBuf, Wire> CODEC =
                StreamCodec.composite(ByteBufCodecs.VAR_INT, Wire::n, BlockPos.STREAM_CODEC, Wire::pos, Wire::new);

        @Override
        public CustomPacketPayload.Type<Wire> type() {
            return TYPE;
        }
    }

    /** 发往服务端，处理器登记在主线程上：说 "main <是不是服务端线程>"。 */
    public record Main(int n) implements CustomPacketPayload {
        static final CustomPacketPayload.Type<Main> TYPE = PayloadsMod.type("rmc_test_payloads", "main");
        static final StreamCodec<RegistryFriendlyByteBuf, Main> CODEC = StreamCodec.composite(ByteBufCodecs.VAR_INT, Main::n, Main::new);

        @Override
        public CustomPacketPayload.Type<Main> type() {
            return TYPE;
        }
    }

    /**
     * 发往客户端，处理器在 RegisterClientPayloadHandlersEvent 里登记在网络线程上：说 "echo <是不是客户端线程> <线程名>"。
     * 32：再等世界关了说 "left"，等下一次的世界开了回一条 Wire 7，说 "replied"。
     */
    public record Echo(int n) implements CustomPacketPayload {
        static final CustomPacketPayload.Type<Echo> TYPE = PayloadsMod.type("rmc_test_payloads", "echo");
        static final StreamCodec<RegistryFriendlyByteBuf, Echo> CODEC = StreamCodec.composite(ByteBufCodecs.VAR_INT, Echo::n, Echo::new);

        @Override
        public CustomPacketPayload.Type<Echo> type() {
            return TYPE;
        }
    }

    /** 最多等 10 秒。 */
    private static void until(BooleanSupplier what) {
        long end = System.nanoTime() + 10_000_000_000L;
        while (!what.getAsBoolean() && System.nanoTime() < end) {
            LockSupport.parkNanos(1_000_000L);
        }
    }

    private static boolean onServer() {
        return MinecraftServer.INSTANCE.isSameThread();
    }

    /**
     * 1～3：说 "wire <数> <是不是服务端线程> <EffectiveSide> <线程名>"，睡 200 毫秒，3 睡完再说 "wire end"。
     * 10：交任务放石头，任务说 "task <是不是服务端线程>"，做完说 "done"；再把 Main 交给它自己的处理器，最后回一条 20 和一条 Echo。
     * 11：交一个抛异常的任务。30：等世界关了说 "gone"，等下一次的世界开了再交任务，说 "late <交的时候抛了什么>"。
     * 40：把没登记过的包交给处理器，说 "still here"；等玩家重生，说 "again <换没换新的对象>"。
     */
    private static void wireAtServer(Wire p, IPayloadContext context) {
        say("wire " + p.n() + " " + onServer() + " " + EffectiveSide.get() + " " + Thread.currentThread().getName());
        if (p.n() == 30) {
            until(MinecraftServer.INSTANCE::isStopped);
            say("gone");
            until(() -> !MinecraftServer.INSTANCE.isStopped());
            context.reply(new Echo(31));
            try {
                context.enqueueWork(() -> say("不该执行"));
                say("late ok");
            } catch (RejectedExecutionException e) {
                say("late " + e.getClass().getSimpleName());
            }
        } else if (p.n() == 40) {
            CustomPacketPayload.Type<CustomPacketPayload> nobody = type("rmc_test_payloads", "nobody");
            context.handle(() -> nobody);
            say("still here");
            Player before = context.player();
            until(() -> context.player() != before);
            say("again " + (context.player() != before));
        } else if (p.n() == 50) {
            // 启动以后才登记，桥会写一条带模组名字的警告
            NeoForge.EVENT_BUS.addListener(EventPriority.LOWEST, (PlayerInteractEvent.RightClickItem e) -> {});
            context.enqueueWork(() -> {
                NeoForge.EVENT_BUS.addListener(EventPriority.HIGHEST, (PlayerInteractEvent.RightClickItem e) -> {});
                say("listening");
            });
        } else if (p.n() == 11) {
            context.enqueueWork((Runnable) () -> {
                throw new IllegalStateException("late");
            });
        } else if (p.n() == 10) {
            context.enqueueWork(() -> {
                say("task " + onServer());
                context.player().level().setBlockAndUpdate(p.pos(), Blocks.STONE.defaultBlockState());
            }).thenRun(() -> say("done"));
            context.handle(new Main(1));
            context.reply(new Wire(20, p.pos()));
            context.reply(new Echo(21));
        } else {
            LockSupport.parkNanos(200_000_000L);
            if (p.n() == 3) {
                say("wire end");
            }
        }
    }

    /** 说 "wire client <是不是客户端线程> <EffectiveSide> <线程名>"，交的任务说 "client task <是不是客户端线程>"。 */
    private static void wireAtClient(Wire p, IPayloadContext context) {
        say("wire client " + Minecraft.getInstance().isSameThread() + " " + EffectiveSide.get() + " " + Thread.currentThread().getName());
        context.enqueueWork(() -> say("client task " + Minecraft.getInstance().isSameThread()));
    }

    // ---- 登记 ----

    public PayloadsMod(IEventBus modBus) {
        modBus.addListener(PayloadsMod::register);
        // pong 的客户端处理器在这里登记，登记时包已经在了
        modBus.addListener((RegisterClientPayloadHandlersEvent e) -> {
            say("stage client");
            lateClient = e;
            e.register(Pong.TYPE, (p, context) -> say("pong " + p.n() + " " + context.flow()));
            e.register(Echo.TYPE, HandlerThread.NETWORK, (p, context) -> {
                say("echo " + Minecraft.getInstance().isSameThread() + " " + Thread.currentThread().getName());
                if (p.n() == 32) {
                    until(MinecraftServer.INSTANCE::isStopped);
                    say("left");
                    until(() -> !MinecraftServer.INSTANCE.isStopped());
                    context.reply(new Wire(7, new BlockPos(0, 64, 0)));
                    say("replied");
                }
            });
        });
        modBus.addListener((FMLCommonSetupEvent e) -> Codecs.run());

        IEventBus bus = NeoForge.EVENT_BUS;
        // 左键绿宝石块：客户端发 ping（位置是上面一格）和 both；左键铁块：发两条 boom
        bus.addListener((PlayerInteractEvent.LeftClickBlock e) -> {
            if (e.getLevel().getBlockState(e.getPos()).is(Blocks.EMERALD_BLOCK)) {
                ClientPacketDistributor.sendToServer(new Ping(300, "你好，世界", e.getPos().above()), new Both(8));
            } else if (e.getLevel().getBlockState(e.getPos()).is(Blocks.IRON_BLOCK)) {
                ClientPacketDistributor.sendToServer(new Boom(1));
                ClientPacketDistributor.sendToServer(new Boom(2));
            }
        });
        // 右键金块：发给点的人
        bus.addListener((PlayerInteractEvent.RightClickBlock e) -> {
            if (e.getLevel().getBlockState(e.getPos()).is(Blocks.GOLD_BLOCK) && e.getEntity() instanceof ServerPlayer player) {
                PacketDistributor.sendToPlayer(player, new Pong(7));
            }
        });
        // 右键石头：连发三个 wire；右键泥土：发 10（位置是上面一格）和 11
        bus.addListener((PlayerInteractEvent.RightClickBlock e) -> {
            BlockPos above = e.getPos().above();
            if (e.getLevel().getBlockState(e.getPos()).is(Blocks.STONE)) {
                ClientPacketDistributor.sendToServer(new Wire(1, above), new Wire(2, above), new Wire(3, above));
            } else if (e.getLevel().getBlockState(e.getPos()).is(Blocks.DIRT)) {
                ClientPacketDistributor.sendToServer(new Wire(10, above), new Wire(11, above));
            } else if (e.getLevel().getBlockState(e.getPos()).is(Blocks.SAND)) {
                ClientPacketDistributor.sendToServer(new Wire(30, above), new Wire(31, above));
            } else if (e.getLevel().getBlockState(e.getPos()).is(Blocks.GRAVEL)) {
                ClientPacketDistributor.sendToServer(new Wire(40, above));
            } else if (e.getLevel().getBlockState(e.getPos()).is(Blocks.OAK_PLANKS)) {
                ClientPacketDistributor.sendToServer(new Wire(50, above));
            } else if (e.getLevel().getBlockState(e.getPos()).is(Blocks.GLASS)) {
                tooLate(() -> late.playToServer(PayloadsMod.<Boom>type("rmc_test_payloads", "late"), Boom.CODEC, (p, context) -> say("bad handler")));
                tooLate(() -> lateClient.register(Pong.TYPE, (p, context) -> say("bad handler")));
            }
        });
    }

    /** 登记的阶段过了还拿着的。 */
    private static PayloadRegistrar late;
    private static RegisterClientPayloadHandlersEvent lateClient;

    /** "too late <异常> <是不是说阶段过了>" */
    private static void tooLate(Runnable register) {
        try {
            register.run();
            say("too late 没有抛异常");
        } catch (RuntimeException e) {
            say("too late " + e.getClass().getSimpleName() + " " + e.getMessage().endsWith("after registration phase."));
        }
    }

    private static void register(RegisterPayloadHandlersEvent e) {
        say("stage common");
        PayloadRegistrar r = e.registrar("1");
        r.playToServer(Ping.TYPE, Ping.CODEC, PayloadsMod::ping);
        r.versioned("2").optional().playToClient(Pong.TYPE, Pong.CODEC);
        r.playBidirectional(Both.TYPE, Both.CODEC, (p, context) -> {
            say("both server " + p.n() + " " + context.flow());
            context.reply(new Both(p.n() + 1));
        }, (p, context) -> say("both client " + p.n() + " " + context.flow()));

        // 登记错的："bad <哪一种> <异常>"
        bad("minecraft", () -> r.playToServer(PayloadsMod.<Boom>type("minecraft", "stolen"), Boom.CODEC, (p, context) -> say("bad handler")));
        bad("blank", () -> e.registrar(" ").playToServer(PayloadsMod.<Boom>type("rmc_test_payloads", "blank"), Boom.CODEC, (p, context) -> say("bad handler")));
        bad("again", () -> r.playToServer(Ping.TYPE, Ping.CODEC, (p, context) -> say("bad handler")));
        bad("no-handler", () -> r.playToServer(PayloadsMod.<Boom>type("rmc_test_payloads", "no_handler"), Boom.CODEC, null));

        // 登记错以后接着登记
        r.playToServer(Boom.TYPE, Boom.CODEC, (p, context) -> {
            if (p.n() == 1) {
                throw new IllegalStateException("boom");
            }
            say("boom " + p.n());
        });
        // 换版本、改成可选的，线程不变
        r.executesOn(HandlerThread.NETWORK).versioned("3").optional()
                .playBidirectional(Wire.TYPE, Wire.CODEC, PayloadsMod::wireAtServer, PayloadsMod::wireAtClient);
        late = r;
        // executesOn 给的是新的一份，r 还在主线程上
        r.playToServer(Main.TYPE, Main.CODEC, (p, context) -> say("main " + onServer())).playToClient(Echo.TYPE, Echo.CODEC);
    }

    private static void bad(String what, Runnable register) {
        try {
            register.run();
            say("bad " + what + " 没有抛异常");
        } catch (RuntimeException e) {
            say("bad " + what + " " + e.getClass().getSimpleName());
        }
    }

    /** "ping <数> <文字> <x> <y> <z> <方向>"，放石头，"placed <读回来的方块>"，回 pong。 */
    private static void ping(Ping p, IPayloadContext context) {
        BlockPos pos = p.pos();
        say("ping " + p.n() + " " + p.text() + " " + pos.getX() + " " + pos.getY() + " " + pos.getZ() + " " + context.flow());
        context.enqueueWork(() -> {
            Level level = context.player().level();
            level.setBlockAndUpdate(pos, Blocks.STONE.defaultBlockState());
            say("placed " + level.getBlockState(pos).getBlock());
        });
        // 任务当场执行，所以排在 placed 后面
        say("replying");
        context.reply(new Pong(p.n() + 1));
    }
}
