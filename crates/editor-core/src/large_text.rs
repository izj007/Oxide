//! 超大文件（>4 GB）的内存映射只读文本视图。
//!
//! 设计要点：
//! - 文件通过 `mmap` 映射，**不读入内存**，操作系统按页换入，4 GB+ 文件也能秒开；
//! - 行索引使用 checkpoint（每 4096 行记一个行首字节偏移），索引体积约为行数的 1/512，
//!   4 GB 日志通常只需几 MB 到几十 MB；
//! - 取文本时按 checkpoint 顺序扫描，一次取一段连续行（`lines_range`），
//!   调用方只取可视窗口，天然是 O(可见行数) 的虚拟化渲染；
//! - 只读：编辑能力保留给普通内存文档，避免对映射页做原地写导致数据损坏。

use memmap2::Mmap;
use std::fmt;
use std::fs::File;
use std::io;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

/// 每隔多少行记录一个行首 checkpoint。
pub const CHECKPOINT_INTERVAL: u64 = 4096;

/// 扫描索引时的进度回调间隔（字节）。
const PROGRESS_STEP: u64 = 8 * 1024 * 1024;

pub struct LargeText {
    /// 空文件无法建立映射，用 `None` 表示。
    map: Option<Mmap>,
    /// 第 `i` 个元素 = 第 `i * CHECKPOINT_INTERVAL` 行的行首字节偏移。
    checkpoints: Vec<u64>,
    line_count: u64,
    has_crlf: bool,
}

impl fmt::Debug for LargeText {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LargeText")
            .field("bytes", &self.byte_len())
            .field("lines", &self.line_count)
            .field("checkpoints", &self.checkpoints.len())
            .field("crlf", &self.has_crlf)
            .finish()
    }
}

impl LargeText {
    /// 映射文件并建立行索引。
    ///
    /// `progress(scanned_bytes, total_bytes)` 会被周期性调用，可直接写入原子变量供 UI 轮询。
    pub fn open(path: &Path, cancel: &AtomicBool, progress: impl Fn(u64, u64)) -> io::Result<Self> {
        let file = File::open(path)?;
        let total = file.metadata()?.len();
        if total == 0 {
            return Ok(Self {
                map: None,
                checkpoints: vec![0],
                line_count: 1,
                has_crlf: false,
            });
        }
        // SAFETY: 只读映射；文件被外部进程截断时读取会得到 SIGBUS，这是只读查看器的已知取舍，
        // 与 ripgrep / less 等工具一致。
        let map = unsafe { Mmap::map(&file)? };
        let bytes: &[u8] = &map;

        let mut checkpoints: Vec<u64> = Vec::with_capacity((total / 4096 / 40) as usize + 2);
        checkpoints.push(0);
        let mut line: u64 = 0;
        let mut pos: usize = 0;
        let mut next_progress = PROGRESS_STEP;
        let mut has_crlf = false;

        while pos < bytes.len() {
            if cancel.load(Ordering::Relaxed) {
                return Err(io::Error::new(io::ErrorKind::Interrupted, "索引已取消"));
            }
            let Some(i) = memchr::memchr(b'\n', &bytes[pos..]) else {
                break;
            };
            let nl = pos + i;
            if !has_crlf && nl > 0 && bytes[nl - 1] == b'\r' {
                has_crlf = true;
            }
            line += 1;
            pos = nl + 1;
            if line % CHECKPOINT_INTERVAL == 0 {
                checkpoints.push(pos as u64);
            }
            if pos as u64 >= next_progress {
                progress(pos as u64, total);
                next_progress = pos as u64 + PROGRESS_STEP;
            }
        }

        // "a\nb\n" -> 3 行（末尾空行），与内存文档 `split('\n')` 的行数保持一致。
        let line_count = line + 1;
        progress(total, total);
        Ok(Self {
            map: Some(map),
            checkpoints,
            line_count,
            has_crlf,
        })
    }

    pub fn byte_len(&self) -> u64 {
        self.map.as_ref().map(|m| m.len() as u64).unwrap_or(0)
    }

    pub fn line_count(&self) -> u64 {
        self.line_count
    }

    pub fn has_crlf(&self) -> bool {
        self.has_crlf
    }

    pub fn avg_line_len(&self) -> f64 {
        self.byte_len() as f64 / self.line_count.max(1) as f64
    }

    fn bytes(&self) -> &[u8] {
        self.map.as_ref().map(|m| &m[..]).unwrap_or(&[])
    }

    /// 从 `pos` 之后找下一个换行符，返回换行符下标。
    fn next_newline(&self, pos: usize) -> Option<usize> {
        let bytes = self.bytes();
        if pos >= bytes.len() {
            return None;
        }
        memchr::memchr(b'\n', &bytes[pos..]).map(|i| pos + i)
    }

    /// 把 `line` 定位到行首字节偏移，返回 (offset, 该行实际行号)。
    fn seek_line(&self, line: u64) -> (usize, u64) {
        let block = (line / CHECKPOINT_INTERVAL) as usize;
        let mut cur = block as u64 * CHECKPOINT_INTERVAL;
        let mut pos = *self.checkpoints.get(block).unwrap_or(&0) as usize;
        while cur < line {
            match self.next_newline(pos) {
                Some(nl) => {
                    pos = nl + 1;
                    cur += 1;
                }
                None => break,
            }
        }
        (pos.min(self.bytes().len()), cur)
    }

    /// 取单行文本（不含行尾换行符）。
    pub fn line(&self, line: u64) -> Option<String> {
        if line >= self.line_count {
            return None;
        }
        self.lines_range(line, 1).pop().map(|(_, text)| text)
    }

