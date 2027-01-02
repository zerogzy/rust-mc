package rmc.bridge;

import java.lang.ref.Cleaner;
import java.lang.ref.WeakReference;
import java.util.HashMap;
import java.util.Map;
import java.util.concurrent.atomic.AtomicLong;

/**
 * 引擎里物品带的一份数据（名字、组件、装着的东西），Java 只拿着它的句柄（openspec 变更 item-data-ownership，design.md D6）。
 *
 * 引擎每给一次句柄都记一次数，这边收到一次就要调一次 of 或 again，不管用不用得上。对象被回收时把收过的次数还回去，引擎才放开
 * 那份数据。同一个句柄同时只有一个对象，比内容就是比对象。
 *
 * 把 number 交给本地方法时，对象要活到方法返回：调用后面跟一句 Reference.reachabilityFence。
 */
public final class ItemData {
    private static final Cleaner CLEANER = Cleaner.create();
    private static final Map<Integer, Count> LIVE = new HashMap<>();

    /** 收过几次。不能引用着 ItemData，不然它永远不会被回收。 */
    private static final class Count implements Runnable {
        final int number;
        final AtomicLong times = new AtomicLong(1);
        WeakReference<ItemData> of;

        Count(int number) {
            this.number = number;
        }

        @Override
        public void run() {
            synchronized (LIVE) {
                // 回收以后又收到同一个句柄的，表里已经是新的那一个
                LIVE.remove(this.number, this);
            }
            Native.dropData(this.number, this.times.get());
        }
    }

    public final int number;
    private final Count count;

    private ItemData(Count count) {
        this.number = count.number;
        this.count = count;
    }

    /** 收下引擎给的一个句柄；没有数据（0）是 null。 */
    public static ItemData of(int number) {
        if (number == 0) {
            return null;
        }
        synchronized (LIVE) {
            Count count = LIVE.get(number);
            ItemData data = count == null ? null : count.of.get();
            if (data != null) {
                return data.again();
            }
            count = new Count(number);
            data = new ItemData(count);
            count.of = new WeakReference<>(data);
            LIVE.put(number, count);
            CLEANER.register(data, count);
            return data;
        }
    }

    /** 又收到一次同一个句柄。 */
    public ItemData again() {
        this.count.times.incrementAndGet();
        return this;
    }

    /**
     * 收下一串格子的句柄：从 at 开始，每 step 个数里有一个。都没有数据时是 null。before 是这些格子上一次的，
     * 没变的不用查表；可以是 null。
     */
    static ItemData[] all(int[] numbers, int at, int step, ItemData[] before) {
        ItemData[] out = null;
        for (int i = 0, k = at; k < numbers.length; i++, k += step) {
            int n = numbers[k];
            if (n == 0) {
                continue;
            }
            if (out == null) {
                out = new ItemData[(numbers.length - at + step - 1) / step];
            }
            ItemData old = before != null && i < before.length ? before[i] : null;
            out[i] = old != null && old.number == n ? old.again() : of(n);
        }
        return out;
    }

    static ItemData at(ItemData[] all, int i) {
        return all == null ? null : all[i];
    }

    public static int number(ItemData data) {
        return data == null ? 0 : data.number;
    }
}
