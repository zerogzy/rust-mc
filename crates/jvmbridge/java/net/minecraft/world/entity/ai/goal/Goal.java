package net.minecraft.world.entity.ai.goal;

import java.util.EnumSet;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.world.entity.Entity;
import net.minecraft.world.level.Level;

/** 照原版 26.3 的同名类。模组直接继承它的 Goal 整条在 JVM 里跑（compat-bridge-4 design.md D4）。 */
public abstract class Goal {
    private final EnumSet<Flag> flags = EnumSet.noneOf(Flag.class);

    public abstract boolean canUse();

    public boolean canContinueToUse() {
        return this.canUse();
    }

    public boolean isInterruptable() {
        return true;
    }

    public void start() {}

    public void stop() {}

    public boolean requiresUpdateEveryTick() {
        return false;
    }

    public void tick() {}

    public void setFlags(EnumSet<Flag> requiredControlFlags) {
        this.flags.clear();
        this.flags.addAll(requiredControlFlags);
    }

    @Override
    public String toString() {
        return this.getClass().getSimpleName();
    }

    public EnumSet<Flag> getFlags() {
        return this.flags;
    }

    protected int adjustedTickDelay(int ticks) {
        return this.requiresUpdateEveryTick() ? ticks : reducedTickDelay(ticks);
    }

    protected static int reducedTickDelay(int ticks) {
        return -Math.floorDiv(-ticks, 2);
    }

    protected static ServerLevel getServerLevel(Entity entity) {
        return (ServerLevel) entity.level();
    }

    protected static ServerLevel getServerLevel(Level level) {
        return (ServerLevel) level;
    }

    public enum Flag {
        MOVE,
        LOOK,
        JUMP,
        TARGET
    }
}
