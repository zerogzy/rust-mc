package net.minecraft.core;

import io.netty.buffer.ByteBuf;
import java.util.Iterator;
import java.util.List;
import java.util.function.IntFunction;
import java.util.function.Predicate;
import java.util.stream.Stream;
import net.minecraft.network.codec.ByteBufCodecs;
import net.minecraft.network.codec.StreamCodec;
import net.minecraft.util.RandomSource;
import net.minecraft.util.StringRepresentable;
import net.minecraft.world.entity.Entity;
import net.minecraft.world.phys.Vec3;

/** 声明的顺序就是 get3DDataValue()，过边界也用它。 */
public enum Direction implements StringRepresentable {
    DOWN(-1, "down", AxisDirection.NEGATIVE, Axis.Y),
    UP(-1, "up", AxisDirection.POSITIVE, Axis.Y),
    NORTH(2, "north", AxisDirection.NEGATIVE, Axis.Z),
    SOUTH(0, "south", AxisDirection.POSITIVE, Axis.Z),
    WEST(1, "west", AxisDirection.NEGATIVE, Axis.X),
    EAST(3, "east", AxisDirection.POSITIVE, Axis.X);

    private static final Direction[] BY_3D = values();
    private static final Direction[] BY_2D = {SOUTH, WEST, NORTH, EAST};
    /** 超出范围的绕回来。 */
    public static final IntFunction<Direction> BY_ID = id -> BY_3D[Math.floorMod(id, BY_3D.length)];
    public static final StreamCodec<ByteBuf, Direction> STREAM_CODEC = ByteBufCodecs.idMapper(BY_ID, Direction::get3DDataValue);

    private final int data2d;
    private final String name;
    private final AxisDirection axisDirection;
    private final Axis axis;
    private final Vec3i step;

    Direction(int data2d, String name, AxisDirection axisDirection, Axis axis) {
        this.data2d = data2d;
        this.name = name;
        this.axisDirection = axisDirection;
        this.axis = axis;
        int sign = axisDirection.getStep();
        this.step = new Vec3i(axis == Axis.X ? sign : 0, axis == Axis.Y ? sign : 0, axis == Axis.Z ? sign : 0);
    }

    public int get3DDataValue() {
        return this.ordinal();
    }

    /** 竖直方向是 -1。 */
    public int get2DDataValue() {
        return this.data2d;
    }

    public static Direction from3DDataValue(int data) {
        return BY_3D[Math.abs(data % BY_3D.length)];
    }

    public static Direction from2DDataValue(int data) {
        return BY_2D[Math.abs(data % BY_2D.length)];
    }

    public static Direction fromYRot(double yRot) {
        return from2DDataValue((int) Math.floor(yRot / 90.0 + 0.5) & 3);
    }

    public static Direction fromAxisAndDirection(Axis axis, AxisDirection direction) {
        return switch (axis) {
            case X -> direction == AxisDirection.POSITIVE ? EAST : WEST;
            case Y -> direction == AxisDirection.POSITIVE ? UP : DOWN;
            case Z -> direction == AxisDirection.POSITIVE ? SOUTH : NORTH;
        };
    }

    public static Direction get(AxisDirection axisDirection, Axis axis) {
        return fromAxisAndDirection(axis, axisDirection);
    }

    public static Direction byName(String name) {
        for (Direction direction : BY_3D) {
            if (direction.name.equals(name)) {
                return direction;
            }
        }
        return null;
    }

    public static Stream<Direction> stream() {
        return Stream.of(BY_3D);
    }

    public static Direction getRandom(RandomSource random) {
        return BY_3D[random.nextInt(BY_3D.length)];
    }

    /** 六个方向按和视线的夹角从小到大排。 */
    public static Direction[] orderedByNearest(Entity entity) {
        double pitch = Math.toRadians(entity.getXRot());
        double yaw = Math.toRadians(entity.getYRot());
        double x = -Math.sin(yaw) * Math.cos(pitch);
        double y = -Math.sin(pitch);
        double z = Math.cos(yaw) * Math.cos(pitch);
        Direction alongX = x > 0.0 ? EAST : WEST;
        Direction alongY = y > 0.0 ? UP : DOWN;
        Direction alongZ = z > 0.0 ? SOUTH : NORTH;
        double ax = Math.abs(x);
        double ay = Math.abs(y);
        double az = Math.abs(z);
        if (Math.abs(Math.sin(yaw)) > Math.abs(Math.cos(yaw))) {
            if (ay > ax) {
                return ordered(alongY, alongX, alongZ);
            }
            return az > ay ? ordered(alongX, alongZ, alongY) : ordered(alongX, alongY, alongZ);
        }
        if (ay > az) {
            return ordered(alongY, alongZ, alongX);
        }
        return ax > ay ? ordered(alongZ, alongX, alongY) : ordered(alongZ, alongY, alongX);
    }

