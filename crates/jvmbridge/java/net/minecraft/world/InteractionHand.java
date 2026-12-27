package net.minecraft.world;

import io.netty.buffer.ByteBuf;
import net.minecraft.network.codec.ByteBufCodecs;
import net.minecraft.network.codec.StreamCodec;
import net.minecraft.world.entity.EquipmentSlot;

/** 声明的顺序就是 Native 里 hand 的编号。 */
public enum InteractionHand {
    MAIN_HAND,
    OFF_HAND;

    /** 超出范围的当主手。 */
    public static final StreamCodec<ByteBuf, InteractionHand> STREAM_CODEC = ByteBufCodecs.idMapper(id -> id == 1 ? OFF_HAND : MAIN_HAND, InteractionHand::ordinal);

    public EquipmentSlot asEquipmentSlot() {
        return this == MAIN_HAND ? EquipmentSlot.MAINHAND : EquipmentSlot.OFFHAND;
    }
}
