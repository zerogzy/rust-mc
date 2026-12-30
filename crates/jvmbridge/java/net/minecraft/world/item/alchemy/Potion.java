package net.minecraft.world.item.alchemy;

import net.rmc.Extra;

/** 只有名字，效果在引擎里。 */
public class Potion {
    private final String name;

    @Extra
    Potion(String name) {
        this.name = name;
    }

    public String name() {
        return this.name;
    }
}
