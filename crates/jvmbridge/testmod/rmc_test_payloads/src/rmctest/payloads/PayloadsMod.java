package rmctest.payloads;

import net.minecraft.core.BlockPos;
import net.minecraft.network.RegistryFriendlyByteBuf;
import net.minecraft.network.codec.ByteBufCodecs;
import net.minecraft.network.codec.StreamCodec;
import net.minecraft.network.protocol.common.custom.CustomPacketPayload;
import net.minecraft.resources.Identifier;
import net.minecraft.server.level.ServerPlayer;
import net.minecraft.world.level.Level;
import net.minecraft.world.level.block.Blocks;
import net.neoforged.bus.api.IEventBus;
import net.neoforged.fml.common.Mod;
import net.neoforged.fml.event.lifecycle.FMLCommonSetupEvent;
import net.neoforged.neoforge.client.network.ClientPacketDistributor;
import net.neoforged.neoforge.client.network.event.RegisterClientPayloadHandlersEvent;
import net.neoforged.neoforge.common.NeoForge;
import net.neoforged.neoforge.event.entity.player.PlayerInteractEvent;
import net.neoforged.neoforge.network.PacketDistributor;
import net.neoforged.neoforge.network.event.RegisterPayloadHandlersEvent;
import net.neoforged.neoforge.network.handling.IPayloadContext;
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

    // ---- 登记 ----

    public PayloadsMod(IEventBus modBus) {
        modBus.addListener(PayloadsMod::register);
        // pong 的客户端处理器在这里登记，登记时包已经在了
        modBus.addListener((RegisterClientPayloadHandlersEvent e) -> {
            say("stage client");
            e.register(Pong.TYPE, (p, context) -> say("pong " + p.n() + " " + context.flow()));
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
