"""Declare every supported keyboard in Android's system picker.

Legacy subtype attributes/IDs are preserved verbatim. New explicit IDs are stable
SHA-256-derived positive values, never array indices; a collision is an error.
Run from anywhere. No Gradle, model download or native compilation is needed.
"""

from pathlib import Path
import hashlib
import json
import re
import xml.etree.ElementTree as ET
from xml.sax.saxutils import quoteattr

ROOT = Path(__file__).resolve().parents[1]
CAT = (
    ROOT
    / "android/app/src/main/java/org/furrysoftwarefoundation/fumokeyboard/data/EnabledKeyboard.kt"
)
XML = ROOT / "android/app/src/main/res/xml/method.xml"
STRINGS = ROOT / "android/app/src/main/res/values/keyboard_subtypes.xml"
NS = "http://schemas.android.com/apk/res/android"
ET.register_namespace("android", NS)


def a(name):
    return "{" + NS + "}" + name


LEGACY = {
    "en_US:qwerty": 1001,
    "ja_JP:qwerty": 1002,
    "en_US:dvorak": 1003,
    "zh_CN:qwerty": 1004,
    "ja_JP:gojuon": 1005,
}
NATIVE = {
    "en_GB": "English (UK)",
    "en_AU": "English (Australia)",
    "en_CA": "English (Canada)",
    "en_IN": "English (India)",
    "en_KE": "English (Kenya)",
    "en_NG": "English (Nigeria)",
    "en_PH": "English (Philippines)",
    "en_ZA": "English (South Africa)",
    "es_AR": "Español (Argentina)",
    "es_US": "Español (Estados Unidos)",
    "fr_BE": "Français (Belgique)",
    "fr_CA": "Français (Canada)",
    "fr_CH": "Français (Suisse)",
    "de_CH": "Deutsch (Schweiz)",
    "it_CH": "Italiano (Svizzera)",
    "nl_BE": "Nederlands (België)",
    "ro_MD": "Română (Republica Moldova)",
    "ar_EG": "العربية (مصر)",
    "ar_MA": "العربية (المغرب)",
    "he_IL": "עברית",
    "ar_SA": "العربية",
    "hi_IN": "हिन्दी",
    "ko_KR": "한국어",
    "en_US": "English (US)",
    "es_ES": "Español (España)",
    "es_MX": "Español (México)",
    "fr_FR": "Français",
    "de_DE": "Deutsch",
    "it_IT": "Italiano",
    "pt_BR": "Português (Brasil)",
    "ru_RU": "Русский",
    "cs_CZ": "Čeština",
    "da_DK": "Dansk",
    "el_GR": "Ελληνικά",
    "fi_FI": "Suomi",
    "hr_HR": "Hrvatski",
    "lt_LT": "Lietuvių",
    "lv_LV": "Latviešu",
    "nb_NO": "Norsk bokmål",
    "nl_NL": "Nederlands",
    "pl_PL": "Polski",
    "pt_PT": "Português (Portugal)",
    "ro_RO": "Română",
    "sl_SI": "Slovenščina",
    "sr_RS": "Српски",
    "sv_SE": "Svenska",
    "tr_TR": "Türkçe",
    "ja_JP": "日本語",
    "zh_CN": "中文（简体）",
    "zh_TW": "中文（繁體・臺灣）",
    "zh_HK": "中文（繁體・香港）",
}
LAYOUT = {
    "dubeolsik": "두벌식 · Dubeolsik",
    "dvorak": "DVORAK",
    "azerty": "AZERTY",
    "qwertz": "QWERTZ",
    "gojuon": "五十音",
    "kana12": "12キー（フリック・トグル）",
    "godan": "Godan（五段）",
    "kana_jis": "JISかな",
    "zhuyin": "注音 · 標準",
    "zhuyin9": "注音 · 九鍵",
    "cangjie": "倉頡",
    "quick": "速成",
    "q9": "九方 Q9",
    "wubi": "五笔",
    "shuangpin": "双拼 · 小鹤",
}


def label(locale, scheme):
    if scheme == "qwerty" and locale.startswith("ar_"):
        return "العربية"
    if scheme == "qwerty" and locale in {"he_IL", "hi_IN"}:
        return {"he_IL": "עברית", "hi_IN": "देवनागरी · InScript"}[locale]
    if scheme == "qwerty":
        return (
            "ローマ字 · QWERTY"
            if locale == "ja_JP"
            else "拼音 · QWERTY"
            if locale.startswith("zh_")
            else "Ελληνικό"
            if locale.startswith("el_")
            else "QWERTY"
        )
    if scheme == "cyrillic":
        return "ЉЊЕРТЗ" if locale.startswith("sr_") else "ЙЦУКЕН"
    if scheme == "pinyin9":
        return "拼音 · 九键" if locale == "zh_CN" else "拼音 · 九鍵"
    if scheme == "stroke":
        return "笔画" if locale == "zh_CN" else "筆畫"
    return LAYOUT[scheme]


def stable_id(profile):
    return LEGACY.get(
        profile,
        0x20000000
        | (
            int.from_bytes(
                hashlib.sha256(
                    ("fumo.keyboard.subtype.v1/" + profile).encode()
                ).digest()[:4],
                "big",
            )
            & 0x1FFFFFFF
        ),
    )


