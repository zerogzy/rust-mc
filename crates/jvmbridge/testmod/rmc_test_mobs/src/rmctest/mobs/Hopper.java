package rmctest.mobs;

import net.minecraft.core.BlockPos;
import net.minecraft.network.syncher.EntityDataAccessor;
import net.minecraft.network.syncher.EntityDataSerializers;
import net.minecraft.network.syncher.SynchedEntityData;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.sounds.SoundEvent;
import net.minecraft.world.damagesource.DamageSource;
import net.minecraft.world.entity.AgeableMob;
import net.minecraft.world.entity.EntityDimensions;
import net.minecraft.world.entity.EntityType;
import net.minecraft.world.entity.Pose;
import net.minecraft.world.entity.ai.goal.FloatGoal;
import net.minecraft.world.entity.ai.goal.LookAtPlayerGoal;
import net.minecraft.world.entity.ai.goal.PanicGoal;
import net.minecraft.world.entity.ai.goal.TemptGoal;
import net.minecraft.world.entity.animal.Animal;
import net.minecraft.world.entity.player.Player;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.item.Items;
import net.minecraft.world.level.Level;
import net.minecraft.world.level.LevelReader;
import net.minecraft.world.level.block.Blocks;
import net.minecraft.world.level.storage.ValueInput;
import net.minecraft.world.level.storage.ValueOutput;

/** 规格里的那只：类里能重写的回调都重写了，Goal 只有原版的四条。 */
public class Hopper extends Animal {
    private static final EntityDataAccessor<Integer> DATA = SynchedEntityData.defineId(Hopper.class, EntityDataSerializers.INT);

    /** `aiStep` 每刻加一，存档里叫 Hops；渲染器把它放进渲染状态。 */
    int hops;

    public Hopper(EntityType<? extends Hopper> type, Level level) {
        super(type, level);
        if (MobsMod.slowBuild) {
            MobsMod.say("build asleep");
            try {
                Thread.sleep(500);
            } catch (InterruptedException e) {
                throw new IllegalStateException(e);
            }
            MobsMod.say("build awake");
        }
    }

    @Override
    protected void defineSynchedData(SynchedEntityData.Builder entityData) {
        super.defineSynchedData(entityData);
        entityData.define(DATA, 7);
    }

    @Override
    protected void registerGoals() {
        this.goalSelector.addGoal(0, new FloatGoal(this));
        this.goalSelector.addGoal(2, new PanicGoal(this, 1.25));
        this.goalSelector.addGoal(5, new TemptGoal(this, 1.0, s -> s.is(Items.WHEAT), false));
        this.goalSelector.addGoal(7, new LookAtPlayerGoal(this, Player.class, 6.0F));
    }

    /** 一刻说一行：`aiStep id=… x=… z=… baby=… hops=…（加过以后的） data=…（加过以后的）`。 */
    @Override
    public void aiStep() {
        super.aiStep();
        if (MobsMod.throwAiStep) {
            throw new IllegalStateException("开关 throw_ai_step 开着");
        }
        if (MobsMod.slowAiStep) {
            MobsMod.say("aiStep asleep");
            try {
                Thread.sleep(500);
            } catch (InterruptedException e) {
                throw new IllegalStateException(e);
            }
            MobsMod.say("aiStep awake");
        }
        this.hops++;
        int data = this.entityData.get(DATA) + 1;
        this.entityData.set(DATA, data);
        MobsMod.say("aiStep id=" + this.getId() + " x=" + this.getX() + " z=" + this.getZ() + " baby=" + this.isBaby() + " hops=" + this.hops
            + " data=" + data);
    }

    /** 脚下是石头 10，否则照 Animal。 */
    @Override
    public float getWalkTargetValue(BlockPos pos, LevelReader level) {
        return level.getBlockState(pos.below()).is(Blocks.STONE) ? 10.0F : super.getWalkTargetValue(pos, level);
    }

    @Override
    protected boolean shouldDropLoot(ServerLevel level) {
        return false;
    }

    @Override
    public boolean isFood(ItemStack itemStack) {
        return itemStack.is(Items.WHEAT);
    }

    /** 引擎不调它：注册时该有一条警告。 */
    @Override
    public AgeableMob getBreedOffspring(ServerLevel level, AgeableMob partner) {
        return null;
    }

    @Override
    protected EntityDimensions getDefaultDimensions(Pose pose) {
        return this.isBaby() ? this.getType().getDimensions().scale(0.5F).withEyeHeight(0.3F) : super.getDefaultDimensions(pose);
    }

    @Override
    protected SoundEvent getAmbientSound() {
        return this.isBaby() ? MobsMod.BABY.get() : MobsMod.SAY.get();
    }

    @Override
    protected SoundEvent getHurtSound(DamageSource source) {
        return MobsMod.HURT.get();
    }

    @Override
    protected void addAdditionalSaveData(ValueOutput output) {
        super.addAdditionalSaveData(output);
        output.putInt("Hops", this.hops);
    }

    @Override
    protected void readAdditionalSaveData(ValueInput input) {
        super.readAdditionalSaveData(input);
        this.hops = input.getIntOr("Hops", 0);
    }
}
