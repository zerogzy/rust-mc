package net.minecraft.util;

public enum TriState implements StringRepresentable {
    TRUE("true"),
    FALSE("false"),
    DEFAULT("default");

    private final String name;

    TriState(String name) {
        this.name = name;
    }

    public static TriState from(boolean value) {
        return value ? TRUE : FALSE;
    }

    public boolean toBoolean(boolean defaultValue) {
        return this == DEFAULT ? defaultValue : this == TRUE;
    }

    @Override
    public String getSerializedName() {
        return this.name;
    }
}
