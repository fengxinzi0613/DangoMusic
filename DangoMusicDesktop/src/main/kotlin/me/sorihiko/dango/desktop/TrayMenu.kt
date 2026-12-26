package me.sorihiko.dango.desktop

import java.awt.Color
import java.awt.Dimension
import java.awt.Frame
import java.awt.GraphicsEnvironment
import java.awt.GridLayout
import java.awt.Point
import java.awt.Toolkit
import java.awt.Window
import java.awt.event.KeyEvent
import java.awt.event.WindowAdapter
import java.awt.event.WindowEvent
import javax.swing.BorderFactory
import javax.swing.JButton
import javax.swing.JComponent
import javax.swing.JDialog
import javax.swing.JPanel
import javax.swing.KeyStroke
import javax.swing.SwingConstants

/** Swing paints the labels using the same CJK font as the main player. */
internal class TrayMenu(onShow: () -> Unit, onQuit: () -> Unit) : AutoCloseable {
    private val backgroundColor = Color(252, 251, 255)
    private val selectionColor = Color(230, 225, 242)
    private val openButton = menuButton("打开 DM", onShow)
    private val quitButton = menuButton("退出", onQuit)
    private val dialog = JDialog(null as Frame?).apply {
        isUndecorated = true
        type = Window.Type.UTILITY
        isAlwaysOnTop = true
        defaultCloseOperation = JDialog.HIDE_ON_CLOSE
        name = "Dango Tray Menu"
        contentPane = JPanel(GridLayout(2, 1)).apply {
            background = backgroundColor
            border = BorderFactory.createCompoundBorder(
                BorderFactory.createLineBorder(Color(207, 202, 219)),
                BorderFactory.createEmptyBorder(3, 3, 3, 3),
            )
            add(openButton)
            add(quitButton)
        }
        rootPane.registerKeyboardAction(
            { this@TrayMenu.hide() }, KeyStroke.getKeyStroke(KeyEvent.VK_ESCAPE, 0),
            JComponent.WHEN_IN_FOCUSED_WINDOW,
        )
        addWindowFocusListener(object : WindowAdapter() {
            override fun windowLostFocus(e: WindowEvent) = this@TrayMenu.hide()
        })
        pack()
    }

    fun showAt(anchor: Point) {
        val displays = GraphicsEnvironment.getLocalGraphicsEnvironment()
        val config = displays.screenDevices.firstOrNull { it.defaultConfiguration.bounds.contains(anchor) }
            ?.defaultConfiguration ?: displays.defaultScreenDevice.defaultConfiguration
        val bounds = config.bounds
        val insets = Toolkit.getDefaultToolkit().getScreenInsets(config)
        val left = bounds.x + insets.left
        val top = bounds.y + insets.top
        val right = bounds.x + bounds.width - insets.right
        val bottom = bounds.y + bounds.height - insets.bottom
        val x = anchor.x.coerceIn(left, maxOf(left, right - dialog.width))
        val y = (anchor.y - dialog.height - 2).coerceIn(top, maxOf(top, bottom - dialog.height))
        dialog.setLocation(x, y)
        dialog.isVisible = true
        dialog.toFront()
        openButton.requestFocusInWindow()
    }

    fun hide() {
        dialog.isVisible = false
    }

    override fun close() = dialog.dispose()

    private fun menuButton(label: String, action: () -> Unit) = JButton(label).apply {
        font = Fonts.cjkPlain.deriveFont(13f)
        foreground = Color(32, 30, 40)
        horizontalAlignment = SwingConstants.LEADING
        preferredSize = Dimension(124, 30)
        isRolloverEnabled = true
        isContentAreaFilled = false
        isOpaque = true
        background = backgroundColor
        border = BorderFactory.createEmptyBorder(0, 10, 0, 10)
        addChangeListener {
            background = if (model.isRollover || model.isPressed) selectionColor else backgroundColor
        }
        addActionListener {
            this@TrayMenu.hide()
            action()
        }
    }
}
