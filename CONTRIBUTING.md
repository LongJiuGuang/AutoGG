# 参与 AutoGG 开发

## AI 编写说明与署名

AutoGG 初版由 LongJiuGuang 提出需求，**GPT（OpenAI Codex）作为 AI 贡献者编写了应用代码、测试和文档**。完整分工见[贡献者名单](CONTRIBUTORS.md)。

如果使用 AI 编写或修改了代码，请在拉取请求中注明工具、涉及的文件和实际验证过的行为。请区分本地实测结果与尚待验证的兼容性。

## 报告问题

请在 [Issues](https://github.com/LongJiuGuang/AutoGG/issues) 中提供 Windows 版本、AutoGG 版本、虚拟驱动类型、复现步骤和预期结果。遇到无声问题时，请补充面板电平是否变化，以及目标软件中选用的录音设备。

提交前请去掉日志里的用户名、路径和设备标识符。请勿上传私人录音、设备备份或整个本地配置目录。

## 修改和验证

在 Windows x64 上准备 Rust MSVC、Visual Studio C++ 构建工具和 Windows SDK。进入项目根目录执行以下命令。

```powershell
.\cargo.cmd fmt --all -- --check
.\cargo.cmd build --locked --release
.\cargo.cmd test --locked --release --bin AutoGG
```

修改面板时，可在已安装 Windows App Runtime 的交互式 Windows 会话中运行原生控件测试。

```powershell
.\cargo.cmd test --locked --release --bin AutoGG native_panel -- --ignored --nocapture
```

音频回环测试会向虚拟通道发送测试音，后台性能测试会短暂打开实体麦克风并将输出静音。运行前请结束通话和录音，参考 [README 的测试说明](README.md#源码与测试)。修改设备管理时，请验证原名称、启用状态和默认输入输出能否保留或还原。

## 提交拉取请求

请说明解决的问题、主要改动、运行过的测试和未覆盖的设备。发布包由 `package.py` 生成，无需提交 `build`、`target` 或 `dist` 目录。
