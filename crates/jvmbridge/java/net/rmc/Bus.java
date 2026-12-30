package net.rmc;

import java.lang.reflect.InvocationTargetException;
import java.lang.reflect.Method;
import java.lang.reflect.Modifier;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.concurrent.CopyOnWriteArrayList;
import java.util.function.Consumer;
import net.neoforged.bus.api.Event;
import net.neoforged.bus.api.EventPriority;
import net.neoforged.bus.api.ICancellableEvent;
import net.neoforged.bus.api.IEventBus;
import net.neoforged.bus.api.SubscribeEvent;
import net.neoforged.fml.event.IModBusEvent;
import rmc.bridge.Errors;
import rmc.bridge.Events;
import rmc.bridge.ModLoading;
import rmc.bridge.Native;

/** 事件总线（compat-bridge-2 design.md D1）：每个模组一条模组总线，全局一条游戏总线。登记时的检查照 bus 8.0.5。 */
public final class Bus implements IEventBus {
    private static final EventPriority[] PRIORITIES = EventPriority.values();

    /** 监听的做法；反射调的会抛受检异常。 */
    private interface Call {
        void run(Event e) throws Throwable;
    }

    private static final class Listener {
        final Class<?> type;
        final EventPriority priority;
        /** 哪个模组登记的。 */
        final String mod;
        /** unregister 认的对象。 */
        final Object owner;
        final boolean receiveCanceled;
        final Call call;
        boolean failed;

        Listener(Class<?> type, EventPriority priority, String mod, Object owner, boolean receiveCanceled, Call call) {
            this.type = type;
            this.priority = priority;
            this.mod = mod;
            this.owner = owner;
            this.receiveCanceled = receiveCanceled;
            this.call = call;
        }
    }

    /** 模组总线是哪个模组的；游戏总线是 null。 */
    private final String modId;
    private final List<Listener> listeners = new CopyOnWriteArrayList<>();

    public Bus(String modId) {
        this.modId = modId;
    }

    // ---- 登记 ----

    private void add(Class<?> type, EventPriority priority, Object owner, boolean receiveCanceled, Call call) {
        this.check(type);
        String mod = this.modId != null ? this.modId : ModLoading.current();
        this.listeners.add(new Listener(type, priority, mod, owner, receiveCanceled, call));
        Events.added(this.modId != null, mod, type, priority);
    }

    private void check(Class<?> type) {
        if (Modifier.isAbstract(type.getModifiers())) {
            throw new IllegalArgumentException("Cannot register listeners for abstract " + type + ". Register a listener to one of its subclasses instead!");
        }
        if (AbsentEvent.class.isAssignableFrom(type)) {
            return;
        }
        boolean forMod = IModBusEvent.class.isAssignableFrom(type);
        if (this.modId == null && forMod) {
            throw new IllegalArgumentException("IModBusEvent events are not allowed on the common NeoForge bus! Use a mod bus instead.");
        }
        if (this.modId != null && !forMod) {
            throw new IllegalArgumentException("This bus only accepts subclasses of " + IModBusEvent.class + ", which " + type + " is not.");
        }
    }

    @Override
    public void register(Object target) {
        boolean statics = target instanceof Class<?>;
        Class<?> c = statics ? (Class<?>) target : target.getClass();
        inherited(c);
        boolean any = false;
        for (Method m : c.getDeclaredMethods()) {
            if (!m.isAnnotationPresent(SubscribeEvent.class)) {
                continue;
            }
            any = true;
            if (Modifier.isStatic(m.getModifiers()) != statics) {
                throw new IllegalArgumentException(statics
                        ? "Expected @SubscribeEvent method " + m + " to be static because register() was called with a class type. Either make the method static, or call register() with an instance of " + c + "."
                        : "Expected @SubscribeEvent method " + m + " to NOT be static because register() was called with an instance type. Either make the method non-static, or call register(" + c.getSimpleName() + ".class).");
            }
            this.register(target, m, eventType(m));
        }
        if (!any) {
            throw new IllegalArgumentException(c + " has no @SubscribeEvent methods, but register was called anyway. The event bus only recognizes listener methods that have the @SubscribeEvent annotation.");
        }
    }

