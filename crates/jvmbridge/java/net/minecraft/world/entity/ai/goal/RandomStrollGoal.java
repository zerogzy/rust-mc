package net.minecraft.world.entity.ai.goal;

import net.minecraft.world.entity.PathfinderMob;
import net.rmc.EngineGoal;

/** 只记参数，跑在引擎里（见 {@link EngineGoal}）。间隔引擎固定是 120。 */
public class RandomStrollGoal extends EngineGoal {
    protected final PathfinderMob mob;
    protected final double speedModifier;

    public RandomStrollGoal(PathfinderMob mob, double speedModifier) {
        this.mob = mob;
        this.speedModifier = speedModifier;
    }

    @net.rmc.Extra
    @Override
    public String rmcKind() {
        return "RandomStroll";
    }

    @net.rmc.Extra
    @Override
    public double[] rmcNums() {
        return new double[] {this.speedModifier};
    }
}
