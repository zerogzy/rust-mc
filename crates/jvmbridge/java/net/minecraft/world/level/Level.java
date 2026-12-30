package net.minecraft.world.level;

import java.util.List;
import net.minecraft.core.BlockPos;
import net.minecraft.core.particles.ParticleOptions;
import net.minecraft.sounds.SoundEvent;
import net.minecraft.sounds.SoundSource;
import net.minecraft.util.RandomSource;
import net.minecraft.util.StringRepresentable;
import net.minecraft.world.damagesource.DamageSources;
import net.minecraft.world.entity.Entity;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.Blocks;
import net.minecraft.world.level.block.entity.BlockEntity;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.material.FluidState;
import net.minecraft.world.phys.AABB;
import net.rmc.Extra;
import net.rmc.GameRandom;
import net.rmc.Todo;
import rmc.bridge.BlockEntities;
import rmc.bridge.Entities;
import rmc.bridge.Far;
import rmc.bridge.Ids;
import rmc.bridge.Native;

/** 没有自己的状态，全部转给引擎正在处理的那个世界。服务端的是 ServerLevel，客户端预测时是 ClientLevel。 */
public abstract class Level implements LevelAccessor {
    private final DamageSources damageSources = new DamageSources();

    @Extra
    protected Level() {}

    @Override
    public boolean isClientSide() {
        return false;
    }

    @Override
    public BlockState getBlockState(BlockPos pos) {
        int x = pos.getX();
        int y = pos.getY();
        int z = pos.getZ();
        return Ids.state(this.away() ? Far.block(x, y, z) : Native.getBlock(x, y, z));
    }

    /** 模组自己的线程在碰服务端的世界，见 Far。 */
    private boolean away() {
        return !this.isClientSide() && Far.away();
    }

    @Override
    public FluidState getFluidState(BlockPos pos) {
        return this.getBlockState(pos).getFluidState();
    }

    @Override
    public boolean setBlock(BlockPos pos, BlockState blockState, int updateFlags) {
        if (this.away()) {
            BlockPos at = pos.immutable();
            return Far.change("setBlock", at, () -> this.setBlock(at, blockState, updateFlags));
        }
        BlockEntities.beforeChange();
        boolean done = Native.setBlock(pos.getX(), pos.getY(), pos.getZ(), Ids.id(blockState), updateFlags);
        BlockEntities.afterChange();
        Far.changed();
        return done;
    }

    /** 走桥的方块才有；事件的监听、只读的回调里总是 null。别的线程上也是 null，和原版一样。 */
    @Override
    public BlockEntity getBlockEntity(BlockPos pos) {
        return this.away() ? null : BlockEntities.get(pos);
    }

    /** 引擎在格子变了的时候自己通知比较器，这里是模组另外要的。 */
    public void updateNeighbourForOutputSignal(BlockPos pos, Block changedBlock) {
        if (this.away()) {
            BlockPos at = pos.immutable();
            Far.ask("updateNeighbourForOutputSignal", () -> {
                this.updateNeighbourForOutputSignal(at, changedBlock);
                return null;
            });
            return;
        }
        Native.beChanged(pos.getX(), pos.getY(), pos.getZ());
    }

    @Override
    public boolean addFreshEntity(Entity entity) {
        return this.away() ? Far.ask("addFreshEntity", () -> this.addFreshEntity(entity)) : Entities.add(entity);
    }

    /** 只找得到模组自己的实体。 */
    @Override
    public <T extends Entity> List<T> getEntitiesOfClass(Class<T> baseClass, AABB bb) {
        return this.away() ? Far.ask("getEntitiesOfClass", () -> this.getEntitiesOfClass(baseClass, bb)) : Entities.find(baseClass, bb);
    }

    /** 连锁更新的层数由引擎自己限。 */
    @Override
    public boolean setBlock(BlockPos pos, BlockState blockState, int updateFlags, int updateLimit) {
        return this.setBlock(pos, blockState, updateFlags);
    }

    public boolean setBlockAndUpdate(BlockPos pos, BlockState blockState) {
        return this.setBlock(pos, blockState, Block.UPDATE_ALL);
    }

    /** 含水的方块拿掉之后留下水。 */
    @Override
    public boolean removeBlock(BlockPos pos, boolean movedByPiston) {
        BlockState left = this.getFluidState(pos).isEmpty() ? Blocks.AIR.defaultBlockState() : this.getFluidState(pos).createLegacyBlock();
        return this.setBlock(pos, left, Block.UPDATE_ALL | (movedByPiston ? Block.UPDATE_MOVE_BY_PISTON : 0));
    }

