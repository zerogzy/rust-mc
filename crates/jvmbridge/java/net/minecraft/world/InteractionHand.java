package net.minecraft.world;

import net.minecraft.world.entity.EquipmentSlot;

/** 声明的顺序就是 Native 里 hand 的编号。 */
public enum InteractionHand {
    MAIN_HAND,
    OFF_HAND;

    public EquipmentSlot asEquipmentSlot() {
        return this == MAIN_HAND ? EquipmentSlot.MAINHAND : EquipmentSlot.OFFHAND;
    }
}
