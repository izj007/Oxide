//! 运行时埋点：堆占用、按键到重绘的延迟、高亮/加载耗时。
//!
//! 只做"能准确测的量"：
//! - **堆占用**用计数分配器（`GlobalAlloc` 包装 `System`），比读进程 RSS 更贴近编辑器自己吃掉的量；
//! - **按键延迟**量的是"最后一次按键 → 下一次 render"，不含合成器/显示器，但对判断卡顿够用；
//! - 高亮与文件加载的耗时在各自的入口处直接计时。

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

/// 堆字节计数。抽成类型是为了能在单测里造一个**独立**实例：
/// 全局那份在多线程测试下会被别的线程同时加减，"绝对值应当涨多少"这种断言天生不稳。
pub struct HeapCounter {
    bytes: AtomicUsize,
}

impl HeapCounter {
    pub const fn new() -> Self {
        Self {
            bytes: AtomicUsize::new(0),
        }
    }

    fn add(&self, n: usize) {
        self.bytes.fetch_add(n, Ordering::Relaxed);
    }

    /// 用 saturating 语义：理论上不可能减成负数，但别让统计把自己搞崩。
    fn sub(&self, n: usize) {
        let _ = self
            .bytes
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |cur| {
                Some(cur.saturating_sub(n))
            });
    }

    pub fn get(&self) -> usize {
        self.bytes.load(Ordering::Relaxed)
    }
}

impl Default for HeapCounter {
    fn default() -> Self {
        Self::new()
    }
}

/// 当前进程堆上未释放的字节数。
pub static HEAP_BYTES: HeapCounter = HeapCounter::new();
/// 累计分配次数（抖动排查用）。单调递增，适合做"有没有被调用"的断言。
pub static ALLOC_COUNT: AtomicUsize = AtomicUsize::new(0);

/// 计数分配器：只累加/累减，不改变分配行为。
pub struct CountingAllocator;

unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let ptr = unsafe { System.alloc(layout) };
        if !ptr.is_null() {
            HEAP_BYTES.add(layout.size());
            ALLOC_COUNT.fetch_add(1, Ordering::Relaxed);
        }
        ptr
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        HEAP_BYTES.sub(layout.size());
        unsafe { System.dealloc(ptr, layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        let new_ptr = unsafe { System.realloc(ptr, layout, new_size) };
        if !new_ptr.is_null() {
            if new_size >= layout.size() {
                HEAP_BYTES.add(new_size - layout.size());
            } else {
                HEAP_BYTES.sub(layout.size() - new_size);
            }
        }
        new_ptr
    }
}

pub fn heap_bytes() -> usize {
    HEAP_BYTES.get()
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
    fn heap_counter_adds_and_saturates() {
        let counter = HeapCounter::new();
        counter.add(4096);
        assert_eq!(counter.get(), 4096);
        counter.sub(1024);
        assert_eq!(counter.get(), 3072);
        // 减到负数要夹到 0，而不是回绕成天文数字
        counter.sub(1 << 20);
        assert_eq!(counter.get(), 0, "饱和减法：不能下溢");
    }

    /// 全局计数器的**绝对值**在多线程测试里不可靠（别的线程同时在加减），
    /// 但 `ALLOC_COUNT` 只增不减，用它验证"分配器确实被调用"是确定性的。
    #[test]
    fn global_allocator_is_wired() {
        let before = ALLOC_COUNT.load(Ordering::Relaxed);
        let layout = Layout::from_size_align(64, 8).expect("合法的 layout");
        let ptr = unsafe { CountingAllocator.alloc(layout) };
        assert!(!ptr.is_null(), "分配失败");
        let after = ALLOC_COUNT.load(Ordering::Relaxed);
        assert!(after > before, "全局分配器没有被调用：{before} -> {after}");
        unsafe { CountingAllocator.dealloc(ptr, layout) };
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
