//! 自动更新：查 GitHub Releases、下载、替换当前可执行文件。
//!
//! 只做"能自证"的部分：
//! - 版本比较是纯函数（可单测）；
//! - 资产挑选按当前平台匹配（可单测）；
//! - 镜像前缀只是拼 URL（可单测）；
//! - 真正替换 exe 只在 Windows 上做，且先把自己改名再拷新的——
//!   Windows 允许给运行中的 exe 改名，但不允许覆盖。

use std::fs::File;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use serde::Deserialize;
use thiserror::Error;

/// 上游仓库（写死；换仓库时只改这里和 README 的下载链接）。
pub const REPO: &str = "izj007/Oxide";

#[derive(Debug, Error)]
pub enum UpdateError {
    #[error("网络请求失败: {0}")]
    Http(String),
    #[error("解析响应失败: {0}")]
    Parse(String),
    #[error("文件操作失败: {0}")]
    Io(String),
    #[error("压缩包损坏: {0}")]
    Archive(String),
    #[error("{0}")]
    Other(String),
}

/// 更新源配置。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    /// GitHub API 根地址；镜像可以把这里换成代理地址。
    pub api_base: String,
    /// 下载前缀（例如 `https://ghfast.top/`），留空表示直连 GitHub。
    pub mirror: String,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            api_base: "https://api.github.com".to_string(),
            mirror: String::new(),
        }
    }
}

impl Config {
    fn api_url(&self) -> String {
        format!(
            "{}/repos/{REPO}/releases/latest",
            self.api_base.trim_end_matches('/')
        )
    }

    /// 给下载地址套上镜像前缀。
    ///
    /// 约定和常见 GitHub 代理一致：`https://ghfast.top/` + 原始 URL。
    fn download_url(&self, url: &str) -> String {
        let mirror = self.mirror.trim();
        if mirror.is_empty() {
            return url.to_string();
        }
        format!("{}/{}", mirror.trim_end_matches('/'), url)
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct Asset {
    pub name: String,
    #[serde(rename = "browser_download_url")]
    pub url: String,
    #[serde(default)]
    pub size: u64,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Release {
    pub tag_name: String,
    // 注意：GitHub 对没设置标题的 release 会返回 `"name": null`，
    // 而 `#[serde(default)]` 只在"字段缺失"时生效，遇到显式 null 会报
    // `invalid type: null, expected a string` —— 自动更新曾因此全线失败。
    // 所以这两个字段必须用 Option。
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub body: Option<String>,
    #[serde(default)]
    pub assets: Vec<Asset>,
}

/// 当前平台期望的资产名关键字。
pub fn platform_keyword() -> &'static str {
    if cfg!(target_os = "windows") {
        "windows-x64.zip"
    } else if cfg!(target_os = "macos") {
        "macos"
    } else {
        "linux"
    }
}

/// 从 release 里挑当前平台的包。
pub fn asset_for_current_platform(release: &Release) -> Option<&Asset> {
    let keyword = platform_keyword();
    release.assets.iter().find(|a| a.name.contains(keyword))
}

/// `v0.2.1` / `0.2.1-beta.1` → (0, 2, 1)。
fn parse_version(text: &str) -> (u64, u64, u64) {
    let trimmed = text.trim().trim_start_matches(['v', 'V']);
    let core = trimmed.split(['-', '+']).next().unwrap_or("");
    let mut parts = core.split('.').map(|p| p.parse::<u64>().unwrap_or(0));
    (
        parts.next().unwrap_or(0),
        parts.next().unwrap_or(0),
        parts.next().unwrap_or(0),
    )
}

/// release 的 tag 是否比当前版本新。
pub fn is_newer(current: &str, tag: &str) -> bool {
    parse_version(tag) > parse_version(current)
}

fn http_get_bytes(url: &str, limit: u64) -> Result<Vec<u8>, UpdateError> {
    let mut response = ureq::get(url)
        .header(
            "User-Agent",
            &format!("Oxide/{}", env!("CARGO_PKG_VERSION")),
        )
        .call()
        .map_err(|e| UpdateError::Http(format!("{url}: {e}")))?;
    let bytes = response
        .body_mut()
        .with_config()
        .limit(limit)
        .read_to_vec()
        .map_err(|e| UpdateError::Http(format!("读取响应失败: {e}")))?;
    Ok(bytes)
}

/// 查最新 release。
pub fn latest(config: &Config) -> Result<Release, UpdateError> {
    let body = http_get_bytes(&config.api_url(), 4 * 1024 * 1024)?;
    serde_json::from_slice(&body).map_err(|e| UpdateError::Parse(format!("{e}")))
}

/// 下载资产到 `dest`，返回写入了多少字节。
pub fn download(config: &Config, asset: &Asset, dest: &Path) -> Result<u64, UpdateError> {
    let url = config.download_url(&asset.url);
    // 包大约 10~20 MB，给 256 MB 上限防止镜像返回错误页时把内存吃光
    let bytes = http_get_bytes(&url, 256 * 1024 * 1024)?;
    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent).map_err(|e| UpdateError::Io(e.to_string()))?;
    }
    let mut file = File::create(dest).map_err(|e| UpdateError::Io(e.to_string()))?;
    file.write_all(&bytes)
        .map_err(|e| UpdateError::Io(e.to_string()))?;
    Ok(bytes.len() as u64)
}

