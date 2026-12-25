package net.minecraft.world.level;

import java.util.List;
import net.minecraft.world.entity.Entity;
import net.minecraft.world.phys.AABB;

public interface EntityGetter {
    <T extends Entity> List<T> getEntitiesOfClass(Class<T> baseClass, AABB bb);
}
