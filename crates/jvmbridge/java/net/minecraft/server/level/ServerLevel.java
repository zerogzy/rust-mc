package net.minecraft.server.level;

import net.minecraft.core.particles.ParticleOptions;
import net.minecraft.server.MinecraftServer;
import net.minecraft.world.level.Level;
import net.rmc.Extra;
import rmc.bridge.Native;

/** 引擎正在处理的那个世界，只能在世界的回调里用。 */
public class ServerLevel extends Level implements net.minecraft.world.level.ServerLevelAccessor {
    @Extra
    public static final ServerLevel INSTANCE = new ServerLevel();

    @Override
    public ServerLevel getLevel() {
        return this;
    }

    private ServerLevel() {}

    public MinecraftServer getServer() {
        return MinecraftServer.INSTANCE;
    }

    /** 返回收到的玩家数，单机总是 1。 */
    public <T extends ParticleOptions> int sendParticles(
            T particle, double x, double y, double z, int count, double xDist, double yDist, double zDist, double speed) {
        String id = particleId(particle);
        if (id == null) {
            return 0;
        }
        Native.particles(id, -1, x, y, z, count, xDist, yDist, zDist, speed);
        return 1;
    }
}
