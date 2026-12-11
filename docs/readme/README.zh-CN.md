# FileNavigation

[全部语言](../../README.md) · [最新版本](https://github.com/CSXFanMeng/filenavigation/releases/latest)

FileNavigation 是一个使用 Rust + Tauri 编写的桌面应用，用于在指定本地目录中查找文件和文件夹。搜索完全在本机执行，不会上传文件名、路径或文件内容。

## 功能

- 本地轮转分级日志，记录正常信息、警告和错误，提供唯一定位码、调用栈及设置内查看器 ([详情](../DIAGNOSTICS.md))
- 检查文件占用并展示详细进程信息，支持拖入文件，在确认并重新核验进程身份后解锁
- 在指定目录下搜索本地文件和文件夹
- 将本地目录拖入窗口后，立即按当前搜索规则查找其中的文件
- 使用 SHA-256/SHA-512 在本地校验单个文件、整个文件夹或当前筛选结果，并生成可比对的整体指纹
- 清理指定文件夹、当前搜索目录或筛选结果中的重复文件；使用 SHA-256 确认内容，每组强制保留一份并移入系统回收站
- 支持普通关键字或正则表达式文件名匹配，并可控制大小写
- 全异步 Rust/Tauri 后端，支持取消搜索和实时进度
- 结果过滤、类型过滤、排序及大量结果渐进渲染
- 以搜索目录为根显示多级结果树，目录默认折叠、优先排序并汇总全部子级文件大小
- 仅指定目录、不输入关键字时直接浏览目录下的全部可见内容，不限制结果数量
- 使用 Lucide 图标的现代化响应式界面，并提供无障碍焦点状态
- 应用自行绘制无边框窗口，提供可拖拽的多语言窗口控制
- 主工作区固定在窗口内，结果列表独立滚动
- 20 种语言界面，翻译保存在独立语言文件中
- 标题栏更新窗口显示可滚动的当前语言 GitHub Release 日志，并支持签名自动安装
- 设置窗口提供可持久保存的浅色和深色预设主题
- 显示安装包摘要，便于手动校验完整性

## 下载

- Windows：`.exe` 和 `.msi`
- macOS：`.dmg` 和 `.app`
- Linux：`.deb`、`.rpm` 和 `.AppImage`

请从 [GitHub Releases](https://github.com/CSXFanMeng/filenavigation/releases/latest) 下载正式发布产物。

## 本地开发

```bash
npm install
npm run tauri:dev
```

如果 PowerShell 阻止 `npm.ps1`，请使用：

```powershell
npm.cmd install
npm.cmd run tauri:dev
```

## 构建

```bash
npm run tauri:build
```

构建产物位于 `src-tauri/target/release/bundle/`。

## 语言与更新

UI 翻译分别保存在 `src/i18n/locales`。发布说明维护在 [RELEASE_NOTES.md](../../RELEASE_NOTES.md)，使用明确的 `<!-- lang:xx -->` 语言块。更新检查优先读取当前 UI 语言，然后回退英文，最后回退完整 Release 正文。

## 使用 OpenAI Codex 与 GPT-5.6 构建

OpenAI Codex 与 GPT-5.6 作为工程协作工具参与了 FileNavigation 的开发，协助完成架构设计、可取消的全异步搜索、模块化国际化、响应式与无边框界面调试、跨平台 CI 与 Release 自动化、多语言文档，以及持续的构建和测试验证。

AI 仅用于开发过程。FileNavigation 运行时不会调用 OpenAI 服务，也不会将文件名、路径、搜索内容或文件内容发送给任何模型。

## 许可证

本项目使用 [FileNavigation Non-Commercial Source License](../../LICENSE.md)。禁止商业使用、转售、SaaS 托管、收费托管服务、闭源商业集成和商业产品捆绑。
