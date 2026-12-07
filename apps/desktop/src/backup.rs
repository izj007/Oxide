//! 未保存内容的缓存（hot exit）。
//!
//! 编辑器关掉之后，`未命名-1.txt` 里敲的东西不该消失。这里把"有改动但没保存"的文档
//! 写进 `<配置目录>/backup/`，下次启动再读回来：
//!
//! ```text
//! <配置目录>/backup/
//!   index.json      # 每条：id / 名字 / 原路径 / 是否未命名 / 时间戳
//!   <id>.txt        # 正文原文（不是编码后的字节，恢复时不需要再解码）
//! ```
//!
//! 只缓存"脏"文档：保存过、或者内容与磁盘一致的文档没有缓存价值。
//! 大文件（mmap 视图）与只读文档直接跳过——它们的正文不在内存里。

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// 一条缓存记录。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Entry {
    pub id: String,
    /// 标签上显示的名字，例如 `未命名-1.txt`
    pub name: String,
    /// 未命名文档这里是占位路径（等于名字），真实文件是磁盘路径
    pub path: String,
    /// 新建的空白文档（还没落过盘）
    pub untitled: bool,
    /// 写入时间（unix 秒），只用于展示与排错
    pub saved_at: u64,
}

/// `index.json` 的结构。
#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Index {
    #[serde(default)]
    pub entries: Vec<Entry>,
}

/// 缓存目录：跟配置文件同级。
pub fn dir(settings_path: &Path) -> PathBuf {
    settings_path
        .parent()
        .map(|d| d.join("backup"))
        .unwrap_or_else(|| PathBuf::from("backup"))
}

/// 读索引；文件缺失或损坏都当空处理（缓存丢了不该影响启动）。
pub fn read_index(dir: &Path) -> Index {
    let Ok(text) = std::fs::read_to_string(dir.join("index.json")) else {
        return Index::default();
    };
    serde_json::from_str(&text).unwrap_or_default()
}

/// 读某条记录的正文。
pub fn read_content(dir: &Path, id: &str) -> Option<String> {
    std::fs::read_to_string(dir.join(format!("{id}.txt"))).ok()
}

/// 立刻丢弃某个文档的缓存（用户手工关掉标签时调用）。
///
/// 不能只等下一次 `sync` 去剪枝：关掉标签后如果马上崩溃/强杀，索引里那条还在，
/// 下次启动又会被恢复出来。所以这里同时删正文文件和索引记录。
pub fn forget(dir: &Path, id: &str) {
    let _ = std::fs::remove_file(dir.join(format!("{id}.txt")));

    let mut index = read_index(dir);
    let before = index.entries.len();
    index.entries.retain(|e| e.id != id);
    if index.entries.len() != before {
        let json = serde_json::to_string_pretty(&index).unwrap_or_else(|_| "{}".to_string());
        let _ = std::fs::write(dir.join("index.json"), json);
    }
}

/// 用一批"当前应该存在的缓存"整体重写目录，并删掉不再需要的文件。
///
/// 整体重写而不是增量更新：条目数量是个位数，简单可靠比省那点 IO 重要；
/// 而且能顺手清掉那些"后来保存了"的旧缓存。
pub fn sync(dir: &Path, items: &[(String, String, String, bool, String)]) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;

    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);

    let mut entries = Vec::with_capacity(items.len());
    let mut keep = HashSet::new();
    for (id, name, path, untitled, content) in items {
        std::fs::write(dir.join(format!("{id}.txt")), content)?;
        keep.insert(format!("{id}.txt"));
        entries.push(Entry {
            id: id.clone(),
            name: name.clone(),
            path: path.clone(),
            untitled: *untitled,
            saved_at: now,
        });
    }

    let index = Index { entries };
    let json = serde_json::to_string_pretty(&index).unwrap_or_else(|_| "{}".to_string());
    std::fs::write(dir.join("index.json"), json)?;

    // 清掉已经不需要的正文文件（保存过了 / 标签关掉了 / 内容清空了）
    if let Ok(read) = std::fs::read_dir(dir) {
        for entry in read.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.ends_with(".txt") && !keep.contains(&name) {
                let _ = std::fs::remove_file(entry.path());
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("oxide-backup-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn sync_writes_and_prunes() {
        let dir = temp_dir("sync");
        sync(
            &dir,
            &[(
                "doc-untitled-1".to_string(),
                "未命名-1.txt".to_string(),
                "未命名-1.txt".to_string(),
                true,
                "hello".to_string(),
            )],
        )
        .unwrap();

        let index = read_index(&dir);
        assert_eq!(index.entries.len(), 1);
        assert!(index.entries[0].untitled);
        assert_eq!(
            read_content(&dir, "doc-untitled-1").as_deref(),
            Some("hello")
        );

        // 第二次同步不再包含它（用户保存了），正文文件应当被清掉
        sync(&dir, &[]).unwrap();
        assert!(read_index(&dir).entries.is_empty());
        assert!(!dir.join("doc-untitled-1.txt").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn broken_index_is_ignored() {
        let dir = temp_dir("broken");
        std::fs::write(dir.join("index.json"), "{not json").unwrap();
        assert!(read_index(&dir).entries.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 手工关闭标签后必须立刻查不到这条缓存：否则下次启动又会把它捡回来。
    #[test]
    fn forget_drops_entry_and_content() {
        let dir = temp_dir("forget");
        sync(
            &dir,
            &[
                (
                    "doc-untitled-1".to_string(),
                    "未命名-1.txt".to_string(),
                    "未命名-1.txt".to_string(),
                    true,
                    "keep me".to_string(),
                ),
                (
                    "doc-untitled-2".to_string(),
                    "未命名-2.txt".to_string(),
                    "未命名-2.txt".to_string(),
                    true,
                    "drop me".to_string(),
                ),
            ],
        )
        .unwrap();

        forget(&dir, "doc-untitled-2");

        let index = read_index(&dir);
        assert_eq!(index.entries.len(), 1);
        assert_eq!(index.entries[0].id, "doc-untitled-1");
        assert!(read_content(&dir, "doc-untitled-2").is_none());
        assert!(read_content(&dir, "doc-untitled-1").is_some());

        // 再忘一次（已经不存在）也不该报错/写坏索引
        forget(&dir, "doc-untitled-2");
        assert_eq!(read_index(&dir).entries.len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