def main():
    profiles = list(
        dict.fromkeys(
            re.findall(
                r'EnabledKeyboard\(\s*"([^"]+)"\s*,\s*"([^"]+)"\s*\)', CAT.read_text()
            )
        )
    )
    ids = {f"{loc}:{scheme}": stable_id(f"{loc}:{scheme}") for loc, scheme in profiles}
    assert len(set(ids.values())) == len(ids)
    tree = ET.parse(XML)
    root = tree.getroot()
    old = {}
    for node in list(root):
        extra = node.get(a("imeSubtypeExtraValue"), "")
        p = next(
            (
                x.removeprefix("ProfileId=")
                for x in extra.split(",")
                if x.startswith("ProfileId=")
            ),
            None,
        )
        if p in LEGACY:
            assert int(node.get(a("subtypeId"))) == LEGACY[p]
            old[p] = node
        root.remove(node)
    assert set(old) == set(LEGACY)
    for profile in LEGACY:
        root.append(old[profile])
    resources = ET.Element("resources")
    resources.append(
        ET.Comment(
            " Generated by utils/generate_android_subtypes.py. Explicit subtype IDs are profile-derived and stable. "
        )
    )
    for locale, scheme in profiles:
        profile = f"{locale}:{scheme}"
        if profile in LEGACY:
            continue
        key = (locale + "_" + scheme).lower().replace("-", "_")
        layout_name = label(locale, scheme)
        name = ET.SubElement(
            resources,
            "string",
            {"name": "subtype_profile_" + key, "translatable": "false"},
        )
        name.text = NATIVE[locale] + "\\n" + layout_name
        layout = ET.SubElement(
            resources,
            "string",
            {"name": "layout_profile_" + key, "translatable": "false"},
        )
        layout.text = layout_name
        roman = scheme in {
            "qwerty",
            "dvorak",
            "azerty",
            "qwertz",
            "shuangpin",
            "wubi",
        } and not locale.startswith(("ru_", "sr_", "el_", "he_", "ar_", "hi_"))
        tag = locale.replace("_", "-")
        if locale.startswith("zh_"):
            tag = (
                "zh-"
                + ("Hans" if locale == "zh_CN" else "Hant")
                + "-"
                + locale.split("_")[1]
            )
        if locale == "sr_RS":
            tag = "sr-Cyrl-RS"
        short = (
            "한"
            if locale == "ko_KR"
            else "あ"
            if locale == "ja_JP"
            else {
                "zhuyin": "注",
                "zhuyin9": "注",
                "cangjie": "倉",
                "quick": "速",
                "q9": "九",
                "stroke": "筆",
                "wubi": "五",
            }.get(scheme, "拼")
            if locale.startswith("zh_")
            else locale.split("_")[1]
        )
        attrs = {
            "subtypeId": str(ids[profile]),
            "shortLabel": short,
            "layoutLabel": "@string/layout_profile_" + key,
            "imeSubtypeLocale": locale,
            "languageTag": tag,
            "imeSubtypeMode": "keyboard",
            "isAsciiCapable": str(roman).lower(),
            "imeSubtypeExtraValue": f"ProfileId={profile},KeyboardLayoutSet={scheme}"
            + (",AsciiCapable" if roman else ""),
            "label": "@string/subtype_profile_" + key,
        }
        ET.SubElement(root, "subtype", {a(k): v for k, v in attrs.items()})
    lines = [
        '<?xml version="1.0" encoding="utf-8"?>',
        "<input-method xmlns:android=" + quoteattr(NS),
    ]
    for index, (key, value) in enumerate(root.attrib.items()):
        lines.append(
            "    android:"
            + key.split("}", 1)[1]
            + "="
            + quoteattr(value)
            + (">" if index == len(root.attrib) - 1 else "")
        )
    lines.append(
        "    <!-- Generated catalog additions use stable profile-derived IDs; the first five legacy subtypes retain their original attributes. -->"
    )
    for node in root:
        lines.append("    <subtype")
        for index, (key, value) in enumerate(node.attrib.items()):
            lines.append(
                "        android:"
                + key.split("}", 1)[1]
                + "="
                + quoteattr(value)
                + (" />" if index == len(node.attrib) - 1 else "")
            )
    lines.append("</input-method>")
    XML.write_text("\n".join(lines) + "\n")
    # All alphabetic keyboards have a spelling pack. Multiple layouts of
    # the same locale share a single spell checker and personal vocabulary.
    spell = ET.Element("spell-checker", {a("label"): "@string/spellchecker_name"})
    for locale in dict.fromkeys(loc for loc, _ in profiles):
        if locale.startswith(("zh_", "ja_", "ko_")):
            continue
        key = "spelling_" + locale.lower()
        ET.SubElement(
            resources, "string", {"name": key, "translatable": "false"}
        ).text = NATIVE[locale]
        ET.SubElement(
            spell, "subtype", {a("label"): "@string/" + key, a("subtypeLocale"): locale}
        )
    ET.indent(spell, space="    ")
    XML.with_name("spellchecker.xml").write_text(
        '<?xml version="1.0" encoding="utf-8"?>\n'
        + ET.tostring(spell, encoding="unicode")
        + "\n"
    )
    ET.indent(resources, space="    ")
    STRINGS.write_text(
        '<?xml version="1.0" encoding="utf-8"?>\n'
        + ET.tostring(resources, encoding="unicode")
        + "\n"
    )
    print(
        "Declared",
        len(ids),
        "profiles; preserved",
        len(LEGACY),
        "legacy subtype IDs/attributes; new stable IDs",
        len(ids) - len(LEGACY),
    )
    print("Native locales", len({locale for locale, scheme in profiles}))
    print("ID map", json.dumps(ids, ensure_ascii=False, sort_keys=True))


if __name__ == "__main__":
    main()
