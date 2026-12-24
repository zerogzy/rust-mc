package net.minecraft.server.level;

import net.minecraft.world.level.Level;
import net.rmc.Extra;

/** 引擎正在处理的那个世界，只能在世界的回调里用。 */
public class ServerLevel extends Level {
    @Extra
    public static final ServerLevel INSTANCE = new ServerLevel();

    private ServerLevel() {}
}
