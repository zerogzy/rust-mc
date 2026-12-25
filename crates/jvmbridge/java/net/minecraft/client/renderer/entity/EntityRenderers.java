package net.minecraft.client.renderer.entity;

import net.minecraft.world.entity.Entity;
import net.minecraft.world.entity.EntityType;
import rmc.bridge.Renders;

public class EntityRenderers {
    /** 走桥的生物的渲染器交给引擎（compat-bridge-4 design.md D6）；别的实体（座位那种）收下不用。 */
    public static <T extends Entity> void register(EntityType<? extends T> type, EntityRendererProvider<T> renderer) {
        Renders.renderer(type, renderer);
    }
}
