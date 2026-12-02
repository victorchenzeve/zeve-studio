# zeve studio

轻量的本地生图、生视频工作台。在桌面上填入密钥、写提示词，结果直接下载到本地文件夹，不经过任何网页端上传。

- 纯 Rust + Tauri 2：一个进程，不需要 Python；Linux 上实测发布版主程序约 7.6 MB，Windows 安装包预计更小。
- 两种调用方式：用**中转站**的一把密钥调用所有模型，或**直连**火山方舟、阿里百炼。
- 与御（zeve os / YU）的关系：生成层的思路参考御的 `yu/providers/generation`，模型目录沿用御 `catalog.json` 的 `generators` 格式。**studio 是独立程序，不读写御的任何文件、配置或环境变量。**

## 支持的模型

| 线路 | 模型 | 类型 |
| --- | --- | --- |
| 火山方舟 | Seedream 5.0 Pro / 5.0 / 4.5 | 图片（同步返回） |
| 火山方舟 | Seedance 2.5 / 2.0 | 视频（异步任务，轮询） |
| 阿里百炼 | Qwen-Image 3.0 Pro | 图片 |

自定义模型：在配置目录（Windows 为 `%APPDATA%\com.zeve.studio\`）放一个 `models.json`，格式同 `crates/studio-core/catalog.json`。同 ID 覆盖，新 ID 追加。

## 作品保存在哪

默认是“图片”文件夹下的 `zeve-studio`，可在设置里改。按日期分文件夹：

```
zeve-studio/
  2026-12-02/
    d73b86b5_1.png
    d73b86b5_2.png
    d73b86b5.json      ← 模型、提示词、参数、上游任务号
```

厂商返回的链接一到两天就过期，所以拿到结果立刻下载；先写 `.part` 再改名，下载中断不会留下坏文件。

## 任务可靠性

- 视频任务拿到上游任务号后**先写入本地数据库再开始等待**。应用中途关闭，下次打开会接着查询。
- 失败或取消的视频任务点“继续等待”，只会继续查询，**不会重新提交、重复扣费**。
- 图片请求发出后应用被关掉、没收到回复的，不会自动重发（可能已扣费），标为失败，由用户决定是否重试。
- 上游的拒绝原因（余额不足、内容被拒、参数错误）原样显示。

## 密钥

存放在系统凭据管理器（Windows 凭据管理器 / macOS 钥匙串），不写进任何文件，界面也拿不到密钥原文。

## 目录结构

```
crates/studio-core/   生成层（不依赖界面，可单独测试）
  catalog.json        内置模型目录
  src/generation.rs   方舟、百炼协议（中转站沿用同样格式）
  src/jobs.rs         任务队列：提交 → 轮询 → 下载落盘
  src/download.rs     落盘与 .json 记录
  src/store.rs        SQLite 任务索引
  tests/jobs.rs       用模拟上游跑完整流程
  examples/relay_e2e.rs  对着真实运行的中转站联调
app/                  界面（React + TypeScript + Vite）
app/src-tauri/        桌面壳与命令、设置、密钥
```

## 开发

需要 Rust（stable）和 Node 22。

```bash
cargo test -p studio-core          # 生成层测试，不需要任何密钥
cd app && npm ci && npx tauri dev  # 开发模式运行
cd app && npx tauri build          # 打包（Windows 上产出 NSIS 安装包）
```

和中转站联调（中转站可接它自带的 `mock_upstream.py`，不需要真实厂商密钥）：

```bash
cargo run -p studio-core --example relay_e2e -- http://127.0.0.1:8000 sk-你的密钥 ./out
```

推送到 GitHub 后，`.github/workflows/build.yml` 会自动跑测试并在 Windows 上打出安装包（在 Actions 页面的 Artifacts 下载）。安装包暂未做代码签名，首次运行 Windows 可能提示“未知发布者”。
