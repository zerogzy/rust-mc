package net.minecraft.world.entity;

import java.util.ArrayList;
import java.util.List;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Direction;
import net.minecraft.core.Holder;
import net.minecraft.core.TypedInstance;
import net.minecraft.network.chat.Component;
import net.minecraft.network.syncher.SynchedEntityData;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.sounds.SoundEvent;
import net.minecraft.sounds.SoundSource;
import net.minecraft.util.RandomSource;
import net.minecraft.world.Nameable;
import net.minecraft.world.damagesource.DamageSource;
import net.minecraft.world.level.Level;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.storage.ValueInput;
import net.minecraft.world.level.storage.ValueOutput;
import net.minecraft.world.phys.AABB;
import net.minecraft.world.phys.Vec3;
import net.rmc.Extra;
import net.rmc.Todo;
import rmc.bridge.Entities;
import rmc.bridge.Native;
import rmc.bridge.People;

/**
 * 三种：做这件事的玩家（数字现问引擎）；事件、生成得到的生物（一份快照，改动按编号交命令）；模组自己的实体，只在 Java
 * 这边有（{@link Entities}）。
 */
public abstract class Entity implements Nameable, TypedInstance<EntityType<?>> {
    /** 引擎里没有对应的（重生以前的玩家、刚下令生成的生物、模组自己的实体），改动什么都不做。 */
    @Extra
    public static final int NO_TARGET = Integer.MIN_VALUE;

    /** 引擎里的玩家和生物（快照）是 null。 */
    protected final SynchedEntityData entityData;
    private final EntityType<?> type;
    /** 模组自己的实体的编号；别的是 0，不用。 */
    private final int ownId;
    private Vec3 position = Vec3.ZERO;
    /** 上一刻的位置。走桥的生物每次进 Java 前由引擎填（compat-bridge-4 design.md D3），别的实体一直是 0。 */
    public double xo;
    public double yo;
    public double zo;
    /** 进世界以后过了几刻；走桥的生物由引擎填。 */
    public int tickCount;
    private boolean inWater;
    private boolean onGround;
    public boolean noPhysics;
    private float yRot;
    private float xRot;
    /** 只有服务端改，客户端也看。 */
    private volatile Entity vehicle;
    private volatile List<Entity> passengers = List.of();
    private RemovalReason removalReason;

    /** 引擎里的玩家和生物。 */
    @Extra
    protected Entity() {
        this.type = null;
        this.ownId = 0;
        this.entityData = null;
    }

    /** 模组自己的实体。 */
    public Entity(EntityType<?> type, Level level) {
        this.type = type;
        this.ownId = Entities.newId();
        SynchedEntityData.Builder data = new SynchedEntityData.Builder();
        this.defineSynchedData(data);
        this.entityData = data.build();
    }

    /** 命令作用在谁身上：引擎里的实体编号（生物从 1 往上，玩家从 -1 往下），或者 {@link #NO_TARGET}。 */
    @Extra
    public int rmcTarget() {
        return NO_TARGET;
    }

    /** 是引擎里在场的玩家，不管现在在不在处理他的事。 */
    @Extra
    public final boolean rmcPresent() {
        int target = this.rmcTarget();
        return target < 0 && target != NO_TARGET;
    }

    public EntityType<?> getType() {
        return this.type;
    }

    /** 引擎的玩家和生物没有自己的名字，都是种类的名字。 */
    @Override
    public Component getName() {
        return Component.translatable(this.getType().getDescriptionId());
    }

    @Override
    public Holder<EntityType<?>> typeHolder() {
        return this.getType().builtInRegistryHolder();
    }

    public Vec3 position() {
        return this.position;
    }

    /** 只有模组自己的实体能这样挪。 */
    public void setPos(double x, double y, double z) {
        if (this.type == null) {
            Todo.once("挪动玩家和引擎的生物（Entity.setPos）");
            return;
        }
        this.position = new Vec3(x, y, z);
    }

    public final void setPos(Vec3 pos) {
        this.setPos(pos.x, pos.y, pos.z);
    }

    /**
     * 引擎把这只生物现在的样子填进来。
     *
     * @param v 位置 3 个、上一刻的位置 3 个、身体朝向、俯仰、进世界几刻、在不在水里、落没落地
     */
    @Extra
    public void rmcFill(double[] v) {
        this.position = new Vec3(v[0], v[1], v[2]);
        this.xo = v[3];
        this.yo = v[4];
        this.zo = v[5];
        this.yRot = (float) v[6];
        this.xRot = (float) v[7];
        this.tickCount = (int) v[8];
        this.inWater = v[9] != 0.0;
        this.onGround = v[10] != 0.0;
    }

