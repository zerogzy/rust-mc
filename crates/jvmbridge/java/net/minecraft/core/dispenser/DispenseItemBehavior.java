package net.minecraft.core.dispenser;

import com.mojang.logging.LogUtils;
import net.minecraft.world.item.ItemStack;
import org.slf4j.Logger;

/**
 * 原版的同名接口：一种物品从发射器里发射出来时做什么。
 * 没做的：引擎的发射器不认模组登记的行为（DispenserBlock.registerBehavior 桥里没有），模组写的 dispense 不会被调到。
 */
public interface DispenseItemBehavior {
    Logger LOGGER = LogUtils.getLogger();
    DispenseItemBehavior NOOP = (source, dispensed) -> dispensed;

    ItemStack dispense(BlockSource source, ItemStack dispensed);
}
