package net.minecraft.world.entity.ai.goal;

import net.minecraft.world.entity.LivingEntity;
import net.minecraft.world.entity.PathfinderMob;
import net.rmc.EngineGoal;
import rmc.bridge.Mobs;

/** 只记参数，跑在引擎里（见 {@link EngineGoal}）。带谓词的构造函数没有。 */
public class AvoidEntityGoal<T extends LivingEntity> extends EngineGoal {
    protected final PathfinderMob mob;
    protected final float maxDist;
    protected final Class<T> avoidClass;
    private final double walkSpeedModifier;
    private final double sprintSpeedModifier;

    public AvoidEntityGoal(PathfinderMob mob, Class<T> avoidClass, float maxDist, double walkSpeedModifier, double sprintSpeedModifier) {
        this.mob = mob;
        this.avoidClass = avoidClass;
        this.maxDist = maxDist;
        this.walkSpeedModifier = walkSpeedModifier;
        this.sprintSpeedModifier = sprintSpeedModifier;
    }

    @net.rmc.Extra
    @Override
    public String rmcKind() {
        return "AvoidEntity";
    }

    @net.rmc.Extra
    @Override
    public double[] rmcNums() {
        return new double[] {this.maxDist, this.walkSpeedModifier, this.sprintSpeedModifier};
    }

    @net.rmc.Extra
    @Override
    public String rmcText() {
        return Mobs.typeName(this.avoidClass);
    }
}
