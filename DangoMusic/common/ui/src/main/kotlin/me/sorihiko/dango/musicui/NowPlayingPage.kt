package me.sorihiko.dango.musicui

import me.sorihiko.dango.i18n.I18n
import me.sorihiko.dango.music.CoverCache
import me.sorihiko.dango.music.MusicPlayer
import me.sorihiko.dango.ui.GlassStyle
import me.sorihiko.dango.ui.LayoutBounds
import me.sorihiko.dango.ui.ShapeStyle
import me.sorihiko.dango.ui.Theme

/** The desktop player's focused view of the current track. */
internal class NowPlayingPage(
    private val ui: Ui,
    private val lyricsEnabled: () -> Boolean,
    private val setLyricsEnabled: (Boolean) -> Unit,
    private val back: () -> Unit,
) {
    fun draw(area: LayoutBounds, glass: GlassStyle): LayoutBounds {
        val center = area.x + area.width / 2f
        val card = LayoutBounds(center - 141f, area.y + 7f, 282f, 208f)
        ui.ctx.drawGlass(card, glass.copy(radius = 22f))

        val backButton = LayoutBounds(card.x + 9f, card.y + 8f, 30f, 30f)
        if (ui.hover(backButton)) ui.card(backButton, Theme.CARD_HOVER, 15f)
        Theme.drawChevron(ui.ctx, backButton.x + 15f, backButton.y + 15f, 11f, 180f, Theme.TEXT_PRIMARY)
        ui.hits += backButton to back

        val track = MusicPlayer.shownTrack
        val label = track?.name?.takeIf { it.isNotBlank() } ?: I18n.text("Not playing")
        val title = ui.trim(label, card.width - 82f, 20f, Theme.FONT_DISPLAY)
        val titleWidth = ui.width(title, 20f, Theme.FONT_DISPLAY)
        ui.text(title, center - titleWidth / 2f, card.y + 22f, 20f, Theme.TEXT_PRIMARY, Theme.FONT_DISPLAY)

        val row = LayoutBounds(center - 76f, card.y + 49f, 152f, 32f)
        val active = lyricsEnabled()
        ui.card(row, if (ui.hover(row)) Theme.CARD_HOVER else Theme.CARD, 16f)
        ui.text(I18n.text("Desktop lyrics"), row.x + 12f, row.y + 10f, 12f, Theme.TEXT_PRIMARY, Theme.FONT_MEDIUM)
        val switch = LayoutBounds(row.right - 46f, row.y + 7f, 34f, 18f)
        val toggle = { setLyricsEnabled(!lyricsEnabled()) }
        ui.toggleSwitch(switch, active, row, key = this, action = toggle)
        ui.hits += row to toggle

        val cover = LayoutBounds(center - 55f, card.y + 91f, 110f, 110f)
        ui.drawCover(cover, track?.let { CoverCache.trackRoundedLarge(it, 0.10f) }, 12f)
        ui.ctx.drawShape(cover, ShapeStyle(radius = 10f, borderWidth = 1f, borderColor = Theme.HAIRLINE))
        return card
    }
}