    /** {@code @EventBusSubscriber} 的类：静态的监听方法，按事件类分到两条总线。 */
    public static void subscribe(Class<?> c, Bus mod, Bus game) {
        inherited(c);
        boolean any = false;
        for (Method m : c.getDeclaredMethods()) {
            if (!m.isAnnotationPresent(SubscribeEvent.class)) {
                continue;
            }
            any = true;
            if (!Modifier.isStatic(m.getModifiers())) {
                throw new IllegalArgumentException("@SubscribeEvent method " + m + " in an @EventBusSubscriber class must be static");
            }
            Class<?> type = eventType(m);
            (IModBusEvent.class.isAssignableFrom(type) ? mod : game).register(c, m, type);
        }
        if (!any) {
            throw new IllegalArgumentException(c + " has no @SubscribeEvent methods, but it is annotated with @EventBusSubscriber");
        }
    }

    private static void inherited(Class<?> c) {
        for (Class<?> s = c.getSuperclass(); s != null && s != Object.class; s = s.getSuperclass()) {
            for (Method m : s.getDeclaredMethods()) {
                if (m.isAnnotationPresent(SubscribeEvent.class)) {
                    throw new IllegalArgumentException("Attempted to register a listener object of type " + c + ", however its supertype " + s
                            + " has a @SubscribeEvent method: " + m + ". This is not allowed! Only the listener object can have @SubscribeEvent methods.");
                }
            }
        }
    }

    private static Class<?> eventType(Method m) {
        Class<?>[] p = m.getParameterTypes();
        if (p.length != 1) {
            throw new IllegalArgumentException("Method " + m + " has @SubscribeEvent annotation. It has " + p.length + " arguments, but event handler methods require a single argument only.");
        }
        if (!Event.class.isAssignableFrom(p[0])) {
            throw new IllegalArgumentException("Method " + m + " has @SubscribeEvent annotation, but takes an argument that is not an Event subtype : " + p[0]);
        }
        return p[0];
    }

    private void register(Object target, Method m, Class<?> type) {
        m.setAccessible(true);
        Object self = Modifier.isStatic(m.getModifiers()) ? null : target;
        SubscribeEvent how = m.getAnnotation(SubscribeEvent.class);
        this.add(type, how.priority(), target, how.receiveCanceled(), e -> {
            try {
                m.invoke(self, e);
            } catch (InvocationTargetException x) {
                throw x.getCause();
            }
        });
    }

    /** 只用来认监听要的事件类。 */
    private static final class Probe extends Event {}

    /** lambda、方法引用、匿名类在进模组代码之前先把参数转成它要的类型，转不了时异常的文字里有类名。 */
    private static Class<?> typeOf(Consumer<?> consumer) {
        String head = "class " + Probe.class.getName() + " cannot be cast to class ";
        try {
            @SuppressWarnings("unchecked")
            Consumer<Object> c = (Consumer<Object>) consumer;
            c.accept(new Probe());
        } catch (ClassCastException e) {
            String s = e.getMessage();
            if (s != null && s.startsWith(head)) {
                String name = s.substring(head.length()).split(" ", 2)[0];
                try {
                    Class<?> type = Class.forName(name, false, Bus.class.getClassLoader());
                    if (Event.class.isAssignableFrom(type)) {
                        return type;
                    }
                } catch (ClassNotFoundException missing) {
                    throw new IllegalStateException("Failed to resolve consumer event type: " + consumer, missing);
                }
            }
        } catch (RuntimeException e) {
            // 监听收的是 Event 本身，模组的代码跑起来了：认不出
        }
        throw new IllegalStateException("Failed to resolve consumer event type: " + consumer);
    }

    @Override
    public <T extends Event> void addListener(Consumer<T> consumer) {
        this.addListener(EventPriority.NORMAL, false, consumer);
    }

    @Override
    public <T extends Event> void addListener(Class<T> eventType, Consumer<T> consumer) {
        this.addListener(EventPriority.NORMAL, false, eventType, consumer);
    }

    @Override
    public <T extends Event> void addListener(EventPriority priority, Consumer<T> consumer) {
        this.addListener(priority, false, consumer);
    }

    @Override
    public <T extends Event> void addListener(EventPriority priority, Class<T> eventType, Consumer<T> consumer) {
        this.addListener(priority, false, eventType, consumer);
    }

    @Override
    @SuppressWarnings("unchecked")
    public <T extends Event> void addListener(EventPriority priority, boolean receiveCanceled, Consumer<T> consumer) {
        this.addListener(priority, receiveCanceled, (Class<T>) typeOf(consumer), consumer);
    }

    @Override
    @SuppressWarnings("unchecked")
    public <T extends Event> void addListener(EventPriority priority, boolean receiveCanceled, Class<T> eventType, Consumer<T> consumer) {
        this.add(eventType, priority, consumer, receiveCanceled, e -> consumer.accept((T) e));
    }

