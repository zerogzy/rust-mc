package net.minecraft.network.chat.contents;

import java.util.Arrays;
import java.util.Objects;
import net.minecraft.network.chat.ComponentContents;

public class TranslatableContents implements ComponentContents {
    public static final Object[] NO_ARGS = new Object[0];

    private final String key;
    private final String fallback;
    private final Object[] args;

    public TranslatableContents(String key, String fallback, Object[] args) {
        this.key = key;
        this.fallback = fallback;
        this.args = args;
    }

    public String getKey() {
        return this.key;
    }

    public String getFallback() {
        return this.fallback;
    }

    public Object[] getArgs() {
        return this.args;
    }

    @Override
    public boolean equals(Object o) {
        return this == o
                || o instanceof TranslatableContents that
                        && this.key.equals(that.key)
                        && Objects.equals(this.fallback, that.fallback)
                        && Arrays.equals(this.args, that.args);
    }

    @Override
    public int hashCode() {
        return (this.key.hashCode() * 31 + Objects.hashCode(this.fallback)) * 31 + Arrays.hashCode(this.args);
    }

    @Override
    public String toString() {
        return "translation{key='" + this.key + "'"
                + (this.fallback == null ? "" : ", fallback='" + this.fallback + "'")
                + ", args=" + Arrays.toString(this.args) + "}";
    }
}
