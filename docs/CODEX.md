# 用 Codex 操作 Rove 标签页

在「设置 → AI Agent」中复制提示词并粘贴给 Codex。也可以展开「手动配置客户端」，复制 Codex 的 TOML 配置，添加到 `~/.codex/config.toml` 或项目的 `.codex/config.toml`。旧版 `--codex-mcp` 配置可以继续使用。

配置加载后，让 Codex 调用 `rove_status` 检查连接，再按 [Rove MCP 接入指南](MCP.md) 授权当前标签页。使用同一份 Rove 资料的客户端共用网站授权。
