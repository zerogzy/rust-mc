package net.minecraft.world.entity.ai.goal.target;

import java.util.ArrayList;
import java.util.List;
import net.minecraft.world.entity.PathfinderMob;
import rmc.bridge.Mobs;

/** 只记参数，跑在引擎里。`setAlertOthers` 的例外名单引擎没有，只记"叫不叫同伴"。 */
public class HurtByTargetGoal extends TargetGoal {
    private final Class<?>[] toIgnoreDamage;
    private boolean alertSameType;

    public HurtByTargetGoal(PathfinderMob mob, Class<?>... ignoreDamageFromTheseTypes) {
        super(mob, true);
        this.toIgnoreDamage = ignoreDamageFromTheseTypes;
    }

    public HurtByTargetGoal setAlertOthers(Class<?>... exceptTheseTypes) {
        this.alertSameType = true;
        return this;
    }

    @net.rmc.Extra
    @Override
    public String rmcKind() {
        return "HurtByTarget";
    }

    @net.rmc.Extra
    @Override
    public double[] rmcNums() {
        return new double[] {this.alertSameType ? 1.0 : 0.0};
    }

    @net.rmc.Extra
    @Override
    public String rmcText() {
        List<String> names = new ArrayList<>();
        for (Class<?> c : this.toIgnoreDamage) {
            names.add(Mobs.typeName(c));
        }
        return String.join(",", names);
    }
}
