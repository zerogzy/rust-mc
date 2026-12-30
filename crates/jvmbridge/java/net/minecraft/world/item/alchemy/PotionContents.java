package net.minecraft.world.item.alchemy;

import java.util.Optional;
import net.minecraft.core.Holder;
import net.rmc.Extra;

/** 原版还有颜色、自定义的效果和名字，桥里没有。 */
public record PotionContents(Optional<Holder<Potion>> potion) {
    public static final PotionContents EMPTY = new PotionContents(Optional.empty());

    /** Native.potion 说的内容：null 是没有这个组件，空串是没有指名药水。 */
    @Extra
    public static PotionContents rmcOf(String id) {
        return id == null ? null : id.isEmpty() ? EMPTY : new PotionContents(Potions.rmcHolder(id));
    }

    @Extra
    public PotionContents {}

    public PotionContents(Holder<Potion> potion) {
        this(Optional.of(potion));
    }

    public boolean is(Holder<Potion> potion) {
        return this.potion.isPresent() && this.potion.get() == potion;
    }
}
