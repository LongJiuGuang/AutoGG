# AutoGG · Windows 麦克风均衡器

AutoGG 把麦克风的声音送入十段均衡器，再通过 Windows 虚拟录音设备供通话、游戏和录音软件使用。界面使用 Rust 和 WinUI 3，音频后台使用 WASAPI 和 Win32 托盘。程序本身不联网，也不保存录音。

**[下载 Windows x64 版](https://github.com/LongJiuGuang/AutoGG/releases/latest)** · [贡献指南](CONTRIBUTING.md) · [贡献者](CONTRIBUTORS.md)

> **AI 编写说明**　AutoGG 初版由 [LongJiuGuang](https://github.com/LongJiuGuang) 提出功能需求并选定技术栈，由 OpenAI 的 **GPT（Codex）** 编写 Rust 代码、WinUI 3 界面、测试和文档。第三方依赖的作者和许可见 [第三方声明](THIRD-PARTY-NOTICES.txt)。

## 快速开始

需要 Windows 11 x64 和可用的 SteelSeries Sonar 麦克风通道或标准版 VB-CABLE。下载包不含驱动。首次启用会改名并启用已有的虚拟录音端，操作前请阅读[虚拟麦克风和还原](#虚拟麦克风和还原)。

1. 双击 `AutoGG.exe`。如果使用压缩包，请先解压。
2. 在「输入麦克风」中选择实际说话用的麦克风。若右侧尚未显示 `AutoGG`，打开「设备设置」，选择已安装的通道并点击「启用 AutoGG」。
3. 可以先选「清晰人声」，然后点「开始处理」。对着麦克风说话，观察输出电平条是否变化。实时调整各频段或前级增益即可听到通话软件里的变化。
4. 在需要使用的应用里将**麦克风或录音输入**选为 `AutoGG`。可以在 Windows「设置 → 系统 → 声音 → 输入」中选择同一设备。播放器和耳机输出保持原来的选择。

关闭面板后，正在运行的后台会继续占用输入麦克风并输出处理后的声音。双击托盘图标可重新打开。点「停止处理」或右键托盘图标选「停止处理并退出后台」即可释放输入麦克风。停止后设备名仍在列表中，AutoGG 此时不再向它送声。程序没有添加开机自启，下次开机需手动开始处理。

## 调音

- 预设有平直、清晰人声、温暖低音、柔和齿音、语音通话。手动调节后会保存一组「自定义」参数。切换到其他预设后，选择「自定义」即可找回最近一次手动调整。
- 31 Hz 至 16 kHz 的十个频段及前级增益均可调 ±12 dB。「重置」将它们归零。曲线表示 EQ 的理论频率响应，不包含前级和限幅器，绘图范围为 ±12 dB。
- 觉得闷时可稍减 250 Hz，提高清晰度可尝试给 2 kHz 或 4 kHz 加 1–2 dB。正常讲话时可以把输出峰值控制在 −12 至 −6 dBFS，给大声说话留出空间。
- 关闭「均衡器」可旁通十段和前级，保留输出限幅。「静音」会让输出渐变到静音，后台仍在处理。要结束采集请停止处理。
- 设置随调整保存在 `%LOCALAPPDATA%\AutoGG\settings.txt`，包括输入、通道、增益、静音和旁通状态。启动时只会打开面板。

## 虚拟麦克风和还原

AutoGG 复用已有的虚拟音频通道，启用配对的播放端和录音端，把录音端命名为 `AutoGG`。Windows 和部分应用会在名称后附上驱动名，例如 `AutoGG (SteelSeries Sonar Virtual Audio Device)`。AutoGG 不会自动设为系统默认麦克风。请避免让 Sonar 或其他软件同时向同一虚拟通道送声，否则可能混入其他声音。

要恢复设备，请先在其他应用中切回实体麦克风，停止处理，进入「设备设置」，选择已配置的通道，点击「还原设备」。该操作使用 `%LOCALAPPDATA%\AutoGG\sonar.txt` 或 `cable.txt` 中保存的原名称和启用状态。**还原前请保留备份文件**。还原后可以直接删除程序文件。

## 运行环境与故障排查

- 适用于 Windows 11 x64。界面需要 [Windows App Runtime](https://learn.microsoft.com/windows/apps/windows-app-sdk/downloads) 1.8 或 2.0 的 x64 版本。若系统提示缺少 `VCRUNTIME140.dll`，请安装 [Microsoft Visual C++ x64 运行库](https://aka.ms/vs/17/release/vc_redist.x64.exe)。
- 若未找到虚拟通道，可使用已安装的 SteelSeries Sonar，或从 [VB-Audio 官网](https://vb-audio.com/Cable/) 安装标准版 VB-CABLE。初版已实测 Sonar 通道，VB-CABLE 尚未经过实机验证。Windows 的设备启用和改名接口可能随系统或驱动更新而变化。
- 若看不到新名称，停止处理后刷新设备列表，并重开目标应用。请确认虚拟通道两端均已启用，且系统没有把虚拟播放端当成耳机输出。
- 如果电平无变化，检查是否静音、实体输入是否正确、Windows「隐私和安全性 → 麦克风」是否允许桌面应用访问。关闭独占使用该设备的程序。若输入设备被拔下，后台会定时重试原设备，停止后可以手动切换。
- 面板打不开时检查 `%LOCALAPPDATA%\AutoGG\startup-error.txt`。音频流失败时检查同目录的 `audio-error.txt`。需要从命令行停止后台可用 `AutoGG.exe --stop`。

## 源码与测试

从压缩包构建时，请先进入 `source` 目录。使用 Rust 1.88 或更新的 MSVC x64 工具链、Visual Studio C++ 构建工具和 Windows SDK。`cargo.cmd` 优先使用本工作区的工具链，找不到时使用 PATH 中的 `cargo.exe`。源码包不含编译器和构建缓存。可选的 `python package.py` 会用 Python 3.11 或更新版本在 `dist` 下构建并校验压缩包。运行软件无需安装 Python 或 Rust。

```powershell
.\cargo.cmd build --locked --release
.\cargo.cmd test --locked --release --bin AutoGG
.\cargo.cmd test --locked --release --bin AutoGG native_panel -- --ignored --nocapture
.\cargo.cmd run --locked --release --example probe
```

产物为 `target\release\AutoGG.exe`。音频线程按 WASAPI 事件唤醒，以 48 kHz 浮点单声道处理，并将结果复制到虚拟通道各声道。固定容量队列补偿输入和虚拟驱动的时钟漂移。界面关闭后，后台无需运行 XAML。

以下测试需要提前配置虚拟通道，并停止现有后台、通话和录音。前两条命令短暂向 Sonar 虚拟录音设备发送 1 kHz 测试音，不使用实体输入。第三条使用临时配置，短暂打开默认实体麦克风，十段均启用且输出静音，测量后台进程并检查退出。

```powershell
.\cargo.cmd run --locked --release --example loopback
.\cargo.cmd run --locked --release --example loopback -- --eq
.\cargo.cmd test --locked --release --test background muted_background -- --ignored --nocapture
```

依赖许可见 `THIRD-PARTY-NOTICES.txt`。
