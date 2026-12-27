package net.neoforged.neoforge.network.registration;

import net.minecraft.network.FriendlyByteBuf;
import net.minecraft.network.RegistryFriendlyByteBuf;
import net.minecraft.network.codec.StreamCodec;
import net.minecraft.network.protocol.PacketFlow;
import net.minecraft.network.protocol.common.custom.CustomPacketPayload;
import net.neoforged.neoforge.network.handling.IPayloadHandler;
import net.rmc.Todo;
import rmc.bridge.Payloads;

/** 只有游戏阶段的包：configuration 开头的收下不管，common 开头的只在游戏阶段收发。 */
public class PayloadRegistrar {
    private final String version;
    private final boolean optional;

    public PayloadRegistrar(String version) {
        this(version, false);
    }

    private PayloadRegistrar(String version, boolean optional) {
        this.version = version;
        this.optional = optional;
    }

    public PayloadRegistrar versioned(String version) {
        return new PayloadRegistrar(version, this.optional);
    }

    public PayloadRegistrar optional() {
        return new PayloadRegistrar(this.version, true);
    }

    public PayloadRegistrar executesOn(HandlerThread thread) {
        return this;
    }

    /** flow 是 null 时两个方向都行。 */
    private <T extends CustomPacketPayload> PayloadRegistrar add(
            CustomPacketPayload.Type<T> type, StreamCodec<?, T> codec, IPayloadHandler<T> server, IPayloadHandler<T> client, PacketFlow flow) {
        Payloads.register(type, codec, server, client, flow, this.version, this.optional);
        return this;
    }

    private PayloadRegistrar configuration(CustomPacketPayload.Type<?> type) {
        Todo.once("配置阶段的网络包 " + type.id());
        return this;
    }

    public <T extends CustomPacketPayload> PayloadRegistrar playToClient(CustomPacketPayload.Type<T> type, StreamCodec<? super RegistryFriendlyByteBuf, T> codec, IPayloadHandler<T> handler) {
        return this.add(type, codec, null, handler, PacketFlow.CLIENTBOUND);
    }

    public <T extends CustomPacketPayload> PayloadRegistrar playToClient(CustomPacketPayload.Type<T> type, StreamCodec<? super RegistryFriendlyByteBuf, T> codec) {
        return this.add(type, codec, null, null, PacketFlow.CLIENTBOUND);
    }

    public <T extends CustomPacketPayload> PayloadRegistrar playToServer(CustomPacketPayload.Type<T> type, StreamCodec<? super RegistryFriendlyByteBuf, T> codec, IPayloadHandler<T> handler) {
        return this.add(type, codec, handler, null, PacketFlow.SERVERBOUND);
    }

    public <T extends CustomPacketPayload> PayloadRegistrar playBidirectional(CustomPacketPayload.Type<T> type, StreamCodec<? super RegistryFriendlyByteBuf, T> codec, IPayloadHandler<T> serverHandler, IPayloadHandler<T> clientHandler) {
        return this.add(type, codec, serverHandler, clientHandler, null);
    }

    public <T extends CustomPacketPayload> PayloadRegistrar playBidirectional(CustomPacketPayload.Type<T> type, StreamCodec<? super RegistryFriendlyByteBuf, T> codec, IPayloadHandler<T> serverHandler) {
        return this.add(type, codec, serverHandler, null, null);
    }

    public <T extends CustomPacketPayload> PayloadRegistrar configurationToClient(CustomPacketPayload.Type<T> type, StreamCodec<? super FriendlyByteBuf, T> codec, IPayloadHandler<T> handler) {
        return this.configuration(type);
    }

    public <T extends CustomPacketPayload> PayloadRegistrar configurationToClient(CustomPacketPayload.Type<T> type, StreamCodec<? super FriendlyByteBuf, T> codec) {
        return this.configuration(type);
    }

    public <T extends CustomPacketPayload> PayloadRegistrar configurationToServer(CustomPacketPayload.Type<T> type, StreamCodec<? super FriendlyByteBuf, T> codec, IPayloadHandler<T> handler) {
        return this.configuration(type);
    }

    public <T extends CustomPacketPayload> PayloadRegistrar configurationBidirectional(CustomPacketPayload.Type<T> type, StreamCodec<? super FriendlyByteBuf, T> codec, IPayloadHandler<T> serverHandler, IPayloadHandler<T> clientHandler) {
        return this.configuration(type);
    }

    public <T extends CustomPacketPayload> PayloadRegistrar configurationBidirectional(CustomPacketPayload.Type<T> type, StreamCodec<? super FriendlyByteBuf, T> codec, IPayloadHandler<T> serverHandler) {
        return this.configuration(type);
    }

    public <T extends CustomPacketPayload> PayloadRegistrar commonToClient(CustomPacketPayload.Type<T> type, StreamCodec<? super FriendlyByteBuf, T> codec, IPayloadHandler<T> handler) {
        return this.add(type, codec, null, handler, PacketFlow.CLIENTBOUND);
    }

    public <T extends CustomPacketPayload> PayloadRegistrar commonToClient(CustomPacketPayload.Type<T> type, StreamCodec<? super FriendlyByteBuf, T> codec) {
        return this.add(type, codec, null, null, PacketFlow.CLIENTBOUND);
    }

    public <T extends CustomPacketPayload> PayloadRegistrar commonToServer(CustomPacketPayload.Type<T> type, StreamCodec<? super FriendlyByteBuf, T> codec, IPayloadHandler<T> handler) {
        return this.add(type, codec, handler, null, PacketFlow.SERVERBOUND);
    }

    public <T extends CustomPacketPayload> PayloadRegistrar commonBidirectional(CustomPacketPayload.Type<T> type, StreamCodec<? super FriendlyByteBuf, T> codec, IPayloadHandler<T> serverHandler, IPayloadHandler<T> clientHandler) {
        return this.add(type, codec, serverHandler, clientHandler, null);
    }

    public <T extends CustomPacketPayload> PayloadRegistrar commonBidirectional(CustomPacketPayload.Type<T> type, StreamCodec<? super FriendlyByteBuf, T> codec, IPayloadHandler<T> serverHandler) {
        return this.add(type, codec, serverHandler, null, null);
    }
}
