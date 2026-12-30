package rmctest.mobhooks;

import java.util.EnumSet;
import net.minecraft.core.BlockPos;
import net.minecraft.network.syncher.EntityDataAccessor;
import net.minecraft.network.syncher.EntityDataSerializers;
import net.minecraft.network.syncher.SynchedEntityData;
import net.minecraft.resources.Identifier;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.sounds.SoundEvent;
import net.minecraft.tags.ItemTags;
import net.minecraft.world.DifficultyInstance;
import net.minecraft.world.InteractionHand;
import net.minecraft.world.InteractionResult;
import net.minecraft.world.damagesource.DamageSource;
import net.minecraft.world.effect.MobEffectInstance;
import net.minecraft.world.effect.MobEffects;
import net.minecraft.world.entity.AgeableMob;
import net.minecraft.world.entity.EntitySpawnReason;
import net.minecraft.world.entity.EntityType;
import net.minecraft.world.entity.Mob;
import net.minecraft.world.entity.MoverType;
import net.minecraft.world.entity.SpawnGroupData;
import net.minecraft.world.entity.ai.goal.FloatGoal;
import net.minecraft.world.entity.ai.goal.Goal;
import net.minecraft.world.entity.ai.goal.PanicGoal;
import net.minecraft.world.entity.animal.Animal;
import net.minecraft.world.entity.player.Player;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.item.Items;
import net.minecraft.world.level.Level;
import net.minecraft.world.level.ServerLevelAccessor;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.storage.ValueInput;
import net.minecraft.world.level.storage.ValueOutput;
import net.minecraft.world.phys.Vec3;

/** 各种测试生物。 */
final class Kinds {
    private Kinds() {}

    /** 共用的两个必须实现的方法；食物是小麦。 */
    abstract static class Base extends Animal {
        Base(EntityType<? extends Base> type, Level level) {
            super(type, level);
        }

        @Override
        public AgeableMob getBreedOffspring(ServerLevel level, AgeableMob partner) {
            return null;
        }

        @Override
        public boolean isFood(ItemStack itemStack) {
            return itemStack.is(Items.WHEAT);
        }
    }

    /** 规格列的方法一个都没重写，只有原版 Goal。 */
    static class Plain extends Base {
        Plain(EntityType<Plain> type, Level level) {
            super(type, level);
        }

        @Override
        protected void registerGoals() {
            this.goalSelector.addGoal(0, new FloatGoal(this));
            this.goalSelector.addGoal(1, new PanicGoal(this, 1.25));
        }
    }

    // ---------------- 每刻和移动 ----------------

    /** 三个方法各说一行："step customServerAiStep"、"step travel"、"step tick"（super 之后）。 */
    static class Order extends Base {
        Order(EntityType<? extends Order> type, Level level) {
            super(type, level);
        }

        @Override
        protected void customServerAiStep(ServerLevel level) {
            super.customServerAiStep(level);
            MobHooksMod.say("step customServerAiStep");
        }

        @Override
        public void travel(Vec3 input) {
            MobHooksMod.say("step travel");
            super.travel(input);
        }

        @Override
        public void tick() {
            super.tick();
            MobHooksMod.say("step tick");
        }
    }

    /** 另外重写 aiStep，super 之后说 "step aiStep"。 */
    static class OrderAll extends Order {
        OrderAll(EntityType<OrderAll> type, Level level) {
            super(type, level);
        }

        @Override
        public void aiStep() {
            super.aiStep();
            MobHooksMod.say("step aiStep");
        }
    }

    /** 目标是走到 x 正方向 8 格外，走一次，说 "go <找没找到路>"。没重写 travel（对照）。 */
    static class Walker extends Base {
        Walker(EntityType<? extends Walker> type, Level level) {
            super(type, level);
        }

        @Override
        protected void registerGoals() {
            this.goalSelector.addGoal(1, new GoFar(this));
        }
    }

    static class GoFar extends Goal {
        private final Mob mob;
        private boolean went;

        GoFar(Mob mob) {
            this.mob = mob;
            this.setFlags(EnumSet.of(Goal.Flag.MOVE));
        }

        @Override
        public boolean canUse() {
            return !this.went;
        }

