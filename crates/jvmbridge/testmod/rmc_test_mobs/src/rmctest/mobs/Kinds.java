package rmctest.mobs;

import java.util.EnumSet;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.world.entity.AgeableMob;
import net.minecraft.world.entity.EntityType;
import net.minecraft.world.entity.PathfinderMob;
import net.minecraft.world.entity.ai.goal.FloatGoal;
import net.minecraft.world.entity.ai.goal.Goal;
import net.minecraft.world.entity.ai.goal.PanicGoal;
import net.minecraft.world.entity.animal.Animal;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.level.Level;

/** hopper 以外的几种，各看一件事。 */
final class Kinds {
    private Kinds() {}

    /** 共用的两个必须实现的方法。 */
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
            return false;
        }
    }

    /** 只有原版 Goal：跑起来不该进 JVM。 */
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

    /** 幼年才逃：`canUse` 是 `mob.isBaby() && super.canUse()`。开始一次说一行 `scaredy start id=…`。 */
    static class Scaredy extends Base {
        Scaredy(EntityType<Scaredy> type, Level level) {
            super(type, level);
        }

        @Override
        protected void registerGoals() {
            this.goalSelector.addGoal(1, new BabyPanic(this));
        }
    }

    static class BabyPanic extends PanicGoal {
        private final PathfinderMob owner;

        BabyPanic(PathfinderMob mob) {
            super(mob, 1.25);
            this.owner = mob;
        }

        @Override
        public boolean canUse() {
            return this.owner.isBaby() && super.canUse();
        }

        @Override
        public void start() {
            MobsMod.say("scaredy start id=" + this.owner.getId());
            super.start();
        }
    }

    /** 进世界 10 刻以后跳。开始一次说一行 `jumper start id=…`。 */
    static class Jumper extends Base {
        Jumper(EntityType<Jumper> type, Level level) {
            super(type, level);
        }

        @Override
        protected void registerGoals() {
            this.goalSelector.addGoal(1, new Hop(this));
        }
    }

    static class Hop extends Goal {
        private final Jumper mob;

        Hop(Jumper mob) {
            this.mob = mob;
            this.setFlags(EnumSet.of(Goal.Flag.JUMP));
        }

        @Override
        public boolean canUse() {
            if (MobsMod.throwCanUse) {
                throw new IllegalStateException("开关 throw_can_use 开着");
            }
            return this.mob.tickCount >= 10;
        }

        @Override
        public boolean canContinueToUse() {
            return false;
        }

        @Override
        public void start() {
            MobsMod.say("jumper start id=" + this.mob.getId());
            this.mob.getJumpControl().jump();
        }
    }

    /** 开始时让导航往 x 正方向走 4 格，只走一次。 */
    static class Walker extends Base {
        Walker(EntityType<Walker> type, Level level) {
            super(type, level);
        }

        @Override
        protected void registerGoals() {
            this.goalSelector.addGoal(1, new GoEast(this));
        }
    }

    static class GoEast extends Goal {
        private final Walker mob;
        private boolean went;

        GoEast(Walker mob) {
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
            boolean ok = this.mob.getNavigation().moveTo(this.mob.getX() + 4.0, this.mob.getY(), this.mob.getZ(), 1.0);
            MobsMod.say("walker moveTo=" + ok);
        }
    }

    /** 造不出来的。 */
    static class Broken extends Base {
        Broken(EntityType<Broken> type, Level level) {
            super(type, level);
            throw new IllegalStateException("broken 造不出来");
        }
    }
}
