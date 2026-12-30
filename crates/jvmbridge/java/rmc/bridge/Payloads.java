package rmc.bridge;

import io.netty.buffer.Unpooled;
import io.netty.handler.codec.DecoderException;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.Objects;
import java.util.concurrent.CompletableFuture;
import java.util.concurrent.CompletionException;
import java.util.concurrent.Executor;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.concurrent.RejectedExecutionException;
import java.util.function.Supplier;
import net.minecraft.client.Minecraft;
import net.minecraft.core.RegistryAccess;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.network.RegistryFriendlyByteBuf;
import net.minecraft.network.chat.Component;
import net.minecraft.network.codec.StreamCodec;
import net.minecraft.network.protocol.PacketFlow;
import net.minecraft.network.protocol.common.custom.CustomPacketPayload;
import net.minecraft.resources.Identifier;
import net.minecraft.server.MinecraftServer;
import net.minecraft.world.entity.player.Player;
import net.neoforged.fml.util.thread.SidedThreadGroups;
import net.neoforged.neoforge.network.handling.IPayloadContext;
import net.neoforged.neoforge.network.handling.IPayloadHandler;
import net.neoforged.neoforge.network.registration.HandlerThread;
import net.rmc.Todo;

/**
 * 模组的网络包接上引擎的模组消息（openspec 变更 bridge-payloads）。发的时候就写成字节，收到了再解；检查和异常照 NeoForge 的
 * NetworkRegistry、ClientNetworkRegistry。
 */
public final class Payloads {
    private Payloads() {}

    // 收件人，和 Rust 的 payload.rs 一致
    public static final int SERVER = 0;
    public static final int PLAYER = 1;
    public static final int ALL = 2;
    public static final int NEAR = 3;
    public static final int TRACKING = 4;
    /** 除了一个玩家，和 NEAR、TRACKING 合用。 */
    private static final int OTHERS = 8;

    private static final class Kind {
        final String mod = ModLoading.current();
        final Identifier id;
        final StreamCodec<RegistryFriendlyByteBuf, CustomPacketPayload> codec;
        /** null 是两个方向。 */
        final PacketFlow flow;
        final IPayloadHandler<CustomPacketPayload> server;
        IPayloadHandler<CustomPacketPayload> client;

        Kind(Identifier id, StreamCodec<RegistryFriendlyByteBuf, CustomPacketPayload> codec, PacketFlow flow,
                IPayloadHandler<CustomPacketPayload> server, IPayloadHandler<CustomPacketPayload> client) {
            this.id = id;
            this.codec = codec;
            this.flow = flow;
            this.server = server;
            this.client = client;
        }

        boolean goes(PacketFlow way) {
            return this.flow == null || this.flow == way;
        }
    }

    /** 下标就是引擎给的编号。 */
    private static final List<Kind> KINDS = new ArrayList<>();
    private static final Map<Identifier, Integer> BY_NAME = new HashMap<>();
    private static final RegistryAccess REGISTRIES = RegistryAccess.fromRegistryOfRegistries(BuiltInRegistries.REGISTRY);

    // ---- 网络线程（openspec 变更 bridge-threading，design.md D7） ----

    /** 登记在主线程上的，照 MainThreadPayloadHandler：在网络线程上碰到时排过去。没包这一层的就是登记在网络线程上的。 */
    private record OnMain(IPayloadHandler<CustomPacketPayload> handler) implements IPayloadHandler<CustomPacketPayload> {
        @Override
        public void handle(CustomPacketPayload payload, IPayloadContext context) {
            context.enqueueWork(() -> this.handler.handle(payload, context));
        }
    }

    @SuppressWarnings("unchecked")
    private static IPayloadHandler<CustomPacketPayload> on(HandlerThread thread, IPayloadHandler<?> handler) {
        IPayloadHandler<CustomPacketPayload> h = (IPayloadHandler<CustomPacketPayload>) handler;
        return h != null && thread == HandlerThread.MAIN ? new OnMain(h) : h;
    }

    /** 两个方向各一条，先后就是收到的先后。 */
    private static final ExecutorService TO_SERVER = network(SidedThreadGroups.SERVER);
    // 不在两个分边的组里，NeoForge 只把服务端的放进 SERVER
    private static final ExecutorService TO_CLIENT = network(SidedThreadGroups.SERVER.getParent());

    private static ExecutorService network(ThreadGroup group) {
        return Executors.newSingleThreadExecutor(r -> {
            Thread t = new Thread(group, r, "Netty Local IO #0");
            t.setDaemon(true);
            return t;
        });
    }

    // ---- 登记 ----

    /** 登记的阶段过了。 */
    private static boolean done;

