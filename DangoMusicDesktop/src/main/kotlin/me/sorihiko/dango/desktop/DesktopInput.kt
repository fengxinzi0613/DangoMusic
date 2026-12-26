package me.sorihiko.dango.desktop

import java.awt.event.KeyEvent

/** 桌面窗口的实时输入状态：鼠标在哪、按着谁、键盘谁在按。GUI 线程写，渲染线程读。 */
object DesktopInput {

    @Volatile var mouseX = 0
    @Volatile var mouseY = 0
    @Volatile var leftDown = false
    @Volatile var rightDown = false
    @Volatile var middleDown = false

    /** LWJGL 2 键码 → 按着没有 */
    private val keys = HashSet<Int>()

    @Synchronized fun setKey(lwjglKey: Int, down: Boolean) {
        if (down) keys.add(lwjglKey) else keys.remove(lwjglKey)
    }

    @Synchronized fun isDown(lwjglKey: Int) = keys.contains(lwjglKey)

    @Synchronized fun clear() = keys.clear()

    /**
     * AWT 的 KeyEvent.VK_* → LWJGL 2 键码（和 Keys.kt 一致，也就是配置文件里存的那套数）。
     * 高版本 Minecraft 用 GLFW，各平台层各转一次；这里按 LWJGL 2 的编号表来。
     */
    fun toLwjgl(vk: Int): Int = when (vk) {
        KeyEvent.VK_ESCAPE -> 1
        0x31 -> 2; 0x32 -> 3; 0x33 -> 4; 0x34 -> 5; 0x35 -> 6
        0x36 -> 7; 0x37 -> 8; 0x38 -> 9; 0x39 -> 10; 0x30 -> 11
        KeyEvent.VK_MINUS -> 12; KeyEvent.VK_EQUALS -> 13; KeyEvent.VK_BACK_SPACE -> 14
        KeyEvent.VK_TAB -> 15
        0x51 -> 16; 0x57 -> 17; 0x45 -> 18; 0x52 -> 19; 0x54 -> 20
        0x59 -> 21; 0x55 -> 22; 0x49 -> 23; 0x4F -> 24; 0x50 -> 25
        KeyEvent.VK_OPEN_BRACKET -> 26; KeyEvent.VK_CLOSE_BRACKET -> 27
        KeyEvent.VK_ENTER -> 28
        KeyEvent.VK_CONTROL -> 29
        KeyEvent.VK_A -> 30; KeyEvent.VK_S -> 31; KeyEvent.VK_D -> 32; KeyEvent.VK_F -> 33; KeyEvent.VK_G -> 34
        KeyEvent.VK_H -> 35; KeyEvent.VK_J -> 36; KeyEvent.VK_K -> 37; KeyEvent.VK_L -> 38
        KeyEvent.VK_SEMICOLON -> 39; KeyEvent.VK_QUOTE -> 40; KeyEvent.VK_BACK_QUOTE -> 41
        KeyEvent.VK_SHIFT -> 42; KeyEvent.VK_BACK_SLASH -> 43
        KeyEvent.VK_Z -> 44; KeyEvent.VK_X -> 45; KeyEvent.VK_C -> 46; KeyEvent.VK_V -> 47; KeyEvent.VK_B -> 48
        KeyEvent.VK_N -> 49; KeyEvent.VK_M -> 50
        KeyEvent.VK_COMMA -> 51; KeyEvent.VK_PERIOD -> 52; KeyEvent.VK_SLASH -> 53
        KeyEvent.VK_CAPS_LOCK -> 58
        KeyEvent.VK_F1 -> 59; KeyEvent.VK_F2 -> 60; KeyEvent.VK_F3 -> 61; KeyEvent.VK_F4 -> 62; KeyEvent.VK_F5 -> 63
        KeyEvent.VK_F6 -> 64; KeyEvent.VK_F7 -> 65; KeyEvent.VK_F8 -> 66; KeyEvent.VK_F9 -> 67; KeyEvent.VK_F10 -> 68
        KeyEvent.VK_F11 -> 87; KeyEvent.VK_F12 -> 88
        KeyEvent.VK_HOME -> 199; KeyEvent.VK_UP -> 200; KeyEvent.VK_PAGE_UP -> 201
        KeyEvent.VK_LEFT -> 203; KeyEvent.VK_RIGHT -> 205; KeyEvent.VK_END -> 207
        KeyEvent.VK_DOWN -> 208; KeyEvent.VK_PAGE_DOWN -> 209; KeyEvent.VK_INSERT -> 210; KeyEvent.VK_DELETE -> 211
        KeyEvent.VK_NUM_LOCK -> 69; KeyEvent.VK_SCROLL_LOCK -> 70
        KeyEvent.VK_ALT -> 56
        KeyEvent.VK_SPACE -> 57
        else -> 0
    }
}
