package net.minecraft.world.entity;

/** 照原版 26.3 的同名类。 */
public enum MoverType {
    SELF,
    PLAYER,
    PISTON,
    SHULKER_BOX,
    SHULKER;

    public boolean isServerAndClientSimulated() {
        return this != SELF;
    }
}
