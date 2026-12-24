package net.neoforged.neoforge.common.extensions;

import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.material.PushReaction;

/** NeoForge 加在 Block 上的方法，只写了模组重写过的。 */
public interface IBlockExtension {
    /** 返回 null 表示用属性里的。 */
    default PushReaction getPistonPushReaction(BlockState state) {
        return null;
    }
}
