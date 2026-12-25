package net.minecraft.client.renderer.entity;

import net.minecraft.client.model.EntityModel;
import net.minecraft.client.renderer.entity.state.LivingEntityRenderState;
import net.minecraft.resources.Identifier;
import net.minecraft.world.entity.LivingEntity;
import net.rmc.Extra;

/** 照原版 26.3 的同名类；渲染层（RenderLayer）、名字牌这些没有。 */
public abstract class LivingEntityRenderer<T extends LivingEntity, S extends LivingEntityRenderState, M extends EntityModel<? super S>>
        extends EntityRenderer<T, S> {
    protected M model;

    public LivingEntityRenderer(EntityRendererProvider.Context context, M model, float shadow) {
        super(context);
        this.model = model;
        this.shadowRadius = shadow;
    }

    public M getModel() {
        return this.model;
    }

    public abstract Identifier getTextureLocation(S state);

    @Override
    public void extractRenderState(T entity, S state, float partialTicks) {
        super.extractRenderState(entity, state, partialTicks);
    }

    /** 这一帧用哪个模型（`AgeableMobRenderer` 幼年的用幼年的）。 */
    @Extra
    public M rmcModel(S state) {
        return this.model;
    }

    @Extra
    public final float rmcShadow() {
        return this.shadowRadius;
    }
}