/// 从 zip 里取出可执行文件，落到 `out_path`。
///
/// 包里是 `Oxide/oxide.exe` 这种结构，所以按文件名找而不是按固定路径找。
pub fn extract_binary(zip_path: &Path, out_path: &Path) -> Result<PathBuf, UpdateError> {
    let file = File::open(zip_path).map_err(|e| UpdateError::Io(e.to_string()))?;
    let mut archive =
        zip::ZipArchive::new(file).map_err(|e| UpdateError::Archive(e.to_string()))?;

    let wanted = if cfg!(windows) { "oxide.exe" } else { "oxide" };
    for index in 0..archive.len() {
        let mut entry = archive
            .by_index(index)
            .map_err(|e| UpdateError::Archive(e.to_string()))?;
        if !entry.is_file() {
            continue;
        }
        let name = entry
            .name()
            .rsplit('/')
            .next()
            .unwrap_or_default()
            .to_string();
        if name != wanted {
            continue;
        }
        if let Some(parent) = out_path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| UpdateError::Io(e.to_string()))?;
        }
        let mut out = File::create(out_path).map_err(|e| UpdateError::Io(e.to_string()))?;
        let mut buf = Vec::new();
        entry
            .read_to_end(&mut buf)
            .map_err(|e| UpdateError::Archive(e.to_string()))?;
        out.write_all(&buf)
            .map_err(|e| UpdateError::Io(e.to_string()))?;
        return Ok(out_path.to_path_buf());
    }
    Err(UpdateError::Archive(format!("压缩包里没有找到 {wanted}")))
}

/// 用新 exe 替换当前进程的可执行文件；调用方负责重启。
///
/// Windows 上运行中的 exe 不能覆盖，但**可以改名**：先把自己挪成 `.old`，
/// 再把新文件放到原位置。旧的 `.old` 会在下次启动时由 `cleanup_old` 删掉。
pub fn replace_current_exe(new_exe: &Path) -> Result<PathBuf, UpdateError> {
    let current = std::env::current_exe().map_err(|e| UpdateError::Io(e.to_string()))?;
    swap_exe(&current, new_exe)?;
    Ok(current)
}

/// 替换时遇到瞬时占用的重试次数与间隔。
///
/// Windows 上杀掉/重启瞬间、杀毒软件扫描、资源管理器取图标都可能短暂锁住 exe，
/// 单次 rename 失败就放弃太脆——之前用户在设置页看到的
/// 「另一个程序正在使用此文件 (os error 32)」就是这么来的。
const SWAP_ATTEMPTS: u32 = 8;
const SWAP_RETRY_DELAY: std::time::Duration = std::time::Duration::from_millis(120);

/// 这类错误通常是瞬时的，值得等一会儿再试。
fn is_transient_io(err: &std::io::Error) -> bool {
    matches!(
        err.raw_os_error(),
        // ERROR_SHARING_VIOLATION / ERROR_LOCK_VIOLATION / ERROR_ACCESS_DENIED
        Some(32) | Some(33) | Some(5)
    )
}

