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

    public MobShell(EntityType<?> type, int id, Vec3 position, float health) {
        this.type = type;
        this.id = id;
        this.position = position;
        this.health = health;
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
