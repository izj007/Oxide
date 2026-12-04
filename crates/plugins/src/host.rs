//! 插件宿主：目录扫描、清单解析、启停、持久化、命令执行。
//!
//! 目录约定（`<配置目录>/plugins`）：
//! ```text
//! plugins/
//!   hello-text/
//!     plugin.json
//!     index.js
//! ```
//! 每个子目录是一个插件。启停状态存在同目录的 `plugins-state.json`，
//! 只记录"被禁用的 id"，这样新放进来的插件默认就是启用的，符合直觉。

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use crate::PluginError;
use crate::manifest::{PluginManifest, RuntimeKind, parse as parse_manifest};
use crate::process;
use crate::sandbox::{self, EditorSnapshot, Limits, PluginCommand, PluginOutcome, TextOp};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PluginState {
    Active,
    Disabled,
    Error,
}

impl PluginState {
    pub fn label(self) -> &'static str {
        match self {
            PluginState::Active => "ACTIVE",
            PluginState::Disabled => "DISABLED",
            PluginState::Error => "ERROR",
        }
    }
}

/// 一个已发现的插件。清单坏了也会留一条记录（`state = Error`），
/// 这样用户能在侧栏看到"哪个插件加载失败、为什么"，而不是凭空消失。
#[derive(Debug, Clone)]
pub struct LoadedPlugin {
    pub manifest: PluginManifest,
    pub dir: PathBuf,
    pub state: PluginState,
    pub error: Option<String>,
    pub commands: Vec<PluginCommand>,
    pub memory_bytes: usize,
    /// 入口文件的绝对路径（JS 脚本或外部进程）。
    pub entry: PathBuf,
    /// 加载时记录的"清单 + 入口"修改时间之和，用来发现磁盘上的改动（热重载）
    pub signature: u64,
    /// 入口脚本源码（仅 JS 运行时），激活后缓存，执行命令时不再读盘。
    source: Option<String>,
}

impl LoadedPlugin {
    pub fn memory_mb(&self) -> f32 {
        self.memory_bytes as f32 / (1024.0 * 1024.0)
    }
}

pub struct PluginHost {
    root: PathBuf,
    state_file: PathBuf,
    limits: Limits,
    disabled: BTreeSet<String>,
    plugins: Vec<LoadedPlugin>,
}

impl PluginHost {
    /// 打开（必要时创建）插件目录并扫描一遍。
    pub fn open(root: impl Into<PathBuf>, state_file: impl Into<PathBuf>) -> Self {
        let root = root.into();
        let state_file = state_file.into();
        let mut host = Self {
            root,
            state_file,
            limits: Limits::default(),
            disabled: BTreeSet::new(),
            plugins: Vec::new(),
        };
        let _ = std::fs::create_dir_all(&host.root);
        host.seed_builtin_if_empty();
        host.disabled = host.read_state();
        host.rescan();
        host
    }

