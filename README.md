# Dango Music

Dango Music 桌面音乐播放器的两代实现：旧版用 Kotlin/JVM 写，新版用 Rust 重写。

## 目录

| 路径 | 说明 |
| --- | --- |
| `DangoMusic/` | 上游 Minecraft mod 的源码（`common/core`、`common/ui` 等），旧版桌面端直接复用它 |
| `DangoMusicDesktop/` | 旧版桌面端：Kotlin/JVM + Java2D / OpenGL，带 DST 桥接、3D 歌词、托盘、迷你播放器 |
| `DangoMusicRust/` | 新版桌面端：Rust + egui/eframe + rodio，只保留网易云 |

## 旧版 · DangoMusicDesktop（Kotlin/JVM）

- 构建：Gradle + JDK 21。`build.gradle.kts` 里的 `dangoCommon` 指向 `../DangoMusic/common`，所以两个目录要放在一起。
- 功能：网易云 / QQ 音乐 / 汽水音乐、DST 联机版桥接、3D 歌词、桌面迷你播放器、系统托盘。
- 实测（空闲）：工作集约 412 MB，私有内存约 520 MB，发布目录约 129 MB（含 JRE runtime）。
- 详细说明见 `DangoMusicDesktop/README.md`。

## 新版 · DangoMusicRust

- 构建：Windows + Rust（GNU 工具链 / rust-lld），在 `DangoMusicRust` 里跑 `build.ps1` 即可；产物在 `target\release\dango-music-rust.exe`。
- 功能：网易云扫码登录、我的歌单 / 推荐歌单 / 每日推荐、搜索、播放队列、逐句歌词和翻译、桌面歌词、托盘、3D 歌词、迷你播放器。
- 没有做的：QQ 音乐 / 酷狗、一起听歌、DST 桥接。
- 实测：空闲工作集约 118–170 MB；单文件 exe 约 5.9 MB。
- 详细说明见 `DangoMusicRust/README.md`。

## 来源与许可

- `DangoMusic/` 来自 [Sorihiko/DangoMusic](https://github.com/Sorihiko/DangoMusic)，GPL-3.0，对应提交 `d6ddc6a`（2026-11-21）。
- `DangoMusicDesktop/`、`DangoMusicRust/` 是在它之上写的桌面端，随上游同许可（GPL-3.0）。

登录 cookie、设置、音频缓存这些本机数据不在仓库里。
