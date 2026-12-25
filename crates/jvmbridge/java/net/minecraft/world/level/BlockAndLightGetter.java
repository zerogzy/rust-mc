package net.minecraft.world.level;

import net.minecraft.core.BlockPos;
import rmc.bridge.Native;

/** 照原版 26.3 的同名接口，只有读亮度的一个方法。 */
public interface BlockAndLightGetter extends BlockGetter {
    /** 天空光减去 skyDarkening 以后和方块光取大的。只能在生物的回调（落脚点打分、生成规则、Goal）里用，别处是 0。 */
    default int getRawBrightness(BlockPos pos, int skyDarkening) {
        int both = Native.mobLight(pos.getX(), pos.getY(), pos.getZ());
        return Math.max((both >> 4) - skyDarkening, both & 15);
    }
}