    @SuppressWarnings("unchecked")
    public static <T extends CustomPacketPayload> void register(CustomPacketPayload.Type<T> type, StreamCodec<?, T> codec, HandlerThread thread,
            IPayloadHandler<T> server, IPayloadHandler<T> client, PacketFlow flow, String version, boolean optional) {
        Identifier id = type.id();
        if (done) {
            throw new UnsupportedOperationException("Cannot register payload " + id + " after registration phase.");
        }
        if (version.isBlank()) {
            throw new UnsupportedOperationException("Cannot register payload " + id + " with a blank version.");
        }
        if (id.getNamespace().equals("minecraft")) {
            throw new UnsupportedOperationException("Cannot register payload " + id + " using the domain \"minecraft\".");
        }
        if (flow != PacketFlow.CLIENTBOUND && server == null) {
            throw new IllegalArgumentException("Cannot register serverbound payload " + id + " without a server-side handler");
        }
        if (BY_NAME.containsKey(id)) {
            throw new UnsupportedOperationException("Cannot register payload " + id + " as it is already registered.");
        }
        int kind = Native.registerPayload(id.toString(), version.strip(),optional, flow == null ? 2 : flow.ordinal());
        KINDS.add(new Kind(id, (StreamCodec<RegistryFriendlyByteBuf, CustomPacketPayload>) (StreamCodec<?, ?>) codec, flow,
                on(thread, server), on(thread, client)));
        BY_NAME.put(id, kind);
    }

    public static <T extends CustomPacketPayload> void registerClient(CustomPacketPayload.Type<T> type, HandlerThread thread, IPayloadHandler<T> handler) {
        if (done) {
            throw new UnsupportedOperationException("Cannot register client-side handler for payload " + type.id() + " after registration phase.");
        }
        Integer kind = BY_NAME.get(type.id());
        if (kind == null) {
            throw new IllegalArgumentException("Cannot register client handler for unknown payload type " + type);
        }
        Kind k = KINDS.get(kind);
        if (!k.goes(PacketFlow.CLIENTBOUND)) {
            throw new IllegalArgumentException("Cannot register client handler for serverbound payload " + type);
        }
        if (k.client != null) {
            throw new UnsupportedOperationException("Duplicate clientbound handler registration for payload " + type.id());
        }
        k.client = on(thread, handler);
    }

    /** 登记完了：发往客户端却没有处理器的，NeoForge 不让启动；桥只写错误，收到时丢掉。 */
    static void done() {
        done = true;
        for (Kind k : KINDS) {
            if (k.goes(PacketFlow.CLIENTBOUND) && k.client == null) {
                Native.log(2, "模组 " + k.mod + " 的网络包 " + k.id + " 没有客户端的处理器，收到时丢掉");
            }
        }
    }

    /** who：PLAYER 是发给谁，NEAR、TRACKING 是除了谁（可以没有），别的不用。 */
    public static void send(int to, Player who, double x, double y, double z, double r, CustomPacketPayload payload, CustomPacketPayload... more) {
        send(to, who, x, y, z, r, payload);
        for (CustomPacketPayload p : more) {
            send(to, who, x, y, z, r, p);
        }
    }

    private static void send(int to, Player who, double x, double y, double z, double r, CustomPacketPayload payload) {
        Objects.requireNonNull(payload, "Cannot send null payload");
        PacketFlow way = to == SERVER ? PacketFlow.SERVERBOUND : PacketFlow.CLIENTBOUND;
        Identifier id = payload.type().id();
        Integer kind = BY_NAME.get(id);
        if (kind == null || !KINDS.get(kind).goes(way)) {
            throw new UnsupportedOperationException("Payload " + id + " may not be sent to the " + (to == SERVER ? "server" : "client") + "!");
        }
        // 走了的人：发给他的不发，除了他的没有人要除
        People.Person p = to == PLAYER || who != null ? who.rmcPerson() : null;
        if (p != null && p.gone()) {
            if (to == PLAYER) {
                return;
            }
            p = null;
        }
        RegistryFriendlyByteBuf out = new RegistryFriendlyByteBuf(Unpooled.buffer(), REGISTRIES);
        KINDS.get(kind).codec.encode(out, payload);
        byte[] bytes = new byte[out.readableBytes()];
        out.readBytes(bytes);
        boolean others = p != null && (to == NEAR || to == TRACKING);
        Native.sendPayload(kind, others ? to | OTHERS : to, p == null ? 0 : p.id, bytes, x, y, z, r);
    }

    /** 引擎调：解不开的、解完还有剩的抛异常。 */
    static CustomPacketPayload decode(int kind, byte[] bytes) {
        Kind k = KINDS.get(kind);
        RegistryFriendlyByteBuf in = new RegistryFriendlyByteBuf(Unpooled.wrappedBuffer(bytes), REGISTRIES);
        CustomPacketPayload p = k.codec.decode(in);
        if (in.isReadable()) {
            throw new DecoderException("Payload " + k.id + " was larger than I expected, found " + in.readableBytes() + " bytes extra");
        }
        return p;
    }

