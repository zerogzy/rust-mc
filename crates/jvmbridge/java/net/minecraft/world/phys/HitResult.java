package net.minecraft.world.phys;

public abstract class HitResult {
    protected final Vec3 location;

    protected HitResult(Vec3 location) {
        this.location = location;
    }

    public abstract Type getType();

    public Vec3 getLocation() {
        return this.location;
    }

    public enum Type {
        MISS,
        BLOCK,
        ENTITY
    }
}