    /// 取 `[start, start + count)` 区间的行，返回 (行号, 文本)。
    ///
    /// 依次扫描，只读取可视窗口，因此代价与 `count` 成正比，与文件总长无关。
    pub fn lines_range(&self, start: u64, count: usize) -> Vec<(u64, String)> {
        if count == 0 || start >= self.line_count {
            return Vec::new();
        }
        let bytes = self.bytes();
        let (mut pos, mut cur) = self.seek_line(start);
        let mut out = Vec::with_capacity(count);
        while out.len() < count && cur < self.line_count && pos <= bytes.len() {
            let end = self.next_newline(pos).unwrap_or(bytes.len());
            let mut slice = &bytes[pos..end];
            if slice.last() == Some(&b'\r') {
                slice = &slice[..slice.len() - 1];
            }
            out.push((cur, String::from_utf8_lossy(slice).into_owned()));
            if end >= bytes.len() {
                break;
            }
            pos = end + 1;
            cur += 1;
        }
        out
    }

    /// 用于状态栏显示的粗略字节偏移估算（大文件不维护精确行偏移表）。
    pub fn approx_offset_of_line(&self, line: u64) -> u64 {
        let (pos, _) = self.seek_line(line);
        pos as u64
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn write_temp(name: &str, content: &[u8]) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join("oxide-large-text-tests");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(name);
        let mut f = File::create(&path).unwrap();
        f.write_all(content).unwrap();
        f.flush().unwrap();
        path
    }

    #[test]
    fn indexes_lf_file_and_reads_windows() {
        let mut content = String::new();
        for i in 0..10_000 {
            content.push_str(&format!("line-{i}\n"));
        }
        let path = write_temp("lf.txt", content.as_bytes());
        let text = LargeText::open(&path, &AtomicBool::new(false), |_, _| {}).unwrap();
        assert_eq!(text.line_count(), 10_001);
        assert_eq!(text.line(0).unwrap(), "line-0");
        assert_eq!(text.line(9999).unwrap(), "line-9999");
        assert_eq!(text.line(10_000).unwrap(), "");

        let window = text.lines_range(5000, 3);
        assert_eq!(window.len(), 3);
        assert_eq!(window[0].1, "line-5000");
        assert_eq!(window[2].1, "line-5002");
    }

    #[test]
    fn strips_crlf_and_tracks_flag() {
        let path = write_temp("crlf.txt", b"a\r\nb\r\nc");
        let text = LargeText::open(&path, &AtomicBool::new(false), |_, _| {}).unwrap();
        assert!(text.has_crlf());
        assert_eq!(
            text.lines_range(0, 3),
            vec![(0, "a".into()), (1, "b".into()), (2, "c".into())]
        );
    }

    #[test]
    fn checkpoint_boundaries_are_consistent() {
        let mut content = String::new();
        for i in 0..(CHECKPOINT_INTERVAL * 3 + 7) {
            content.push_str(&format!("{i}\n"));
        }
        let path = write_temp("checkpoints.txt", content.as_bytes());
        let text = LargeText::open(&path, &AtomicBool::new(false), |_, _| {}).unwrap();
        for line in [
            CHECKPOINT_INTERVAL - 1,
            CHECKPOINT_INTERVAL,
            CHECKPOINT_INTERVAL * 2,
            CHECKPOINT_INTERVAL * 3 + 5,
        ] {
            assert_eq!(text.line(line).unwrap(), format!("{line}"));
        }
    }

    #[test]
    fn cancellation_aborts_indexing() {
        let mut content = String::new();
        for i in 0..1000 {
            content.push_str(&format!("{i}\n"));
        }
        let path = write_temp("cancel.txt", content.as_bytes());
        let cancel = AtomicBool::new(true);
        assert!(LargeText::open(&path, &cancel, |_, _| {}).is_err());
    }

    /// 手工压测：默认 `#[ignore]`，用 `cargo test -p oxide-core manual_large_file -- --ignored --nocapture` 触发。
    #[test]
    #[ignore]
    fn manual_large_file_1_5gb_smoke() {
        use std::io::Write;
        let path = std::env::temp_dir()
            .join("oxide-large-text-tests")
            .join("huge-1.5g.log");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        if !path.exists() || std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0) < 1_500_000_000
        {
            let mut f = std::io::BufWriter::with_capacity(8 << 20, File::create(&path).unwrap());
            let line =
                "2026-12-03T03:00:00Z INFO light-editor: virtualized large file smoke line\n";
            let mut written = 0u64;
            while written < 1_500_000_000 {
                f.write_all(line.as_bytes()).unwrap();
                written += line.len() as u64;
            }
            f.flush().unwrap();
        }
        let started = std::time::Instant::now();
        let text = LargeText::open(&path, &AtomicBool::new(false), |_, _| {}).unwrap();
        let index_ms = started.elapsed().as_millis();
        let checkpoint_bytes = text.checkpoints.len() * std::mem::size_of::<u64>();
        println!(
            "bytes={} lines={} index_ms={} checkpoints={} index_bytes={} avg_line={:.1}",
            text.byte_len(),
            text.line_count(),
            index_ms,
            text.checkpoints.len(),
            checkpoint_bytes,
            text.avg_line_len()
        );
        assert!(text.line_count() > 10_000_000);
        let last = text.line_count() - 2;
        let tail = text.lines_range(last, 3);
        println!("tail sample = {:?}", tail);
        assert!(tail[0].1.contains("virtualized large file smoke line"));
        std::fs::remove_file(&path).ok();
    }
}
