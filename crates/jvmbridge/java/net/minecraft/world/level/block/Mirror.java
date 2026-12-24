package net.minecraft.world.level.block;

import net.minecraft.core.Direction;
import net.minecraft.util.StringRepresentable;

public enum Mirror implements StringRepresentable {
    NONE("none", null),
    LEFT_RIGHT("left_right", Direction.Axis.Z),
    FRONT_BACK("front_back", Direction.Axis.X);

    private final String id;
    private final Direction.Axis flipped;

    Mirror(String id, Direction.Axis flipped) {
        this.id = id;
        this.flipped = flipped;
    }

    public Rotation getRotation(Direction value) {
        return value.getAxis() == this.flipped ? Rotation.CLOCKWISE_180 : Rotation.NONE;
    }

    public Direction mirror(Direction direction) {
        return direction.getAxis() == this.flipped ? direction.getOpposite() : direction;
    }

    @Override
    public String getSerializedName() {
        return this.id;
    }
}