    /// 覆盖沙箱上限（测试与"高信任模式"用）。
    pub fn with_limits(mut self, limits: Limits) -> Self {
        self.limits = limits;
        self
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn plugins(&self) -> &[LoadedPlugin] {
        &self.plugins
    }

    pub fn active_count(&self) -> usize {
        self.plugins
            .iter()
            .filter(|p| p.state == PluginState::Active)
            .count()
    }

    /// 所有可执行命令：`(plugin_id, command_id, title)`。
    pub fn command_table(&self) -> Vec<(String, String, String)> {
        let mut out = Vec::new();
        for plugin in &self.plugins {
            if plugin.state != PluginState::Active {
                continue;
            }
            for cmd in &plugin.commands {
                out.push((
                    plugin.manifest.id.clone(),
                    cmd.id.clone(),
                    cmd.title.clone(),
                ));
            }
        }
        out
    }

    /// 重新扫描整个目录（保持启停状态）。
    pub fn rescan(&mut self) {
        let mut ids = Vec::new();
        if let Ok(entries) = std::fs::read_dir(&self.root) {
            for entry in entries.flatten() {
                let path = entry.path();
                if !path.is_dir() {
                    continue;
                }
                let manifest_path = path.join("plugin.json");
                if !manifest_path.is_file() {
                    continue;
                }
                let dir_name = path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                ids.push((dir_name, path, manifest_path));
            }
        }
        ids.sort_by(|a, b| a.0.cmp(&b.0));

        let mut plugins = Vec::with_capacity(ids.len());
        for (dir_name, dir, manifest_path) in ids {
            plugins.push(self.load_one(dir_name, dir, manifest_path));
        }
        self.plugins = plugins;
    }

    fn load_one(&self, dir_name: String, dir: PathBuf, manifest_path: PathBuf) -> LoadedPlugin {
        let raw = match std::fs::read_to_string(&manifest_path) {
            Ok(raw) => raw,
            Err(err) => {
                return LoadedPlugin::broken(
                    dir_name,
                    dir,
                    format!("读取 plugin.json 失败: {err}"),
                );
            }
        };
        let manifest = match parse_manifest(&raw) {
            Ok(manifest) => manifest,
            Err(err) => return LoadedPlugin::broken(dir_name, dir, err.to_string()),
        };
        let entry = dir.join(&manifest.main);
        // 先算签名再 move dir
        let signature = file_signature(&dir);
        let mut plugin = LoadedPlugin {
            manifest,
            dir,
            entry,
            signature,
            state: PluginState::Disabled,
            error: None,
            commands: Vec::new(),
            memory_bytes: 0,
            source: None,
        };

        if self.disabled.contains(&plugin.manifest.id) {
            return plugin;
        }
        if !plugin.entry.is_file() {
            plugin.state = PluginState::Error;
            plugin.error = Some(format!("入口文件不存在: {}", plugin.entry.display()));
            return plugin;
        }
        match self.activate(&mut plugin) {
            Ok(()) => plugin.state = PluginState::Active,
            Err(err) => {
                plugin.state = PluginState::Error;
                plugin.error = Some(err.to_string());
            }
        }
        plugin
    }

    fn activate(&self, plugin: &mut LoadedPlugin) -> Result<(), PluginError> {
        match plugin.manifest.runtime {
            RuntimeKind::Javascript => {
                let source = std::fs::read_to_string(&plugin.entry).map_err(|e| {
                    PluginError::Io(format!("读取入口脚本 {} 失败: {e}", plugin.entry.display()))
                })?;
                let activation = sandbox::activate(&plugin.manifest, &source, self.limits)?;
                plugin.commands = activation.commands;
                plugin.memory_bytes = activation.memory_bytes;
                plugin.source = Some(source);
            }
            RuntimeKind::RustIpc => {
                // 外部进程插件：语言由插件自己决定，宿主只按协议问一次命令表
                plugin.commands = process::describe(&plugin.entry, self.limits)?;
                plugin.memory_bytes = 0;
                plugin.source = None;
            }
        }
        Ok(())
    }

    /// 启用 / 禁用。禁用只丢运行时，不改磁盘文件。
    pub fn set_enabled(&mut self, plugin_id: &str, enabled: bool) -> Result<(), PluginError> {
        if enabled {
            self.disabled.remove(plugin_id);
        } else {
            self.disabled.insert(plugin_id.to_string());
        }
        self.write_state();
        let Some(index) = self.plugins.iter().position(|p| p.manifest.id == plugin_id) else {
            return Err(PluginError::NotFound(plugin_id.to_string()));
        };
        let dir = self.plugins[index].dir.clone();
        let manifest_path = dir.join("plugin.json");
        let dir_name = dir
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let reloaded = self.load_one(dir_name, dir, manifest_path);
        self.plugins[index] = reloaded;
        if self.plugins[index].state == PluginState::Error {
            let message = self.plugins[index]
                .error
                .clone()
                .unwrap_or_else(|| "插件加载失败".into());
            return Err(PluginError::Script(message));
        }
        Ok(())
    }

    /// 重新加载单个插件（改完脚本不用重启应用）。
    pub fn reload(&mut self, plugin_id: &str) -> Result<(), PluginError> {
        let Some(index) = self.plugins.iter().position(|p| p.manifest.id == plugin_id) else {
            return Err(PluginError::NotFound(plugin_id.to_string()));
        };
        let dir = self.plugins[index].dir.clone();
        let manifest_path = dir.join("plugin.json");
        let dir_name = dir
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let reloaded = self.load_one(dir_name, dir, manifest_path);
        let failed = reloaded.state == PluginState::Error;
        let message = reloaded.error.clone();
        self.plugins[index] = reloaded;
        match (failed, message) {
            (true, Some(message)) => Err(PluginError::Script(message)),
            _ => Ok(()),
        }
    }

    /// 磁盘上的插件文件变了吗？变了就重新加载，返回被重载的 id 列表。
    ///
    /// 只比较清单与入口的修改时间：够用且没有文件监听依赖，
    /// 代价是最多晚一个轮询周期才发现改动。
    pub fn hot_reload(&mut self) -> Vec<String> {
        let ids: Vec<String> = self.plugins.iter().map(|p| p.manifest.id.clone()).collect();
        let mut reloaded = Vec::new();
        for id in ids {
            let Some(index) = self.plugins.iter().position(|p| p.manifest.id == id) else {
                continue;
            };
            let current = file_signature(&self.plugins[index].dir);
            if self.plugins[index].signature == current {
                continue;
            }
            self.plugins[index].signature = current;
            if self.reload(&id).is_ok() {
                reloaded.push(id);
            }
        }
        reloaded
    }

    /// 从任意目录安装插件（把整个目录复制进插件根目录）。
    ///
    /// 校验"含 plugin.json 且 id 不重复"，避免把一堆无关目录塞进来。
    pub fn install_from_dir(&mut self, source: &Path) -> Result<String, PluginError> {
        let manifest_path = source.join("plugin.json");
        if !manifest_path.is_file() {
            return Err(PluginError::Manifest(format!(
                "{} 里没有 plugin.json",
                source.display()
            )));
        }
        let raw = std::fs::read_to_string(&manifest_path)
            .map_err(|e| PluginError::Io(format!("读取清单失败: {e}")))?;
        let manifest = parse_manifest(&raw)?;
        if self.plugins.iter().any(|p| p.manifest.id == manifest.id) {
            return Err(PluginError::Manifest(format!(
                "插件 {} 已经安装过了",
                manifest.id
            )));
        }
        let target = self.root.join(&manifest.id);
        copy_dir(source, &target).map_err(|e| PluginError::Io(format!("复制插件失败: {e}")))?;
        self.rescan();
        Ok(manifest.id)
    }

    /// 卸载插件：直接删磁盘上的插件目录（不可恢复）。
    pub fn uninstall(&mut self, plugin_id: &str) -> Result<(), PluginError> {
        let Some(index) = self.plugins.iter().position(|p| p.manifest.id == plugin_id) else {
            return Err(PluginError::NotFound(plugin_id.to_string()));
        };
        let dir = self.plugins[index].dir.clone();
        // 只删插件根目录下的子目录，防止清单里的路径把删除引到别处
        if !dir.starts_with(&self.root) {
            return Err(PluginError::Io(format!(
                "拒绝删除插件目录之外的路径: {}",
                dir.display()
            )));
        }
        std::fs::remove_dir_all(&dir)
            .map_err(|e| PluginError::Io(format!("删除 {} 失败: {e}", dir.display())))?;
        self.plugins.remove(index);
        self.disabled.remove(plugin_id);
        self.write_state();
        Ok(())
    }

    /// 执行一条插件命令。
    pub fn run(
        &self,
        plugin_id: &str,
        command_id: &str,
        snapshot: &EditorSnapshot,
    ) -> Result<PluginOutcome, PluginError> {
        let plugin = self
            .plugins
            .iter()
            .find(|p| p.manifest.id == plugin_id)
            .ok_or_else(|| PluginError::NotFound(plugin_id.to_string()))?;
        if plugin.state == PluginState::Disabled {
            return Err(PluginError::Disabled(plugin_id.to_string()));
        }
        if plugin.state == PluginState::Error {
            return Err(PluginError::Script(
                plugin
                    .error
                    .clone()
                    .unwrap_or_else(|| "插件处于错误状态".into()),
            ));
        }
        if !plugin.commands.iter().any(|c| c.id == command_id) {
            return Err(PluginError::NotFound(format!("{plugin_id}/{command_id}")));
        }
        let outcome = match plugin.manifest.runtime {
            RuntimeKind::Javascript => {
                let source = plugin
                    .source
                    .as_deref()
                    .ok_or_else(|| PluginError::Script("插件源码未缓存".to_string()))?;
                sandbox::invoke(&plugin.manifest, source, command_id, snapshot, self.limits)?
            }
            RuntimeKind::RustIpc => {
                process::invoke(&plugin.entry, command_id, snapshot, self.limits)?
            }
        };
        // 宿主侧再校验一次副作用权限：脚本层的 `need()` 只是让报错更友好，
        // 真正的门禁必须在这里，否则改一改 JS 就能绕过去。
        self.validate_ops(&plugin.manifest, &outcome)?;
        Ok(outcome)
    }

    fn validate_ops(
        &self,
        manifest: &PluginManifest,
        outcome: &PluginOutcome,
    ) -> Result<(), PluginError> {
        for op in &outcome.ops {
            let needed = match op {
                TextOp::ReplaceSelection(_) | TextOp::InsertAtCaret(_) => "selection.write",
                TextOp::Clipboard(_) => "clipboard.write",
            };
            if !manifest.has_capability(needed) {
                return Err(PluginError::Script(format!(
                    "插件未声明能力 {needed}，拒绝执行产生的修改"
                )));
            }
        }
        if !outcome.notes.is_empty() && !manifest.has_capability("notify") {
            return Err(PluginError::Script("插件未声明能力 notify".into()));
        }
        Ok(())
    }

    fn read_state(&self) -> BTreeSet<String> {
        let Ok(raw) = std::fs::read_to_string(&self.state_file) else {
            return BTreeSet::new();
        };
        #[derive(serde::Deserialize)]
        struct State {
            #[serde(default)]
            disabled: Vec<String>,
        }
        serde_json::from_str::<State>(&raw)
            .map(|s| s.disabled.into_iter().collect())
            .unwrap_or_default()
    }

    fn write_state(&self) {
        #[derive(serde::Serialize)]
        struct State<'a> {
            disabled: Vec<&'a String>,
        }
        let state = State {
            disabled: self.disabled.iter().collect(),
        };
        if let Ok(json) = serde_json::to_string_pretty(&state) {
            let _ = std::fs::write(&self.state_file, json);
        }
    }

