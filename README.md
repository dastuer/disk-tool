# disk-tool

Windows 平台下的交互式磁盘分析工具，类似 Linux 上的 [ncdu](https://dev.yorhel.nl/ncdu)。

使用 Rust 编写，支持 USN Journal 快速扫描和标准目录遍历两种模式。

## 功能特性

- **USN Journal 快速扫描** — 以管理员身份运行时，通过 `FSCTL_ENUM_USN_DATA` 直接枚举 NTFS MFT 记录，速度快
- **标准目录遍历** — 非管理员模式下使用 `rayon` 并行递归遍历，无需提升权限
- **交互式 TUI 界面** — 基于 ratatui 构建，显示文件/目录大小、比例条形图、项目数
- **目录导航** — 进入/退出子目录浏览
- **多种排序方式** — 按大小、名称、项目数、修改时间排序
- **删除功能** — 支持在 TUI 中直接删除文件/目录（带确认）
- **实时进度** — 扫描过程中显示已扫描文件数

## 安装

### 从源码构建

前置条件：

- Rust 工具链（通过 [rustup](https://rustup.rs/) 安装）
- Visual Studio Build Tools 2022（含 C++ 桌面开发工作负载）或 Windows SDK

```bash
# 克隆项目
git clone <repo-url>
cd disk-tool

# 构建 release 版本
cargo build --release

# 二进制文件位于
# target/release/disk-tool.exe
```

> **注意**：如果在 Git Bash / MSYS2 环境下构建，需要设置 `LIB` 环境变量指向 Windows SDK 和 MSVC 库路径，或使用 Developer Command Prompt / PowerShell。

## 使用方法

```bash
# 扫描当前目录所在磁盘
disk-tool.exe

# 扫描指定磁盘（推荐以管理员身份运行以启用 USN 快速模式）
disk-tool.exe C:

# 扫描指定路径
disk-tool.exe D:\Projects
```

### 管理员模式 vs 普通模式

| 模式 | 扫描方式 | 权限要求 | 速度 |
|------|---------|---------|------|
| 管理员 | USN Journal + read_dir | 需要管理员权限 | 快 |
| 普通 | 并行 read_dir 递归遍历 | 无需提升 | 中等 |

程序启动时自动检测权限并选择最优扫描方式。

## 快捷键

| 按键 | 功能 |
|------|------|
| `↑` / `↓` / `k` / `j` | 移动光标 |
| `Enter` / `→` / `l` | 进入选中目录 |
| `←` / `h` / `Backspace` | 返回上级目录 |
| `s` | 按大小排序（默认） |
| `n` | 按名称排序 |
| `i` | 按项目数排序 |
| `m` | 按修改时间排序 |
| `d` | 删除选中项（需按 `y` 确认） |
| `q` / `Esc` | 退出 |

## TUI 界面说明

```
  D:\                          Total: 28.5 GiB  Items: 8,255
──────────────────────────────────────────────────────────────
▸   12.3 GiB  ████████████░░░░    2,341  Program Files
    8.6 GiB  ████████░░░░░░░░    1,567  Users
    5.1 GiB  █████░░░░░░░░░░░    4,102  Windows
    1.2 GiB  ██░░░░░░░░░░░░░░      156  temp
  234.5 MiB  █░░░░░░░░░░░░░░░       89  .git
    45.2 MiB  ░░░░░░░░░░░░░░░░        -  README.md
──────────────────────────────────────────────────────────────
  Dir: 28.5 GiB   Sort: [s]ize   [d]elete  [?]help  [q]uit
```

- **▸** — 当前选中项
- **蓝色目录名** — 文件夹（可进入）
- **白色文件名** — 文件（不可进入）
- **项目数** — 目录显示子项总数，文件显示 `-`
- **条形图** — 相对最大项的比例

## 项目结构

```
src/
├── main.rs               入口：命令行参数、权限检测、扫描线程 + TUI 启动
├── app.rs                应用状态：目录导航、排序、格式化工具函数
├── scanner/
│   ├── mod.rs            DirNode 树结构定义、SortMode 枚举
│   ├── usn.rs            USN Journal 扫描器（管理员模式）
│   └── fallback.rs       并行目录遍历扫描器（普通模式）
├── ntfs/
│   ├── mod.rs            模块导出
│   └── usn_api.rs        Win32 USN Journal API 封装（DeviceIoControl、USN_RECORD_V2）
└── tui/
    ├── mod.rs            TUI 事件循环、键盘输入处理、删除操作
    └── ui.rs             ratatui 渲染：头部、文件列表、底栏、删除确认弹窗
```

## 依赖

| Crate | 用途 |
|-------|------|
| [ratatui](https://crates.io/crates/ratatui) | TUI 框架 |
| [crossterm](https://crates.io/crates/crossterm) | 终端后端（跨平台终端控制） |
| [windows](https://crates.io/crates/windows) | Win32 API 绑定（USN Journal、文件系统） |
| [rayon](https://crates.io/crates/rayon) | 并行目录遍历 |
| [anyhow](https://crates.io/crates/anyhow) | 错误处理 |

## 技术细节

### USN Journal 扫描流程

1. `CreateFileW` 打开 `\\.\X:` 卷句柄
2. `FSCTL_QUERY_USN_JOURNAL` 查询 USN 日志元信息
3. `FSCTL_ENUM_USN_DATA` 循环枚举所有 MFT 记录
4. 解析 `USN_RECORD_V2` 提取文件名、父目录引用、文件属性
5. 构建 parent→children 映射，递归生成目录树
6. 使用 `std::fs::read_dir` 遍历目录填充文件大小

### 并行目录遍历

- 使用 `rayon` 的 `par_iter()` 对子目录并行扫描
- 跳过符号链接和 Junction Point 防止无限循环
- 扫描过程中通过 `AtomicU64` 报告进度

## 已知限制

- 仅支持 Windows NTFS 文件系统
- USN Journal 模式需要管理员权限
- 非管理员模式下某些受保护目录（如 `System Volume Information`）无法访问
- 不支持网络驱动器

## License

MIT
