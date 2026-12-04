# Oxide 插件目录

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