    /// 第一次运行时建目录、写说明与示例插件。
    ///
    /// 不自带示例的话，插件页永远是空的，用户根本不知道"该往哪儿放什么"。
    fn seed_builtin_if_empty(&self) {
        let has_plugin = std::fs::read_dir(&self.root)
            .map(|entries| {
                entries
                    .flatten()
                    .any(|e| e.path().join("plugin.json").is_file())
            })
            .unwrap_or(false);
        if has_plugin {
            return;
        }
        let _ = std::fs::write(self.root.join("README.md"), SAMPLE_README);
        let sample = self.root.join("hello-text");
        if std::fs::create_dir_all(&sample).is_ok() {
            let _ = std::fs::write(sample.join("plugin.json"), SAMPLE_MANIFEST);
            let _ = std::fs::write(sample.join("index.js"), SAMPLE_SCRIPT);
        }
    }
}

impl LoadedPlugin {
    fn broken(id: String, dir: PathBuf, error: String) -> Self {
        Self {
            manifest: PluginManifest {
                id: id.clone(),
                name: id,
                version: "-".into(),
                publisher: String::new(),
                description: String::new(),
                runtime: RuntimeKind::Javascript,
                main: "index.js".into(),
                capabilities: Vec::new(),
                activation_events: Vec::new(),
            },
            entry: dir.join("index.js"),
            signature: 0,
            dir,
            state: PluginState::Error,
            error: Some(error),
            commands: Vec::new(),
            memory_bytes: 0,
            source: None,
        }
    }
}

