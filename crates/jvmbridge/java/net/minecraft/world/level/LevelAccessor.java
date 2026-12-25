package net.minecraft.world.level;

import net.minecraft.core.BlockPos;
import net.minecraft.core.Holder;
import net.minecraft.core.particles.ParticleOptions;
import net.minecraft.sounds.SoundEvent;
import net.minecraft.sounds.SoundSource;
import net.minecraft.util.RandomSource;
import net.minecraft.world.entity.Entity;
import net.minecraft.world.level.gameevent.GameEvent;
import net.rmc.Todo;

public interface LevelAccessor extends EntityGetter, LevelReader, LevelWriter, ScheduledTickAccess {
    long getGameTime();

    RandomSource getRandom();

    default void playSound(Entity except, BlockPos pos, SoundEvent soundEvent, SoundSource source) {
        this.playSound(except, pos, soundEvent, source, 1.0F, 1.0F);
    }

    void playSound(Entity except, BlockPos pos, SoundEvent sound, SoundSource source, float volume, float pitch);

    void addParticle(ParticleOptions particle, double x, double y, double z, double xd, double yd, double zd);

    void levelEvent(Entity source, int type, BlockPos pos, int data);

    default void levelEvent(int type, BlockPos pos, int data) {
        this.levelEvent(null, type, pos, data);
    }

    default void gameEvent(Entity sourceEntity, Holder<GameEvent> gameEvent, BlockPos pos) {
        Todo.once("游戏事件（gameEvent）");
    }
}
