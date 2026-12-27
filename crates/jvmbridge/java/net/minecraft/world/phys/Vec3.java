package net.minecraft.world.phys;

import io.netty.buffer.ByteBuf;
import net.minecraft.core.Vec3i;
import net.minecraft.network.codec.StreamCodec;

public class Vec3 {
    public static final StreamCodec<ByteBuf, Vec3> STREAM_CODEC = StreamCodec.of(
            (output, value) -> output.writeDouble(value.x).writeDouble(value.y).writeDouble(value.z),
            input -> new Vec3(input.readDouble(), input.readDouble(), input.readDouble()));
    public static final Vec3 ZERO = new Vec3(0.0, 0.0, 0.0);
    public static final Vec3 X_AXIS = new Vec3(1.0, 0.0, 0.0);
    public static final Vec3 Y_AXIS = new Vec3(0.0, 1.0, 0.0);
    public static final Vec3 Z_AXIS = new Vec3(0.0, 0.0, 1.0);

    public final double x;
    public final double y;
    public final double z;

    public Vec3(double x, double y, double z) {
        this.x = x;
        this.y = y;
        this.z = z;
    }

    public Vec3(Vec3i vec) {
        this(vec.getX(), vec.getY(), vec.getZ());
    }

    public static Vec3 atLowerCornerOf(Vec3i pos) {
        return new Vec3(pos);
    }

    public static Vec3 atLowerCornerWithOffset(Vec3i pos, double x, double y, double z) {
        return new Vec3(pos.getX() + x, pos.getY() + y, pos.getZ() + z);
    }

    public static Vec3 atCenterOf(Vec3i pos) {
        return atLowerCornerWithOffset(pos, 0.5, 0.5, 0.5);
    }

    public static Vec3 atBottomCenterOf(Vec3i pos) {
        return atLowerCornerWithOffset(pos, 0.5, 0.0, 0.5);
    }

    public Vec3 add(double x, double y, double z) {
        return new Vec3(this.x + x, this.y + y, this.z + z);
    }

    public Vec3 add(Vec3 vec) {
        return this.add(vec.x, vec.y, vec.z);
    }

    public Vec3 subtract(double x, double y, double z) {
        return this.add(-x, -y, -z);
    }

    public Vec3 subtract(Vec3 vec) {
        return this.subtract(vec.x, vec.y, vec.z);
    }

    public Vec3 vectorTo(Vec3 vec) {
        return vec.subtract(this);
    }

    public Vec3 multiply(double xScale, double yScale, double zScale) {
        return new Vec3(this.x * xScale, this.y * yScale, this.z * zScale);
    }

    public Vec3 multiply(Vec3 scale) {
        return this.multiply(scale.x, scale.y, scale.z);
    }

    public Vec3 scale(double scale) {
        return this.multiply(scale, scale, scale);
    }

    public Vec3 reverse() {
        return this.scale(-1.0);
    }

    public Vec3 normalize() {
        double length = this.length();
        return length < 1.0E-5F ? ZERO : new Vec3(this.x / length, this.y / length, this.z / length);
    }

    public double dot(Vec3 vec) {
        return this.x * vec.x + this.y * vec.y + this.z * vec.z;
    }

    public Vec3 cross(Vec3 vec) {
        return new Vec3(this.y * vec.z - this.z * vec.y, this.z * vec.x - this.x * vec.z, this.x * vec.y - this.y * vec.x);
    }

    public double distanceTo(Vec3 vec) {
        return Math.sqrt(this.distanceToSqr(vec));
    }

    public double distanceToSqr(Vec3 vec) {
        return this.distanceToSqr(vec.x, vec.y, vec.z);
    }

    public double distanceToSqr(double x, double y, double z) {
        double dx = x - this.x;
        double dy = y - this.y;
        double dz = z - this.z;
        return dx * dx + dy * dy + dz * dz;
    }

    public double length() {
        return Math.sqrt(this.lengthSqr());
    }

    public double lengthSqr() {
        return this.dot(this);
    }

    public double horizontalDistance() {
        return Math.sqrt(this.horizontalDistanceSqr());
    }

    public double horizontalDistanceSqr() {
        return this.x * this.x + this.z * this.z;
    }

    @Override
    public boolean equals(Object o) {
        return this == o
                || o instanceof Vec3 that
                        && Double.compare(this.x, that.x) == 0
                        && Double.compare(this.y, that.y) == 0
                        && Double.compare(this.z, that.z) == 0;
    }

    @Override
    public int hashCode() {
        return (Double.hashCode(this.x) * 31 + Double.hashCode(this.y)) * 31 + Double.hashCode(this.z);
    }

    @Override
    public String toString() {
        return "(" + this.x + ", " + this.y + ", " + this.z + ")";
    }
}
