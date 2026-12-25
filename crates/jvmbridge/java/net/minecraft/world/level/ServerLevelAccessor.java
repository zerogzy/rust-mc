package net.minecraft.world.level;

import net.minecraft.server.level.ServerLevel;

/** 照原版 26.3 的同名接口。 */
public interface ServerLevelAccessor extends LevelAccessor {
    ServerLevel getLevel();
}
