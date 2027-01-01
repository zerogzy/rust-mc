package net.minecraft.client.multiplayer;

import net.minecraft.core.BlockPos;
import net.minecraft.sounds.SoundEvent;
import net.minecraft.sounds.SoundSource;
import net.minecraft.world.entity.Entity;
import net.minecraft.world.level.Level;
import net.minecraft.world.level.block.entity.BlockEntity;
import net.rmc.Extra;
import rmc.bridge.BlockEntities;
import rmc.bridge.Native;

/**
 * 客户端预测时的世界：读写的是预测的那一份，改了的方块等服务端确认，声音、掉落这些不算数。
 * 方块实体是客户端自己的一份，每次回调从引擎重抄，改了不写回；还没有自己的实体。
 */
public class ClientLevel extends Level {
    @Extra
    public static final ClientLevel INSTANCE = new ClientLevel();

    private ClientLevel() {}

    @Override
    public boolean isClientSide() {
        return true;
    }

    @Override
    public BlockEntity getBlockEntity(BlockPos pos) {
        return BlockEntities.onClient(pos);
    }

    @Override
    public void playLocalSound(double x, double y, double z, SoundEvent sound, SoundSource source, float volume, float pitch, boolean distanceDelay) {
        Native.playSound(x, y, z, sound.location().toString(), volume, pitch);
    }

    /** 原版没有重写 LevelWriter 的这一个：客户端的实体只从服务端来。 */
    @Override
    public boolean addFreshEntity(Entity entity) {
        return false;
    }
}
