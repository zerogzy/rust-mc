package net.minecraft.world.entity;

import net.minecraft.server.level.ServerLevel;
import net.minecraft.sounds.SoundEvent;
import net.minecraft.world.entity.ai.attributes.AttributeSupplier;
import net.minecraft.world.entity.ai.control.JumpControl;
import net.minecraft.world.entity.ai.control.LookControl;
import net.minecraft.world.entity.ai.goal.GoalSelector;
import net.minecraft.world.entity.ai.navigation.PathNavigation;
import net.minecraft.world.level.Level;
import net.rmc.Extra;
import rmc.bridge.Mobs;

/**
 * 两种：引擎的生物在事件里的快照（net.rmc.MobShell）；模组的子类是一只走桥的生物在 Java 里的副本
 * （compat-bridge-4 design.md D3），引擎那只是主，每次进 Java 前把值填进来。
 */
public abstract class Mob extends LivingEntity {
    protected final GoalSelector goalSelector;
    protected final GoalSelector targetSelector;
    /** 引擎里的编号；原型和还没对上的是 {@link Entity#NO_TARGET}。 */
    private int rmcId = NO_TARGET;
    private boolean rmcBaby;
    private float rmcHealth = 1.0F;

    @Extra
    protected Mob() {
        this.goalSelector = null;
        this.targetSelector = null;
    }

    protected Mob(EntityType<? extends Mob> type, Level level) {
        super(type, level);
        this.goalSelector = new GoalSelector();
        this.targetSelector = new GoalSelector();
        if (level instanceof ServerLevel) {
            this.registerGoals();
        }
    }

    protected void registerGoals() {}

    public static AttributeSupplier.Builder createMobAttributes() {
        return LivingEntity.createLivingAttributes().add(net.minecraft.world.entity.ai.attributes.Attributes.FOLLOW_RANGE, 16.0);
    }

    protected SoundEvent getAmbientSound() {
        return null;
    }

    public int getAmbientSoundInterval() {
        return 80;
    }

    public PathNavigation getNavigation() {
        return PathNavigation.INSTANCE;
    }

    public LookControl getLookControl() {
        return LookControl.INSTANCE;
    }

    public JumpControl getJumpControl() {
        return JumpControl.INSTANCE;
    }

    /** 只分得出有没有目标：有的时候是一个不能用的壳。 */
    public LivingEntity getTarget() {
        return Mobs.hasTarget() ? new net.rmc.MobShell(null, NO_TARGET, this.position(), 1.0F) : null;
    }

    @Override
    public float getHealth() {
        return this.rmcHealth;
    }

    @net.rmc.Extra
    @Override
    public int rmcTarget() {
        return this.rmcId;
    }

    @Override
    public int getId() {
        return this.rmcId >= 0 ? this.rmcId : super.getId();
    }

    /** 引擎填：编号、是不是幼年、生命。 */
    @Extra
    public final void rmcFill(int id, boolean baby, float health) {
        this.rmcId = id;
        this.rmcBaby = baby;
        this.rmcHealth = health;
    }

    @Extra
    public final boolean rmcBaby() {
        return this.rmcBaby;
    }

    @Extra
    public final GoalSelector rmcGoals(boolean target) {
        return target ? this.targetSelector : this.goalSelector;
    }

    @Extra
    public final SoundEvent rmcAmbientSound() {
        return this.getAmbientSound();
    }
}
