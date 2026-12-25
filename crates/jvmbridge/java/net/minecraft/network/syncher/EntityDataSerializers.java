package net.minecraft.network.syncher;

/** 原版 26.3 里常用的几种；不同步，所以只是个记号。 */
public class EntityDataSerializers {
    public static final EntityDataSerializer<Byte> BYTE = new EntityDataSerializer<>() {};
    public static final EntityDataSerializer<Integer> INT = new EntityDataSerializer<>() {};
    public static final EntityDataSerializer<Long> LONG = new EntityDataSerializer<>() {};
    public static final EntityDataSerializer<Float> FLOAT = new EntityDataSerializer<>() {};
    public static final EntityDataSerializer<String> STRING = new EntityDataSerializer<>() {};
    public static final EntityDataSerializer<Boolean> BOOLEAN = new EntityDataSerializer<>() {};
}
