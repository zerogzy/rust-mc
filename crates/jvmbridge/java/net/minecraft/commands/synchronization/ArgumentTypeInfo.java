package net.minecraft.commands.synchronization;

/**
 * 原版的同名接口：命令参数类型怎么发给客户端。桥里没有命令（也没有 brigadier），只当类型用，一个方法也没有；
 * 原版的 A 限定为 brigadier 的 ArgumentType，这里不限定。
 */
public interface ArgumentTypeInfo<A, T extends ArgumentTypeInfo.Template<A>> {
    interface Template<A> {
    }
}
