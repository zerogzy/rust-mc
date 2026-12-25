package net.minecraft.network.syncher;

/** 同步数据的一项，照原版 26.3 的同名类。 */
public record EntityDataAccessor<T>(int id, EntityDataSerializer<T> serializer) {
}
