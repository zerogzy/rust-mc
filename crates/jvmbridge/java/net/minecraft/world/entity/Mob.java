package net.minecraft.world.entity;

import java.util.ArrayList;
import java.util.List;
import net.minecraft.core.BlockPos;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.sounds.SoundEvent;
import net.minecraft.world.DifficultyInstance;
import net.minecraft.world.InteractionHand;
import net.minecraft.world.InteractionResult;
import net.minecraft.world.entity.ai.attributes.AttributeSupplier;
import net.minecraft.world.entity.ai.control.JumpControl;
import net.minecraft.world.entity.ai.control.LookControl;
import net.minecraft.world.entity.ai.goal.GoalSelector;
import net.minecraft.world.entity.ai.navigation.PathNavigation;
import net.minecraft.world.entity.player.Player;
import net.minecraft.world.level.Level;
import net.minecraft.world.level.ServerLevelAccessor;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.phys.Vec3;
import net.rmc.Extra;
import rmc.bridge.Mobs;
import rmc.bridge.Native;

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
    private boolean rmcEngineTravel;
    private List<SoundEvent> rmcHeard;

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

    // ---- 引擎早就有的回调（openspec 变更 bridge-hooks，design.md D5～D7） ----

    /** 原版的这一段（跟随距离的随机加成、惯用手）引擎在调之前做过了。 */
    public SpawnGroupData finalizeSpawn(
            ServerLevelAccessor level, DifficultyInstance difficulty, EntitySpawnReason spawnReason, SpawnGroupData groupData) {
        return groupData;
    }

    /** 引擎自己的那一半：喂食、驯服、骑。 */
    protected InteractionResult mobInteract(Player player, InteractionHand hand) {
        return Native.mobSuperInteract() ? InteractionResult.SUCCESS_SERVER : InteractionResult.PASS;
    }

    protected void customServerAiStep(ServerLevel level) {}

    /** super：这一刻交给引擎挪。 */
    @Override
    public void travel(Vec3 input) {
        this.rmcEngineTravel = true;
    }

    /** 引擎里那只的速度和位置就是它的，在回调里读写当场生效。 */
    @Extra
    @Override
    public boolean rmcTouching() {
        return true;
    }

    @Override
    public void setPos(double x, double y, double z) {
        super.setPos(x, y, z);
        if (this.rmcId != NO_TARGET) {
            Native.mobSetPos(x, y, z);
        }
    }

    @Override
    public void move(MoverType moverType, Vec3 delta) {
        double[] p = this.rmcId == NO_TARGET ? null : Native.mobMove(delta.x, delta.y, delta.z);
        if (p != null) {
            super.setPos(p[0], p[1], p[2]);
        }
    }

    /** 注册时在原型上问脚步声：记下它放的，不真的放。 */
    @Override
    public void playSound(SoundEvent sound, float volume, float pitch) {
        if (this.rmcHeard != null) {
            this.rmcHeard.add(sound);
        } else {
            super.playSound(sound, volume, pitch);
        }
    }

    @Extra
    public final List<SoundEvent> rmcStepSounds(BlockState on) {
        this.rmcHeard = new ArrayList<>();
        try {
            this.playStepSound(BlockPos.ZERO, on);
            return this.rmcHeard;
        } finally {
            this.rmcHeard = null;
        }
    }

    /** 引擎的 travel 该不该走：模组的方法里调了 super 才走。 */
    @Extra
    public final boolean rmcTravel(Vec3 input) {
        this.rmcEngineTravel = false;
        this.travel(input);
        return this.rmcEngineTravel;
    }

    @Extra
    public final void rmcCustomServerAiStep() {
        this.customServerAiStep(ServerLevel.INSTANCE);
    }

    @Extra
    public final InteractionResult rmcInteract(Player player, InteractionHand hand) {
        return this.mobInteract(player, hand);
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
