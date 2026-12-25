package net.minecraft.client.model.geom.builders;

import net.rmc.Extra;

/** 一个方块的定义；烘焙在引擎那边，这里只存数。 */
public final class CubeDefinition {
    private final float xTexOffs;
    private final float yTexOffs;
    private final float minX;
    private final float minY;
    private final float minZ;
    private final float width;
    private final float height;
    private final float depth;
    private final CubeDeformation grow;
    private final boolean mirror;
    private final float xTexScale;
    private final float yTexScale;

    /** 原版多一个注释名和"画哪几个面"，引擎都画。 */
    @Extra
    public CubeDefinition(float xTexOffs, float yTexOffs, float minX, float minY, float minZ, float width, float height, float depth,
            CubeDeformation grow, boolean mirror, float xTexScale, float yTexScale) {
        this.xTexOffs = xTexOffs;
        this.yTexOffs = yTexOffs;
        this.minX = minX;
        this.minY = minY;
        this.minZ = minZ;
        this.width = width;
        this.height = height;
        this.depth = depth;
        this.grow = grow;
        this.mirror = mirror;
        this.xTexScale = xTexScale;
        this.yTexScale = yTexScale;
    }

    /** 给引擎的 10 个数：贴图位置、原点、大小、往外长多少、是不是镜像。 */
    @Extra
    public float[] rmcNums() {
        return new float[] {this.xTexOffs, this.yTexOffs, this.minX, this.minY, this.minZ, this.width, this.height, this.depth, this.grow.growX,
                this.mirror ? 1.0F : 0.0F};
    }

    /** 引擎表示不了的写法：三个方向长得不一样，或者贴图另有缩放。 */
    @Extra
    public boolean rmcUnsupported() {
        return this.grow.growX != this.grow.growY || this.grow.growX != this.grow.growZ || this.xTexScale != 1.0F || this.yTexScale != 1.0F;
    }
}
