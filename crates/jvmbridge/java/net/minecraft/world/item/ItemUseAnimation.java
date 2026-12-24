package net.minecraft.world.item;

import java.util.Locale;
import net.minecraft.util.StringRepresentable;

public enum ItemUseAnimation implements StringRepresentable {
    NONE,
    EAT,
    DRINK,
    BLOCK,
    BOW,
    TRIDENT,
    CROSSBOW,
    SPYGLASS,
    TOOT_HORN,
    BRUSH,
    BUNDLE,
    SPEAR;

    @Override
    public String getSerializedName() {
        return this.name().toLowerCase(Locale.ROOT);
    }
}
