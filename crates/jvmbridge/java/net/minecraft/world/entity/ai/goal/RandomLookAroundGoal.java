package net.minecraft.world.entity.ai.goal;

import net.minecraft.world.entity.Mob;
import net.rmc.EngineGoal;

/** 只记参数，跑在引擎里（见 {@link EngineGoal}）。 */
public class RandomLookAroundGoal extends EngineGoal {
    private final Mob mob;

    public RandomLookAroundGoal(Mob mob) {
        this.mob = mob;
    }

    @net.rmc.Extra
    @Override
    public String rmcKind() {
        return "RandomLookAround";
    }
}
