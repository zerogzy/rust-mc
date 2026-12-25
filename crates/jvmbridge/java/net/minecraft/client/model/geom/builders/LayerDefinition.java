package net.minecraft.client.model.geom.builders;

import net.minecraft.client.model.geom.ModelPart;
import net.rmc.Extra;

/** 照原版 26.3 的同名类（贴图宽高直接放在这里，没有 MaterialDefinition）。 */
public class LayerDefinition {
    private final MeshDefinition mesh;
    private final int xTexSize;
    private final int yTexSize;

    private LayerDefinition(MeshDefinition mesh, int xTexSize, int yTexSize) {
        this.mesh = mesh;
        this.xTexSize = xTexSize;
        this.yTexSize = yTexSize;
    }

    public LayerDefinition apply(MeshTransformer transformer) {
        return new LayerDefinition(transformer.apply(this.mesh), this.xTexSize, this.yTexSize);
    }

    public ModelPart bakeRoot() {
        return this.mesh.getRoot().bake(this.xTexSize, this.yTexSize);
    }

    public static LayerDefinition create(MeshDefinition mesh, int xTexSize, int yTexSize) {
        return new LayerDefinition(mesh, xTexSize, yTexSize);
    }

    @Extra
    public MeshDefinition rmcMesh() {
        return this.mesh;
    }

    @Extra
    public int rmcTexWidth() {
        return this.xTexSize;
    }

    @Extra
    public int rmcTexHeight() {
        return this.yTexSize;
    }
}
