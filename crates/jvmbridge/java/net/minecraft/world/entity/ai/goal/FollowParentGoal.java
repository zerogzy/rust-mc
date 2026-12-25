package net.minecraft.world.entity.ai.goal;

import net.minecraft.world.entity.animal.Animal;
import net.rmc.EngineGoal;

/** 只记参数，跑在引擎里（见 {@link EngineGoal}）。 */
public class FollowParentGoal extends EngineGoal {
    private final Animal animal;
    private final double speedModifier;

    public FollowParentGoal(Animal animal, double speedModifier) {
        this.animal = animal;
        this.speedModifier = speedModifier;
    }

    @net.rmc.Extra
    @Override
    public String rmcKind() {
        return "FollowParent";
    }

    @net.rmc.Extra
    @Override
    public double[] rmcNums() {
        return new double[] {this.speedModifier};
    }
}