/// 清单与入口的修改时间之和（秒）。取不到就当 0。
fn file_signature(dir: &Path) -> u64 {
    let mut total = 0u64;
    for name in ["plugin.json", "index.js"] {
        if let Ok(meta) = std::fs::metadata(dir.join(name))
            && let Ok(modified) = meta.modified()
            && let Ok(elapsed) = modified.duration_since(std::time::UNIX_EPOCH)
        {
            total = total.wrapping_add(elapsed.as_secs());
        }
    }
    total
}

/// 递归复制目录（插件都是小文件，不搞复杂了）。
fn copy_dir(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let src = entry.path();
        let dst = to.join(entry.file_name());
        if src.is_dir() {
            copy_dir(&src, &dst)?;
        } else {
            std::fs::copy(&src, &dst)?;
        }
    }
    Ok(())
}

const SAMPLE_README: &str = r#"# Oxide 插件目录

每个子目录是一个插件，至少需要两个文件：

```
你的插件/
  plugin.json   # 清单
  index.js      # 入口脚本（由 plugin.json 的 main 指定）
```

`plugin.json` 示例：

```json
{
  "id": "com.example.demo",
  "name": "示例插件",
  "version": "0.1.0",
  "publisher": "你",
  "description": "一句话说明这个插件做什么",
  "runtime": "javascript",
  "main": "index.js",
  "capabilities": ["selection.read", "notify"]
}
```

