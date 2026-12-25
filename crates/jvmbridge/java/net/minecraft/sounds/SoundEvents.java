package net.minecraft.sounds;

import net.minecraft.core.Holder;
import net.minecraft.core.registries.Registries;
import net.minecraft.resources.Identifier;
import net.minecraft.resources.ResourceKey;

/** 只列方块类型表和模组用到的；类型是 SoundEvent 还是 Holder.Reference 照原版。 */
public class SoundEvents {
    public static final SoundEvent EMPTY = event("intentionally_empty");

    public static final SoundEvent IRON_DOOR_CLOSE = event("block.iron_door.close");
    public static final SoundEvent IRON_DOOR_OPEN = event("block.iron_door.open");
    public static final SoundEvent IRON_TRAPDOOR_CLOSE = event("block.iron_trapdoor.close");
    public static final SoundEvent IRON_TRAPDOOR_OPEN = event("block.iron_trapdoor.open");
    public static final SoundEvent COPPER_DOOR_CLOSE = event("block.copper_door.close");
    public static final SoundEvent COPPER_DOOR_OPEN = event("block.copper_door.open");
    public static final SoundEvent COPPER_TRAPDOOR_CLOSE = event("block.copper_trapdoor.close");
    public static final SoundEvent COPPER_TRAPDOOR_OPEN = event("block.copper_trapdoor.open");
    public static final SoundEvent METAL_PRESSURE_PLATE_CLICK_OFF = event("block.metal_pressure_plate.click_off");
    public static final SoundEvent METAL_PRESSURE_PLATE_CLICK_ON = event("block.metal_pressure_plate.click_on");
    public static final SoundEvent STONE_PRESSURE_PLATE_CLICK_OFF = event("block.stone_pressure_plate.click_off");
    public static final SoundEvent STONE_PRESSURE_PLATE_CLICK_ON = event("block.stone_pressure_plate.click_on");
    public static final SoundEvent STONE_BUTTON_CLICK_OFF = event("block.stone_button.click_off");
    public static final SoundEvent STONE_BUTTON_CLICK_ON = event("block.stone_button.click_on");

    public static final SoundEvent WOODEN_DOOR_CLOSE = event("block.wooden_door.close");
    public static final SoundEvent WOODEN_DOOR_OPEN = event("block.wooden_door.open");
    public static final SoundEvent WOODEN_TRAPDOOR_CLOSE = event("block.wooden_trapdoor.close");
    public static final SoundEvent WOODEN_TRAPDOOR_OPEN = event("block.wooden_trapdoor.open");
    public static final SoundEvent WOODEN_PRESSURE_PLATE_CLICK_OFF = event("block.wooden_pressure_plate.click_off");
    public static final SoundEvent WOODEN_PRESSURE_PLATE_CLICK_ON = event("block.wooden_pressure_plate.click_on");
    public static final SoundEvent WOODEN_BUTTON_CLICK_OFF = event("block.wooden_button.click_off");
    public static final SoundEvent WOODEN_BUTTON_CLICK_ON = event("block.wooden_button.click_on");
    public static final SoundEvent FENCE_GATE_CLOSE = event("block.fence_gate.close");
    public static final SoundEvent FENCE_GATE_OPEN = event("block.fence_gate.open");

    public static final SoundEvent CHERRY_WOOD_DOOR_CLOSE = event("block.cherry_wood_door.close");
    public static final SoundEvent CHERRY_WOOD_DOOR_OPEN = event("block.cherry_wood_door.open");
    public static final SoundEvent CHERRY_WOOD_TRAPDOOR_CLOSE = event("block.cherry_wood_trapdoor.close");
    public static final SoundEvent CHERRY_WOOD_TRAPDOOR_OPEN = event("block.cherry_wood_trapdoor.open");
    public static final SoundEvent CHERRY_WOOD_PRESSURE_PLATE_CLICK_OFF = event("block.cherry_wood_pressure_plate.click_off");
    public static final SoundEvent CHERRY_WOOD_PRESSURE_PLATE_CLICK_ON = event("block.cherry_wood_pressure_plate.click_on");
    public static final SoundEvent CHERRY_WOOD_BUTTON_CLICK_OFF = event("block.cherry_wood_button.click_off");
    public static final SoundEvent CHERRY_WOOD_BUTTON_CLICK_ON = event("block.cherry_wood_button.click_on");
    public static final SoundEvent CHERRY_WOOD_FENCE_GATE_CLOSE = event("block.cherry_wood_fence_gate.close");
    public static final SoundEvent CHERRY_WOOD_FENCE_GATE_OPEN = event("block.cherry_wood_fence_gate.open");

