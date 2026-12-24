package net.minecraft.core;

public class Vec3i implements Comparable<Vec3i> {
    public static final Vec3i ZERO = new Vec3i(0, 0, 0);

    private int x;
    private int y;
    private int z;

    public Vec3i(int x, int y, int z) {
        this.x = x;
        this.y = y;
        this.z = z;
    }

    /** 只给 BlockPos.MutableBlockPos 用。 */
    void assign(int x, int y, int z) {
        this.x = x;
        this.y = y;
        this.z = z;
    }

    public int getX() {
        return this.x;
    }

    public int getY() {
        return this.y;
    }

    public int getZ() {
        return this.z;
    }

    public int get(Direction.Axis axis) {
        return axis.choose(this.x, this.y, this.z);
    }

    public Vec3i offset(int x, int y, int z) {
        return new Vec3i(this.x + x, this.y + y, this.z + z);
    }

    public Vec3i offset(Vec3i vec) {
        return this.offset(vec.getX(), vec.getY(), vec.getZ());
    }

    public Vec3i subtract(Vec3i vec) {
        return this.offset(-vec.getX(), -vec.getY(), -vec.getZ());
    }

    public Vec3i multiply(int scale) {
        return new Vec3i(this.x * scale, this.y * scale, this.z * scale);
    }

    public Vec3i above() {
        return this.above(1);
    }

    public Vec3i above(int steps) {
        return this.relative(Direction.UP, steps);
    }

    public Vec3i below() {
        return this.below(1);
    }

    public Vec3i below(int steps) {
        return this.relative(Direction.DOWN, steps);
    }

    public Vec3i north() {
        return this.north(1);
    }

    public Vec3i north(int steps) {
        return this.relative(Direction.NORTH, steps);
    }

    public Vec3i south() {
        return this.south(1);
    }

    public Vec3i south(int steps) {
        return this.relative(Direction.SOUTH, steps);
    }

    public Vec3i west() {
        return this.west(1);
    }

    public Vec3i west(int steps) {
        return this.relative(Direction.WEST, steps);
    }

    public Vec3i east() {
        return this.east(1);
    }

    public Vec3i east(int steps) {
        return this.relative(Direction.EAST, steps);
    }

    public Vec3i relative(Direction direction) {
        return this.relative(direction, 1);
    }

    public Vec3i relative(Direction direction, int steps) {
        return this.offset(direction.getStepX() * steps, direction.getStepY() * steps, direction.getStepZ() * steps);
    }

    public double distSqr(Vec3i pos) {
        double dx = this.x - pos.x;
        double dy = this.y - pos.y;
        double dz = this.z - pos.z;
        return dx * dx + dy * dy + dz * dz;
    }

    public boolean closerThan(Vec3i pos, double distance) {
        return this.distSqr(pos) < distance * distance;
    }

    public int distManhattan(Vec3i pos) {
        return Math.abs(pos.x - this.x) + Math.abs(pos.y - this.y) + Math.abs(pos.z - this.z);
    }

    @Override
    public boolean equals(Object o) {
        return this == o || o instanceof Vec3i that && this.x == that.x && this.y == that.y && this.z == that.z;
    }

    @Override
    public int hashCode() {
        return (this.y + this.z * 31) * 31 + this.x;
    }

    /** 先比 y，再比 z，最后比 x。 */
    @Override
    public int compareTo(Vec3i pos) {
        if (this.y != pos.y) {
            return this.y - pos.y;
        }
        return this.z != pos.z ? this.z - pos.z : this.x - pos.x;
    }

    @Override
    public String toString() {
        return this.getClass().getSimpleName() + "{x=" + this.x + ", y=" + this.y + ", z=" + this.z + "}";
    }

    public String toShortString() {
        return this.x + ", " + this.y + ", " + this.z;
    }
}
