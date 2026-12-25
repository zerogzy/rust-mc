package net.minecraft.world.entity.animal.polarbear;

import net.minecraft.server.level.ServerLevel;
import net.minecraft.world.entity.AgeableMob;
import net.minecraft.world.entity.EntityType;
import net.minecraft.world.entity.animal.Animal;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.level.Level;

/** 只当名字用（`AvoidEntityGoal(mob, PolarBear.class, …)`）：引擎的北极熊没有 Java 对象。类名到类型名的对应在 rmc.bridge.Mobs。 */
public class PolarBear extends Animal {
    private PolarBear(EntityType<? extends PolarBear> type, Level level) {
        super(type, level);
    }

    @Override
    public AgeableMob getBreedOffspring(ServerLevel level, AgeableMob partner) {
        return null;
    }

    @Override
    public boolean isFood(ItemStack itemStack) {
        return false;
    }
}