    /** 引擎调：交给处理器。payload 是 null 时现解。 */
    static void handle(int kind, boolean server, CustomPacketPayload payload, byte[] bytes, float yaw, float pitch) {
        Kind k = KINDS.get(kind);
        String before = ModLoading.enter(k.mod);
        try {
            Player player = server ? Callbacks.player(yaw, pitch) : Player.rmcCurrent();
            Context context = new Context(k, server, player.rmcPerson(), Thread.currentThread(), Threads.session());
            IPayloadHandler<CustomPacketPayload> h = server ? k.server : k.client;
            if (h == null || h instanceof OnMain) {
                run(k, payload != null ? payload : decode(kind, bytes), context);
                return;
            }
            // 进程里传的，解码也留给网络线程
            (server ? TO_SERVER : TO_CLIENT).execute(() -> {
                // 轮到时连接已经断了，照 Connection.channelRead0 不处理
                if (context.closed()) {
                    return;
                }
                String was = ModLoading.enter(k.mod);
                try {
                    run(k, payload != null ? payload : decode(kind, bytes), context);
                } catch (Throwable t) {
                    failed(k, t);
                } finally {
                    ModLoading.enter(was);
                }
            });
        } catch (Throwable t) {
            failed(k, t);
        } finally {
            ModLoading.enter(before);
        }
    }

    private static void failed(Kind k, Throwable t) {
        Native.log(2, "模组 " + k.mod + " 处理网络包 " + k.id + " 时出错：" + Errors.text(t));
    }

    private static void run(Kind k, CustomPacketPayload payload, Context context) {
        IPayloadHandler<CustomPacketPayload> h = context.server ? k.server : k.client;
        // 没有处理器的启动时说过了
        if (h != null) {
            h.handle(payload, context);
        }
    }

    /** home：引擎把包交来的那条线程，就是这一边的主线程。session：收到时开着的那次世界。 */
    private record Context(Kind kind, boolean server, People.Person who, Thread home, Object session) implements IPayloadContext {
        /** 收到包的那次世界已经关了。客户端连着别的进程的服务器时看不出来：这个进程里没有开着的世界。 */
        private boolean over() {
            return this.session != Threads.session();
        }

        /** 人走没走要到这一边下一次回调时才知道，下一次的世界可能已经开了，所以两样都看。 */
        boolean closed() {
            return this.who.gone() || this.over();
        }

        /** 现问：他可能重生过了。 */
        @Override
        public Player player() {
            return this.who.now();
        }

        @Override
        public void reply(CustomPacketPayload payload) {
            // 上一次世界的人不收下一次的包
            if (!this.closed()) {
                send(this.server ? PLAYER : SERVER, this.server ? this.player() : null, 0, 0, 0, 0, payload);
            }
        }

        @Override
        public void disconnect(Component reason) {
            Todo.once("IPayloadContext.disconnect");
        }

        @Override
        public CompletableFuture<Void> enqueueWork(Runnable task) {
            return this.enqueueWork(() -> {
                task.run();
                return null;
            });
        }

        @Override
        public <T> CompletableFuture<T> enqueueWork(Supplier<T> task) {
            if (Thread.currentThread() == this.home) {
                // 抛的异常照 NeoForge 穿过处理器，由 handle 写日志
                return CompletableFuture.completedFuture(task.get());
            }
            if (this.server && this.over()) {
                // 照 PacketProcessor.scheduleIfPossible：不能排进下一次的世界。客户端的照旧排，原版断开以后 Minecraft 还在
                throw new RejectedExecutionException("Server already shutting down");
            }
            Supplier<T> named = () -> {
                String before = ModLoading.enter(this.kind.mod);
                try {
                    return task.get();
                } finally {
                    ModLoading.enter(before);
                }
            };
            Executor main = this.server ? MinecraftServer.INSTANCE::executeIfPossible : Minecraft.getInstance()::executeIfPossible;
            // 照 NetworkRegistry.guard：写了日志就算做完
            return CompletableFuture.supplyAsync(named, main).exceptionally(t -> {
                failed(this.kind, t instanceof CompletionException && t.getCause() != null ? t.getCause() : t);
                return null;
            });
        }

        @Override
        public PacketFlow flow() {
            return this.server ? PacketFlow.SERVERBOUND : PacketFlow.CLIENTBOUND;
        }

        @Override
        public void handle(CustomPacketPayload payload) {
            Integer other = BY_NAME.get(payload.type().id());
            if (other == null || !KINDS.get(other).goes(this.flow())) {
                // NeoForge 还会断开，这里做不到
                Native.log(2, "模组 " + this.kind.mod + " 转交的网络包 " + payload.type().id() + " 没有登记过，丢掉");
                return;
            }
            run(KINDS.get(other), payload, new Context(KINDS.get(other), this.server, this.who, this.home, this.session));
        }
    }
}
