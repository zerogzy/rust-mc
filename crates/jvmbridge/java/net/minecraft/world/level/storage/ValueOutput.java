package net.minecraft.world.level.storage;

/** 没有带 Codec 的方法，见 {@link ValueInput}。 */
public interface ValueOutput {
    void putBoolean(String name, boolean value);

    void putByte(String name, byte value);

    void putShort(String name, short value);

    void putInt(String name, int value);

    void putLong(String name, long value);

    void putFloat(String name, float value);

    void putDouble(String name, double value);

    void putString(String name, String value);

    void putIntArray(String name, int[] value);

    ValueOutput child(String name);

    ValueOutputList childrenList(String name);

    void discard(String name);

    boolean isEmpty();

    interface ValueOutputList {
        ValueOutput addChild();

        void discardLast();

        boolean isEmpty();
    }
}
