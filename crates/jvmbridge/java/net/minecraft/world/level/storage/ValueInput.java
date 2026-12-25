package net.minecraft.world.level.storage;

import java.util.Optional;
import java.util.stream.Stream;

/** 没有带 Codec 的方法：桥里没有 Codec，用到的模组再加。 */
public interface ValueInput {
    Optional<ValueInput> child(String name);

    ValueInput childOrEmpty(String name);

    Optional<ValueInputList> childrenList(String name);

    ValueInputList childrenListOrEmpty(String name);

    boolean getBooleanOr(String name, boolean defaultValue);

    byte getByteOr(String name, byte defaultValue);

    int getShortOr(String name, short defaultValue);

    Optional<Integer> getInt(String name);

    int getIntOr(String name, int defaultValue);

    long getLongOr(String name, long defaultValue);

    Optional<Long> getLong(String name);

    float getFloatOr(String name, float defaultValue);

    double getDoubleOr(String name, double defaultValue);

    Optional<String> getString(String name);

    String getStringOr(String name, String defaultValue);

    Optional<int[]> getIntArray(String name);

    interface ValueInputList extends Iterable<ValueInput> {
        boolean isEmpty();

        Stream<ValueInput> stream();
    }
}