    @Override
    public <T extends Event> void addListener(boolean receiveCanceled, Consumer<T> consumer) {
        this.addListener(EventPriority.NORMAL, receiveCanceled, consumer);
    }

    @Override
    public <T extends Event> void addListener(boolean receiveCanceled, Class<T> eventType, Consumer<T> consumer) {
        this.addListener(EventPriority.NORMAL, receiveCanceled, eventType, consumer);
    }

    @Override
    public void unregister(Object object) {
        this.listeners.removeIf(l -> l.owner == object);
    }

    /** 模组没装上，它登记的都不要了。 */
    public void forget(String mod) {
        this.listeners.removeIf(l -> mod.equals(l.mod));
    }

    // ---- 触发 ----

    private static boolean canceled(Event e) {
        return e instanceof ICancellableEvent c && c.isCanceled();
    }

    /** 取消了的只给说了 receiveCanceled 的。引擎触发的：只给一个模组的一档监听（priority 是 null 时五档都给）。监听抛的异常写日志，不往外抛。 */
    public void fire(Event event, String mod, EventPriority priority) {
        if (priority == null) {
            for (EventPriority p : PRIORITIES) {
                this.tier(event, mod, p);
            }
            return;
        }
        // 上一次触发已经提前做到最后一档的：引擎接着叫后面的档时不再做；又从那一档或更前面叫起，就是新的一次触发
        Map<String, EventPriority> ahead = AHEAD.get();
        String key = ahead.isEmpty() ? null : mod + " " + event.getClass().getName();
        EventPriority from = key == null ? null : ahead.get(key);
        if (from != null) {
            if (priority.compareTo(from) > 0) {
                return;
            }
            ahead.remove(key);
        }
        this.tier(event, mod, priority);
        if (!canceled(event)) {
            return;
        }
        // 引擎里一取消就不再往下传：本模组后面的档在这里接着做，说了 receiveCanceled 的才收得到
        for (EventPriority p : PRIORITIES) {
            if (p.compareTo(priority) > 0) {
                this.tier(event, mod, p);
            }
        }
        if (!canceled(event)) {
            ahead.put(mod + " " + event.getClass().getName(), priority);
        }
    }

    /** 取消了、本模组后面的档已经接着做完、又改回不取消的：模组和事件 → 是从哪一档接着做的。一次触发只在一条线程上。 */
    private static final ThreadLocal<Map<String, EventPriority>> AHEAD = ThreadLocal.withInitial(HashMap::new);

    /** 一个模组的一档监听。 */
    private void tier(Event event, String mod, EventPriority p) {
        for (Listener l : this.listeners) {
            if (canceled(event) && !l.receiveCanceled) {
                continue;
            }
            if (l.priority == p && l.type.isInstance(event) && mod.equals(l.mod)) {
                run(l, event);
            }
        }
    }

    /** 引擎触发的：按优先级给全部模组的监听，不能取消的才用它。监听抛的异常写日志，不往外抛。 */
    public void fireAll(Event event) {
        for (EventPriority p : PRIORITIES) {
            for (Listener l : this.listeners) {
                if (l.priority == p && l.type.isInstance(event)) {
                    String before = ModLoading.enter(l.mod);
                    try {
                        run(l, event);
                    } finally {
                        ModLoading.enter(before);
                    }
                }
            }
        }
    }

    private static void run(Listener l, Event event) {
        try {
            l.call.run(event);
        } catch (Throwable t) {
            if (!l.failed) {
                l.failed = true;
                Native.log(2, "模组 " + l.mod + " 监听 " + event.getClass().getName() + " 出错（这个监听以后不再写）：" + Errors.text(t));
            }
        }
    }

    /** 模组自己触发的：全部模组的监听都给，异常照原件往外抛。 */
    @Override
    public <T extends Event> T post(T event) {
        for (EventPriority p : PRIORITIES) {
            this.post(p, event);
        }
        return event;
    }

    @Override
    public <T extends Event> T post(EventPriority phase, T event) {
        for (Listener l : this.listeners) {
            if (canceled(event) && !l.receiveCanceled) {
                continue;
            }
            if (l.priority == phase && l.type.isInstance(event)) {
                try {
                    l.call.run(event);
                } catch (RuntimeException | Error t) {
                    throw t;
                } catch (Throwable t) {
                    throw new RuntimeException(t);
                }
            }
        }
        return event;
    }

    @Override
    public void start() {}
}
