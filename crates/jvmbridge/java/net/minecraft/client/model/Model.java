package net.minecraft.client.model;

import java.util.List;
import net.minecraft.client.model.geom.ModelPart;
import net.rmc.Extra;

/** 照原版 26.3 的同名类；画在引擎那边，这里只有零件和 `setupAnim`。 */
public abstract class Model<S> {
    protected final ModelPart root;
    private final List<ModelPart> allParts;

    /** 原版的第二个参数是渲染类型，引擎用不上。 */
    @Extra
    public Model(ModelPart root) {
        this.root = root;
        this.allParts = root.getAllParts();
    }

    public final ModelPart root() {
        return this.root;
    }

    public final List<ModelPart> allParts() {
        return this.allParts;
    }

    public void setupAnim(S state) {
        this.resetPose();
    }

    public final void resetPose() {
        for (ModelPart part : this.allParts) {
            part.resetPose();
        }
    }
}
