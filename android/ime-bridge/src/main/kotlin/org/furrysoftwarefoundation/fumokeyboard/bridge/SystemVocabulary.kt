package org.furrysoftwarefoundation.fumokeyboard.bridge

import android.content.Context
import android.provider.UserDictionary
import uniffi.ime_dictionary.UserWord
import java.util.Locale

/** Android supplies words; lookup, shortcuts and privacy remain in the portable engine. */
internal fun systemVocabulary(context: Context,localeTag: String): List<UserWord> {
    val locale=Locale.forLanguageTag(localeTag.replace('_','-'))
    val words=mutableListOf<UserWord>()
    try {
        context.contentResolver.query(
            UserDictionary.Words.CONTENT_URI,
            arrayOf(UserDictionary.Words.WORD,UserDictionary.Words.FREQUENCY,UserDictionary.Words.SHORTCUT),
            "${UserDictionary.Words.LOCALE} IS NULL OR ${UserDictionary.Words.LOCALE} IN (?, ?, ?)",
            arrayOf(locale.language,locale.toString(),locale.toLanguageTag()),null,
        )?.use { cursor ->
            while(cursor.moveToNext()) {
                val word=cursor.getString(0)?.takeIf { it.isNotBlank() } ?: continue
                words.add(UserWord(word, ((cursor.getLong(1)*160L)/250L).coerceIn(0L,255L).toUByte(),
                    cursor.getString(2)?.takeIf { it.isNotBlank() }))
            }
        }
    } catch (_: SecurityException) {
        // The provider is available only to enabled IMEs/spellcheckers.
    } catch (_: IllegalArgumentException) {
        // Some devices do not ship this optional provider.
    }
    return words
}