    /** 引擎的生物不会着火（compat-bridge-4 design.md D3）。 */
    public boolean isOnFire() {
        return false;
    }

    public boolean isInWater() {
        return this.inWater;
    }

    public boolean onGround() {
        return this.onGround;
    }

    public BlockPos blockPosition() {
        Vec3 p = this.position();
        return BlockPos.containing(p.x, p.y, p.z);
    }

    public final AABB getBoundingBox() {
        Vec3 p = this.position();
        double half = this.getType().getWidth() / 2.0;
        return new AABB(p.x - half, p.y, p.z - half, p.x + half, p.y + this.getType().getHeight(), p.z + half);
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

    /** 玩家和生物是引擎里的编号，玩家的是负数；模组自己的实体从 0x40000000 起。 */
    public int getId() {
        return this.ownId != 0 ? this.ownId : this.rmcTarget();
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

    public boolean isSpectator() {
        return false;
    }

    public SoundSource getSoundSource() {
        return SoundSource.NEUTRAL;
    }

    public void playSound(SoundEvent sound, float volume, float pitch) {
        Vec3 p = this.position();
        this.level().playSound(null, p.x, p.y, p.z, sound, this.getSoundSource(), volume, pitch);
    }

    public boolean isAlive() {
        return this.type != null ? !this.isRemoved() : this.rmcTarget() != NO_TARGET;
    }

    // ---- 模组自己的实体 ----

    /** 原版 baseTick 里的火、水、传送门这些没有。 */
    public void tick() {}

    /** 同步数据：只有一份，不用同步，就是实体上的一张表（见 {@link SynchedEntityData}）。构造函数里调一次，和原版一样。 */
    protected void defineSynchedData(SynchedEntityData.Builder entityData) {}

    public SynchedEntityData getEntityData() {
        return this.entityData;
    }

    /** 存档：走桥的生物在存档、读档时调（compat-bridge-4 design.md D3）；只在 Java 这边有的实体还不存。 */
    protected void readAdditionalSaveData(ValueInput input) {}

    protected void addAdditionalSaveData(ValueOutput output) {}

    @Extra
    public final void rmcLoad(ValueInput input) {
        this.readAdditionalSaveData(input);
    }

    @Extra
    public final void rmcSave(ValueOutput output) {
        this.addAdditionalSaveData(output);
    }

    // ---- 骑乘 ----

    public Entity getVehicle() {
        return this.vehicle;
    }

    public boolean isPassenger() {
        return this.vehicle != null;
    }

    public final List<Entity> getPassengers() {
        return this.passengers;
    }

    public Entity getFirstPassenger() {
        return this.passengers.isEmpty() ? null : this.passengers.getFirst();
    }

    public boolean isVehicle() {
        return !this.passengers.isEmpty();
    }

    public final boolean startRiding(Entity entity) {
        return this.startRiding(entity, false, true);
    }

    /** 能坐的只有现在的玩家，坐的只有模组自己的实体。 */
    public boolean startRiding(Entity entityToRide, boolean force, boolean sendEventAndTriggers) {
        if (entityToRide == this.vehicle) {
            return false;
        }
        if (this != People.current() || entityToRide.type == null) {
            Todo.once("玩家坐模组实体以外的骑乘（Entity.startRiding）");
            return false;
        }
        if (!force && !(this.canRide(entityToRide) && entityToRide.passengers.isEmpty())) {
            return false;
        }
        Vec3 at = entityToRide.position();
        if (!Native.ride(entityToRide.getId(), at.x, at.y + entityToRide.type.getHeight(), at.z)) {
            return false;
        }
        this.stopRiding();
        this.vehicle = entityToRide;
        List<Entity> all = new ArrayList<>(entityToRide.passengers);
        all.add(this);
        entityToRide.passengers = List.copyOf(all);
        return true;
    }

    /** 没有下来以后 60 刻不能再坐的冷却：能坐的只有玩家，原版的 Player.removeVehicle 把它清成 0。 */
    protected boolean canRide(Entity vehicle) {
        return !this.isShiftKeyDown();
    }

    public void stopRiding() {
        this.rmcLeave();
    }

    /** 解开两边的关系。返回本来坐没坐着。 */
    @Extra
    public final boolean rmcLeave() {
        Entity old = this.vehicle;
        if (old == null) {
            return false;
        }
        this.vehicle = null;
        old.passengers = old.passengers.stream().filter(p -> p != this).toList();
        return true;
    }

    public void ejectPassengers() {
        this.passengers.forEach(Entity::stopRiding);
    }

    // ---- 去掉 ----

    public void remove(RemovalReason reason) {
        this.setRemoved(reason);
    }

    public final boolean isRemoved() {
        return this.removalReason != null;
    }

    public RemovalReason getRemovalReason() {
        return this.removalReason;
    }

    public final void setRemoved(RemovalReason reason) {
        if (this.removalReason == null) {
            this.removalReason = reason;
        }
        if (this.removalReason.shouldDestroy()) {
            this.stopRiding();
        }
        this.getPassengers().forEach(Entity::stopRiding);
    }

    /** 从世界里拿走，不算死。 */
    public final void discard() {
        if (this.type != null) {
            this.remove(RemovalReason.DISCARDED);
        } else if (this.rmcTarget() >= 0) {
            Native.removeMob(this.rmcTarget());
        }
    }

    public enum RemovalReason {
        KILLED(true, false),
        DISCARDED(true, false),
        UNLOADED_TO_CHUNK(false, true),
        UNLOADED_WITH_PLAYER(false, false),
        CHANGED_DIMENSION(false, false);

        private final boolean destroy;
        private final boolean save;

        RemovalReason(boolean destroy, boolean save) {
            this.destroy = destroy;
            this.save = save;
        }

        public boolean shouldDestroy() {
            return this.destroy;
        }

        public boolean shouldSave() {
            return this.save;
        }
    }

    // ---- 对玩家的命令 ----

    public final void igniteForSeconds(float numberOfSeconds) {
        this.igniteForTicks((int) Math.floor(numberOfSeconds * 20.0F));
    }

    /** 引擎按秒点燃，不满一秒进一；原版点燃会清掉冻结。 */
    public void igniteForTicks(int numberOfTicks) {
        if (!this.player("Entity.igniteForSeconds")) {
            return;
        }
        if (numberOfTicks > 0) {
            Native.fire(this.rmcTarget(), (numberOfTicks + 19) / 20);
        }
        Native.freeze(this.rmcTarget(), 0);
    }

    public void setTicksFrozen(int ticks) {
        if (this.player("Entity.setTicksFrozen")) {
            Native.freeze(this.rmcTarget(), ticks);
        }
    }

    public void clearFreeze() {
        this.setTicksFrozen(0);
    }

    public final void hurt(DamageSource source, float damage) {
        this.hurtServer(ServerLevel.INSTANCE, source, damage);
    }

    /** 引擎正拿它踩着、碰着方块（stepOn、entityInside）：受伤、改速度当场做（openspec 变更 bridge-hooks，design.md D2）。 */
    @Extra
    public boolean rmcTouching() {
        return false;
    }

    public void move(MoverType moverType, Vec3 delta) {
        Todo.once("挪动玩家和引擎的生物（Entity.move）");
    }

    /** 引擎的脚步声是固定的名字，注册时问一次（openspec 变更 bridge-hooks，design.md D7）。 */
    protected void playStepSound(BlockPos pos, BlockState blockState) {}

    public Vec3 getDeltaMovement() {
        double[] v = this.rmcTouching() ? Native.motionTouching() : null;
        if (v == null) {
            Todo.once("在 stepOn、entityInside 以外读实体的速度（Entity.getDeltaMovement）");
            return Vec3.ZERO;
        }
        return new Vec3(v[0], v[1], v[2]);
    }

    public void setDeltaMovement(Vec3 deltaMovement) {
        this.setDeltaMovement(deltaMovement.x, deltaMovement.y, deltaMovement.z);
    }

    public void setDeltaMovement(double xd, double yd, double zd) {
        if (!this.rmcTouching() || !Native.setMotionTouching(xd, yd, zd)) {
            Todo.once("在 stepOn、entityInside 以外改实体的速度（Entity.setDeltaMovement）");
        }
    }

    /** 踩着、碰着方块时按来源的种类算；别的时候伤害的种类引擎还分不了，都算魔法伤害。 */
    public boolean hurtServer(ServerLevel level, DamageSource source, float damage) {
        int hit = this.rmcTouching() ? Native.hurtTouching(source.getMsgId(), damage) : -1;
        if (hit >= 0) {
            return hit != 0;
        }
        if (!this.player("Entity.hurt")) {
            return false;
        }
        Native.damage(this.rmcTarget(), damage);
        return true;
    }

    /** 是在场的玩家；是生物时写一次"还没有对应的功能"。 */
    private boolean player(String what) {
        if (this.rmcTarget() >= 0) {
            Todo.once("对生物的 " + what);
        }
        return this.rmcPresent();
    }
}
