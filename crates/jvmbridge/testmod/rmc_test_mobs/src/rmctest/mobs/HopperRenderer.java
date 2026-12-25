package rmctest.mobs;

import net.minecraft.client.renderer.entity.AgeableMobRenderer;
import net.minecraft.client.renderer.entity.EntityRendererProvider;
import net.minecraft.resources.Identifier;

public class HopperRenderer extends AgeableMobRenderer<Hopper, HopperState, HopperModel> {
    private static final Identifier ADULT = Identifier.fromNamespaceAndPath(MobsMod.ID, "textures/entity/hopper.png");
    private static final Identifier BABY = Identifier.fromNamespaceAndPath(MobsMod.ID, "textures/entity/hopper_baby.png");

    public HopperRenderer(EntityRendererProvider.Context context) {
        super(context, new HopperModel(context.bakeLayer(HopperModel.MAIN)), new HopperModel(context.bakeLayer(HopperModel.BABY)), 0.3F);
    }

    @Override
    public HopperState createRenderState() {
        return new HopperState();
    }

    @Override
    public void extractRenderState(Hopper entity, HopperState state, float partialTicks) {
        super.extractRenderState(entity, state, partialTicks);
        state.hops = entity.hops;
    }

    @Override
    public Identifier getTextureLocation(HopperState state) {
        return state.isBaby ? BABY : ADULT;
    }
}
