package me.sorihiko.dango.desktop

import me.sorihiko.dango.gfx.CjkStyle
import me.sorihiko.dango.platform.Keys
import java.awt.Color
import java.awt.event.ActionEvent
import java.awt.event.InputMethodEvent
import java.awt.event.KeyEvent
import java.text.AttributedCharacterIterator
import javax.swing.AbstractAction
import javax.swing.JTextField
import javax.swing.KeyStroke
import javax.swing.event.DocumentEvent
import javax.swing.event.DocumentListener
import javax.swing.text.AbstractDocument
import javax.swing.text.AttributeSet
import javax.swing.text.DocumentFilter

/** Swing owns the editable search text, caret and Windows IME composition. */
internal class DesktopSearchField(
    private val changed: (String) -> Unit,
    private val submit: () -> Unit,
    private val cancel: () -> Unit,
) : JTextField() {
    private var loading = false
    private var updatingComposition = false
    private var composing = false

    init {
        isVisible = false
        isOpaque = false
        border = null
        foreground = Color(242, 247, 255)
        caretColor = foreground
        selectionColor = Color(78, 96, 160)
        selectedTextColor = Color.WHITE
        focusTraversalKeysEnabled = false
        enableInputMethods(true)
        updateFont(12f)

        (document as AbstractDocument).documentFilter = object : DocumentFilter() {
            override fun insertString(fb: FilterBypass, offset: Int, text: String, attrs: AttributeSet?) {
                replace(fb, offset, 0, text, attrs)
            }

            override fun replace(fb: FilterBypass, offset: Int, length: Int, text: String?, attrs: AttributeSet?) {
                if (text == null || updatingComposition || composing) {
                    super.replace(fb, offset, length, text, attrs)
                    return
                }
                val available = (MAX_QUERY_LENGTH - (fb.document.length - length)).coerceAtLeast(0)
                super.replace(fb, offset, length, clean(text).take(available), attrs)
            }
        }
        document.addDocumentListener(object : DocumentListener {
            override fun insertUpdate(e: DocumentEvent) = publish()
            override fun removeUpdate(e: DocumentEvent) = publish()
            override fun changedUpdate(e: DocumentEvent) = publish()
        })
        addActionListener {
            if (composing) {
                inputContext?.endComposition()
            } else {
                publish()
                submit()
            }
        }
        inputMap.put(KeyStroke.getKeyStroke(KeyEvent.VK_ESCAPE, 0), "close-search")
        actionMap.put("close-search", object : AbstractAction() {
            override fun actionPerformed(e: ActionEvent) {
                if (composing) inputContext?.endComposition() else cancel()
            }
        })
    }

    fun load(query: String) {
        loading = true
        try {
            inputContext?.endComposition()
            composing = false
            text = query
            caretPosition = document.length
        } finally {
            loading = false
        }
    }

    fun updateFont(size: Float) {
        if (font.size2D != size || font.family == "Dialog") font = Fonts.cjk(CjkStyle.PLAIN, size)
    }

    override fun processInputMethodEvent(e: InputMethodEvent) {
        updatingComposition = true
        try {
            super.processInputMethodEvent(e)
        } finally {
            updatingComposition = false
        }
        if (e.id == InputMethodEvent.INPUT_METHOD_TEXT_CHANGED) {
            val input = e.text
            composing = input != null && input.endIndex - input.beginIndex > e.committedCharacterCount
            publish()
        }
    }

    private fun publish() {
        if (loading || updatingComposition) return
        val committed = if (!composing) text else {
            val input = inputMethodRequests
            val range = input.getCommittedText(0, input.committedTextLength, null)
            buildString {
                var ch = range.first()
                while (ch != AttributedCharacterIterator.DONE) {
                    append(ch)
                    ch = range.next()
                }
            }
        }
        changed(clean(committed).take(MAX_QUERY_LENGTH))
    }

    private fun clean(value: String): String = value.map { if (it == '\r' || it == '\n') ' ' else it }
        .filter(Keys::isAllowedChar).joinToString("")

    private companion object {
        const val MAX_QUERY_LENGTH = 80
    }
}