fn old_path_for(current: &Path) -> PathBuf {
    current.with_file_name(format!(
        "{}.old",
        current
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "oxide.exe".to_string())
    ))
}

/// 把 `current` 改名成 `<名字>.old`，再把 `new_exe` 拷过去。
///
/// 遇到共享冲突/拒绝访问会重试几次（见 [`SWAP_ATTEMPTS`]）；拷失败会把旧文件改回去，
/// 至少还能继续用旧版本。抽成带路径参数的函数是为了能单测
/// （真正的 `current_exe()` 是测试进程自己，不能动）。
pub fn swap_exe(current: &Path, new_exe: &Path) -> Result<(), UpdateError> {
    let old = old_path_for(current);
    let mut last_err: Option<std::io::Error> = None;
    for attempt in 0..SWAP_ATTEMPTS {
        if attempt > 0 {
            std::thread::sleep(SWAP_RETRY_DELAY);
        }
        // .old 若已存在先删掉；删不掉（被占用）就直接尝试改名，失败会进入下一轮
        match std::fs::remove_file(&old) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(_) => {}
        }
        match std::fs::rename(current, &old) {
            Ok(()) => {
                if let Err(err) = std::fs::copy(new_exe, current) {
                    // 拷失败就把旧文件改回去，至少还能继续用旧版本
                    let _ = std::fs::remove_file(current);
                    let _ = std::fs::rename(&old, current);
                    return Err(UpdateError::Io(format!("写入新版本失败: {err}")));
                }
                return Ok(());
            }
            Err(err) if is_transient_io(&err) => {
                last_err = Some(err);
            }
            Err(err) => {
                return Err(UpdateError::Io(format!(
                    "把当前程序改名为 {} 失败: {err}",
                    old.display()
                )));
            }
        }
    }
    Err(UpdateError::Io(format!(
        "把当前程序改名为 {} 失败: {}（程序文件被其它进程占用，常见于杀毒软件或另一个 Oxide 实例）",
        old.display(),
        last_err
            .map(|e| e.to_string())
            .unwrap_or_else(|| "未知错误".to_string())
    )))
}

/// 暂存的新 exe 文件名（放在 `%TEMP%/oxide-update/` 下）。
fn pending_exe_name() -> &'static str {
    if cfg!(windows) {
        "oxide.new.exe"
    } else {
        "oxide.new"
    }
}

/// 暂存更新的目录。与下载解包用的是同一个目录，因此 `extract_binary` 的产物可以直接暂存。
pub fn pending_dir() -> PathBuf {
    std::env::temp_dir().join("oxide-update")
}

fn pending_marker() -> &'static str {
    "pending.txt"
}

/// 把解包好的新 exe 标成"待下次启动安装"。
///
/// 用在「即时替换被占用」的兜底：当前进程退出后文件锁自然释放，
/// 下次启动时由 [`apply_pending`] 先换文件、再拉起新版本。
pub fn stage_pending(source: &Path, tag: &str) -> Result<PathBuf, UpdateError> {
    stage_pending_in(&pending_dir(), source, tag)
}

fn stage_pending_in(dir: &Path, source: &Path, tag: &str) -> Result<PathBuf, UpdateError> {
    std::fs::create_dir_all(dir).map_err(|e| UpdateError::Io(e.to_string()))?;
    let dest = dir.join(pending_exe_name());
    if source != dest {
        std::fs::copy(source, &dest).map_err(|e| UpdateError::Io(e.to_string()))?;
    }
    std::fs::write(dir.join(pending_marker()), tag).map_err(|e| UpdateError::Io(e.to_string()))?;
    Ok(dest)
}

/// 是否有待安装的更新。
pub fn has_pending() -> bool {
    let dir = pending_dir();
    dir.join(pending_exe_name()).exists() && dir.join(pending_marker()).exists()
}

/// 安装待安装的更新（替换当前 exe），返回被替换的路径。
///
/// 启动流程在开窗口之前调用：此时上个进程刚退出、文件锁已释放，
/// 换完由调用方拉起新 exe 退出自己。失败会清掉暂存，避免每次启动都卡在这里。
pub fn apply_pending() -> Result<PathBuf, UpdateError> {
    let current = std::env::current_exe().map_err(|e| UpdateError::Io(e.to_string()))?;
    apply_pending_in(&pending_dir(), &current)?;
    Ok(current)
}

