package net.minecraft.world.entity.ai.goal;

import net.minecraft.world.entity.PathfinderMob;

/** 引擎里和 {@link RandomStrollGoal} 是同一条：不特意避开水（compat-bridge-4 debt.md）。 */
public class WaterAvoidingRandomStrollGoal extends RandomStrollGoal {
    protected final float probability;

    public WaterAvoidingRandomStrollGoal(PathfinderMob mob, double speedModifier) {
        this(mob, speedModifier, 0.001F);
    }

    public WaterAvoidingRandomStrollGoal(PathfinderMob mob, double speedModifier, float probability) {
        super(mob, speedModifier);
        this.probability = probability;
    }
}
