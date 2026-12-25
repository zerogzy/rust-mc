package net.minecraft.world.entity.ai.attributes;

import net.rmc.Extra;

/** 只当名字用：属性的值和修饰符在引擎里。 */
public class Attribute {
    private final String descriptionId;
    private final double defaultValue;

    @Extra
    public Attribute(String descriptionId, double defaultValue) {
        this.descriptionId = descriptionId;
        this.defaultValue = defaultValue;
    }

    public double getDefaultValue() {
        return this.defaultValue;
    }

    public String getDescriptionId() {
        return this.descriptionId;
    }
}
