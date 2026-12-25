package net.minecraft.client.renderer.entity.state;

import net.minecraft.world.entity.Pose;

/** 原版 26.3 的同名类里引擎填得出的字段；每帧由 rmc.bridge.Renders 填（compat-bridge-4 design.md D6）。 */
public class LivingEntityRenderState extends EntityRenderState {
    public float bodyRot;
    public float yRot;
    public float xRot;
    public float deathTime;
    public float walkAnimationPos;
    public float walkAnimationSpeed;
    public float scale = 1.0F;
    public float ageScale = 1.0F;
    public boolean isUpsideDown;
    public boolean isFullyFrozen;
    public boolean isBaby;
    public boolean isInWater;
    public boolean hasRedOverlay;
    public Pose pose = Pose.STANDING;

    public boolean hasPose(Pose pose) {
        return this.pose == pose;
    }
}
