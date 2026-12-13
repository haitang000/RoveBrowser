# Rove MCP

Windows 版 Rove 内置本地 stdio MCP 服务。客户端通过 `Rove.exe --mcp` 启动服务，操作网页时需要打开对应资料的 Rove 窗口。无需安装 Node.js 或开启 Chrome DevTools MCP。

每次启动 Rove 时，浏览器都会自动重建本地 MCP 监听，即使未配置自动授权网站。仍在运行的 stdio 服务会在下次调用时连接新窗口。重启后，手动共享需要重新授权，已保存的网站规则继续生效。

## 连接客户端

打开浏览器菜单中的「Rove MCP 配置」，或进入「设置 → AI Agent」。选择客户端并复制配置。Rove 会填入当前程序和资料目录的绝对路径。

| 客户端 | 配置格式 | 配置文件 |
| --- | --- | --- |
| Claude Desktop | JSON `mcpServers` | `%APPDATA%\Claude\claude_desktop_config.json` |
| Cursor | JSON `mcpServers` | `~/.cursor/mcp.json` |
| VS Code | JSON `servers` | `.vscode/mcp.json` |
| Codex | TOML `[mcp_servers.rove]` | `~/.codex/config.toml` 或项目的 `.codex/config.toml` |

如果文件里已有其他服务，只合并 `rove` 条目。重新加载客户端后，在 MCP 工具列表中查找 `rove_shared_tab`。其他支持 stdio 的客户端也可以使用复制结果中的 `command` 和 `args`。旧参数 `--codex-mcp` 仍然有效。

## 授权与使用

复制配置不会授予网站访问权。打开 HTTP(S) 网页，等加载完成后在浏览器菜单选择「允许 MCP 使用此标签页」。同一份 Rove 资料下的 MCP 客户端共用授权，包括升级前已保存的网站规则。只连接可信的客户端。

先调用 `rove_shared_tab` 获取当前获授权的标签页 ID，再调用 `rove_snapshot` 读取主文档。`rove_click` 和 `rove_fill` 使用最近一次快照中的元素编号，`rove_scroll` 按像素滚动页面。页面发生变化后，重新获取快照。

可从菜单选择「停止与 MCP 共享」。切换或关闭标签页、跨源导航、退出 Rove 也会结束手动共享。自动授权可在「设置 → AI Agent」管理，只适用于当前标签页。黑名单始终优先，域名规则包括子域名。

Windows 版 Rove 最小化时会为当前获授权的标签页保留原有视口。MCP 可以继续读取、填写、点击和滚动，无需还原窗口。手动共享和自动授权均适用。最小化不会暂停授权，若要停止操作，请停止共享或移除自动授权。网页自身仍可能暂停后台活动。

若页面暂时不可见，MCP 会在执行操作前自动重试，最多额外等待约 2 秒。获取标签信息和快照时，页面仍在加载也会重试。每次重试都会重新检查授权。若仍提示 `tab_not_visible`，请还原 Rove 窗口、关闭遮罩或 Peek 预览，确认目标页为当前标签，再获取标签信息和新快照。

## 开发验证

在 Windows 上构建 Debug 程序后运行 `npm run test:native:mcp`。测试使用临时资料和本地测试网页。
