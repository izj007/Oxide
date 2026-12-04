// 示例插件：所有命令都出现在命令面板里（搜索「文本」或插件名）。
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