        @Override
        public boolean canContinueToUse() {
            return !this.mob.getNavigation().isDone();
        }

        @Override
        public void start() {
            this.went = true;
            MobHooksMod.say("go " + this.mob.getNavigation().moveTo(this.mob.getX() + 8.0, this.mob.getY(), this.mob.getZ(), 1.0));
        }
    }

    /** 重写了 travel，里面只调 super。 */
    static class Strider extends Walker {
        Strider(EntityType<Strider> type, Level level) {
            super(type, level);
        }

        @Override
        public void travel(Vec3 input) {
            super.travel(input);
        }
    }

    /** travel 什么都不做。 */
    static class Frozen extends Walker {
        Frozen(EntityType<Frozen> type, Level level) {
            super(type, level);
        }

        @Override
        public void travel(Vec3 input) {}
    }

    /** travel 里不调 super，自己设速度再照它挪：每刻往 x 正方向 0.25 格。 */
    static class Glider extends Base {
        Glider(EntityType<Glider> type, Level level) {
            super(type, level);
        }

        @Override
        public void travel(Vec3 input) {
            this.setDeltaMovement(0.25, 0.0, 0.0);
            this.move(MoverType.SELF, this.getDeltaMovement());
        }
    }

    /** travel 里不调 super，自己设位置：每刻往 z 正方向 0.5 格。 */
    static class Slider extends Base {
        Slider(EntityType<Slider> type, Level level) {
            super(type, level);
        }

        @Override
        public void travel(Vec3 input) {
            this.setPos(this.getX(), this.getY(), this.getZ() + 0.5);
        }
    }

    // ---------------- 出生 ----------------

    /** 出生时说 "finalize <编号> <原因>"，原因是刷怪蛋时 variant（同步数据，随存档）设成 3；每刻说 "variant <编号> <variant>"。 */
    static class Finalizer extends Base {
        private static final EntityDataAccessor<Integer> VARIANT = SynchedEntityData.defineId(Finalizer.class, EntityDataSerializers.INT);

        Finalizer(EntityType<Finalizer> type, Level level) {
            super(type, level);
        }

        @Override
        protected void defineSynchedData(SynchedEntityData.Builder entityData) {
            super.defineSynchedData(entityData);
            entityData.define(VARIANT, 0);
        }

        @Override
        public SpawnGroupData finalizeSpawn(
                ServerLevelAccessor level, DifficultyInstance difficulty, EntitySpawnReason spawnReason, SpawnGroupData groupData) {
            MobHooksMod.say("finalize " + this.getId() + " " + spawnReason);
            if (spawnReason == EntitySpawnReason.SPAWN_ITEM_USE) {
                this.entityData.set(VARIANT, 3);
            }
            SpawnGroupData data = super.finalizeSpawn(level, difficulty, spawnReason, groupData);
            MobHooksMod.say("baby " + this.isBaby());
            return data;
        }

        @Override
        public void aiStep() {
            super.aiStep();
            MobHooksMod.say("variant " + this.getId() + " " + this.entityData.get(VARIANT));
        }

        @Override
        protected void addAdditionalSaveData(ValueOutput output) {
            super.addAdditionalSaveData(output);
            output.putInt("Variant", this.entityData.get(VARIANT));
        }

        @Override
        protected void readAdditionalSaveData(ValueInput input) {
            super.readAdditionalSaveData(input);
            this.entityData.set(VARIANT, input.getIntOr("Variant", 0));
        }
    }

    // ---------------- 右键 ----------------

    /** 每次说 "interact <手里的>"。木棍：发光，SUCCESS；probe_used：CONSUME；probe_pass：PASS；别的走 super。 */
    static class Toucher extends Base {
        Toucher(EntityType<Toucher> type, Level level) {
            super(type, level);
        }

        @Override
        protected InteractionResult mobInteract(Player player, InteractionHand hand) {
            ItemStack held = player.getItemInHand(hand);
            MobHooksMod.say("interact " + held.getItem());
            if (held.is(Items.STICK)) {
                this.addEffect(new MobEffectInstance(MobEffects.GLOWING, 200));
                return InteractionResult.SUCCESS;
            }
            if (held.is(MobHooksMod.PROBE_USED.get())) {
                return InteractionResult.CONSUME;
            }
            if (held.is(MobHooksMod.PROBE_PASS.get())) {
                return InteractionResult.PASS;
            }
            return super.mobInteract(player, hand);
        }
    }

