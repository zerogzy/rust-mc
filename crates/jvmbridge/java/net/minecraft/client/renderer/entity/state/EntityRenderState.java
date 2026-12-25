package net.minecraft.client.renderer.entity.state;

import net.minecraft.world.entity.EntityType;

/** 原版 26.3 的同名类里引擎填得出的几个字段。 */
public class EntityRenderState {
    public EntityType<?> entityType;
    public double x;
    public double y;
    public double z;
    public float ageInTicks;
    public float boundingBoxWidth;
    public float boundingBoxHeight;
    public float eyeHeight;
    public boolean isInvisible;
}
