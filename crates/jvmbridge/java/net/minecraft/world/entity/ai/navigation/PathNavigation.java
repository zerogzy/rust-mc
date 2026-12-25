package net.minecraft.world.entity.ai.navigation;

import net.minecraft.world.entity.Entity;
import net.rmc.Extra;
import rmc.bridge.Native;

/**
 * 寻路在引擎里：这里把调用转给"正在回调的那只生物"的导航（compat-bridge-4 design.md D4），所以只能在模组自己的 Goal 和
 * `aiStep` 里用，别处调了什么都不做。
 */
public abstract class PathNavigation {
    /** 所有生物共用这一个：转给谁由引擎当时在回调哪一只决定。 */
    @Extra
    public static final PathNavigation INSTANCE = new PathNavigation() {};

    @Extra
    private PathNavigation() {}

    public boolean moveTo(double x, double y, double z, double speedModifier) {
        return Native.mobMoveTo(x, y, z, speedModifier);
    }

    public boolean moveTo(Entity target, double speedModifier) {
        return this.moveTo(target.getX(), target.getY(), target.getZ(), speedModifier);
    }

    public void stop() {
        Native.mobStop();
    }

    public boolean isDone() {
        return Native.mobNavDone();
    }

    public boolean isInProgress() {
        return !this.isDone();
    }

    public void setSpeedModifier(double speedModifier) {
        Native.mobSpeed(speedModifier);
    }

    /** 引擎的生物都会浮水。 */
    public void setCanFloat(boolean canFloat) {}
}