fn apply_pending_in(dir: &Path, current: &Path) -> Result<(), UpdateError> {
    let exe = dir.join(pending_exe_name());
    let marker = dir.join(pending_marker());
    if !exe.exists() {
        let _ = std::fs::remove_file(&marker);
        return Err(UpdateError::Other("没有待安装的更新".to_string()));
    }
    let result = swap_exe(current, &exe);
    // 无论成败都清掉暂存：成功时文件已拷过去，失败时留着只会在下次启动再卡一次
    let _ = std::fs::remove_file(&exe);
    let _ = std::fs::remove_file(&marker);
    result
}

/// 删掉上次更新留下的 `.old`（启动时调用，失败无所谓）。
pub fn cleanup_old() {
    let Ok(current) = std::env::current_exe() else {
        return;
    };
    let old = current.with_file_name(format!(
        "{}.old",
        current
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "oxide.exe".to_string())
    ));
    if old.exists() {
        let _ = std::fs::remove_file(old);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_comparison() {
        assert!(is_newer("0.1.0", "v0.1.1"));
        assert!(is_newer("0.1.0", "v0.2.0"));
        assert!(is_newer("0.9.9", "1.0.0"));
        assert!(!is_newer("0.1.0", "v0.1.0"));
        assert!(!is_newer("0.2.0", "v0.1.9"));
        // 预发布后缀按主版本比较
        assert!(is_newer("0.1.0", "v0.1.1-beta.2"));
        assert!(!is_newer("1.0.0", "v1.0.0-rc1"));
    }

    #[test]
    fn mirror_prefix_joins_once() {
        let cfg = Config {
            api_base: "https://api.github.com/".to_string(),
            mirror: "https://ghfast.top/".to_string(),
        };
        assert_eq!(
            cfg.download_url("https://github.com/x/y.zip"),
            "https://ghfast.top/https://github.com/x/y.zip"
        );
        assert_eq!(
            cfg.api_url(),
            "https://api.github.com/repos/izj007/Oxide/releases/latest"
        );

        let plain = Config::default();
        assert_eq!(
            plain.download_url("https://github.com/x/y.zip"),
            "https://github.com/x/y.zip"
        );
    }

    fn sample_release() -> Release {
        serde_json::from_str(
            r#"{
              "tag_name": "v0.2.0",
              "name": "0.2.0",
              "assets": [
                {"name": "Oxide-windows-x64.zip", "browser_download_url": "https://e/win.zip", "size": 11},
                {"name": "Oxide-linux-x64.tar.gz", "browser_download_url": "https://e/linux.tgz"},
                {"name": "Oxide-macos-arm64.tar.gz", "browser_download_url": "https://e/mac.tgz"}
              ]
            }"#,
        )
        .unwrap()
    }

    #[test]
    fn picks_asset_for_platform() {
        let release = sample_release();
        let asset = asset_for_current_platform(&release).expect("应当能挑到当前平台的包");
        if cfg!(windows) {
            assert_eq!(asset.name, "Oxide-windows-x64.zip");
        } else if cfg!(target_os = "macos") {
            assert!(asset.name.contains("macos"));
        } else {
            assert!(asset.name.contains("linux"));
        }
    }

    #[test]
    fn extracts_binary_from_zip() {
        use zip::write::SimpleFileOptions;

        let dir = std::env::temp_dir().join(format!("oxide-update-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let zip_path = dir.join("pkg.zip");

        // 包里文件名的平台差异：Windows 是 oxide.exe，其它平台是 oxide
        let wanted = if cfg!(windows) { "oxide.exe" } else { "oxide" };
        {
            let file = File::create(&zip_path).unwrap();
            let mut writer = zip::ZipWriter::new(file);
            writer
                .start_file(format!("Oxide/{wanted}"), SimpleFileOptions::default())
                .unwrap();
            writer.write_all(b"binary-bytes").unwrap();
            writer.finish().unwrap();
        }

        let out = dir.join("extracted.exe");
        let path = extract_binary(&zip_path, &out).expect("应当能解出可执行文件");
        let content = std::fs::read(&path).unwrap();
        assert_eq!(content, b"binary-bytes");

        // 名字不匹配时要明确报错，而不是悄悄解出别的东西
        let other = dir.join("other.zip");
        {
            let file = File::create(&other).unwrap();
            let mut writer = zip::ZipWriter::new(file);
            writer
                .start_file("Oxide/readme.txt", SimpleFileOptions::default())
                .unwrap();
            writer.write_all(b"nope").unwrap();
            writer.finish().unwrap();
        }
        assert!(extract_binary(&other, &dir.join("none")).is_err());

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// GitHub 对没设标题的 release 返回 `"name": null`，这里必须能解析。
    #[test]
    fn release_with_null_name_parses() {
        let json = r#"{
            "tag_name": "v0.2.1",
            "name": null,
            "body": null,
            "assets": [
                {
                    "name": "Oxide-windows-x64.zip",
                    "browser_download_url": "https://example.com/a.zip",
                    "size": 100
                }
            ]
        }"#;
        let release: Release = serde_json::from_str(json).expect("null 字段也要能解析");
        assert_eq!(release.tag_name, "v0.2.1");
        assert!(release.name.is_none());
        assert_eq!(release.assets.len(), 1);
        assert!(is_newer("0.2.0", &release.tag_name));
    }

    #[test]
    fn swap_renames_old_and_installs_new() {
        let dir = std::env::temp_dir().join(format!("oxide-swap-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let current = dir.join("oxide.exe");
        let new = dir.join("oxide.new.exe");
        std::fs::write(&current, b"old-bytes").unwrap();
        std::fs::write(&new, b"new-bytes").unwrap();

        swap_exe(&current, &new).expect("替换应当成功");

        assert_eq!(std::fs::read(&current).unwrap(), b"new-bytes");
        let old = dir.join("oxide.exe.old");
        assert!(old.exists(), "旧文件应改名成 .old 留着");
        assert_eq!(std::fs::read(&old).unwrap(), b"old-bytes");

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 32/33/5 是 Windows 上典型的"被占用"错误，其余错误不该白等。
    #[test]
    fn transient_io_codes_are_recognised() {
        assert!(is_transient_io(&std::io::Error::from_raw_os_error(32)));
        assert!(is_transient_io(&std::io::Error::from_raw_os_error(33)));
        assert!(is_transient_io(&std::io::Error::from_raw_os_error(5)));
        assert!(!is_transient_io(&std::io::Error::from_raw_os_error(2)));
    }

    /// 暂存 → 下次启动替换：把新文件换到位并清掉暂存，不能残留导致反复安装。
    #[test]
    fn staged_update_is_installed_on_next_start() {
        let dir = std::env::temp_dir().join(format!("oxide-pending-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let current = dir.join("oxide.exe");
        let incoming = dir.join("incoming.exe");
        std::fs::write(&current, b"old-bytes").unwrap();
        std::fs::write(&incoming, b"new-bytes").unwrap();

        let stage_dir = dir.join("update");
        stage_pending_in(&stage_dir, &incoming, "v9.9.9").unwrap();
        assert!(stage_dir.join(pending_exe_name()).exists());
        assert!(stage_dir.join(pending_marker()).exists());

        apply_pending_in(&stage_dir, &current).expect("应当替换成功");
        assert_eq!(std::fs::read(&current).unwrap(), b"new-bytes");
        assert!(
            !stage_dir.join(pending_exe_name()).exists(),
            "暂存的 exe 应清掉"
        );
        assert!(!stage_dir.join(pending_marker()).exists(), "标记应清掉");

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 拷失败时要把旧文件改回去，不能让用户两头落空。
    #[test]
    fn failed_copy_restores_the_old_exe() {
        let dir = std::env::temp_dir().join(format!("oxide-swap-fail-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let current = dir.join("oxide.exe");
        std::fs::write(&current, b"old-bytes").unwrap();

        // 新文件不存在 → copy 失败
        let err = swap_exe(&current, &dir.join("missing.exe"));
        assert!(err.is_err());
        assert_eq!(
            std::fs::read(&current).unwrap(),
            b"old-bytes",
            "原文件要回来"
        );
        assert!(!dir.join("oxide.exe.old").exists(), "旧文件不应残留");

        let _ = std::fs::remove_dir_all(&dir);
    }
}