    /** 这个轴的两个方向里，实体更朝着的那个。 */
    public static Direction getFacingAxis(Entity entity, Axis axis) {
        double yaw = Math.toRadians(entity.getYRot());
        return switch (axis) {
            case X -> -Math.sin(yaw) > 0.0 ? EAST : WEST;
            case Y -> entity.getXRot() < 0.0F ? UP : DOWN;
            case Z -> Math.cos(yaw) > 0.0 ? SOUTH : NORTH;
        };
    }

    private static Direction[] ordered(Direction a, Direction b, Direction c) {
        return new Direction[] {a, b, c, c.getOpposite(), b.getOpposite(), a.getOpposite()};
    }

    public AxisDirection getAxisDirection() {
        return this.axisDirection;
    }

    public Axis getAxis() {
        return this.axis;
    }

    public Direction getOpposite() {
        return BY_3D[this.ordinal() ^ 1];
    }

    public Direction getClockWise() {
        return switch (this) {
            case NORTH -> EAST;
            case EAST -> SOUTH;
            case SOUTH -> WEST;
            case WEST -> NORTH;
            default -> throw new IllegalStateException("Unable to get Y-rotated facing of " + this);
        };
    }

    public Direction getCounterClockWise() {
        return switch (this) {
            case NORTH -> WEST;
            case WEST -> SOUTH;
            case SOUTH -> EAST;
            case EAST -> NORTH;
            default -> throw new IllegalStateException("Unable to get CCW facing of " + this);
        };
    }

    public int getStepX() {
        return this.step.getX();
    }

    public int getStepY() {
        return this.step.getY();
    }

    public int getStepZ() {
        return this.step.getZ();
    }

    public Vec3i getUnitVec3i() {
        return this.step;
    }

    public Vec3 getUnitVec3() {
        return new Vec3(this.getStepX(), this.getStepY(), this.getStepZ());
    }

    public float toYRot() {
        return (this.data2d & 3) * 90;
    }

    public String getName() {
        return this.name;
    }

    @Override
    public String getSerializedName() {
        return this.name;
    }

    @Override
    public String toString() {
        return this.name;
    }

    public enum Axis implements Predicate<Direction>, StringRepresentable {
        X("x"),
        Y("y"),
        Z("z");

        public static final Axis[] VALUES = values();

        private final String name;

        Axis(String name) {
            this.name = name;
        }

        public static Axis byName(String name) {
            for (Axis axis : VALUES) {
                if (axis.name.equals(name)) {
                    return axis;
                }
            }
            return null;
        }

        public String getName() {
            return this.name;
        }

        public boolean isVertical() {
            return this == Y;
        }

        public boolean isHorizontal() {
            return this != Y;
        }

        public Direction getPositive() {
            return fromAxisAndDirection(this, AxisDirection.POSITIVE);
        }

        public Direction getNegative() {
            return fromAxisAndDirection(this, AxisDirection.NEGATIVE);
        }

        public Plane getPlane() {
            return this == Y ? Plane.VERTICAL : Plane.HORIZONTAL;
        }

        public int choose(int x, int y, int z) {
            return this == X ? x : this == Y ? y : z;
        }

        public double choose(double x, double y, double z) {
            return this == X ? x : this == Y ? y : z;
        }

        @Override
        public boolean test(Direction input) {
            return input != null && input.getAxis() == this;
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

    public enum AxisDirection {
        POSITIVE(1, "Towards positive"),
        NEGATIVE(-1, "Towards negative");

        private final int step;
        private final String name;

        AxisDirection(int step, String name) {
            this.step = step;
            this.name = name;
        }

        public int getStep() {
            return this.step;
        }

        public String getName() {
            return this.name;
        }

        public AxisDirection opposite() {
            return this == POSITIVE ? NEGATIVE : POSITIVE;
        }

        @Override
        public String toString() {
            return this.name;
        }
    }

    public enum Plane implements Predicate<Direction>, Iterable<Direction> {
        HORIZONTAL,
        VERTICAL;

        /** 不能存在构造函数里：Direction 初始化时可能先碰到 Plane。 */
        private List<Direction> faces() {
            return this == HORIZONTAL ? List.of(NORTH, EAST, SOUTH, WEST) : List.of(UP, DOWN);
        }

        public Direction getRandomDirection(RandomSource random) {
            List<Direction> faces = this.faces();
            return faces.get(random.nextInt(faces.size()));
        }

        @Override
        public boolean test(Direction input) {
            return input != null && input.getAxis().getPlane() == this;
        }

        @Override
        public Iterator<Direction> iterator() {
            return this.faces().iterator();
        }

        public Stream<Direction> stream() {
            return this.faces().stream();
        }

        public int length() {
            return this.faces().size();
        }
    }
}
