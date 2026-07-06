# Rustbuster

`Rustbuster` 是一个使用 Rust 编写的轻量目录扫描工具，目标风格接近 `gobuster` / `feroxbuster`，但保持较小的代码体积和清晰的实现结构。

当前实现基于以下技术栈：

- `clap`：命令行参数解析
- `tokio` + `futures`：异步并发扫描
- `reqwest`：HTTP 请求
- `log` + `env_logger`：日志输出
- `anyhow`：错误处理
- `itertools`：路径组合与集合处理
- `colorful`：彩色输出

## 功能特性

- 高并发目录扫描
- 支持 `GET` / `HEAD`
- 支持扩展名爆破
- 支持状态码包含/排除过滤
- 支持基础 soft-404 / baseline 过滤
- 支持自定义请求头
- 支持配置文件
- 启动时打印最终生效配置摘要
- 默认自动发现字典文件

## 项目结构

```text
src/
  main.rs
  lib.rs
  cli.rs
  config.rs
  runner.rs
  scanner.rs
  output.rs
  wordlist.rs

wordlists/
  common.txt

rustbuster-config.toml
Cargo.toml
```

## 构建

```powershell
cargo build
```

## 运行

最简单的运行方式：

```powershell
cargo run -- --url https://example.com
```

如果没有显式提供 `--wordlist`，程序会自动尝试查找默认字典：

- `wordlists/common.txt`
- `common.txt`

查找位置：

- 可执行文件所在目录
- 当前工作目录

## 常用示例

### 指定目标并使用默认字典

```powershell
cargo run -- --url https://example.com
```

### 指定字典

```powershell
cargo run -- --url https://example.com --wordlist .\wordlists\common.txt
```

### 指定状态码过滤

```powershell
cargo run -- --url https://example.com -s 200,301,302,403
```

### 启用扩展名爆破

```powershell
cargo run -- --url https://example.com -x php,txt,bak
```

### 显示响应长度

```powershell
cargo run -- --url https://example.com --show-length
```

### 使用配置文件

```powershell
cargo run -- --config .\rustbuster-config.toml
```

## 配置文件

默认配置文件名：

- `rustbuster-config.toml`

兼容旧文件名：

- `rustbuster.toml`

配置文件查找顺序：

1. `--config <path>` 显式指定
2. 可执行文件目录下的 `rustbuster-config.toml`
3. 当前工作目录下的 `rustbuster-config.toml`
4. 兼容旧文件名 `rustbuster.toml`

配置优先级：

1. 命令行参数
2. 配置文件
3. 代码内默认值

也就是说，命令行始终覆盖配置文件。

## 配置文件示例

项目根目录自带一个全注释模板：

- `D:\project\Rust\Rustbuster\rustbuster-config.toml`

你可以取消注释任意行来启用对应设置。

例如：

```toml
# url = "https://target.example"
# wordlist = "wordlists/common.txt"
# threads = 50
# timeout = 5000
# status = [200, 204, 301, 302, 307, 308, 401, 403]
```

`headers` 支持两种写法：

### inline table

```toml
# headers = { "Authorization" = "Bearer token", "X-Test" = "1" }
```

### TOML table

```toml
# [headers]
# Authorization = "Bearer token"
# X-Test = "1"
```

## 输出说明

程序启动时会输出：

- banner
- 最终生效配置摘要

扫描过程中：

- 命中结果输出到 `stdout`
- 启动摘要输出到 `stderr`

这样可以更方便地重定向结果。

如果使用 `--quiet`，则不会输出 banner、配置摘要和最终统计。

## 开发检查

格式化：

```powershell
cargo fmt --all
```

静态检查：

```powershell
cargo clippy --all-targets --all-features -- -D warnings
```

测试：

```powershell
cargo test
```

## 当前状态

当前版本是一个轻量、可运行、已通过测试和 `clippy` 检查的目录扫描器原型，后续可以继续增强：

- 递归扫描
- JSON 输出
- 更强的 soft-404 过滤
- 配置来源标记
- 更接近 `feroxbuster` 的输出和控制项
