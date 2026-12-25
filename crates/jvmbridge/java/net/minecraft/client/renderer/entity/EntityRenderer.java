package net.minecraft.client.renderer.entity;

import net.minecraft.client.renderer.culling.Frustum;
import net.minecraft.client.renderer.entity.state.EntityRenderState;
import net.minecraft.world.entity.Entity;

/**
 * 画在引擎那边。`LivingEntityRenderer` 的子类每帧由 rmc.bridge.Renders 调（compat-bridge-4 design.md D6）；
 * 别的渲染器登记收下、不建也不画（compat-bridge-3 design.md D7）。
 */
public abstract class EntityRenderer<T extends Entity, S extends EntityRenderState> {
    protected float shadowRadius;
    protected float shadowStrength = 1.0F;

    protected EntityRenderer(EntityRendererProvider.Context context) {}

    public boolean shouldRender(T entity, Frustum culler, double camX, double camY, double camZ, float partialTicks) {
        return true;
    }

    public abstract S createRenderState();

    /** 引擎的值在调它之前已经填进 state 了，这里什么都不做。 */
    public void extractRenderState(T entity, S state, float partialTicks) {}
}
