package net.minecraft.world.entity.item;

import net.minecraft.world.entity.Entity;
import net.minecraft.world.entity.EntityType;
import net.minecraft.world.entity.EntityTypes;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.level.Level;
import net.minecraft.world.phys.Vec3;
import net.rmc.Extra;

/** 事件里的掉落物：只有里面那一叠和位置，引擎里没有编号。 */
public class ItemEntity extends Entity {
    private final Vec3 position;
    private ItemStack item;

    public ItemEntity(Level level, double x, double y, double z, ItemStack itemStack) {
        this.position = new Vec3(x, y, z);
        this.item = itemStack;
    }

    public ItemStack getItem() {
        return this.item;
    }

    public void setItem(ItemStack itemStack) {
        this.item = itemStack;
    }

    @Extra
    @Override
    public int rmcTarget() {
        return NO_TARGET;
    }

    @Override
    public EntityType<?> getType() {
        return EntityTypes.ITEM;
    }

    @Override
    public Vec3 position() {
        return this.position;
    }
}
