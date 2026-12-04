# Luogu 本地练习 CLI

基于洛谷公开 API 的只读命令行工具，支持题目管理、C++ / Python / Rust 本地评测、题单/比赛批量导入、
用户查询等。工具不提供登录功能，也不会读取、保存或发送登录 Cookie/会话。

## 安装与快速开始

在 [GitHub Releases](https://github.com/mico-v/luogu/releases) 下载适合平台的压缩包，
解压后将 `luogu`（Windows 为 `luogu.exe`）放入 PATH。支持 Linux x86_64/ARM64、
macOS Intel/Apple Silicon、Windows x86_64。每次发布附带 `SHA256SUMS`：Linux 可运行
`sha256sum --ignore-missing -c SHA256SUMS`；macOS 使用 `shasum -a 256`、Windows 使用
`Get-FileHash -Algorithm SHA256` 对照其中对应文件的值。

Linux 预编译包要求 glibc 2.35+；其他系统可从源码编译。macOS 产物尚未签名／公证，
请确认来源和校验值后再按系统提示允许运行。本地评测另需安装 `g++` / `clang++`；
Windows 题单／比赛符号链接需要开发者模式或创建符号链接权限。

```bash
# 从任意目录运行，题目和评测历史统一放到这个默认工作区
luogu config init --global --workspace ~/luogu-workspace
luogu config show
luogu fetch P1000
# 编写工作区 problems/P1000/main.cpp 后：
luogu judge P1000
```

也可以为已有项目初始化配置：

```bash
cd ~/my-practice
luogu config init
luogu fetch P1000
# 从 my-practice 的任意子目录执行，仍然使用同一个项目
luogu catalog
```

从源码构建／安装（Rust 1.89+，建议 stable）：

```bash
cargo build --release --locked
cargo install --path . --locked
```

## 命令

### 获取题目

```bash
luogu fetch P1000
luogu fetch https://www.luogu.com.cn/problem/P1000
```

常用参数：
- `--base-dir <PATH>`：临时覆盖配置中的题目根目录
- `--force`：刷新题面与官方样例，**绝不覆盖解题源码**；修改过的旧生成文件先保存 `.bak`

题单也可以直接交给 `fetch` 批量导入：

```bash
luogu fetch 100
luogu fetch https://www.luogu.com.cn/training/100
```

### 多语言本地评测

```bash
luogu judge P1000
```

常用参数：
- `--source main.cpp`：指定源文件（支持 `.cpp/.cc/.cxx/.py/.rs`）
- `--timeout 3`：单测超时秒数
- `--cflags`：额外编译参数（可重复）

### 目录与历史

```bash
luogu catalog
luogu catalog --history
```

### 本地网页服务

```bash
luogu serve
```

默认地址：`http://127.0.0.1:8787/`

---

## 新增命令

### 搜索题目

```bash
# 搜索关键词
luogu search --keyword "线段树"

# 按难度筛选 (0-7)
luogu search --difficulty 3

# 按标签筛选
luogu search --tag "123"

# 组合搜索
luogu search --keyword "动态规划" --difficulty 4 --page 1

# 排序
luogu search --keyword "图论" --order-by totalAccepted --order desc
```

### 题单批量导入

```bash
# 查看公开题单列表
luogu training --list

# 查看题单列表（搜索）
luogu training --list --keyword "动态规划"

# 导入整个题单的题目
luogu fetch 100
luogu fetch https://www.luogu.com.cn/training/100

# 强制覆盖已有文件
luogu fetch 100 --force

# 保留原 training 命令用法
luogu training 100
```

### 比赛导入

```bash
# 查看比赛列表
luogu contest --list

# 筛选比赛
luogu contest --list --method 1 --public 1

# 导入比赛的所有题目
luogu contest 12345
```

### 用户信息查询

```bash
# 按 UID 查询
luogu user 12345

# 按用户名搜索
luogu user --search "mico"

# 通过用户名查找（自动搜索）
luogu user "mico"
```

### 获取题解

```bash
# 查看题解列表
luogu solution P1000

# 查看完整题解内容
luogu solution P1000 --index 1

# 保存题解到本地
luogu solution P1000 --save -i 1
```

### 查看提交记录

仅查询无需登录即可访问的记录和公开源代码。

```bash
# 查看指定题目的公开提交
luogu record --pid P1000

# 查看指定用户的公开提交
luogu record --user 12345

# 查看提交详情
luogu record 12345678

# 查看提交源代码
luogu record 12345678 --source
```

### 标签管理

```bash
# 列出所有标签
luogu tags
```

### 排名查询

```bash
# 咕值排名
luogu rank

# 咕值排名（翻页）
luogu rank --page 2

# 等级分排名
luogu rank --type elo
```

## 数据目录

- `.luogu/problems.json`：题目元数据
- `.luogu/judge_log.jsonl`：评测历史
- `problems/PID/T.md`：题目描述
- `problems/PID/testcases/main.N.in` / `main.N.ans`：样例数据（`N` 从 0 开始）
- `problems/PID/main.cpp`：仅在配置了代码模板时生成；training 导入会创建空文件以保证链接有效
- `training/<training-id>-<training标题>/<problem-id>-<problem标题>`：指向 `problems/PID` 的目录符号链接
- `contest/<contest-id>-<contest标题>/<problem-id>-<problem标题>`：比赛导入生成的同类目录符号链接
- 打开链接目录内的 `main.cpp` 时，CompetiTest 会直接读取目标目录内现有的 `testcases/main.N.in/.ans`

## 工作区与配置

### 配置命令

```bash
luogu config init                              # 当前目录创建项目配置，不覆盖已有文件
luogu config init --global --workspace ~/oj    # 设置全局默认工作区
luogu config path                              # 查看全局配置文件位置
luogu config show                              # JSON：配置来源、工作区、最终生效值
luogu config check                             # 校验字段／路径／模板，不联网、不写文件
luogu --workspace ~/another-oj fetch P1000      # 临时切换所有题目、集合和元数据路径
luogu --config /path/to/custom.json catalog    # 使用指定配置
```

普通命令不再自动生成配置文件；没有配置时仍能使用默认值。只有显式 `config init`
创建配置，下载／评测按需创建运行数据。`init` 永远不会覆盖已有配置，可手工可以用 `config get/set/unset/edit` 管理，编辑后用
`config check` 校验。配置不是目录权限检查器：它不检查编译器是否安装，也不会联网测试 API。

### 工作区选择顺序

从高到低：

1. `--workspace`，其次 `LUOGU_WORKSPACE`。
2. 显式 `--config`（其次 `LUOGU_CONFIG`）的父目录；同时传 `--workspace` 时以后者为准。
3. 从当前目录向父目录查找最近的 `luogu_config.json`，以它的父目录为工作区。
4. 全局配置的 `workspace`。
5. 当前目录（无配置时的兼容默认行为）。

因此，已初始化的项目会覆盖全局默认工作区；若要强制使用另一个目录，传 `--workspace`。
程序不会改变进程的当前目录。`--base-dir` 仍只覆盖题目根目录，**不切换配置和历史**，
其相对路径仍基于调用目录；一般应优先使用 `--workspace`。

### 配置文件与合并规则

全局配置路径：
- `LUOGU_CONFIG_HOME/config.json`（如果设置）。
- 否则 `$XDG_CONFIG_HOME/luogu/config.json`。
- Linux/macOS 默认 `~/.config/luogu/config.json`；Windows 默认 `%APPDATA%/luogu/config.json`。

按字段递归合并：**内置默认值 < 全局配置 < 工作区旧 `judge_cpp.json` 的评测字段 < 项目配置**，
最后由命令行参数覆盖对应命令参数。数组整体替换，不拼接。`workspace` 只允许写在全局配置；
项目文件的工作区由其位置或 `--workspace` 确定。不接受未知字段，拼写错误会直接报错。

完整默认示例见 [`examples/luogu_config.json`](examples/luogu_config.json)。一般只需要写改动的字段：

```json
{
  "directories": {
    "problems": "problems",
    "training": "training",
    "contest": "contest",
    "testcases": "testcases",
    "state": ".luogu"
  },
  "source": "main.cpp",
  "template": {"code": "", "path": "templates/main.cpp"},
  "judge": {
    "compiler": "g++",
    "cpp_standard": "c++17",
    "optimization": "O2",
    "extra_flags": [],
    "timeout_seconds": 3.0,
    "output_limit_bytes": 4194304
  },
  "network": {
    "timeout_seconds": 30,
    "connect_timeout_seconds": 10
  },
  "server": {
    "host": "127.0.0.1",
    "port": 8787,
    "history_limit": 200
  }
}
```

> 上例的 `template.path` 是示范；使用前需创建该模板文件，或将路径改成空字符串。

- `directories.problems/training/contest/state`：相对路径以**选定工作区**为基准，亦可使用绝对路径和 `~/`。
- `directories.testcases`：题目内的相对样例子目录，不可使用绝对路径或 `..`。
- `template.path`：相对路径基于**声明它的配置文件**，支持绝对路径和 `~/`。
  `template.code` 非空时优先；都为空时不创建源文件，单题与集合导入行为一致。
- `source`：单个源文件名，默认 `main.cpp`；主名用于样例里的 `$(FNOEXT)`。
- `testcases.input_format/output_format`：默认 `$(FNOEXT).$(TCNUM).in` / `$(FNOEXT).$(TCNUM).ans`，
  必须含 `$(TCNUM)`，编号从 0 开始。兼容旧 `testcases.directory`，同层新字段优先。
- `naming.training/contest/problem`：默认 `$(ID)-$(TITLE)`，结果必须是单个目录名。
  标题中的分隔符和非法字符替换为 `-`。
- `network.user_agent`：可自定义请求标识，默认 `luogu/<版本>` 并附项目地址。
  请求与连接超时必须在 1–86400 秒之间。
- `judge.timeout_seconds`：每个样例的运行超时（不包含编译），必须有限且大于 0，最多 86400 秒。
  `--timeout` 可临时覆盖；`output_limit_bytes` 限制 stdout + stderr 总量，超过判为 `OLE`。
  输出按短间隔检查，限制不是操作系统硬配额。
- `judge.compiler/cpp_standard/optimization/extra_flags`：统一管理编译器与编译参数；
  `--cflags` 额外追加参数。已有 `judge_cpp.json` 仍读取，但不再自动创建，建议迁入 `judge`。
- `server`：本地目录网页默认值，支持 `serve --host/--port/--history-limit` 覆盖。

配置可指定编译器和代码模板，请像对待可执行文件一样审查不可信项目的配置。
本地评测运行你的代码，**不是安全沙箱**；不要执行不可信提交或向公网暴露本地网页服务。

## 日常使用与可靠下载

```bash
luogu fetch https://www.luogu.com.cn/contest/123 --retry-failed
luogu training 100 --retry-failed
luogu fetch P1000 --edit
luogu open P1000
cd problems/P1000
luogu judge                         # 自动识别题目；题单链接目录也支持
luogu judge --source main.py         # Python；Rust 使用 main.rs
luogu judge --test main.0.in --exact
luogu judge --fail-fast
luogu judge --rerun-failed
luogu judge --watch                  # 内容变化后防抖，串行重跑；Ctrl-C 退出
luogu doctor                        # 离线诊断配置、工具、写权限和目录链接
luogu status
luogu status --collection training/100-题单名
```

- `.luogu-problem.json` 记录生成文件与内容指纹，最后才提交：中断／缺文件可在下次下载补齐，
  不再只看目录是否存在。已有完整单题默认不联网；跳过时也会修复题目索引。
- 题单和比赛使用相同导入逻辑，持久化失败项与未完成项；`--retry-failed` 重试上次失败的项，
  仍需读取远端集合列表。部分失败返回退出码 3，不再静默成功。集合内串行下载，不并发冲击 API。
- 修改过的旧样例／题面先做时间戳备份再刷新；未改动且已被远端移除的官方样例会清理。
  已有自建数据建议迁入独立的 `.luogu-tests`；新下载不会修改它。
- `status` 和网页仅显示**最近本地测试**。选跑部分测试通过标为 `PARTIAL_PASS`，
  只有整套本地测试通过才标为 `LOCAL_PASS`，两者均不代表洛谷在线 AC。
- 编译和运行均有时间／输出上限。C++ 缓存检查编译器、参数、环境、预处理结果和依赖内容；
  头文件变化、二进制变化会失效。自定义编译／链接参数、时间宏、预处理输出超过上限等情况
  保守跳过缓存；Rust 每次重新编译，Python 直接执行。`--no-cache` 强制重新编译。
- watch 监控题目内常规文件（含自建测试），不递归跟随内部符号链接；配置变化后需重启 watch。
- `serve` 支持题号／标题搜索、状态筛选、集合进度和题面／测试详情，只读，不从网页执行代码。
  题面以纯文本 Markdown 展示，避免把远端内容当作 HTML 执行。

### 自建测试与源码重置

```bash
luogu testcase add edge --input input.txt --expected expected.txt --pid P1000
luogu testcase list --pid P1000
luogu judge P1000 --test custom/edge
luogu testcase remove edge --pid P1000
# 仅在确实需要恢复模板时；要求配置了模板，已有源码先备份，再重置
luogu source-reset P1000 --yes
```

`testcase add` 不覆盖同名测试；`remove` 只删除自建测试，不影响官方样例。测试文件为 UTF-8 文本。

### 编辑器和配置管理

```bash
luogu config get directories.problems
luogu config set judge.timeout_seconds 2.5
luogu config set editor.command '["code", "--wait", "{file}"]'
luogu config unset judge.timeout_seconds   # 只删除当前层，恢复继承／默认值
luogu config set network.retries 3 --global
luogu config edit                         # --global 编辑全局层
```

`set` 的值先尝试解析 JSON，否则当普通字符串。写入前验证，不接受未知字段或无效范围；
`config get/show` 看的是生效值，`unset` 只移除指定层的值。编辑已有文件前先 `config init`。
`editor.command` 是程序与参数数组，支持 `{file}` / `{directory}`，**不经 shell 插值**；
未配置时将 VISUAL / EDITOR 的整个值当作可执行程序名（含参数请用数组）。
配置文件可指定程序路径，不要信任未经审查的项目配置。

新增可配置项（均有默认值）：

| 配置键 | 默认值 | 用途 |
|---|---|---|
| `network.retries` | `3` | 首次请求之外最多重试次数，0–10 |
| `network.retry_delay_ms` | `500` | 指数退避初始延迟 |
| `network.max_retry_delay_seconds` | `60` | 最大等待；Retry-After 超过此值则报告失败，不提前重试 |
| `judge.compile_timeout_seconds` | `30` | 编译／版本／预处理各阶段限时 |
| `judge.compile_output_limit_bytes` | `1048576` | 每个编译阶段 stdout + stderr 上限 |
| `judge.cache` | `true` | 保守 C++ 编译缓存 |
| `judge.comparison` | `"tokens"` | `tokens` 或 `exact` |
| `judge.watch_interval_ms` | `250` | 监控间隔及稳定窗口，10–60000 |
| `judge.python` / `judge.rust_compiler` | `"python3"` / `"rustc"` | 对应可执行文件，Windows 可将 Python 设为 `"python"` |
| `judge.rust_flags` | `["--edition=2021", "-O"]` | Rust 编译参数 |
| `editor.command` | `[]` | 编辑器 argv；无配置时尝试 VISUAL / EDITOR |

仅连接／超时错误与 HTTP 429/500/502/503/504 自动重试，401/403/404 不按瞬时错误重试。
支持 Retry-After 秒数和 HTTP 日期。不读取登录 Cookie。

### JSON、退出码与补全

```bash
luogu --format json catalog
luogu --format json judge P1000
luogu --format json search --keyword 线段树
luogu completions bash > luogu.bash
luogu completions zsh > _luogu
luogu completions fish > luogu.fish
luogu completions powershell > luogu.ps1
```

JSON 成功结果写 stdout：`{"schema_version":1,"ok":true,"data":...}`。
评测／集合失败仍在 stdout 提供 `ok:false` 与详细结果，stderr 返回结构化错误：
`{"schema_version":1,"ok":false,"error":{"code":2,"message":"..."}}`。
JSON 模式关闭进度文本；远端只读查询返回对应 API 数据对象。`--help/--version` 保留标准文本行为。
长驻的 `judge --watch`、`serve` 使用文本模式；网页 JSON 接口为 `/api/problems`、
`/api/history?pid=P1000`、`/api/status`、`/api/problem/P1000`。题解 JSON 查询与 `--save` 分开执行。

退出码：`0` 成功，`1` 配置／网络／编译／其他操作错误，`2` 本地测试失败，
`3` 集合部分失败，`64` CLI 参数错误，`130` 评测／watch 被中断。

## 开发与发布

```bash
make check     # fmt + clippy + 离线测试 + 发布元数据检查
```

CI 在 Linux/macOS/Windows 运行测试。推送与包版本一致的 `vX.Y.Z` 标签后，Release 工作流
先验证／测试，再在原生 runner 构建五种平台压缩包，生成 SHA256SUMS，全部上传完成后才公开发布。
发布流程、迁移说明分别见 [`CONTRIBUTING.md`](CONTRIBUTING.md) 和 [`CHANGELOG.md`](CHANGELOG.md)。

## 注意事项

- **只读访问**：不提供登录、提交或会话管理。题解、记录等内容仅在无需登录即可访问时可用。
- **API 限流**：请合理使用，避免短时间内大量请求。
- **题单/比赛导入**：会依次 fetch 每道题目，速度取决于网络状况。