    public static final SoundEvent NETHER_WOOD_DOOR_CLOSE = event("block.nether_wood_door.close");
    public static final SoundEvent NETHER_WOOD_DOOR_OPEN = event("block.nether_wood_door.open");
    public static final SoundEvent NETHER_WOOD_TRAPDOOR_CLOSE = event("block.nether_wood_trapdoor.close");
    public static final SoundEvent NETHER_WOOD_TRAPDOOR_OPEN = event("block.nether_wood_trapdoor.open");
    public static final SoundEvent NETHER_WOOD_PRESSURE_PLATE_CLICK_OFF = event("block.nether_wood_pressure_plate.click_off");
    public static final SoundEvent NETHER_WOOD_PRESSURE_PLATE_CLICK_ON = event("block.nether_wood_pressure_plate.click_on");
    public static final SoundEvent NETHER_WOOD_BUTTON_CLICK_OFF = event("block.nether_wood_button.click_off");
    public static final SoundEvent NETHER_WOOD_BUTTON_CLICK_ON = event("block.nether_wood_button.click_on");
    public static final SoundEvent NETHER_WOOD_FENCE_GATE_CLOSE = event("block.nether_wood_fence_gate.close");
    public static final SoundEvent NETHER_WOOD_FENCE_GATE_OPEN = event("block.nether_wood_fence_gate.open");

    public static final SoundEvent BAMBOO_WOOD_DOOR_CLOSE = event("block.bamboo_wood_door.close");
    public static final SoundEvent BAMBOO_WOOD_DOOR_OPEN = event("block.bamboo_wood_door.open");
    public static final SoundEvent BAMBOO_WOOD_TRAPDOOR_CLOSE = event("block.bamboo_wood_trapdoor.close");
    public static final SoundEvent BAMBOO_WOOD_TRAPDOOR_OPEN = event("block.bamboo_wood_trapdoor.open");
    public static final SoundEvent BAMBOO_WOOD_PRESSURE_PLATE_CLICK_OFF = event("block.bamboo_wood_pressure_plate.click_off");
    public static final SoundEvent BAMBOO_WOOD_PRESSURE_PLATE_CLICK_ON = event("block.bamboo_wood_pressure_plate.click_on");
    public static final SoundEvent BAMBOO_WOOD_BUTTON_CLICK_OFF = event("block.bamboo_wood_button.click_off");
    public static final SoundEvent BAMBOO_WOOD_BUTTON_CLICK_ON = event("block.bamboo_wood_button.click_on");
    public static final SoundEvent BAMBOO_WOOD_FENCE_GATE_CLOSE = event("block.bamboo_wood_fence_gate.close");
    public static final SoundEvent BAMBOO_WOOD_FENCE_GATE_OPEN = event("block.bamboo_wood_fence_gate.open");

    public static final SoundEvent BOTTLE_FILL = event("item.bottle.fill");
    public static final SoundEvent BUCKET_EMPTY = event("item.bucket.empty");
    public static final SoundEvent BUCKET_FILL = event("item.bucket.fill");
    public static final SoundEvent FIRE_EXTINGUISH = event("block.fire.extinguish");
    public static final SoundEvent FLINTANDSTEEL_USE = event("item.flintandsteel.use");
    public static final SoundEvent LEVER_CLICK = event("block.lever.click");
    public static final SoundEvent METAL_PLACE = event("block.metal.place");
    public static final SoundEvent STONE_PLACE = event("block.stone.place");
    public static final SoundEvent WOOD_PLACE = event("block.wood.place");
    public static final Holder.Reference<SoundEvent> SHOVEL_FLATTEN = holder("item.shovel.flatten");
    public static final Holder.Reference<SoundEvent> GENERIC_DRINK = holder("entity.generic.drink");
    public static final Holder.Reference<SoundEvent> GENERIC_EAT = holder("entity.generic.eat");
    public static final Holder.Reference<SoundEvent> HONEY_DRINK = holder("item.honey_bottle.drink");
    public static final Holder.Reference<SoundEvent> OMINOUS_BOTTLE_DISPOSE = holder("item.ominous_bottle.dispose");
    public static final SoundEvent UI_STONECUTTER_TAKE_RESULT = event("ui.stonecutter.take_result");

    private static SoundEvent event(String name) {
        return SoundEvent.createVariableRangeEvent(Identifier.withDefaultNamespace(name));
    }

    private static Holder.Reference<SoundEvent> holder(String name) {
        return new Holder.Reference<>(ResourceKey.create(Registries.SOUND_EVENT, Identifier.withDefaultNamespace(name)), event(name));
    }
}
