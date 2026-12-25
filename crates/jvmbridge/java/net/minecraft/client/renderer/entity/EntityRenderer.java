package net.minecraft.client.renderer.entity;

import net.minecraft.client.renderer.culling.Frustum;
import net.minecraft.client.renderer.entity.state.EntityRenderState;
import net.minecraft.world.entity.Entity;

/** 登记收下、不建也不画：模组实体的模型引擎还画不了（compat-bridge-3 design.md D7）。 */
public abstract class EntityRenderer<T extends Entity, S extends EntityRenderState> {
    protected float shadowRadius;
    protected float shadowStrength = 1.0F;

    protected EntityRenderer(EntityRendererProvider.Context context) {}

    public boolean shouldRender(T entity, Frustum culler, double camX, double camY, double camZ, float partialTicks) {
        return true;
    }

    public abstract S createRenderState();

    public void extractRenderState(T entity, S state, float partialTicks) {}
}
