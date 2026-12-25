package net.minecraft.world.entity.ai.control;

import net.rmc.Extra;
import rmc.bridge.Native;

/** 跳在引擎里：转给"正在回调的那只生物"（见 PathNavigation）。 */
public class JumpControl {
    @Extra
    public static final JumpControl INSTANCE = new JumpControl();

    @Extra
    private JumpControl() {}

    public void jump() {
        Native.mobJump();
    }
}
