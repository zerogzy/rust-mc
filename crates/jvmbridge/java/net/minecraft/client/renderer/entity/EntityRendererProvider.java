package net.minecraft.client.renderer.entity;

import net.minecraft.world.entity.Entity;
import net.rmc.Extra;

@FunctionalInterface
public interface EntityRendererProvider<T extends Entity> {
    EntityRenderer<T, ?> create(Context context);

    class Context {
        @Extra
        private Context() {}
    }
}
