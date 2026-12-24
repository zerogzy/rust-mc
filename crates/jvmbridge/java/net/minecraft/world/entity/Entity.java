package net.minecraft.world.entity;

import net.minecraft.core.Direction;
import net.minecraft.core.Holder;
import net.minecraft.core.TypedInstance;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.world.damagesource.DamageSource;
import net.minecraft.world.level.Level;
import net.rmc.Extra;
import net.rmc.Todo;

/** 目前只有"做这件事的玩家"这一个实体。 */
public abstract class Entity implements TypedInstance<EntityType<?>> {
    private float yRot;
    private float xRot;

    @Extra
    protected Entity() {}

    @Override
    public Holder<EntityType<?>> typeHolder() {
        return EntityTypes.PLAYER.builtInRegistryHolder();
    }

    public Level level() {
        return ServerLevel.INSTANCE;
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

    public final void hurt(DamageSource source, float damage) {
        Todo.once("Entity.hurt（" + source + "）");
    }
}
