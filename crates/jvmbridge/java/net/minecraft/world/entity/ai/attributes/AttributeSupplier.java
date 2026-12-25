package net.minecraft.world.entity.ai.attributes;

import java.util.LinkedHashMap;
import java.util.Map;
import net.minecraft.core.Holder;
import net.rmc.Extra;

/** 一个类型的属性初值：名字（`minecraft:max_health`）→ 值，注册时交给引擎（compat-bridge-4 design.md D2）。 */
public class AttributeSupplier {
    private final Map<String, Double> values;

    AttributeSupplier(Map<String, Double> values) {
        this.values = values;
    }

    public static Builder builder() {
        return new Builder();
    }

    public boolean hasAttribute(Holder<Attribute> attribute) {
        return this.values.containsKey(attribute.getRegisteredName());
    }

    public double getBaseValue(Holder<Attribute> attribute) {
        Double v = this.values.get(attribute.getRegisteredName());
        if (v == null) {
            throw new IllegalArgumentException("Can't find attribute " + attribute.getRegisteredName());
        }
        return v;
    }

    public double getValue(Holder<Attribute> attribute) {
        return this.getBaseValue(attribute);
    }

    @Extra
    public Map<String, Double> rmcValues() {
        return this.values;
    }

    public static class Builder {
        private final Map<String, Double> values = new LinkedHashMap<>();

        public Builder add(Holder<Attribute> attribute) {
            this.values.put(attribute.getRegisteredName(), attribute.value().getDefaultValue());
            return this;
        }

        public Builder add(Holder<Attribute> attribute, double baseValue) {
            this.values.put(attribute.getRegisteredName(), baseValue);
            return this;
        }

        public AttributeSupplier build() {
            return new AttributeSupplier(new LinkedHashMap<>(this.values));
        }
    }
}
