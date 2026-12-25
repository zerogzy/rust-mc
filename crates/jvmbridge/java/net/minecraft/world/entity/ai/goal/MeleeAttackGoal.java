package net.minecraft.world.entity.ai.goal;

import net.minecraft.world.entity.PathfinderMob;
import net.rmc.EngineGoal;

/** 只记参数，跑在引擎里（见 {@link EngineGoal}）。 */
public class MeleeAttackGoal extends EngineGoal {
    protected final PathfinderMob mob;
    private final double speedModifier;
    private final boolean followingTargetEvenIfNotSeen;

    public MeleeAttackGoal(PathfinderMob mob, double speedModifier, boolean followingTargetEvenIfNotSeen) {
        this.mob = mob;
        this.speedModifier = speedModifier;
        this.followingTargetEvenIfNotSeen = followingTargetEvenIfNotSeen;
    }

    @net.rmc.Extra
    @Override
    public String rmcKind() {
        return "MeleeAttack";
    }

    @net.rmc.Extra
    @Override
    public double[] rmcNums() {
        return new double[] {this.speedModifier, this.followingTargetEvenIfNotSeen ? 1.0 : 0.0};
    }
}
