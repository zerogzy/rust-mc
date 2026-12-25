package net.minecraft.world.entity;

/** 照原版 26.3 的同名枚举；引擎的生物只有站着这一种。 */
public enum Pose implements net.minecraft.util.StringRepresentable {
    STANDING,
    FALL_FLYING,
    SLEEPING,
    SWIMMING,
    SPIN_ATTACK,
    CROUCHING,
    LONG_JUMPING,
    DYING,
    CROAKING,
    USING_TONGUE,
    SITTING,
    ROARING,
    SNIFFING,
    EMERGING,
    DIGGING,
    SLIDING,
    SHOOTING,
    INHALING;

    @Override
    public String getSerializedName() {
        return this.name().toLowerCase(java.util.Locale.ROOT);
    }
}