可用能力：

| 能力 | 作用 |
| --- | --- |
| `selection.read` | 读 `light.selection` |
| `document.read` | 读 `light.document` / `light.path` |
| `selection.write` | 用 `light.replaceSelection` / `light.insertAtCaret` 改文档 |
| `clipboard.write` | 用 `light.copy` 写剪贴板 |
| `notify` | 用 `light.notify` 弹提示 |

脚本 API：

```js
light.registerCommand("id", "命令面板里的标题", function () {
  const text = light.selection || light.document;   // 读
  light.replaceSelection(text.toUpperCase());       // 写（走操作队列，脚本结束后统一落实）
  light.notify("已处理");                            // 提示
  light.log("调试信息写进输出面板");                  // 日志
});
```

限制：单次执行 2 秒、32 MB 堆；没有 `fetch` / `require` / 文件系统访问。
放好插件后在侧栏「插件」页点刷新，或执行命令「重新扫描插件目录」。

## 另一种插件：外部进程（runtime = rust-ipc）

不想写 JS，就把插件做成一个可执行文件（exe / bat / cmd，任何语言都行），
通过 stdio 上的单行 JSON 与编辑器对话：

```json
{ "id": "com.example.exe", "name": "外部进程插件", "version": "0.1.0",
  "runtime": "rust-ipc", "main": "plugin.exe",
  "capabilities": ["selection.read", "selection.write", "notify"] }
```

协议（每次调用都起一个新进程、用完即退）：

```
plugin.exe --describe
  → {"commands":[{"id":"upper","title":"转大写"}]}

plugin.exe --run upper
  stdin : {"path":"a.txt","language":"Rust","selection":"abc","document":"abc"}
  stdout: {"logs":["..."],"notes":["..."],"ops":[{"k":"replace_selection","t":"ABC"}]}
```

`ops` 的可选类型：`replace_selection` / `insert_caret` / `clipboard`。
插件崩了、超时（2 秒）都会被宿主杀掉，不会拖死编辑器。
"#;

