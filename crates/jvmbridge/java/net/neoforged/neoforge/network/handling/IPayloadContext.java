package net.neoforged.neoforge.network.handling;

import java.util.concurrent.CompletableFuture;
import java.util.function.Supplier;
import net.minecraft.network.chat.Component;
import net.minecraft.network.protocol.PacketFlow;
import net.minecraft.network.protocol.common.custom.CustomPacketPayload;
import net.minecraft.world.entity.player.Player;

/** 没做：listener、connection、protocol、finishCurrentTask、channelHandlerContext；disconnect 只写一条警告。 */
public interface IPayloadContext {
    Player player();

    /** 发回给对面。 */
    void reply(CustomPacketPayload payload);

    void disconnect(Component reason);

    /** 在这一边自己的线程上时当场做完；登记在网络线程上的处理器交的，排到那条线程上做。 */
    CompletableFuture<Void> enqueueWork(Runnable task);

    <T> CompletableFuture<T> enqueueWork(Supplier<T> task);

    PacketFlow flow();

    /** 当成刚收到的另一个包处理。 */
    void handle(CustomPacketPayload payload);
}
