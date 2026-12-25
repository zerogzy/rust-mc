package net.neoforged.neoforge.event.entity;

import java.util.Map;
import net.minecraft.world.entity.EntityType;
import net.minecraft.world.entity.LivingEntity;
import net.minecraft.world.entity.ai.attributes.AttributeSupplier;
import net.neoforged.bus.api.Event;
import net.neoforged.fml.event.IModBusEvent;

/** 照 NeoForge 26.3 的同名类；注册时对每个模组发一次（compat-bridge-4 design.md D2）。 */
public class EntityAttributeCreationEvent extends Event implements IModBusEvent {
    private final Map<EntityType<? extends LivingEntity>, AttributeSupplier> map;

    public EntityAttributeCreationEvent(Map<EntityType<? extends LivingEntity>, AttributeSupplier> map) {
        this.map = map;
    }

    public void put(EntityType<? extends LivingEntity> entity, AttributeSupplier map) {
        if (this.map.containsKey(entity)) {
            throw new IllegalStateException("Duplicate DefaultAttributes entry: " + entity);
        }
        this.map.put(entity, map);
    }
}
