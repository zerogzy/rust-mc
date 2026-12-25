package net.minecraft.world.item;

import net.minecraft.world.entity.EntityType;
import net.rmc.Extra;

/** 刷怪蛋。放出生物在引擎里（`Registrar::spawn_egg_item`），这里只记着是哪种（compat-bridge-4 design.md D1）。 */
public class SpawnEggItem extends Item {
    public SpawnEggItem(Item.Properties properties) {
        super(properties);
    }

    /** 物品上另存的实体数据引擎没有，只看物品本身登记的类型。 */
    public static EntityType<?> getType(ItemStack itemStack) {
        return itemStack.getItem() instanceof SpawnEggItem egg ? egg.rmcType() : null;
    }

    @Extra
    public EntityType<?> rmcType() {
        return this.properties.spawnEggType;
    }
}
