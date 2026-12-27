package net.neoforged.neoforge.client.network;

import net.minecraft.network.protocol.common.custom.CustomPacketPayload;
import rmc.bridge.Payloads;

public final class ClientPacketDistributor {
    private ClientPacketDistributor() {}

    public static void sendToServer(CustomPacketPayload payload, CustomPacketPayload... payloads) {
        Payloads.send(Payloads.SERVER, null, 0, 0, 0, 0, payload, payloads);
    }
}
