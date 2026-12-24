package net.minecraft.world.item.consume_effects;

import net.minecraft.world.entity.LivingEntity;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.level.Level;
import net.rmc.Todo;

public record TeleportRandomlyConsumeEffect(float diameter, boolean directionalParticles) implements ConsumeEffect {
    public TeleportRandomlyConsumeEffect() {
        this(16.0F, true);
    }

    @Override
    public boolean apply(Level level, ItemStack stack, LivingEntity user) {
        Todo.once("吃完随机传送（TeleportRandomlyConsumeEffect）");
        return false;
    }
}
