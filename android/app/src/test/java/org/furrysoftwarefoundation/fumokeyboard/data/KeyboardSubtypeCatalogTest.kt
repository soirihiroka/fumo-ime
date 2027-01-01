package org.furrysoftwarefoundation.fumokeyboard.data

import java.io.File
import java.security.MessageDigest
import java.util.Locale
import javax.xml.parsers.DocumentBuilderFactory
import org.junit.Assert.*
import org.junit.Test
import org.w3c.dom.Element

/** The OS picker and native picker must expose exactly the same saved IDs. */
class KeyboardSubtypeCatalogTest {
    @Test fun languageSearchAcceptsTheUiLanguageIndependentlyOfTypingLanguages() {
        assertEquals(listOf("ja_JP"), EnabledKeyboard.languagesMatching("japonais", Locale.FRENCH).map { it.locale })
        assertTrue(EnabledKeyboard.languagesMatching("フランス", Locale.JAPANESE).any { it.locale == "fr_FR" })
        assertTrue(EnabledKeyboard.languagesMatching("日本語", Locale.FRENCH).any { it.locale == "ja_JP" })
    }
    @Test fun regionalProfilesCanBeFoundAndRestoredIndependently() {
        for ((query, id) in listOf(
            "British" to "en_GB:qwerty", "en-CA" to "en_CA:qwerty",
            "French Switzerland" to "fr_CH:qwertz", "Dutch Belgium" to "nl_BE:azerty",
            "Arabic Morocco" to "ar_MA:qwerty", "Spanish Argentina" to "es_AR:qwerty"
        )) {
            assertTrue(query, EnabledKeyboard.languagesMatching(query, Locale.ENGLISH).any { it.id == id })
            assertEquals(id, EnabledKeyboard.decode(id).single().id)
        }
    }

    @Test fun everyAlphabeticLocaleHasOneSpellCheckerSubtype() {
        val expected = EnabledKeyboard.available.filter {
            it.language == org.furrysoftwarefoundation.fumokeyboard.core.InputLanguage.LATIN
        }.map { it.locale }.distinct()
        val declared = elements(File(resources, "xml/spellchecker.xml"), "subtype")
        assertEquals(expected, declared.map { it.android("subtypeLocale") })
    }

    private val namespace="http://schemas.android.com/apk/res/android"
    private val resources:File get()=listOf(File("src/main/res"),File("app/src/main/res"),File("android/app/src/main/res"))
        .first {File(it,"xml/method.xml").isFile}
    private fun elements(file:File,name:String):List<Element> {
        val factory=DocumentBuilderFactory.newInstance().apply {isNamespaceAware=true;setFeature("http://apache.org/xml/features/disallow-doctype-decl",true)}
        val nodes=factory.newDocumentBuilder().parse(file).getElementsByTagName(name)
        return (0 until nodes.length).map {nodes.item(it) as Element}
    }
    private fun Element.android(name:String)=getAttributeNS(namespace,name)
    private val legacy=mapOf("en_US:qwerty" to 1001,"ja_JP:qwerty" to 1002,"en_US:dvorak" to 1003,"zh_CN:qwerty" to 1004,"ja_JP:gojuon" to 1005)
    private fun stableId(profile:String):Int=legacy[profile]?:run {
        val bytes=MessageDigest.getInstance("SHA-256").digest(("fumo.keyboard.subtype.v1/"+profile).toByteArray(Charsets.UTF_8))
        val prefix=((bytes[0].toInt() and 255) shl 24) or ((bytes[1].toInt() and 255) shl 16) or
            ((bytes[2].toInt() and 255) shl 8) or (bytes[3].toInt() and 255)
        0x20000000 or (prefix and 0x1fffffff)
    }

    @Test fun manifestExactlyCoversEverySupportedProfileWithStableUniqueIdsAndNativeLabels() {
        val catalog=EnabledKeyboard.available.associateBy {it.id}
        val subtypes=elements(File(resources,"xml/method.xml"),"subtype")
        val declared=subtypes.associateBy {node->node.android("imeSubtypeExtraValue").split(',')
            .single {it.startsWith("ProfileId=")}.removePrefix("ProfileId=")}
        assertEquals("No missing or obsolete OS picker profiles",catalog.keys,declared.keys)
        assertEquals(catalog.size,subtypes.size)
        assertEquals(subtypes.size,subtypes.map {it.android("subtypeId")}.toSet().size)
        val strings=resources.resolve("values").listFiles().orEmpty().filter {it.extension=="xml"}
            .flatMap {elements(it,"string")}.associate {it.getAttribute("name") to it.textContent}
        for((id,node) in declared) {
            val profile=catalog.getValue(id)
            assertEquals(id,stableId(id),node.android("subtypeId").toInt())
            assertEquals(profile.locale,node.android("imeSubtypeLocale"))
            assertEquals("keyboard",node.android("imeSubtypeMode"))
            assertTrue(node.android("shortLabel").isNotBlank())
            val expected=Locale.forLanguageTag(profile.locale.replace('_','-'))
            val tag=Locale.forLanguageTag(node.android("languageTag"))
            assertEquals(expected.language,tag.language);assertEquals(expected.country,tag.country)
            if(profile.locale in setOf("zh_TW","zh_HK"))assertEquals("Hant",tag.script)
            val description=strings[node.android("label").removePrefix("@string/")]
            val layout=strings[node.android("layoutLabel").removePrefix("@string/")]
            assertTrue("Native label for $id",!description.isNullOrBlank())
            assertTrue("Layout description for $id",!layout.isNullOrBlank())
            if(id !in legacy)assertEquals("Layout agrees with native catalog for $id",profile.layoutName,layout)
            assertEquals(profile.layout,node.android("imeSubtypeExtraValue").split(',').single {it.startsWith("KeyboardLayoutSet=")}.substringAfter('='))
            assertEquals(node.android("isAsciiCapable")=="true",node.android("imeSubtypeExtraValue").split(',').contains("AsciiCapable"))
        }
    }

    @Test fun existingFiveSubtypesKeepEveryIdentityAndPresentationAttribute() {
        val nodes=elements(File(resources,"xml/method.xml"),"subtype").associateBy {it.android("subtypeId").toInt()}
        for((id,number) in legacy) {
            val locale=id.substringBefore(':');val layout=id.substringAfter(':')
            val node=nodes.getValue(number)
            assertEquals(locale,node.android("imeSubtypeLocale"))
            assertEquals(locale.replace('_','-'),node.android("languageTag"))
            assertEquals("keyboard",node.android("imeSubtypeMode"))
            val ascii=number!=1005
            assertEquals(ascii.toString(),node.android("isAsciiCapable"))
            assertEquals("ProfileId=$id,KeyboardLayoutSet=$layout"+if(ascii)",AsciiCapable"else"",node.android("imeSubtypeExtraValue"))
            assertEquals(when(number){1001,1003->"US";1004->"拼";else->"あ"},node.android("shortLabel"))
            assertEquals(when(number){1001,1002->"@string/layout_qwerty";1003->"@string/layout_dvorak";1004->"@string/layout_pinyin";else->"@string/layout_gojuon"},node.android("layoutLabel"))
            assertEquals(when(number){1001->"@string/subtype_en_qwerty";1002->"@string/subtype_ja_qwerty";1003->"@string/subtype_en_dvorak";1004->"@string/subtype_zh_qwerty";else->"@string/subtype_ja_gojuon"},node.android("label"))
        }
    }
}
