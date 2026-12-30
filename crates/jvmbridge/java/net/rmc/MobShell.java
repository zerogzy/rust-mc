package net.rmc;

import net.minecraft.world.entity.EntityType;
import net.minecraft.world.entity.Mob;
import net.minecraft.world.phys.Vec3;

/** 生物在事件发生那一刻的样子；改动按编号交命令（compat-bridge-2 design.md D6）。 */
public final class MobShell extends Mob {
    private final EntityType<?> type;
    private final int id;
    private final Vec3 position;
    private final float health;
    /** 踩着、碰着方块的那一只，见 {@link #touching}。 */
    private final boolean touching;

    public MobShell(EntityType<?> type, int id, Vec3 position, float health) {
        this(type, id, position, health, false);
    }

    private MobShell(EntityType<?> type, int id, Vec3 position, float health, boolean touching) {
        this.type = type;
        this.id = id;
        this.position = position;
        this.health = health;
        this.touching = touching;
    }

    /** 踩着、碰着方块的生物（openspec 变更 bridge-hooks，design.md D2）：引擎没说编号和血量，只在那次回调里能受伤、改速度。 */
    public static MobShell touching(EntityType<?> type, Vec3 position) {
        return new MobShell(type, NO_TARGET, position, 1.0F, true);
    }

    @Override
    public boolean rmcTouching() {
        return this.touching;
    }

    @Override
    public boolean isAlive() {
        return this.touching || super.isAlive();
    }

    @Override
    public int rmcTarget() {
        return this.id;
    }

    @Override
    public EntityType<?> getType() {
        return this.type;
    }

    @Override
    public Vec3 position() {
        return this.position;
    }

    @Override
    public float getHealth() {
        return this.health;
    }
}
