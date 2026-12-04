//! 注入到沙箱里的 JS 前置代码。
//!
//! 设计要点：
//! 1. 读取类原语（`__light_sel` 等）只在这里被闭包捕获，随后从 globalThis 删掉，
//!    插件代码再也摸不到裸接口，只能走 `light.*`（每次都检查能力）。
//! 2. 写操作不直接改文档，只把 `{k, t}` 记进 `ops`，脚本跑完后由宿主统一落实——
//!    这样"沙箱里跑一半炸了"不会留下半个改动。
//! 3. 所有内部函数都是 `globalThis.__light_*`，命名统一前缀，方便审查与清理。
(function () {
  "use strict";

  const can = globalThis.__light_cap;
  const readSelection = globalThis.__light_sel;
  const readDocument = globalThis.__light_doc;
  const readPath = globalThis.__light_path;
  const pluginId = globalThis.__light_plugin_id;

  delete globalThis.__light_cap;
  delete globalThis.__light_sel;
  delete globalThis.__light_doc;
  delete globalThis.__light_path;
  delete globalThis.__light_plugin_id;

  const ops = [];
  const logs = [];
  const notes = [];
  const commands = new Map();

  function need(cap) {
    if (!can(cap)) {
      throw new Error(
        "插件未声明能力 " + cap + "（在 plugin.json 的 capabilities 里加上它）"
      );
    }
  }

  function toText(value) {
    return typeof value === "string" ? value : JSON.stringify(value);
  }

  globalThis.light = {
    pluginId: pluginId(),

    get selection() {
      need("selection.read");
      return readSelection();
    },

    get document() {
      need("document.read");
      return readDocument();
    },

    get path() {
      need("document.read");
      return readPath();
    },

    log: function () {
      const parts = [];
      for (let i = 0; i < arguments.length; i++) {
        parts.push(toText(arguments[i]));
      }
      logs.push(parts.join(" "));
    },

    notify: function (message) {
      need("notify");
      notes.push(String(message));
    },

    replaceSelection: function (text) {
      need("selection.write");
      ops.push({ k: "replace_selection", t: String(text) });
    },

    insertAtCaret: function (text) {
      need("selection.write");
      ops.push({ k: "insert_caret", t: String(text) });
    },

    copy: function (text) {
      need("clipboard.write");
      ops.push({ k: "clipboard", t: String(text) });
    },

    registerCommand: function (id, title, fn) {
      if (typeof id !== "string" || !id) {
        throw new Error("registerCommand: id 必须是非空字符串");
      }
      if (typeof title !== "string" || !title) {
        throw new Error("registerCommand: title 必须是非空字符串");
      }
      if (typeof fn !== "function") {
        throw new Error("registerCommand: 第三个参数必须是函数");
      }
      commands.set(id, { title: title, fn: fn });
    }
  };

  // —— 宿主调用的两个入口 ——

  /** 返回 `[{id, title}]`，用于把命令挂到命令面板。 */
  globalThis.__light_commands = function () {
    const out = [];
    commands.forEach(function (entry, id) {
      out.push({ id: id, title: entry.title });
    });
    return JSON.stringify(out);
  };

  /** 执行一条命令，返回 `{logs, notes, ops}`。 */
  globalThis.__light_run = function (id, payload) {
    const entry = commands.get(id);
    if (!entry) {
      throw new Error("命令未注册: " + id);
    }
    entry.fn(payload || {});
    return JSON.stringify({ logs: logs, notes: notes, ops: ops });
  };
})();
