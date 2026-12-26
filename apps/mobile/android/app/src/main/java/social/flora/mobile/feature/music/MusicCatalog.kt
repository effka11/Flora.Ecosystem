package social.flora.mobile.feature.music

import androidx.compose.ui.graphics.Color
import social.flora.design.parseFloraColorHex

/** One genre of the RN `MUSIC_GENRES` catalog (`lib/music/music_catalog.ts`). */
data class MusicGenreOption(val id: String, val title: String)

/** One subgenre of the static taxonomy (`flora_music/src/domain/genre_catalog.rs`). */
data class MusicSubgenreOption(val id: String, val title: String)

/**
 * Static music taxonomy and cover palette shared by fixtures, the hub carousel
 * and UI labels. Mirrors RN `MUSIC_GENRES`, `MUSIC_DEFAULT_COVERS`,
 * `MUSIC_TRACK_KINDS` and the server genre catalog order.
 */
object MusicCatalog {
    const val DEFAULT_COVER_ID: String = "forest"
    const val DEFAULT_TRACK_KIND_ID: String = "song"

    val genres: List<MusicGenreOption> = listOf(
        MusicGenreOption("pop", "Поп"),
        MusicGenreOption("hiphop", "Хип-хоп"),
        MusicGenreOption("electronics", "Электроника"),
        MusicGenreOption("rock", "Рок"),
        MusicGenreOption("instrumental", "Инструментальная"),
        MusicGenreOption("jazz", "Джаз"),
        MusicGenreOption("folk", "Фолк"),
        MusicGenreOption("rnb", "R&B"),
    )

    /** RN `FLORA_DEFAULT_COVERS` (id -> hex). */
    val covers: List<Pair<String, String>> = listOf(
        "wine" to "#5a3540",
        "ember" to "#5c423c",
        "clay" to "#7a5c45",
        "ochre" to "#655c38",
        "forest" to "#303132",
        "slate" to "#3d4a5c",
        "dusk" to "#4a3d5a",
        "ink" to "#1a1a22",
    )

    /** RN `MUSIC_TRACK_KINDS` labels (id -> label). */
    val trackKinds: List<Pair<String, String>> = listOf(
        "song" to "Нота",
        "podcast" to "Наушники",
        "mic" to "Микрофон",
        "mixer" to "Микшер",
        "idea" to "Лампочка",
        "live" to "Лайв",
        "demo" to "Демо",
        "art" to "Арт",
    )

