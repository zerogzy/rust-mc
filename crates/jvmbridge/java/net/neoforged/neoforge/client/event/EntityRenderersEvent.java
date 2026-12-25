package net.neoforged.neoforge.client.event;

import java.util.function.Supplier;
import net.minecraft.client.model.geom.ModelLayerLocation;
import net.minecraft.client.model.geom.builders.LayerDefinition;
import net.minecraft.client.renderer.entity.EntityRendererProvider;
import net.minecraft.client.renderer.entity.EntityRenderers;
import net.minecraft.world.entity.Entity;
import net.minecraft.world.entity.EntityType;
import net.neoforged.bus.api.Event;
import net.neoforged.fml.event.IModBusEvent;
import rmc.bridge.Renders;

/** 照 NeoForge 26.3 的同名类；登记的层和渲染器由 rmc.bridge.Renders 交给引擎（compat-bridge-4 design.md D6）。 */
public abstract class EntityRenderersEvent extends Event implements IModBusEvent {
    protected EntityRenderersEvent() {}

    public static class RegisterLayerDefinitions extends EntityRenderersEvent {
        public RegisterLayerDefinitions() {}

        public void registerLayerDefinition(ModelLayerLocation layerLocation, Supplier<LayerDefinition> supplier) {
            Renders.layer(layerLocation, supplier);
        }
    }

    public static class RegisterRenderers extends EntityRenderersEvent {
        public RegisterRenderers() {}

        public <T extends Entity> void registerEntityRenderer(EntityType<? extends T> entityType, EntityRendererProvider<T> entityRendererProvider) {
            EntityRenderers.register(entityType, entityRendererProvider);
        }
    }
}