const SAMPLE_MANIFEST: &str = r#"{
  "id": "com.oxide.hello-text",
  "name": "文本工具（示例）",
  "version": "1.0.0",
  "publisher": "Oxide",
  "description": "统计选中文本、转大写、按行排序、格式化 JSON——演示 QuickJS 插件能做什么",
  "runtime": "javascript",
  "main": "index.js",
  "capabilities": ["selection.read", "document.read", "selection.write", "notify"]
}
"#;

const SAMPLE_SCRIPT: &str = r#"// 示例插件：所有命令都出现在命令面板里（搜索「文本」或插件名）。
// 直接改这个文件后，在侧栏「插件」页点刷新即可生效，不用重启应用。

light.registerCommand("stats", "统计选中文本", function () {
  const text = light.selection || light.document;
  const chars = Array.from(text).length;
  const lines = text.length ? text.split(/\r\n|\r|\n/).length : 0;
  const words = (text.match(/[A-Za-z0-9_]+|[\u4e00-\u9fa5]/g) || []).length;
  light.notify("字符 " + chars + " · 行 " + lines + " · 词 " + words);
  light.log("stats: chars=" + chars + " lines=" + lines + " words=" + words);
});

light.registerCommand("upper", "选中文本转大写", function () {
  const text = light.selection;
  if (!text) {
    light.notify("先选中一段文本");
    return;
  }
  light.replaceSelection(text.toUpperCase());
});

light.registerCommand("sort-lines", "选中行按字典序排序", function () {
  const text = light.selection;
  if (!text) {
    light.notify("先选中要排序的若干行");
    return;
  }
  const sorted = text
    .split(/\r\n|\r|\n/)
    .sort(function (a, b) { return a.localeCompare(b); })
    .join("\n");
  light.replaceSelection(sorted);
});