    /** 先调 super，说 "super <它的结果算不算用掉>"，不管结果都返回 SUCCESS。 */
    static class Wrapper extends Base {
        Wrapper(EntityType<Wrapper> type, Level level) {
            super(type, level);
        }

        @Override
        protected InteractionResult mobInteract(Player player, InteractionHand hand) {
            MobHooksMod.say("super " + super.mobInteract(player, hand).consumesAction());
            return InteractionResult.SUCCESS;
        }
    }

    /** 调了 super 以后抛异常。 */
    static class LateThrower extends Base {
        LateThrower(EntityType<LateThrower> type, Level level) {
            super(type, level);
        }

        @Override
        protected InteractionResult mobInteract(Player player, InteractionHand hand) {
            super.mobInteract(player, hand);
            throw new IllegalStateException("喂完以后出错");
        }
    }

    /** 不调 super，说手里的是不是镐，返回 PASS。 */
    static class Refuser extends Base {
        Refuser(EntityType<Refuser> type, Level level) {
            super(type, level);
        }

        @Override
        protected InteractionResult mobInteract(Player player, InteractionHand hand) {
            MobHooksMod.say("pickaxe " + player.getItemInHand(hand).is(ItemTags.PICKAXES));
            return InteractionResult.PASS;
        }
    }

    // ---------------- 声音 ----------------

    static SoundEvent sound(String name) {
        return SoundEvent.createVariableRangeEvent(Identifier.fromNamespaceAndPath("minecraft", name));
    }

    /** 音量 0.4、音调是原来的一半，脚步声是猪的；会走 8 格。 */
    static class Quiet extends Walker {
        Quiet(EntityType<Quiet> type, Level level) {
            super(type, level);
        }

        @Override
        protected SoundEvent getAmbientSound() {
            return sound("entity.pig.ambient");
        }

        @Override
        protected SoundEvent getHurtSound(DamageSource source) {
            return sound("entity.pig.hurt");
        }

        @Override
        protected SoundEvent getDeathSound() {
            return sound("entity.pig.death");
        }

        @Override
        protected float getSoundVolume() {
            return 0.4F;
        }

        @Override
        public float getVoicePitch() {
            return super.getVoicePitch() * 0.5F;
        }

        @Override
        protected void playStepSound(BlockPos pos, BlockState blockState) {
            this.playSound(sound("entity.pig.step"), 0.15F, 1.0F);
        }
    }

    // ---------------- 抛异常 ----------------

    private static IllegalStateException bug() {
        return new IllegalStateException("测试用的错误");
    }

    /** 游戏里调的六个方法每次都抛异常。会走 8 格，有受伤声。 */
    static class Thrower extends Walker {
        Thrower(EntityType<Thrower> type, Level level) {
            super(type, level);
        }

        @Override
        protected SoundEvent getHurtSound(DamageSource source) {
            return sound("entity.pig.hurt");
        }

        @Override
        public void tick() {
            throw bug();
        }

        @Override
        protected void customServerAiStep(ServerLevel level) {
            throw bug();
        }

        @Override
        public void travel(Vec3 input) {
            throw bug();
        }

        @Override
        public SpawnGroupData finalizeSpawn(
                ServerLevelAccessor level, DifficultyInstance difficulty, EntitySpawnReason spawnReason, SpawnGroupData groupData) {
            throw bug();
        }

        @Override
        protected InteractionResult mobInteract(Player player, InteractionHand hand) {
            throw bug();
        }

        @Override
        protected float getSoundVolume() {
            throw bug();
        }
    }

    /** 注册时在原型上问的两个方法抛异常。 */
    static class BadSounds extends Base {
        BadSounds(EntityType<BadSounds> type, Level level) {
            super(type, level);
        }

        @Override
        public float getVoicePitch() {
            throw bug();
        }

        @Override
        protected void playStepSound(BlockPos pos, BlockState blockState) {
            throw bug();
        }
    }
}
