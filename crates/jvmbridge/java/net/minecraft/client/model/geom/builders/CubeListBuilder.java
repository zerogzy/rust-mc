package net.minecraft.client.model.geom.builders;

import java.util.ArrayList;
import java.util.List;

/** 照原版 26.3 的同名类；带"只画哪几个面"的 addBox 没有（引擎六个面都画）。 */
public class CubeListBuilder {
    private final List<CubeDefinition> cubes = new ArrayList<>();
    private int xTexOffs;
    private int yTexOffs;
    private boolean mirror;

    public CubeListBuilder texOffs(int xTexOffs, int yTexOffs) {
        this.xTexOffs = xTexOffs;
        this.yTexOffs = yTexOffs;
        return this;
    }

    public CubeListBuilder mirror() {
        return this.mirror(true);
    }

    public CubeListBuilder mirror(boolean mirror) {
        this.mirror = mirror;
        return this;
    }

    public CubeListBuilder addBox(String id, float x0, float y0, float z0, int w, int h, int d, CubeDeformation g, int xTexOffs, int yTexOffs) {
        this.texOffs(xTexOffs, yTexOffs);
        return this.add(x0, y0, z0, w, h, d, g, this.mirror, 1.0F, 1.0F);
    }

    public CubeListBuilder addBox(String id, float x0, float y0, float z0, int w, int h, int d, int xTexOffs, int yTexOffs) {
        this.texOffs(xTexOffs, yTexOffs);
        return this.add(x0, y0, z0, w, h, d, CubeDeformation.NONE, this.mirror, 1.0F, 1.0F);
    }

    public CubeListBuilder addBox(float x0, float y0, float z0, float w, float h, float d) {
        return this.add(x0, y0, z0, w, h, d, CubeDeformation.NONE, this.mirror, 1.0F, 1.0F);
    }

    public CubeListBuilder addBox(String id, float x0, float y0, float z0, float w, float h, float d) {
        return this.add(x0, y0, z0, w, h, d, CubeDeformation.NONE, this.mirror, 1.0F, 1.0F);
    }

    public CubeListBuilder addBox(String id, float x0, float y0, float z0, float w, float h, float d, CubeDeformation g) {
        return this.add(x0, y0, z0, w, h, d, g, this.mirror, 1.0F, 1.0F);
    }

    public CubeListBuilder addBox(float x0, float y0, float z0, float w, float h, float d, boolean mirror) {
        return this.add(x0, y0, z0, w, h, d, CubeDeformation.NONE, mirror, 1.0F, 1.0F);
    }

    public CubeListBuilder addBox(float x0, float y0, float z0, float w, float h, float d, CubeDeformation g, float xTexScale, float yTexScale) {
        return this.add(x0, y0, z0, w, h, d, g, this.mirror, xTexScale, yTexScale);
    }

    public CubeListBuilder addBox(float x0, float y0, float z0, float w, float h, float d, CubeDeformation g) {
        return this.add(x0, y0, z0, w, h, d, g, this.mirror, 1.0F, 1.0F);
    }

    private CubeListBuilder add(float x0, float y0, float z0, float w, float h, float d, CubeDeformation g, boolean mirror, float xTexScale,
            float yTexScale) {
        this.cubes.add(new CubeDefinition(this.xTexOffs, this.yTexOffs, x0, y0, z0, w, h, d, g, mirror, xTexScale, yTexScale));
        return this;
    }

    public List<CubeDefinition> getCubes() {
        return List.copyOf(this.cubes);
    }

    public static CubeListBuilder create() {
        return new CubeListBuilder();
    }
}
