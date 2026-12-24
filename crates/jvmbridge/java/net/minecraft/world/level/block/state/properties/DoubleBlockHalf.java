package net.minecraft.world.level.block.state.properties;

import net.minecraft.core.Direction;
import net.minecraft.util.StringRepresentable;

public enum DoubleBlockHalf implements StringRepresentable {
    UPPER("upper", Direction.DOWN),
    LOWER("lower", Direction.UP);

    private final String name;
    private final Direction directionToOther;

    DoubleBlockHalf(String name, Direction directionToOther) {
        this.name = name;
        this.directionToOther = directionToOther;
    }

    public Direction getDirectionToOther() {
        return this.directionToOther;
    }

    public DoubleBlockHalf getOtherHalf() {
        return this == UPPER ? LOWER : UPPER;
    }

    @Override
    public String getSerializedName() {
        return this.name;
    }

    @Override
    public String toString() {
        return this.name;
    }
}
