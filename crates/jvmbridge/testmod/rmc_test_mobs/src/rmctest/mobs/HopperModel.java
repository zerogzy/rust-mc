package rmctest.mobs;

import java.util.Set;
import net.minecraft.client.model.BabyModelTransform;
import net.minecraft.client.model.EntityModel;
import net.minecraft.client.model.geom.ModelLayerLocation;
import net.minecraft.client.model.geom.ModelPart;
import net.minecraft.client.model.geom.PartPose;
import net.minecraft.client.model.geom.builders.CubeListBuilder;
import net.minecraft.client.model.geom.builders.LayerDefinition;
import net.minecraft.client.model.geom.builders.MeshDefinition;
import net.minecraft.client.model.geom.builders.PartDefinition;
import net.minecraft.resources.Identifier;
import net.minecraft.util.Mth;

/** 两个零件的模型：`body`、`head`。 */
public class HopperModel extends EntityModel<HopperState> {
    static final ModelLayerLocation MAIN = new ModelLayerLocation(Identifier.fromNamespaceAndPath(MobsMod.ID, "hopper"), "main");
    static final ModelLayerLocation BABY = new ModelLayerLocation(Identifier.fromNamespaceAndPath(MobsMod.ID, "hopper"), "baby");

    private final ModelPart body;
    private final ModelPart head;

    public HopperModel(ModelPart root) {
        super(root);
        this.body = root.getChild("body");
        this.head = root.getChild("head");
    }

    static LayerDefinition main() {
        MeshDefinition mesh = new MeshDefinition();
        PartDefinition root = mesh.getRoot();
        root.addOrReplaceChild("body", CubeListBuilder.create().texOffs(0, 0).addBox(-2.0F, -4.0F, -2.0F, 4.0F, 4.0F, 4.0F), PartPose.offset(0.0F, 20.0F, 0.0F));
        root.addOrReplaceChild("head", CubeListBuilder.create().texOffs(0, 8).mirror().addBox(-1.0F, -2.0F, -1.0F, 2.0F, 2.0F, 2.0F),
            PartPose.offsetAndRotation(0.0F, 14.0F, 0.0F, 0.5F, 0.0F, 0.0F));
        return LayerDefinition.create(mesh, 32, 16);
    }

    static LayerDefinition baby() {
        return main().apply(new BabyModelTransform(Set.of("head")));
    }

    @Override
    public void setupAnim(HopperState state) {
        super.setupAnim(state);
        if (MobsMod.throwSetupAnim) {
            throw new IllegalStateException("开关 throw_setup_anim 开着");
        }
        this.head.xRot = state.xRot * 0.017453292F;
        this.body.yRot = Mth.cos(state.walkAnimationPos) * state.walkAnimationSpeed;
        this.body.y -= state.hops;
    }
}
