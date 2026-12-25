package net.neoforged.neoforge.common.extensions;

import net.minecraft.core.BlockPos;
import net.minecraft.tags.BlockTags;
import net.minecraft.world.level.BlockGetter;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.material.PushReaction;
import net.rmc.Extra;

/** NeoForge 加在 Block 上的方法，只写了模组重写过的。原版的 Block 没有这个接口，所以标 Extra。 */
@Extra
public interface IBlockExtension {
    /** 返回 null 表示用属性里的。 */
    default PushReaction getPistonPushReaction(BlockState state) {
        return null;
    }

    /** 引擎的附魔台只数书架，不问它（compat-bridge-3 debt.md）。 */
    default float getEnchantPowerBonus(BlockState state, BlockGetter level, BlockPos pos) {
        return state.is(BlockTags.ENCHANTMENT_POWER_PROVIDER) ? 1 : 0;
    }
}
