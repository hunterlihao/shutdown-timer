# 定时关机助手 · Shutdown Timer

**简体中文** | [English](README.en.md)

Windows 便携版定时关机工具：倒计时 / 定点 / 每日每周任务，到点关机、重启、睡眠、休眠、注销或锁屏；执行前有可取消的原生提醒窗。整个程序是一个 exe，数据只存在同目录的 `data\` 里。

> 技术栈：**Tauri 2 + Vue 3 + TypeScript + Element Plus**（组件按需引入）。
> 视觉：**light 主题 + 浅蓝主色**，按 `frontend-design` 方法设计——签名元素是「月蚀倒计时盘」：浅蓝纸面上，墨色阴影随时间吞掉圆环，吞满即关机。

## 下载

前往 [Releases](https://github.com/hunterlihao/shutdown-timer/releases/latest) 下载便携版 exe 与使用说明；无需安装，双击即可运行。

## 功能

- **倒计时关机**：天 / 时 / 分 / 秒，实时倒计时，可暂停 / 继续。
- **定点关机**：选择今天或明天的某个具体时刻。
- **每日 / 每周任务**：多选星期 + 时刻，常驻托盘自动滚动到下一次。
- **多种动作**：关机 / 重启 / 睡眠 / 休眠 / 注销 / 锁屏（Win+L）。
- **关机前提醒**：默认提前 60 秒弹**原生提醒窗**（可取消 / 立即执行；秒数可配，0 = 不提醒）。
- **托盘常驻**：关闭窗口即收进托盘，双击托盘重新打开。
- **开机自启 / 单实例**：重复双击只唤醒已有实例。
- **便携**：所有数据在程序同目录 `data\`（SQLite 单文件 + 日志），删文件夹即彻底卸载。

## 低内存设计

Tauri + WebView2 在「窗口打开」时本就比原生重，所以把优化放在程序 99% 时间所处的**托盘态**：

1. **托盘态销毁 WebView**（不是 hide）：只留 Rust 进程跑调度线程，再次打开时按需重建（约 1s）。
2. **提醒窗是原生 Win32 + GDI**：不开第二个 WebView，瞬间弹出、增量内存 <15MB，主界面关着也能弹。
3. **Element Plus 按需引入**：模板里用到哪个才打包哪个组件与样式。
4. 动画全部用 CSS，不引 Framer Motion 等重型库。

实测口径与阈值见 `scripts/measure-memory.ps1`（`PrivateMemorySize64`）：
- 托盘空闲（无 WebView）：目标 **≤ 40 MB**　实测 **2.3 MB**
- 窗口打开（含 WebView2）：目标 **≤ 220 MB**　实测 **170.6 MB**（主进程仅 6.1 MB）

设置页提供「保持窗口常驻」开关：开启可秒开，代价是托盘态多占约 80MB。

## 界面

![主界面](docs/images/main.png)

- 顶部：月蚀倒计时盘 + 下一次任务摘要 + 立即执行 / 取消 / 测试提醒。
- 中部：「任务时刻表」——触发时间、类型、动作、距离执行、启用开关，每行可暂停、编辑、删除。
- 新建任务：`Element Plus` 对话框（类型 → 时长/时间/星期 → 动作）。
- 设置页：提醒秒数、提示音、启动最小化、关闭收托盘、保持常驻、开机自启、默认动作、强制关闭、数据目录、版本。

设计说明见 [docs/design.md](docs/design.md)。

## 开发

```bat
pnpm install
pnpm dev            :: 前端热更新（配合 pnpm tauri dev）
pnpm typecheck      :: vue-tsc 严格模式
pnpm tauri dev      :: 启动开发版
```

构建便携版（离线 cargo + 单元测试 + 类型检查 + release）：

```powershell
pwsh -File scripts\build-portable.ps1
```

产物：`dist-portable\定时关机助手\定时关机助手.exe` + `使用说明.txt`。

## 测试

```powershell
pwsh -File scripts\acceptance-test.ps1   # 单元测试 + 类型检查 + 启动冒烟 + 手工清单
pwsh -File scripts\measure-memory.ps1    # 内存实测
```

`--dry-run` 全局开关：所有电源动作只写日志不真正执行。**自动验收永远用 dry-run。**

## 数据与隐私

`data\` 下：`data.db`（设置 / 任务 / 历史）、`shutdown-timer.log`（运行日志）、`webview\`（WebView2 运行时目录）。程序只加载内嵌界面，不访问外部网页，不上传任何数据。若 exe 所在目录不可写，自动回退到 `%LOCALAPPDATA%\定时关机助手\data` 并在设置页提示。

## 参考的开源项目（仅借鉴设计，拷贝代码前请核对各自许可证）

- [yingming006/ShutdownTool](https://github.com/yingming006/ShutdownTool) —— C# 单文件，天/时/分倒计时、暂停、结束前弹窗、托盘、单实例（MIT）
- [CurtisYan/winautoshutdown](https://github.com/CurtisYan/winautoshutdown) —— Rust + Tauri 的同栈实现（MIT）
- [azheng0108/timer-shutdown-tool](https://github.com/azheng0108/timer-shutdown-tool) —— 任务队列 / 历史 / 多动作（MIT）
- [taylorflatt/windows-shutdown-timer](https://github.com/taylorflatt/windows-shutdown-timer)、[viberSKY/AutoShutdown](https://github.com/viberSKY/AutoShutdown)、[horacehylee/shutd](https://github.com/horacehylee/shutd)
- GitHub 话题：[shutdown-timer](https://github.com/topics/shutdown-timer)、[auto-shutdown](https://github.com/topics/auto-shutdown)

## 已知限制

- 目标平台 Windows 10/11 x64，需 WebView2 运行时（Win11 已预装）。
- 任务只在程序运行时触发；未集成 Windows 任务计划程序（后续可加）。
- 不强制管理员运行；个别企业策略下关机可能需手动提权。
- 休眠需系统已启用（`powercfg /hibernate on`）。
- 系统休眠/关机期间无法触发任务；唤醒后若错过会立即执行（误差 >5min 则跳过并记录，视配置）。
- 如果 exe 位于带 Low Mandatory Level 的开发工作区，Windows 会以低完整性运行它，导致托盘注册被拒绝（错误 5）、关机权限无法启用（错误 1314）。构建脚本会把交付 exe 设为 Medium；日常运行仍推荐放到桌面等普通目录。

## 许可证

MIT，见 [LICENSE](LICENSE)。
