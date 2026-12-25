package net.minecraft.client.renderer.entity;

import net.minecraft.client.model.EntityModel;
import net.minecraft.client.renderer.entity.state.LivingEntityRenderState;
import net.minecraft.world.entity.Mob;
import net.rmc.Extra;

/** 照原版 26.3 的同名类：成年和幼年各一个模型。 */
@Deprecated
public abstract class AgeableMobRenderer<T extends Mob, S extends LivingEntityRenderState, M extends EntityModel<? super S>> extends MobRenderer<T, S, M> {
    private final M adultModel;
    private final M babyModel;

    public AgeableMobRenderer(EntityRendererProvider.Context context, M adultModel, M babyModel, float shadow) {
        super(context, adultModel, shadow);
        this.adultModel = adultModel;
        this.babyModel = babyModel;
    }

    /** 原版在 submit 里换。 */
    @Extra
    @Override
    public M rmcModel(S state) {
        this.model = state.isBaby ? this.babyModel : this.adultModel;
        return this.model;
    }

    @Extra
    public final M rmcBabyModel() {
        return this.babyModel;
    }
}
