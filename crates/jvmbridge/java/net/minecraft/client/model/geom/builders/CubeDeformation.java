package net.minecraft.client.model.geom.builders;

/** 方块往外长多少，照原版 26.3 的同名类。引擎只有三个方向一样的那种，见 {@link rmc.bridge.Renders}。 */
public class CubeDeformation {
    public static final CubeDeformation NONE = new CubeDeformation(0.0F);
    final float growX;
    final float growY;
    final float growZ;

    public CubeDeformation(float growX, float growY, float growZ) {
        this.growX = growX;
        this.growY = growY;
        this.growZ = growZ;
    }

    public CubeDeformation(float grow) {
        this(grow, grow, grow);
    }

    public CubeDeformation extend(float factor) {
        return new CubeDeformation(this.growX + factor, this.growY + factor, this.growZ + factor);
    }

    public CubeDeformation extend(float factorX, float factorY, float factorZ) {
        return new CubeDeformation(this.growX + factorX, this.growY + factorY, this.growZ + factorZ);
    }
}
