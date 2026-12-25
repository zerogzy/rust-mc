package net.minecraft.client.model.geom;

import java.util.ArrayList;
import java.util.List;
import java.util.Map;
import java.util.NoSuchElementException;
import net.rmc.Extra;

/**
 * 一个零件的姿势和子零件。方块和画都在引擎那边（compat-bridge-4 design.md D6）：这里只有模组的 `setupAnim` 会改的数，
 * 每帧算完由 {@link rmc.bridge.Renders} 拷给引擎。
 */
public final class ModelPart {
    public float x;
    public float y;
    public float z;
    public float xRot;
    public float yRot;
    public float zRot;
    public float xScale = 1.0F;
    public float yScale = 1.0F;
    public float zScale = 1.0F;
    public boolean visible = true;
    public boolean skipDraw;
    private final Map<String, ModelPart> children;
    private PartPose initialPose = PartPose.ZERO;
    /** 根零件上记着它是哪个层烘焙出来的（引擎按层画）。 */
    @Extra
    public ModelLayerLocation rmcLayer;

    /** 原版的第一个参数是烘焙好的方块，这里没有。 */
    @Extra
    public ModelPart(Map<String, ModelPart> children) {
        this.children = children;
    }

    public PartPose storePose() {
        return new PartPose(this.x, this.y, this.z, this.xRot, this.yRot, this.zRot, this.xScale, this.yScale, this.zScale);
    }

    public PartPose getInitialPose() {
        return this.initialPose;
    }

    public void setInitialPose(PartPose initialPose) {
        this.initialPose = initialPose;
    }

    public void resetPose() {
        this.loadPose(this.initialPose);
    }

    public void loadPose(PartPose pose) {
        this.x = pose.x();
        this.y = pose.y();
        this.z = pose.z();
        this.xRot = pose.xRot();
        this.yRot = pose.yRot();
        this.zRot = pose.zRot();
        this.xScale = pose.xScale();
        this.yScale = pose.yScale();
        this.zScale = pose.zScale();
    }

    public boolean hasChild(String name) {
        return this.children.containsKey(name);
    }

    public ModelPart getChild(String name) {
        ModelPart child = this.children.get(name);
        if (child == null) {
            throw new NoSuchElementException("Can't find part " + name);
        }
        return child;
    }

    public void setPos(float x, float y, float z) {
        this.x = x;
        this.y = y;
        this.z = z;
    }

    public void setRotation(float xRot, float yRot, float zRot) {
        this.xRot = xRot;
        this.yRot = yRot;
        this.zRot = zRot;
    }

    public boolean isEmpty() {
        return this.children.isEmpty();
    }

    /** 自己在前，子零件按登记的顺序跟在后面；引擎那边的零件也是这个顺序。 */
    public List<ModelPart> getAllParts() {
        List<ModelPart> out = new ArrayList<>();
        this.collect(out);
        return List.copyOf(out);
    }

    private void collect(List<ModelPart> out) {
        out.add(this);
        for (ModelPart child : this.children.values()) {
            child.collect(out);
        }
    }
}
