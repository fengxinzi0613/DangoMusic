# Dango Music 桌面版

把 Minecraft mod [DangoMusic](https://github.com/Sorihiko/DangoMusic) 的界面层（1 万行 Kotlin）搬到桌面，
配一个能自己解码 MP3/Ogg、能连网易云 / QQ 音乐 / 汽水音乐的音源后端，再加一个 DST 联机版桥接。

## 目录

| 路径 | 作用 |
| --- | --- |
| `src/main/kotlin/me/sorihiko/dango/desktop/` | 桌面平台实现（窗口、渲染、输入、3D 歌词、DST 桥接） |
| `../DangoMusic/common/` | 上游核心 + 界面源码，**不复制、不 fork，build.gradle.kts 直接指过去** |
| `../DangoMusic/` | 上游仓库本体，删了这里就编不出来 |
| `../DST/DSTMusic/` | 饥荒联机版 mod 工程（`dangomusic/` 就是 mod 本体） |

桌面版新增的实现文件：

- `Main.kt` — 主窗口、DangoPanel（AWT 画布）、输入分发
- `J2dGfx.kt` / `J2dCanvas.kt` — 实现上游的 `Gfx` 接口，把界面画到 Java2D 上
- `GlLyrics.kt` — 3D 歌词的 OpenGL 窗口（LWJGL + GLFW），鼠标穿透 + 每帧 UpdateLayeredWindow
- `LyricEngine.kt` — 歌词排字、逐字 quad、纹理生成
- `GlassTitleBar.kt` — 无边框窗口的自绘标题栏（拖动、最小化/最大化/关闭）
- `DesktopTray.kt` — 系统托盘常驻（托盘图标、右键菜单、关窗/最小化收托盘、退出）
- `DesktopDstBridge.kt` — 跟 DST mod 的 JSON 桥接（读 `unsafedata/dangomusic_cmd.json`，写 `dangomusic_state.json`）

## 编译

需要 JDK 21（本机装在 `D:\project\env\jdk21\jdk-21.0.13.1+2`）。

```powershell
$env:JAVA_HOME="D:\project\env\jdk21\jdk-21.0.13.1+2"
$env:GRADLE_USER_HOME="D:\project\env\gradle-user"
$env:TEMP="D:\project\env\tmp"; $env:TMP="D:\project\env\tmp"
.\gradlew.bat --no-daemon --console=plain installDist
```

产物在 `build/install/dangomusic-desktop/`。

## 打包成 exe

先 jlink 一个精简运行时，再 jpackage 出 app-image：

```powershell
& $env:JAVA_HOME\bin\jlink.exe --add-modules java.base,java.desktop,java.logging,java.management,java.naming,java.net.http,java.sql,java.xml,jdk.unsupported,jdk.crypto.ec,jdk.localedata --output runtime --strip-debug --no-header-files --no-man-pages --compress=2

& $env:JAVA_HOME\bin\jpackage.exe --type app-image --name "Dango Music" ^
  --input build\install\dangomusic-desktop\lib ^
  --main-jar dangomusic-desktop.jar ^
  --main-class me.sorihiko.dango.desktop.MainKt ^
  --runtime-image runtime ^
  --dest dist ^
  --java-options "-Xmx2g" --app-version 1.0.0
```

生成的 `dist\Dango Music\Dango Music.exe` 就是发布版（当前已发布在 `D:\project\鱼片的文件\Dango Music\`）。

注意：**jpackage 进程必须有写权限**。从低完整性（Low IL）的进程里启动会一直报
`目标目录 ... 不可写`，连管理员目录也一样——那是完整性级别拦的，不是 ACL。

## DST 桥接

饥荒联机版客户端和桌面版通过 `Documents/Klei/DoNotStarveTogether/<userid>/client_save/unsafedata/` 下两个 JSON 通信：

| 文件 | 谁写 | 内容 |
| --- | --- | --- |
| `dangomusic_state.json` | 桌面版 | `v, source, status, track, position, sync, rate, lines, ts, session, command_session, command_seq` |
| `dangomusic_cmd.json` | mod | `v, session, seq, cmd, arg, commands[]` |
| `dangomusic_client.json` | mod | `v, screen`（心跳，桌面版用它判断客户端活着） |
| `dangomusic_player.lock` | 桌面版 | 单写者锁 |

**踩过的坑：时间戳 `ts` 不能写成科学计数法。** DST 用的是 json.luaforge 0.9.40，
它的 `decode_scanNumber` 只认 `+-0123456789.e`（小写 e），Gson 默认输出的 `1.795876905664E9`
会让整个 decode 失败，mod 那边就显示"未连接"。桌面版现在用
`BigDecimal.valueOf(System.currentTimeMillis(), 3)`，输出 `1795876905.664`。

mod 那边要装（junction）：

```cmd
mklink /J "D:\Steam\steamapps\common\Don't Starve Together\mods\dangomusic" "D:\project\DST\DSTMusic\dangomusic"
```

游戏里按 **K** 开面板。

## SmartScreen（"Windows 已保护你的电脑"）

jpackage 生成的 exe 是未签名的，Windows 11 的 SmartScreen 会弹"Microsoft Defender SmartScreen 阻止了无法识别的应用启动"。

已经做了两件事让双击不再弹：

1. 用自签名代码签名证书给 `Dango Music.exe` 签名（`sign-exe.ps1` 可以重跑）
2. 把证书导入 `LocalMachine\Root` 和 `LocalMachine\TrustedPublisher`

**注意**：jpackage 的 launcher 里 Authenticode 目录（PE DataDirectory[4]）指向的位置是无效的
（441344+10072 落在 `.rsrc` 节中间），直接 `Set-AuthenticodeSignature` 会报
`%1 不是有效的 Win32 应用程序`(ERROR_BAD_EXE_FORMAT)。`sign-exe.ps1` 先把这个目录和 PE
校验和清零再签。

重新打包后要再跑一次：

```powershell
powershell -File sign-exe.ps1
```

证书指纹 `7C8C41212A5657703B01E66E622A9F3F82162ECD`，备份在工程目录的 `dango-codesign.cer`。
换机器要重新生成证书并导入那两个证书库，否则 SmartScreen 照样拦。

### jpackage 的 app-image 必须补 java.io.tmpdir

jpackage 生成的 `app/<名字>.cfg` 默认只有 `-Xmx2g`，**没有 `-Djava.io.tmpdir`**。
LWJGL 要把 `lwjgl.dll` 解压到 tmpdir，解压失败就是：

```
[LWJGL] Failed to locate library: lwjgl.dll
[GL] OpenGL 运行库不可用: Failed to locate library: lwjgl.dll
```

结果是 3D 歌词窗口**根本不创建**（主窗口照常开，看起来像"桌面歌词没了"）。

在 `app/Dango Music.cfg` 的 `[JavaOptions]` 里补一行，并在 `app/tmp` 建好目录：

```
java-options=-Djava.io.tmpdir=$APPDIR\tmp
```

补完之后日志里会出现 `[GL] 桌面 3D 歌词已就绪`。

（`Dango Lyrics GL` 窗口平时是 1x1 隐藏状态，只在有歌播放、有歌词要显示时才铺开。
看不到歌词时先确认是不是根本没在播歌。）

## 系统托盘

点击 **×** 将窗口收进系统托盘，点击 **–** 将窗口最小化到任务栏。播放和 DST 桥接继续运行。再次打开启动快捷方式会唤回当前窗口。

- 托盘图标是那个粉色团子（资源 `src/main/resources/dango-tray.png`）。Win11 默认会把新图标折进任务栏的 `^` 溢出区，想常驻可见就在任务栏设置里把它拖出来 / 选择「始终显示」。
- **双击托盘图标**（或右键菜单「打开 DM」）把窗口叫回来。最小化时会保留当前界面。通过播放器界面内快捷键关闭后，重新打开时会重建界面（`MusicScreen` 的关闭是一次性的）。
- 右键菜单只有「打开 DM」和「退出」。悬停提示显示当前歌曲。
- 真正退出只有托盘菜单里的「退出」（或任务管理器结束进程）。
- 系统托盘不可用或图标注册失败时，关闭按钮会把窗口最小化到任务栏，播放和 DST 桥接继续运行。

## 桌面迷你播放器

有歌曲时，Windows 任务栏左侧的空位显示封面、歌名、当前歌词和播放控制，暂停后可从这里继续。鼠标停在卡片上时会变成白色。

## 已知限制

- 3D 歌词窗口有 30fps 上限（每帧 15MB GPU 回读，给 UpdateLayeredWindow 用），60fps 需要降分辨率
- 桌面版必须有 Medium 以上完整性才能写 Documents（从提权窗口启动是 High，正常双击是 Medium，都行）
- 中文输入靠 DangoPanel 里藏的 JTextField 收 IME 事件，普通 JPanel 收不到
