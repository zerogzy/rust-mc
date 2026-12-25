package net.minecraft.world.entity.ai.goal;

import net.minecraft.world.entity.PathfinderMob;
import net.rmc.EngineGoal;

/** 只记参数，跑在引擎里（见 {@link EngineGoal}）。带伤害类型标签的构造函数没有。 */
public class PanicGoal extends EngineGoal {
    protected final PathfinderMob mob;
    protected final double speedModifier;

    public PanicGoal(PathfinderMob mob, double speedModifier) {
        this.mob = mob;
        this.speedModifier = speedModifier;
    }

    @net.rmc.Extra
    @Override
    public String rmcKind() {
        return "Panic";
    }

    @net.rmc.Extra
    @Override
    public double[] rmcNums() {
        return new double[] {this.speedModifier};
    }
}
