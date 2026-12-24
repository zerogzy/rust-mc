package net.minecraft.world.level.block;

import net.minecraft.core.Direction;
import net.minecraft.util.RandomSource;
import net.minecraft.util.StringRepresentable;

/** 声明的顺序就是顺时针转几个 90 度。 */
public enum Rotation implements StringRepresentable {
    NONE("none"),
    CLOCKWISE_90("clockwise_90"),
    CLOCKWISE_180("180"),
    COUNTERCLOCKWISE_90("counterclockwise_90");

    private final String id;

    Rotation(String id) {
        this.id = id;
    }

    public Rotation getRotated(Rotation rot) {
        return values()[this.ordinal() + rot.ordinal() & 3];
    }

    public Direction rotate(Direction direction) {
        if (direction.getAxis() == Direction.Axis.Y) {
            return direction;
        }
        return Direction.from2DDataValue(direction.get2DDataValue() + this.ordinal());
    }

    public static Rotation getRandom(RandomSource random) {
        return values()[random.nextInt(4)];
    }

    @Override
    public String getSerializedName() {
        return this.id;
    }
}
