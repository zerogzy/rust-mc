package net.minecraft.world.entity.ai.goal;

import net.minecraft.world.entity.animal.Animal;
import net.rmc.EngineGoal;

/** 只记参数，跑在引擎里（见 {@link EngineGoal}）。 */
public class BreedGoal extends EngineGoal {
    protected final Animal animal;
    private final double speedModifier;

    public BreedGoal(Animal animal, double speedModifier) {
        this.animal = animal;
        this.speedModifier = speedModifier;
    }

    /** 引擎只和同一种生物配，`clazz` 不用。 */
    public BreedGoal(Animal animal, double speedModifier, Class<? extends Animal> clazz) {
        this(animal, speedModifier);
    }

    @net.rmc.Extra
    @Override
    public String rmcKind() {
        return "Breed";
    }

    @net.rmc.Extra
    @Override
    public double[] rmcNums() {
        return new double[] {this.speedModifier};
    }
}
