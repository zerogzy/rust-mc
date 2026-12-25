package net.minecraft.client.renderer.entity;

import net.minecraft.world.entity.Entity;
import net.minecraft.world.entity.EntityType;

public class EntityRenderers {
    /** 收下不用，见 {@link EntityRenderer}。 */
    public static <T extends Entity> void register(EntityType<? extends T> type, EntityRendererProvider<T> renderer) {}
}
