package net.minecraft.client.renderer.entity;

import net.minecraft.client.model.geom.ModelLayerLocation;
import net.minecraft.client.model.geom.ModelPart;
import net.minecraft.world.entity.Entity;
import net.rmc.Extra;
import rmc.bridge.Renders;

@FunctionalInterface
public interface EntityRendererProvider<T extends Entity> {
    EntityRenderer<T, ?> create(Context context);

    class Context {
        @Extra
        public Context() {}

        /** 层没登记时抛异常，消息里有层名。 */
        public ModelPart bakeLayer(ModelLayerLocation id) {
            return Renders.bake(id);
        }
    }
}
