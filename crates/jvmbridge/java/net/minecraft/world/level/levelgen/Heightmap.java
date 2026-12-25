package net.minecraft.world.level.levelgen;

/** 高度图在引擎里；这里只有种类的名字，登记生成位置规则时交给引擎（compat-bridge-4 design.md D7）。 */
public class Heightmap {
    private Heightmap() {}

    /** 照原版 26.3，名字就是序列化用的键。 */
    public enum Types implements net.minecraft.util.StringRepresentable {
        WORLD_SURFACE_WG,
        WORLD_SURFACE,
        OCEAN_FLOOR_WG,
        OCEAN_FLOOR,
        MOTION_BLOCKING,
        MOTION_BLOCKING_NO_LEAVES;

        public String getSerializationKey() {
            return this.name();
        }

        @Override
        public String getSerializedName() {
            return this.name();
        }
    }
}
