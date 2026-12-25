package rmc.bridge;

import java.lang.classfile.ClassFile;
import java.lang.constant.ClassDesc;

/**
 * 桥和全部模组共用的类装载器（design.md D4）。类不落盘，字节向 Rust 要。
 * 它自己由 JNI 的 DefineClass 定义，看不到经它装入的类，所以取字节的本地方法只能放在这里。
 */
public final class Loader extends ClassLoader {
    public Loader() {
        super("rmc", ClassLoader.getPlatformClassLoader());
    }

    /** 类的字节，名字用点分隔；没有是 null。 */
    private static native byte[] bytes(String name);

    @Override
    protected Class<?> findClass(String name) throws ClassNotFoundException {
        byte[] b = bytes(name);
        if (b == null && isEvent(name)) {
            b = absent(name);
        }
        if (b == null) {
            throw new ClassNotFoundException(name);
        }
        return defineClass(name, b, 0, b.length);
    }

    /**
     * 全部模组 jar 里叫这个名字的资源（如 META-INF/services/com.example.Service），每个 jar 里有的各一份，按装的先后；
     * 一份也没有是 null 或空数组。模组用 java.util.ServiceLoader 找实现时靠它。
     */
    private static native byte[][] resourceBytes(String name);

    @Override
    protected java.net.URL findResource(String name) {
        java.util.Enumeration<java.net.URL> all = this.findResources(name);
        return all.hasMoreElements() ? all.nextElement() : null;
    }

    @Override
    protected java.util.Enumeration<java.net.URL> findResources(String name) {
        byte[][] all = resourceBytes(name);
        java.util.List<java.net.URL> out = new java.util.ArrayList<>();
        if (all != null && all.length > 0) {
            try {
                // 这个类看不到经它装入的类（见类上的说明），也不能有内部类，所以按名字找 net.rmc.BytesUrl 来包 URL
                java.lang.reflect.Method of = Class.forName("net.rmc.BytesUrl", true, this).getMethod("of", String.class, int.class, byte[].class);
                for (int i = 0; i < all.length; i++) {
                    out.add((java.net.URL) of.invoke(null, name, i, all[i]));
                }
            } catch (ReflectiveOperationException e) {
                throw new IllegalStateException("资源 " + name + " 包不成 URL", e);
            }
        }
        return java.util.Collections.enumeration(out);
    }

    /** 桥里没有的 NeoForge 事件类：给一个空的顶上，不然监听类的方法都反射不了（compat-bridge-2 design.md D3）。 */
    private static boolean isEvent(String name) {
        return name.startsWith("net.neoforged.") && (name.endsWith("Event") || name.contains("Event$"));
    }

    private static byte[] absent(String name) {
        return ClassFile.of().build(ClassDesc.of(name), c -> c
                .withFlags(ClassFile.ACC_PUBLIC | ClassFile.ACC_SUPER)
                .withSuperclass(ClassDesc.of("net.rmc.AbsentEvent")));
    }
}