    @Override
    public boolean destroyBlock(BlockPos pos, boolean dropResources) {
        if (this.away()) {
            BlockPos at = pos.immutable();
            return Far.change("destroyBlock", at, () -> this.destroyBlock(at, dropResources));
        }
        BlockEntities.beforeChange();
        boolean done = Native.destroyBlock(pos.getX(), pos.getY(), pos.getZ(), dropResources);
        BlockEntities.afterChange();
        Far.changed();
        return done;
    }

    /** 每次操作只在引擎里算一遍，所以 except 也要听见。 */
    @Override
    public void playSound(Entity except, BlockPos pos, SoundEvent sound, SoundSource source, float volume, float pitch) {
        this.playSound(except, pos.getX() + 0.5, pos.getY() + 0.5, pos.getZ() + 0.5, sound, source, volume, pitch);
    }

    public void playSound(Entity except, double x, double y, double z, SoundEvent sound, SoundSource source, float volume, float pitch) {
        Native.playSound(x, y, z, sound.location().toString(), volume, pitch);
    }

    /** 只在客户端放；服务端的世界里什么都不做，和原版一样。 */
    public void playLocalSound(BlockPos pos, SoundEvent sound, SoundSource source, float volume, float pitch, boolean distanceDelay) {
        this.playLocalSound(pos.getX() + 0.5, pos.getY() + 0.5, pos.getZ() + 0.5, sound, source, volume, pitch, distanceDelay);
    }

    /** 引擎的声音没有按距离晚到的。 */
    public void playLocalSound(double x, double y, double z, SoundEvent sound, SoundSource source, float volume, float pitch, boolean distanceDelay) {}

    /** 引擎的粒子没有按远近少放的，和 addParticle 一样。 */
    public void addAlwaysVisibleParticle(ParticleOptions particle, double x, double y, double z, double xd, double yd, double zd) {
        this.addParticle(particle, x, y, z, xd, yd, zd);
    }

    @Override
    public void levelEvent(Entity source, int type, BlockPos pos, int data) {
        Native.levelEvent(type, pos.getX(), pos.getY(), pos.getZ(), data);
    }

    @Override
    public void addParticle(ParticleOptions particle, double x, double y, double z, double xd, double yd, double zd) {
        String id = particleId(particle);
        if (id != null) {
            // 数量 0：只放一个，后面三个数当速度
            Native.particles(id, -1, x, y, z, 0, xd, yd, zd, 1.0);
        }
    }

    /** 粒子在引擎里的 id；带参数的、模组自己的还不行，写一条警告、返回 null。 */
    @Extra
    protected static String particleId(ParticleOptions particle) {
        String id = particle.rmcId();
        if (id == null) {
            Todo.once("粒子 " + particle.getClass().getName());
        }
        return id;
    }

    public void explode(Entity source, double x, double y, double z, float r, ExplosionInteraction blockInteraction) {
        Native.explode(x, y, z, r, blockInteraction.ordinal());
    }

    /** 引擎的爆炸还不会点火。 */
    public void explode(Entity source, double x, double y, double z, float r, boolean fire, ExplosionInteraction blockInteraction) {
        if (fire) {
            Todo.once("会点火的爆炸（按不点火的炸）");
        }
        this.explode(source, x, y, z, r, blockInteraction);
    }

    public enum ExplosionInteraction implements StringRepresentable {
        NONE("none"),
        BLOCK("block"),
        MOB("mob"),
        TNT("tnt"),
        TRIGGER("trigger");

        private final String id;

        ExplosionInteraction(String id) {
            this.id = id;
        }

        @Override
        public String getSerializedName() {
            return this.id;
        }
    }

    public DamageSources damageSources() {
        return this.damageSources;
    }

    public boolean isRainingAt(BlockPos pos) {
        int x = pos.getX();
        int y = pos.getY();
        int z = pos.getZ();
        return this.away() ? Far.ask("isRainingAt", () -> Native.isRainingAt(x, y, z)) : Native.isRainingAt(x, y, z);
    }

    @Override
    public long getGameTime() {
        return this.away() ? Far.ask("getGameTime", Native::gameTime) : Native.gameTime();
    }

    @Override
    public RandomSource getRandom() {
        return GameRandom.INSTANCE;
    }
}
