package net.minecraft.world.item.alchemy;

import java.util.Optional;
import net.minecraft.core.Holder;
import net.rmc.Extra;

/** 原版还有颜色、自定义的效果和名字，引擎都没有。 */
public record PotionContents(Optional<Holder<Potion>> potion) {
    @Extra
    public PotionContents {}

    public PotionContents(Holder<Potion> potion) {
        this(Optional.of(potion));
    }

    public boolean is(Holder<Potion> potion) {
        return this.potion.isPresent() && this.potion.get() == potion;
    }
}
