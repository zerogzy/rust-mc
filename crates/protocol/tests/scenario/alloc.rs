//! 记下每个线程单次分配的最大字节数的分配器，用来查"按对方声明的长度、数量分配内存"。
//! 一个程序只能有一个全局分配器，`protocol_codec`、`protocol_packets` 共用它；按线程记，别的测试同时在跑也不会混进来。

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

thread_local! {
    static LARGEST: Cell<usize> = const { Cell::new(0) };
}

struct Watch;

// SAFETY: 分配和释放原样交给系统分配器，另外只改一个不分配内存的线程局部变量。
unsafe impl GlobalAlloc for Watch {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let _ = LARGEST.try_with(|m| m.set(m.get().max(layout.size())));
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, p: *mut u8, layout: Layout) {
        unsafe { System.dealloc(p, layout) }
    }

    unsafe fn realloc(&self, p: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        let _ = LARGEST.try_with(|m| m.set(m.get().max(new_size)));
        unsafe { System.realloc(p, layout, new_size) }
    }
}

#[global_allocator]
static WATCH: Watch = Watch;

/// 执行 `f`，返回结果和期间本线程最大的一次分配。
pub fn largest_alloc<T>(f: impl FnOnce() -> T) -> (T, usize) {
    LARGEST.set(0);
    let r = f();
    (r, LARGEST.get())
}
