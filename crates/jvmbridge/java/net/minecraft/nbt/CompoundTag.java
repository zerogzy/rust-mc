package net.minecraft.nbt;

import java.util.LinkedHashMap;
import java.util.Map;
import java.util.Optional;

/** 只有字符串：家具只拿它建了一个不再用的标签。别的类型用到时再加。 */
public final class CompoundTag {
    private final Map<String, String> tags = new LinkedHashMap<>();

    public CompoundTag() {}

    public void putString(String name, String value) {
        this.tags.put(name, value);
    }

    public Optional<String> getString(String name) {
        return Optional.ofNullable(this.tags.get(name));
    }

    public String getStringOr(String name, String defaultValue) {
        return this.tags.getOrDefault(name, defaultValue);
    }

    public boolean contains(String name) {
        return this.tags.containsKey(name);
    }

    public boolean isEmpty() {
        return this.tags.isEmpty();
    }

    @Override
    public String toString() {
        return this.tags.toString();
    }
}
