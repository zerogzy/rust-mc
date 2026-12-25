package net.minecraft.world.phys;

import net.minecraft.core.BlockPos;

public class AABB {
    public final double minX;
    public final double minY;
    public final double minZ;
    public final double maxX;
    public final double maxY;
    public final double maxZ;

    public AABB(double x1, double y1, double z1, double x2, double y2, double z2) {
        this.minX = Math.min(x1, x2);
        this.minY = Math.min(y1, y2);
        this.minZ = Math.min(z1, z2);
        this.maxX = Math.max(x1, x2);
        this.maxY = Math.max(y1, y2);
        this.maxZ = Math.max(z1, z2);
    }

    public AABB(BlockPos pos) {
        this(pos.getX(), pos.getY(), pos.getZ(), pos.getX() + 1, pos.getY() + 1, pos.getZ() + 1);
    }

    public AABB inflate(double xAdd, double yAdd, double zAdd) {
        return new AABB(this.minX - xAdd, this.minY - yAdd, this.minZ - zAdd, this.maxX + xAdd, this.maxY + yAdd, this.maxZ + zAdd);
    }

    public AABB inflate(double amountToAddInAllDirections) {
        return this.inflate(amountToAddInAllDirections, amountToAddInAllDirections, amountToAddInAllDirections);
    }

    public boolean intersects(AABB o) {
        return this.minX < o.maxX && this.maxX > o.minX && this.minY < o.maxY && this.maxY > o.minY && this.minZ < o.maxZ && this.maxZ > o.minZ;
    }

    public double distanceToSqr(Vec3 point) {
        double dx = Math.max(Math.max(this.minX - point.x, point.x - this.maxX), 0.0);
        double dy = Math.max(Math.max(this.minY - point.y, point.y - this.maxY), 0.0);
        double dz = Math.max(Math.max(this.minZ - point.z, point.z - this.maxZ), 0.0);
        return dx * dx + dy * dy + dz * dz;
    }

    public double getXsize() {
        return this.maxX - this.minX;
    }

    public double getYsize() {
        return this.maxY - this.minY;
    }

    public double getZsize() {
        return this.maxZ - this.minZ;
    }

    /** 三条边的平均长度。 */
    public double getSize() {
        return (this.getXsize() + this.getYsize() + this.getZsize()) / 3.0;
    }

    @Override
    public String toString() {
        return "AABB[" + this.minX + ", " + this.minY + ", " + this.minZ + "] -> [" + this.maxX + ", " + this.maxY + ", " + this.maxZ + "]";
    }
}
