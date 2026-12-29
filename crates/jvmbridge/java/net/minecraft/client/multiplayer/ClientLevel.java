package net.minecraft.client.multiplayer;

import net.minecraft.core.BlockPos;
import net.minecraft.world.entity.Entity;
import net.minecraft.world.level.Level;
import net.minecraft.world.level.block.entity.BlockEntity;
import net.rmc.Extra;

/**
 * 客户端预测时的世界：读写的是预测的那一份，改了的方块等服务端确认，声音、掉落这些不算数。
 * 还没有自己的方块实体和实体：getBlockEntity 总是 null。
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
        return null;
    }

    /** 原版没有重写 LevelWriter 的这一个：客户端的实体只从服务端来。 */
    @Override
    public boolean addFreshEntity(Entity entity) {
        return false;
    }
}
