package net.minecraft.client.model.geom.builders;

import java.util.List;
import java.util.function.UnaryOperator;
import net.minecraft.client.model.geom.PartPose;

/** 照原版 26.3 的同名类。 */
public class MeshDefinition {
    private final PartDefinition root;

    public MeshDefinition() {
        this(new PartDefinition(List.of(), PartPose.ZERO));
    }

    private MeshDefinition(PartDefinition root) {
        this.root = root;
    }

    public PartDefinition getRoot() {
        return this.root;
    }

    public MeshDefinition transformed(UnaryOperator<PartPose> function) {
        return new MeshDefinition(this.root.transformed(function));
    }

    public MeshDefinition apply(MeshTransformer transformer) {
        return transformer.apply(this);
    }
}
