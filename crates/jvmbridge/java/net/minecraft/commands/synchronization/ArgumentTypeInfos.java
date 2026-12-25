package net.minecraft.commands.synchronization;

import net.rmc.Extra;
import net.rmc.Todo;

/** 原版的同名类，只有 NeoForge 加的 registerByClass。 */
public class ArgumentTypeInfos {
    /** NeoForge 给原版加的方法（原版 jar 里没有，所以带 @Extra）：把参数类和它的信息对上。桥里没有命令，只写一次警告，原样返回。 */
    @Extra
    public static synchronized <A, T extends ArgumentTypeInfo.Template<A>, I extends ArgumentTypeInfo<A, T>> I registerByClass(
            Class<A> infoClass, I argumentTypeInfo) {
        Todo.once("命令参数类型（ArgumentTypeInfos.registerByClass）");
        return argumentTypeInfo;
    }
}
