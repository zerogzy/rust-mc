//! 回调期间 Java 能读写的世界（design.md D9）：线程局部的栈，回调进 Java 之前压一项，返回时弹出，
//! `Native` 的世界方法用栈顶那一项。栈空时（不在回调里）报错。

use sim::behavior::{BlockCtx, BlockView, PlaceCtx};
use std::cell::RefCell;

/// 栈里的一项。里面是裸指针：只在压它的那次回调期间有效，由 [`enter`] 保证。
#[derive(Clone, Copy)]
pub enum Frame {
    /// 能读能写。
    Edit(*mut BlockCtx<'static, 'static>),
    /// 只读（`updateShape`）。
    View(*const BlockView<'static>),
    /// 只读，另有放置的信息（`getStateForPlacement`）。
    Place(*const PlaceCtx<'static>),
}

impl Frame {
    pub fn edit(c: &mut BlockCtx) -> Self {
        Frame::Edit(std::ptr::from_mut(c).cast())
    }

    pub fn view(c: &BlockView) -> Self {
        Frame::View(std::ptr::from_ref(c).cast())
    }

    pub fn place(c: &PlaceCtx) -> Self {
        Frame::Place(std::ptr::from_ref(c).cast())
    }
}

/// [`Frame`] 借出来的样子。
pub enum World<'x> {
    Edit(&'x mut BlockCtx<'static, 'static>),
    View(&'x BlockView<'static>),
    Place(&'x PlaceCtx<'static>),
}

thread_local! {
    static STACK: RefCell<Vec<Frame>> = const { RefCell::new(Vec::new()) };
}

/// 丢掉时弹出。
pub struct Leave(());

impl Drop for Leave {
    fn drop(&mut self) {
        STACK.with(|s| s.borrow_mut().pop());
    }
}

/// 压一项。调用方要一直拿着返回值，直到这次回调结束，而且期间不碰 `frame` 指的东西。
#[must_use]
pub fn enter(frame: Frame) -> Leave {
    STACK.with(|s| s.borrow_mut().push(frame));
    Leave(())
}

/// 在不在回调里。
pub fn active() -> bool {
    STACK.with(|s| !s.borrow().is_empty())
}

/// 用栈顶的世界做一件事。`f` 里可以再引出回调（换方块引出别的方块的 `onPlace`），那时压的是新的一项。
pub fn with<R>(f: impl FnOnce(World) -> Result<R, String>) -> Result<R, String> {
    let top = STACK.with(|s| s.borrow().last().copied()).ok_or("只能在世界的回调里读写世界")?;
    // SAFETY：指针来自正在进行的回调的参数（`enter` 的约定），那边的借用在进 Java 期间不用；同一线程上嵌套的回调压自己的
    // 一项，返回之前弹掉，所以同一项同时只借出一次。生命期写成 'static 只为了放进栈里，`World` 借不出这个函数。
    f(match top {
        Frame::Edit(p) => World::Edit(unsafe { &mut *p }),
        Frame::View(p) => World::View(unsafe { &*p }),
        Frame::Place(p) => World::Place(unsafe { &*p }),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn outside_a_callback_is_an_error() {
        assert!(!active());
        assert!(with(|_| Ok(())).unwrap_err().contains("回调"));
    }

    /// 嵌套：里面的一项弹掉以后，栈顶还是外面那一项。
    #[test]
    fn nested_frames_pop_in_order() {
        let a = enter(Frame::View(std::ptr::null()));
        {
            let _b = enter(Frame::Place(std::ptr::null()));
            assert!(STACK.with(|s| matches!(s.borrow().last(), Some(Frame::Place(_)))));
        }
        assert!(STACK.with(|s| matches!(s.borrow().last(), Some(Frame::View(_)))));
        drop(a);
        assert!(!active());
    }
}
