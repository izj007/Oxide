//! 运行时埋点：堆占用、按键到重绘的延迟、高亮/加载耗时。
//!
//! 只做"能准确测的量"：
//! - **堆占用**用计数分配器（`GlobalAlloc` 包装 `System`），比读进程 RSS 更贴近编辑器自己吃掉的量；
//! - **按键延迟**量的是"最后一次按键 → 下一次 render"，不含合成器/显示器，但对判断卡顿够用；
//! - 高亮与文件加载的耗时在各自的入口处直接计时。

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

/// 当前进程堆上未释放的字节数。
pub static HEAP_BYTES: AtomicUsize = AtomicUsize::new(0);
/// 累计分配次数（抖动排查用）。
pub static ALLOC_COUNT: AtomicUsize = AtomicUsize::new(0);

/// 计数分配器：只累加/累减，不改变分配行为。
pub struct CountingAllocator;

unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let ptr = unsafe { System.alloc(layout) };
        if !ptr.is_null() {
            HEAP_BYTES.fetch_add(layout.size(), Ordering::Relaxed);
            ALLOC_COUNT.fetch_add(1, Ordering::Relaxed);
        }
        ptr
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // 用 saturating 语义：理论上不可能减成负数，但别让统计把自己搞崩
        let _ = HEAP_BYTES.try_update(Ordering::Relaxed, Ordering::Relaxed, |cur| {
            Some(cur.saturating_sub(layout.size()))
        });
        unsafe { System.dealloc(ptr, layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        let new_ptr = unsafe { System.realloc(ptr, layout, new_size) };
        if !new_ptr.is_null() {
            if new_size >= layout.size() {
                HEAP_BYTES.fetch_add(new_size - layout.size(), Ordering::Relaxed);
            } else {
                let _ = HEAP_BYTES.try_update(Ordering::Relaxed, Ordering::Relaxed, |cur| {
                    Some(cur.saturating_sub(layout.size() - new_size))
                });
            }
        }
        new_ptr
    }
}

pub fn heap_bytes() -> usize {
    HEAP_BYTES.load(Ordering::Relaxed)
}

/// 编辑器运行时指标（性能面板直接读这些值）。
#[derive(Debug, Default, Clone)]
pub struct PerfStats {
    /// 最近一次按键 → 重绘的耗时（ms）
    pub input_ms: f32,
    /// 最近一次整篇语法解析耗时（ms）
    pub highlight_ms: f32,
    /// 最近一次文件加载耗时（ms）
    pub load_ms: f32,
    /// 当前堆占用
    pub heap_bytes: usize,
    /// 累计重绘次数
    pub frames: u64,
    /// 按键时间戳（内部用）
    pub pending_input: Option<Instant>,
}

impl PerfStats {
    /// 记一次按键，等下一次重绘时结算延迟。
    pub fn mark_input(&mut self) {
        self.pending_input = Some(Instant::now());
    }

    /// 重绘时调用：结算按键延迟并累加重绘次数。
    pub fn on_frame(&mut self) {
        self.frames = self.frames.saturating_add(1);
        if let Some(at) = self.pending_input.take() {
            self.input_ms = at.elapsed().as_secs_f32() * 1000.0;
        }
        self.heap_bytes = heap_bytes();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allocator_tracks_heap() {
        // 直接调分配器，而不是 `vec![0u8; n]`：大块零初始化在 std 里可能走
        // `alloc_zeroed` 的快路径（各平台实现不同，macOS 上就绕过了计数），
        // 那样测的是 std 而非我们自己的 alloc/dealloc。
        let layout = Layout::from_size_align(8 * 1024 * 1024, 16).expect("合法的 layout");
        let before = heap_bytes();
        let ptr = unsafe { CountingAllocator.alloc(layout) };
        assert!(!ptr.is_null(), "分配失败");
        let during = heap_bytes();
        assert!(
            during >= before + layout.size(),
            "分配后统计应至少增长 {}：{before} -> {during}",
            layout.size()
        );
        unsafe { CountingAllocator.dealloc(ptr, layout) };
        let after = heap_bytes();
        assert!(after < during, "释放后统计应当回落：{during} -> {after}");
    }

    #[test]
    fn input_latency_is_measured_on_frame() {
        let mut stats = PerfStats::default();
        stats.mark_input();
        std::thread::sleep(std::time::Duration::from_millis(10));
        stats.on_frame();
        assert!(
            stats.input_ms >= 5.0,
            "延迟应当 >= 5ms，实际 {}",
            stats.input_ms
        );
        assert_eq!(stats.frames, 1);
        // 没有新按键时不该把上一次的延迟清零或重算
        stats.on_frame();
        assert!(stats.input_ms >= 5.0);
        assert_eq!(stats.frames, 2);
    }
}
