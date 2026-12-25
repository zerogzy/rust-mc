package net.rmc;

import net.minecraft.world.entity.ai.goal.Goal;
import rmc.bridge.Mobs;

/**
 * 引擎里有实现的原版 Goal 的共同父类（原版没有这一层）。这些类在 Java 里只记构造参数，注册时变成引擎的 Goal；
 * 模组的子类调 `super.canUse()` 这些时落到这里，回到引擎那条的实现（compat-bridge-4 design.md D4）。
 */
@Extra
public abstract class EngineGoal extends Goal {
    /** 引擎的 `Goal` 枚举里的名字。 */
    public abstract String rmcKind();

    /** 构造参数里的数，最多 4 个；含义见 `crates/jvmbridge/src/mob.rs`。 */
    public double[] rmcNums() {
        return new double[0];
    }

    /** 构造参数里的实体类或物品，换成了名字（多个用逗号隔开）。 */
    public String rmcText() {
        return "";
    }

    @Override
    public boolean canUse() {
        return Mobs.superGoal(0);
    }

    @Override
    public boolean canContinueToUse() {
        return Mobs.superGoal(1);
    }

    @Override
    public void start() {
        Mobs.superGoal(2);
    }

    @Override
    public void stop() {
        Mobs.superGoal(3);
    }

    @Override
    public void tick() {
        Mobs.superGoal(4);
    }

    @Override
    public boolean isInterruptable() {
        return Mobs.superGoal(5);
    }

    @Override
    public boolean requiresUpdateEveryTick() {
        return Mobs.superGoal(6);
    }
}
