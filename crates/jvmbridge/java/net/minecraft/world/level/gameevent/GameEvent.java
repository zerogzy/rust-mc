package net.minecraft.world.level.gameevent;

import net.minecraft.core.Holder;
import net.minecraft.core.registries.Registries;
import net.minecraft.resources.Identifier;
import net.minecraft.resources.ResourceKey;

public record GameEvent(int notificationRadius) {
    public static final Holder.Reference<GameEvent> BLOCK_ACTIVATE = event("block_activate");
    public static final Holder.Reference<GameEvent> BLOCK_CHANGE = event("block_change");
    public static final Holder.Reference<GameEvent> BLOCK_CLOSE = event("block_close");
    public static final Holder.Reference<GameEvent> BLOCK_DEACTIVATE = event("block_deactivate");
    public static final Holder.Reference<GameEvent> BLOCK_DESTROY = event("block_destroy");
    public static final Holder.Reference<GameEvent> BLOCK_OPEN = event("block_open");
    public static final Holder.Reference<GameEvent> BLOCK_PLACE = event("block_place");
    public static final Holder.Reference<GameEvent> CONTAINER_CLOSE = event("container_close");
    public static final Holder.Reference<GameEvent> CONTAINER_OPEN = event("container_open");
    public static final Holder.Reference<GameEvent> ENTITY_PLACE = event("entity_place");

    private static Holder.Reference<GameEvent> event(String name) {
        return new Holder.Reference<>(ResourceKey.create(Registries.GAME_EVENT, Identifier.withDefaultNamespace(name)), new GameEvent(16));
    }
}