light.registerCommand("json-format", "格式化选中 JSON", function () {
  const text = light.selection;
  if (!text) {
    light.notify("先选中一段 JSON");
    return;
  }
  try {
    light.replaceSelection(JSON.stringify(JSON.parse(text), null, 2));
  } catch (err) {
    light.notify("不是合法 JSON: " + err.message);
  }
});
"#;

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn temp_root(tag: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("oxide-plugin-test-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write_plugin(root: &Path, id: &str, caps: &str, script: &str) {
        let dir = root.join(id);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("plugin.json"),
            format!(
                r#"{{ "id": "{id}", "name": "{id}", "version": "1.0.0",
                     "capabilities": [{caps}] }}"#
            ),
        )
        .unwrap();
        std::fs::write(dir.join("index.js"), script).unwrap();
    }

    const SCRIPT: &str = r#"
        light.registerCommand("hi", "打个招呼", function () {
            light.notify("hello " + light.selection);
        });
    "#;

    #[test]
    fn seeds_sample_and_activates_it() {
        let root = temp_root("seed");
        let host = PluginHost::open(&root, root.join("plugins-state.json"));
        assert_eq!(host.plugins().len(), 1, "应当写入示例插件");
        let plugin = &host.plugins()[0];
        assert_eq!(plugin.state, PluginState::Active, "{:?}", plugin.error);
        assert_eq!(plugin.commands.len(), 4);
        assert!(plugin.memory_bytes > 0);
        // 再打开一次不应重复写
        let host2 = PluginHost::open(&root, root.join("plugins-state.json"));
        assert_eq!(host2.plugins().len(), 1);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn disable_and_enable_round_trip_is_persisted() {
        let root = temp_root("toggle");
        let state = root.join("plugins-state.json");
        write_plugin(&root, "demo.one", "\"notify\"", SCRIPT);
        let mut host = PluginHost::open(&root, &state);
        assert_eq!(host.plugins().len(), 1);
        assert_eq!(host.plugins()[0].state, PluginState::Active);

        host.set_enabled("demo.one", false).unwrap();
        assert_eq!(host.plugins()[0].state, PluginState::Disabled);
        assert!(host.plugins()[0].commands.is_empty(), "禁用后不应暴露命令");

        // 重新打开：禁用状态要从 state 文件读回来
        let mut reopened = PluginHost::open(&root, &state);
        assert_eq!(reopened.plugins()[0].state, PluginState::Disabled);
        reopened.set_enabled("demo.one", true).unwrap();
        assert_eq!(reopened.plugins()[0].state, PluginState::Active);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn broken_manifest_shows_as_error_without_crashing() {
        let root = temp_root("broken");
        let dir = root.join("bad");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("plugin.json"), "{ not json").unwrap();
        let host = PluginHost::open(&root, root.join("plugins-state.json"));
        let plugin = host
            .plugins()
            .iter()
            .find(|p| p.manifest.id == "bad")
            .expect("坏插件也要留一条记录");
        assert_eq!(plugin.state, PluginState::Error);
        assert!(plugin.error.is_some());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn run_command_produces_outcome_and_enforces_capabilities() {
        let root = temp_root("run");
        write_plugin(&root, "demo.caps", "\"notify\", \"selection.read\"", SCRIPT);
        let host = PluginHost::open(&root, root.join("plugins-state.json"));
        let snapshot = EditorSnapshot {
            selection: "世界".into(),
            ..Default::default()
        };
        let outcome = host.run("demo.caps", "hi", &snapshot).unwrap();
        assert_eq!(outcome.notes, vec!["hello 世界".to_string()]);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn install_uninstall_and_hot_reload() {
        let root = temp_root("market");
        let mut host = PluginHost::open(&root, root.join("plugins-state.json"));
        // 准备一个"外部"插件目录：故意放在插件根目录**之外**，
        // 否则它自己也会被 rescan 当成一个插件（同 id 会出现两条记录）
        let external =
            std::env::temp_dir().join(format!("oxide-plugin-src-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&external);
        std::fs::create_dir_all(&external).unwrap();
        std::fs::write(
            external.join("plugin.json"),
            r#"{ "id": "demo.installed", "name": "装进来的", "version": "1.0.0", "capabilities": ["notify"] }"#,
        )
        .unwrap();
        std::fs::write(
            external.join("index.js"),
            r#"light.registerCommand("hi", "打招呼", function () { light.notify("ok"); });"#,
        )
        .unwrap();

        let id = host.install_from_dir(&external).expect("安装应当成功");
        assert_eq!(id, "demo.installed");
        assert!(root.join("demo.installed").join("plugin.json").is_file());
        assert_eq!(
            host.plugins()
                .iter()
                .find(|p| p.manifest.id == id)
                .map(|p| p.state),
            Some(PluginState::Active)
        );
        // 重复安装要被拦住
        assert!(host.install_from_dir(&external).is_err());

        // 热重载：改脚本后签名变化
        std::thread::sleep(std::time::Duration::from_millis(1100));
        std::fs::write(
            root.join("demo.installed").join("index.js"),
            r#"light.registerCommand("hi2", "又打个招呼", function () { light.notify("ok2"); });"#,
        )
        .unwrap();
        let reloaded = host.hot_reload();
        assert_eq!(reloaded, vec!["demo.installed".to_string()]);
        let plugin = host.plugins().iter().find(|p| p.manifest.id == id).unwrap();
        assert_eq!(plugin.commands[0].id, "hi2");

        // 卸载
        host.uninstall("demo.installed").expect("卸载应当成功");
        assert!(!root.join("demo.installed").exists());
        assert!(!host.plugins().iter().any(|p| p.manifest.id == id));
        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_dir_all(&external);
    }

    #[test]
    fn runaway_command_is_cut_off_by_limits() {
        let root = temp_root("spin");
        write_plugin(
            &root,
            "demo.spin",
            "",
            r#"light.registerCommand("spin", "死循环", function () { while (true) {} });"#,
        );
        let host = PluginHost::open(&root, root.join("plugins-state.json")).with_limits(Limits {
            timeout: Duration::from_millis(120),
            ..Limits::default()
        });
        let err = host
            .run("demo.spin", "spin", &EditorSnapshot::default())
            .expect_err("死循环必须被中断");
        assert!(!err.to_string().is_empty());
        let _ = std::fs::remove_dir_all(&root);
    }
}