    val subgenres: Map<String, List<MusicSubgenreOption>> = mapOf(
        "pop" to listOf(
            MusicSubgenreOption("pop-indie", "Инди-поп"),
            MusicSubgenreOption("pop-synth", "Синти-поп"),
            MusicSubgenreOption("pop-dream", "Дрим-поп"),
            MusicSubgenreOption("pop-art", "Арт-поп"),
            MusicSubgenreOption("pop-dance", "Данс-поп"),
            MusicSubgenreOption("pop-baroque", "Барокко-поп"),
            MusicSubgenreOption("pop-sophisti", "Софисти-поп"),
            MusicSubgenreOption("pop-rock", "Поп-рок"),
        ),
        "hiphop" to listOf(
            MusicSubgenreOption("hiphop-boom-bap", "Бум-бэп"),
            MusicSubgenreOption("hiphop-trap", "Трэп"),
            MusicSubgenreOption("hiphop-jazz-rap", "Джаз-рэп"),
            MusicSubgenreOption("hiphop-lofi", "Лоуфай хип-хоп"),
            MusicSubgenreOption("hiphop-abstract", "Абстрактный хип-хоп"),
            MusicSubgenreOption("hiphop-grime", "Грайм"),
            MusicSubgenreOption("hiphop-drill", "Дрилл"),
            MusicSubgenreOption("hiphop-underground", "Андерграунд"),
        ),
        "electronics" to listOf(
            MusicSubgenreOption("electronics-house", "Хаус"),
            MusicSubgenreOption("electronics-techno", "Техно"),
            MusicSubgenreOption("electronics-ambient", "Эмбиент"),
            MusicSubgenreOption("electronics-idm", "IDM"),
            MusicSubgenreOption("electronics-downtempo", "Даунтемпо"),
            MusicSubgenreOption("electronics-breakbeat", "Брейкбит"),
            MusicSubgenreOption("electronics-dnb", "Драм-н-бейс"),
            MusicSubgenreOption("electronics-trance", "Транс"),
        ),
        "rock" to listOf(
            MusicSubgenreOption("rock-indie", "Инди-рок"),
            MusicSubgenreOption("rock-alt", "Альтернативный рок"),
            MusicSubgenreOption("rock-synth", "Синт рок"),
            MusicSubgenreOption("rock-post-punk", "Пост-панк"),
            MusicSubgenreOption("rock-hard", "Хард-рок"),
            MusicSubgenreOption("rock-shoegaze", "Шугейз"),
            MusicSubgenreOption("rock-metal", "Метал"),
            MusicSubgenreOption("rock-punk", "Панк-рок"),
            MusicSubgenreOption("rock-folk", "Фолк-рок"),
        ),
        "rnb" to listOf(
            MusicSubgenreOption("rnb-neosoul", "Неосоул"),
            MusicSubgenreOption("rnb-alt", "Альтернативный R&B"),
            MusicSubgenreOption("rnb-contemporary", "Современный R&B"),
            MusicSubgenreOption("rnb-classic-soul", "Классический соул"),
            MusicSubgenreOption("rnb-funk", "Фанк"),
            MusicSubgenreOption("rnb-new-jack", "Нью-джек-свинг"),
            MusicSubgenreOption("rnb-crank", "Кранк"),
            MusicSubgenreOption("rnb-dream-soul", "Дрим-соул"),
        ),
        "jazz" to listOf(
            MusicSubgenreOption("jazz-bebop", "Бибоп"),
            MusicSubgenreOption("jazz-cool", "Кул-джаз"),
            MusicSubgenreOption("jazz-fusion", "Фьюжн"),
            MusicSubgenreOption("jazz-smooth", "Смус-джаз"),
            MusicSubgenreOption("jazz-modal", "Модальный джаз"),
            MusicSubgenreOption("jazz-latin", "Латин-джаз"),
            MusicSubgenreOption("jazz-funk", "Джаз-фанк"),
            MusicSubgenreOption("jazz-nu", "Ню-джаз"),
        ),
        "folk" to listOf(
            MusicSubgenreOption("folk-indie", "Инди-фолк"),
            MusicSubgenreOption("folk-neo", "Неофолк"),
            MusicSubgenreOption("folk-acoustic", "Акустический фолк"),
            MusicSubgenreOption("folk-country", "Кантри"),
            MusicSubgenreOption("folk-americana", "Американа"),
            MusicSubgenreOption("folk-ethno", "Этно"),
            MusicSubgenreOption("folk-celtic", "Кельтский фолк"),
            MusicSubgenreOption("folk-dark", "Дарк-фолк"),
        ),
        "instrumental" to listOf(
            MusicSubgenreOption("instrumental-neoclassical", "Неоклассика"),
            MusicSubgenreOption("instrumental-soundtrack", "Саундтрек"),
            MusicSubgenreOption("instrumental-post-rock", "Пост-рок"),
            MusicSubgenreOption("instrumental-ambient", "Эмбиент"),
            MusicSubgenreOption("instrumental-minimal", "Минимализм"),
            MusicSubgenreOption("instrumental-new-age", "Нью-эйдж"),
            MusicSubgenreOption("instrumental-hiphop", "Инструментальный хип-хоп"),
            MusicSubgenreOption("instrumental-acoustic-guitar", "Акустическая гитара"),
        ),
    )

    fun genre(id: String?): MusicGenreOption? =
        genres.firstOrNull { it.id.equals(id?.trim(), ignoreCase = true) }

    fun subgenre(genreId: String?, subgenreId: String?): MusicSubgenreOption? {
        val list = subgenres[genre(genreId)?.id] ?: return null
        return list.firstOrNull { it.id.equals(subgenreId?.trim(), ignoreCase = true) }
    }

    fun normalizeCoverColorId(raw: String?): String =
        covers.firstOrNull { it.first == raw }?.first ?: DEFAULT_COVER_ID

    fun coverColor(raw: String?): Color {
        val id = normalizeCoverColorId(raw)
        val hex = covers.first { it.first == id }.second
        return parseFloraColorHex(hex)
    }

    fun parseTrackKindId(raw: String?): String =
        if (trackKinds.any { it.first == raw }) raw!! else DEFAULT_TRACK_KIND_ID
}
