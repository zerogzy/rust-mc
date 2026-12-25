package net.minecraft.world.entity.ai.control;

import net.minecraft.world.entity.Entity;
import net.minecraft.world.phys.Vec3;
import net.rmc.Extra;
import rmc.bridge.Native;

/** 转头在引擎里：转给"正在回调的那只生物"（见 PathNavigation）。转的速度引擎固定。 */
public class LookControl {
    @Extra
    public static final LookControl INSTANCE = new LookControl();

    @Extra
    private LookControl() {}

    public void setLookAt(double x, double y, double z) {
        Native.mobLookAt(x, y, z);
    }

    public void setLookAt(Vec3 vec) {
        this.setLookAt(vec.x, vec.y, vec.z);
    }

    public void setLookAt(Entity entity) {
        this.setLookAt(entity.getX(), entity.getY() + entity.getType().getDimensions().eyeHeight(), entity.getZ());
    }

    public void setLookAt(Entity entity, float yMaxRotSpeed, float xMaxRotAngle) {
        this.setLookAt(entity);
    }

    public void setLookAt(double x, double y, double z, float yMaxRotSpeed, float xMaxRotAngle) {
        this.setLookAt(x, y, z);
    }
}
