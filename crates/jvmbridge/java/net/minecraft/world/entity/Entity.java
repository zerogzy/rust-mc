package net.minecraft.world.entity;

import net.minecraft.core.BlockPos;
import net.minecraft.core.Direction;
import net.minecraft.core.Holder;
import net.minecraft.core.TypedInstance;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.sounds.SoundEvent;
import net.minecraft.sounds.SoundSource;
import net.minecraft.util.RandomSource;
import net.minecraft.world.damagesource.DamageSource;
import net.minecraft.world.level.Level;
import net.minecraft.world.phys.Vec3;
import net.rmc.Extra;
import net.rmc.Todo;
import rmc.bridge.Native;

/** 两种：做这件事的玩家（数字现问引擎），和事件、生成得到的生物（一份快照，改动按编号交命令）。 */
public abstract class Entity implements TypedInstance<EntityType<?>> {
    /** {@link #rmcTarget()}：玩家。 */
    @Extra
    public static final int PLAYER_TARGET = -1;
    /** 引擎里没有对应的（重生以前的玩家、刚下令生成的生物），改动什么都不做。 */
    @Extra
    public static final int NO_TARGET = -2;

    private float yRot;
    private float xRot;

    @Extra
    protected Entity() {}

    /** 命令作用在谁身上：生物的编号，或者上面两个。 */
    @Extra
    public abstract int rmcTarget();

    public abstract EntityType<?> getType();

    @Override
    public Holder<EntityType<?>> typeHolder() {
        return this.getType().builtInRegistryHolder();
    }

    public abstract Vec3 position();

    public BlockPos blockPosition() {
        Vec3 p = this.position();
        return BlockPos.containing(p.x, p.y, p.z);
    }

    public final double getX() {
        return this.position().x;
    }

    public final double getY() {
        return this.position().y;
    }

    public final double getZ() {
        return this.position().z;
    }

    /** 玩家是 -1；生物是引擎里的编号。 */
    public int getId() {
        return this.rmcTarget();
    }

    public Level level() {
        return ServerLevel.INSTANCE;
    }

    public RandomSource getRandom() {
        return this.level().getRandom();
    }

    public float getYRot() {
        return this.yRot;
    }

    public void setYRot(float yRot) {
        this.yRot = yRot;
    }

    public float getXRot() {
        return this.xRot;
    }

    public void setXRot(float xRot) {
        this.xRot = xRot;
    }

    public Direction getDirection() {
        return Direction.fromYRot(this.getYRot());
    }

    public boolean isShiftKeyDown() {
        return false;
    }

    public boolean isCrouching() {
        return this.isShiftKeyDown();
    }

    public SoundSource getSoundSource() {
        return SoundSource.NEUTRAL;
    }

    public void playSound(SoundEvent sound, float volume, float pitch) {
        Vec3 p = this.position();
        this.level().playSound(null, p.x, p.y, p.z, sound, this.getSoundSource(), volume, pitch);
    }

    public boolean isAlive() {
        return this.rmcTarget() != NO_TARGET;
    }

    public final void igniteForSeconds(float numberOfSeconds) {
        this.igniteForTicks((int) Math.floor(numberOfSeconds * 20.0F));
    }

    /** 引擎按秒点燃，不满一秒进一；原版点燃会清掉冻结。 */
    public void igniteForTicks(int numberOfTicks) {
        if (!this.player("Entity.igniteForSeconds")) {
            return;
        }
        if (numberOfTicks > 0) {
            Native.fire((numberOfTicks + 19) / 20);
        }
        Native.freeze(0);
    }

    public void setTicksFrozen(int ticks) {
        if (this.player("Entity.setTicksFrozen")) {
            Native.freeze(ticks);
        }
    }

    public void clearFreeze() {
        this.setTicksFrozen(0);
    }

    public final void hurt(DamageSource source, float damage) {
        this.hurtServer(ServerLevel.INSTANCE, source, damage);
    }

    /** 伤害的种类引擎还分不了，都算魔法伤害。 */
    public boolean hurtServer(ServerLevel level, DamageSource source, float damage) {
        if (!this.player("Entity.hurt")) {
            return false;
        }
        Native.damage(damage);
        return true;
    }

    /** 从世界里拿走，不算死。 */
    public final void discard() {
        if (this.rmcTarget() >= 0) {
            Native.removeMob(this.rmcTarget());
        }
    }

    /** 是现在的玩家；是生物时写一次"还没有对应的功能"。 */
    private boolean player(String what) {
        if (this.rmcTarget() >= 0) {
            Todo.once("对生物的 " + what);
        }
        return this.rmcTarget() == PLAYER_TARGET;
    }
}
