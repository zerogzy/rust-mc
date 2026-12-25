package net.minecraft.world.entity.ai.goal.target;

import net.minecraft.world.entity.LivingEntity;
import net.minecraft.world.entity.Mob;
import rmc.bridge.Mobs;

/** 只记参数，跑在引擎里。带间隔、选择器的构造函数没有。 */
public class NearestAttackableTargetGoal<T extends LivingEntity> extends TargetGoal {
    protected final Class<T> targetType;

    public NearestAttackableTargetGoal(Mob mob, Class<T> targetType, boolean mustSee) {
        super(mob, mustSee);
        this.targetType = targetType;
    }

    @net.rmc.Extra
    @Override
    public String rmcKind() {
        return "NearestAttackableTarget";
    }

    @net.rmc.Extra
    @Override
    public double[] rmcNums() {
        return new double[] {this.mustSee ? 1.0 : 0.0};
    }

    @net.rmc.Extra
    @Override
    public String rmcText() {
        return Mobs.typeName(this.targetType);
    }
}
