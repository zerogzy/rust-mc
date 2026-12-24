package net.neoforged.neoforge.network.registration;

import net.minecraft.network.codec.StreamCodec;
import net.minecraft.network.protocol.common.custom.CustomPacketPayload;
import net.neoforged.neoforge.network.handling.IPayloadHandler;
import net.rmc.Todo;

/** 网络包收下不管：引擎的网络包还没有接到桥上。 */
public class PayloadRegistrar {
    public PayloadRegistrar(String version) {}

    private PayloadRegistrar ignored(CustomPacketPayload.Type<?> type) {
        Todo.once("网络包 " + type.id());
        return this;
    }

    public PayloadRegistrar versioned(String version) {
        return this;
    }

    public PayloadRegistrar optional() {
        return this;
    }

    public <T extends CustomPacketPayload> PayloadRegistrar playToClient(CustomPacketPayload.Type<T> type, StreamCodec<?, T> codec, IPayloadHandler<T> handler) {
        return this.ignored(type);
    }

    public <T extends CustomPacketPayload> PayloadRegistrar playToClient(CustomPacketPayload.Type<T> type, StreamCodec<?, T> codec) {
        return this.ignored(type);
    }

    public <T extends CustomPacketPayload> PayloadRegistrar playToServer(CustomPacketPayload.Type<T> type, StreamCodec<?, T> codec, IPayloadHandler<T> handler) {
        return this.ignored(type);
    }

    public <T extends CustomPacketPayload> PayloadRegistrar playBidirectional(CustomPacketPayload.Type<T> type, StreamCodec<?, T> codec, IPayloadHandler<T> serverHandler, IPayloadHandler<T> clientHandler) {
        return this.ignored(type);
    }

    public <T extends CustomPacketPayload> PayloadRegistrar playBidirectional(CustomPacketPayload.Type<T> type, StreamCodec<?, T> codec, IPayloadHandler<T> serverHandler) {
        return this.ignored(type);
    }

    public <T extends CustomPacketPayload> PayloadRegistrar configurationToClient(CustomPacketPayload.Type<T> type, StreamCodec<?, T> codec, IPayloadHandler<T> handler) {
        return this.ignored(type);
    }

    public <T extends CustomPacketPayload> PayloadRegistrar configurationToClient(CustomPacketPayload.Type<T> type, StreamCodec<?, T> codec) {
        return this.ignored(type);
    }

    public <T extends CustomPacketPayload> PayloadRegistrar configurationToServer(CustomPacketPayload.Type<T> type, StreamCodec<?, T> codec, IPayloadHandler<T> handler) {
        return this.ignored(type);
    }

    public <T extends CustomPacketPayload> PayloadRegistrar configurationBidirectional(CustomPacketPayload.Type<T> type, StreamCodec<?, T> codec, IPayloadHandler<T> serverHandler, IPayloadHandler<T> clientHandler) {
        return this.ignored(type);
    }

    public <T extends CustomPacketPayload> PayloadRegistrar configurationBidirectional(CustomPacketPayload.Type<T> type, StreamCodec<?, T> codec, IPayloadHandler<T> serverHandler) {
        return this.ignored(type);
    }

    public <T extends CustomPacketPayload> PayloadRegistrar commonToClient(CustomPacketPayload.Type<T> type, StreamCodec<?, T> codec, IPayloadHandler<T> handler) {
        return this.ignored(type);
    }

    public <T extends CustomPacketPayload> PayloadRegistrar commonToClient(CustomPacketPayload.Type<T> type, StreamCodec<?, T> codec) {
        return this.ignored(type);
    }

    public <T extends CustomPacketPayload> PayloadRegistrar commonToServer(CustomPacketPayload.Type<T> type, StreamCodec<?, T> codec, IPayloadHandler<T> handler) {
        return this.ignored(type);
    }

    public <T extends CustomPacketPayload> PayloadRegistrar commonBidirectional(CustomPacketPayload.Type<T> type, StreamCodec<?, T> codec, IPayloadHandler<T> serverHandler, IPayloadHandler<T> clientHandler) {
        return this.ignored(type);
    }

    public <T extends CustomPacketPayload> PayloadRegistrar commonBidirectional(CustomPacketPayload.Type<T> type, StreamCodec<?, T> codec, IPayloadHandler<T> serverHandler) {
        return this.ignored(type);
    }
}
