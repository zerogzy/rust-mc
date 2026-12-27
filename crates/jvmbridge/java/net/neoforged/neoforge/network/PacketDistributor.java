package net.neoforged.neoforge.network;

import net.minecraft.network.protocol.common.custom.CustomPacketPayload;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.server.level.ServerPlayer;
import net.minecraft.world.entity.Entity;
import net.minecraft.world.entity.player.Player;
import net.minecraft.world.level.ChunkPos;
import net.minecraft.world.phys.Vec3;
import rmc.bridge.Payloads;

/** 只有一个世界，"这个世界的玩家"就是所有玩家。 */
public final class PacketDistributor {
    private PacketDistributor() {}

    public static void sendToPlayer(ServerPlayer player, CustomPacketPayload payload, CustomPacketPayload... payloads) {
        Payloads.send(Payloads.PLAYER, player, 0, 0, 0, 0, payload, payloads);
    }

    public static void sendToPlayersInDimension(ServerLevel level, CustomPacketPayload payload, CustomPacketPayload... payloads) {
        sendToAllPlayers(payload, payloads);
    }

    public static void sendToPlayersNear(
            ServerLevel level, ServerPlayer excluded, double x, double y, double z, double radius, CustomPacketPayload payload, CustomPacketPayload... payloads) {
        Payloads.send(Payloads.NEAR, excluded, x, y, z, radius, payload, payloads);
    }

    public static void sendToAllPlayers(CustomPacketPayload payload, CustomPacketPayload... payloads) {
        Payloads.send(Payloads.ALL, null, 0, 0, 0, 0, payload, payloads);
    }

    /** 实体是玩家时不发给他自己。 */
    public static void sendToPlayersTrackingEntity(Entity entity, CustomPacketPayload payload, CustomPacketPayload... payloads) {
        tracking(entity.position(), entity instanceof Player p ? p : null, payload, payloads);
    }

    public static void sendToPlayersTrackingEntityAndSelf(Entity entity, CustomPacketPayload payload, CustomPacketPayload... payloads) {
        tracking(entity.position(), null, payload, payloads);
    }

    public static void sendToPlayersTrackingChunk(ServerLevel level, ChunkPos chunkPos, CustomPacketPayload payload, CustomPacketPayload... payloads) {
        tracking(new Vec3(chunkPos.getMinBlockX(), 0, chunkPos.getMinBlockZ()), null, payload, payloads);
    }

    private static void tracking(Vec3 at, Player but, CustomPacketPayload payload, CustomPacketPayload[] payloads) {
        Payloads.send(Payloads.TRACKING, but, at.x, at.y, at.z, 0, payload, payloads);
    }
}
