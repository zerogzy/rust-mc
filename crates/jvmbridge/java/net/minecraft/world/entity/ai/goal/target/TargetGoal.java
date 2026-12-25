package net.minecraft.world.entity.ai.goal.target;

import net.minecraft.world.entity.Mob;
import net.rmc.EngineGoal;

/** 目标选择器里的 Goal 的父类；只记参数，跑在引擎里（见 {@link EngineGoal}）。 */
public abstract class TargetGoal extends EngineGoal {
    protected final Mob mob;
    protected final boolean mustSee;

    public TargetGoal(Mob mob, boolean mustSee) {
        this.mob = mob;
        this.mustSee = mustSee;
    }
}
