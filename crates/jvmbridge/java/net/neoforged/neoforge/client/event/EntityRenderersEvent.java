package net.neoforged.neoforge.client.event;

import net.minecraft.client.renderer.entity.EntityRendererProvider;
import net.minecraft.client.renderer.entity.EntityRenderers;
import net.minecraft.world.entity.Entity;
import net.minecraft.world.entity.EntityType;
import net.neoforged.bus.api.Event;
import net.neoforged.fml.event.IModBusEvent;

public abstract class EntityRenderersEvent extends Event implements IModBusEvent {
    protected EntityRenderersEvent() {}

    public static class RegisterRenderers extends EntityRenderersEvent {
        public RegisterRenderers() {}

        public <T extends Entity> void registerEntityRenderer(EntityType<? extends T> entityType, EntityRendererProvider<T> entityRendererProvider) {
            EntityRenderers.register(entityType, entityRendererProvider);
        }
    }
}
