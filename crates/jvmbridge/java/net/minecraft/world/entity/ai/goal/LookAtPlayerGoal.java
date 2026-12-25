package net.minecraft.world.entity.ai.goal;

import net.minecraft.world.entity.LivingEntity;
import net.minecraft.world.entity.Mob;
import net.minecraft.world.entity.player.Player;
import net.rmc.EngineGoal;
import net.rmc.Todo;

/** 只记参数，跑在引擎里（见 {@link EngineGoal}）。引擎只会看玩家，概率固定是 0.02。 */
public class LookAtPlayerGoal extends EngineGoal {
    protected final Mob mob;
    protected final float lookDistance;
    protected final float probability;
    protected final Class<? extends LivingEntity> lookAtType;

    public LookAtPlayerGoal(Mob mob, Class<? extends LivingEntity> lookAtType, float lookDistance) {
        this(mob, lookAtType, lookDistance, 0.02F);
    }

    public LookAtPlayerGoal(Mob mob, Class<? extends LivingEntity> lookAtType, float lookDistance, float probability) {
        this.mob = mob;
        this.lookAtType = lookAtType;
        this.lookDistance = lookDistance;
        this.probability = probability;
        if (lookAtType != Player.class) {
            Todo.once("LookAtPlayerGoal 看玩家以外的实体（" + lookAtType.getName() + "）");
        }
    }

    @net.rmc.Extra
    @Override
    public String rmcKind() {
        return "LookAtPlayer";
    }

    @net.rmc.Extra
    @Override
    public double[] rmcNums() {
        return new double[] {this.lookDistance};
    }
}
