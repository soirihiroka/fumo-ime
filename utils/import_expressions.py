# /// script
# requires-python = ">=3.11"
# dependencies = ["pypinyin==0.55.0", "pykakasi==2.3.0"]
# ///
"""Regenerate embedded expression catalogs: uv run utils/import_expressions.py.

CLDR keyword mappings are upstream data; face mood labels are locally curated
heuristics, supplemented by the original Adao aliases and numbered source IDs.
"""

import html
import json
import re
import urllib.request
from pathlib import Path
from pypinyin import lazy_pinyin
from pykakasi import kakasi

root = Path(__file__).resolve().parents[1]
data = root / "ime-engine/data/expressions"
data.mkdir(parents=True, exist_ok=True)
kks = kakasi()


def fetch(url):
    return urllib.request.urlopen(url).read().decode("utf-8", errors="replace")


def aliases(terms, locale):
    out = []
    for term in terms:
        out.append(term.lower())
        if locale == "zh":
            out.append("".join(lazy_pinyin(term)).lower())
        if locale == "ja":
            converted = kks.convert(term)
            out.extend(
                [
                    "".join(v["hepburn"] for v in converted).lower(),
                    "".join(v["hira"] for v in converted),
                ]
            )
    return list(
        dict.fromkeys(x.replace("\t", " ").replace("\n", " ") for x in out if x)
    )


entries = {}
for locale in ["en", "ja", "zh", "zh-Hant", "he", "ar", "hi"]:
    url = f"https://raw.githubusercontent.com/unicode-org/cldr-json/48.0.0/cldr-json/cldr-annotations-full/annotations/{locale}/annotations.json"
    catalog = json.loads(fetch(url))["annotations"]["annotations"]
    for face, record in catalog.items():
        entry = entries.setdefault(face, {})
        terms = record.get("tts", []) + record.get("default", [])
        entry.setdefault(locale, []).extend(terms)
        entry.setdefault("aliases", []).extend(
            aliases(terms, "zh" if locale.startswith("zh") else locale)
        )


def write_catalog(name, entries):
    with (data / name).open("w", encoding="utf-8") as f:
        f.write(
            "# expression TAB JSON language-to-keywords dictionary; see README.md\n"
        )
        for face, mapping in entries.items():
            mapping = {
                lang: list(dict.fromkeys(terms)) for lang, terms in mapping.items()
            }
            f.write(
                face
                + "\t"
                + json.dumps(mapping, ensure_ascii=False, separators=(",", ":"))
                + "\n"
            )


write_catalog("emoji.catalog", entries)
# Curated multilingual mood aliases shared by both imported face catalogs.
moods = {
    "happy": [
        "happy",
        "smile",
        "joy",
        "うれしい",
        "嬉しい",
        "笑顔",
        "えがお",
        "わらう",
        "开心",
        "開心",
        "高兴",
        "微笑",
    ],
    "sad": [
        "sad",
        "cry",
        "crying",
        "悲しい",
        "かなしい",
        "泣く",
        "なく",
        "难过",
        "難過",
        "哭",
        "伤心",
    ],
    "angry": [
        "angry",
        "rage",
        "怒る",
        "おこる",
        "怒り",
        "いかり",
        "生气",
        "生氣",
        "愤怒",
    ],
    "surprised": [
        "surprised",
        "shock",
        "びっくり",
        "驚く",
        "おどろく",
        "惊讶",
        "驚訝",
        "震惊",
    ],
    "confused": ["confused", "confusion", "困る", "こまる", "困惑", "疑惑"],
    "shrug": [
        "shrug",
        "whatever",
        "肩をすくめる",
        "かたをすくめる",
        "耸肩",
        "聳肩",
        "无奈",
    ],
    "love": ["love", "heart", "好き", "すき", "愛", "あい", "爱", "愛", "喜欢", "喜歡"],
    "cat": ["cat", "猫", "ねこ", "猫咪"],
    "bear": ["bear", "熊", "くま"],
    "hello": ["hello", "wave", "こんにちは", "やあ", "你好", "招手"],
    "cute": ["cute", "かわいい", "可愛い", "可爱", "可愛"],
    "kaomoji": [
        "kaomoji",
        "emoticon",
        "face",
        "かおもじ",
        "顔文字",
        "颜文字",
        "顏文字",
        "yanwenzi",
    ],
    "disapproval": [
        "disapproval",
        "unamused",
        "不満",
        "ふまん",
        "不满",
        "不滿",
        "鄙视",
    ],
    "tableflip": [
        "tableflip",
        "table_flip",
        "ちゃぶ台返し",
        "ちゃぶだいがえし",
        "掀桌",
        "翻桌",
    ],
    "scary": ["scary", "afraid", "怖い", "こわい", "害怕", "恐惧"],
    "strong": ["strong", "muscle", "強い", "つよい", "加油", "肌肉"],
    "sleep": ["sleep", "sleepy", "眠い", "ねむい", "困", "睡觉"],
}


def mood_mapping(terms):
    mapping = {"en": [], "ja": [], "zh": [], "aliases": []}
    for term in terms:
        if term.isascii():
            mapping["en"].append(term)
        elif re.search("[ぁ-ゖァ-ヶ]", term):
            mapping["ja"].append(term)
        else:
            # Shared Han spellings are searchable in either language.
            mapping["ja"].append(term)
            mapping["zh"].append(term)
    for locale in ["ja", "zh"]:
        mapping["aliases"].extend(aliases(mapping[locale], locale))
    return mapping


mapped = {key: mood_mapping(terms) for key, terms in moods.items()}
faces = {}


def classify(face, desc=""):
    tags = []
    for key in moods:
        if key in desc.lower():
            tags.append(key)
    for chars, key in [
        ("ಥ╥泪哭", "sad"),
        ("益怒╬", "angry"),
        ("Дд惊", "surprised"),
        ("∀‿◡▽开心笑", "happy"),
        ("♥❤♡", "love"),
        ("ω猫", "cat"),
        ("ಠ¬", "disapproval"),
        ("ﾉノ招呼", "hello"),
        ("ᴥ熊", "bear"),
        ("┻掀", "tableflip"),
        ("ᕦᕙ", "strong"),
    ]:
        if any(c in face + desc for c in chars):
            tags.append(key)
    if "¯" in face:
        tags.insert(0, "shrug")
    return list(dict.fromkeys(tags)) or ["kaomoji"]


def add(face, tags, extra):
    if "\ufffd" in face:
        return
    terms = faces.setdefault(face, {})
    for tag in tags + ["kaomoji"]:
        for locale, words in mapped[tag].items():
            terms.setdefault(locale, []).extend(words)
    terms.setdefault("aliases", []).extend(extra)


raw = fetch("https://wikileaks.org/ciav7p1/cms/page_17760284.html")
raw = raw[raw.index("¢‿¢") :]
raw = raw[: raw.index("{◕ ◡ ◕}") + len("{◕ ◡ ◕}")]
for i, line in enumerate(re.split(r"<br\s*/?>", raw), 1):
    line = html.unescape(re.sub("<[^>]+>", "", line)).strip()
    parts = re.split(r"\s{2,}|\s+[←]| <(?:So|Huu)| <--| - no thx", line, maxsplit=1)
    face = parts[0].strip()
    desc = parts[1] if len(parts) > 1 else ""
    face = re.split(r' < "| O.RLY| WOOP', face)[0].strip()
    face = face.replace("ニガー?", "").strip()
    add(
        face,
        classify(face, desc),
        ["cia", "fbi", "japanese_faces", f"cia{i:03}", f"fbi{i:03}"],
    )
adao = json.loads(
    fetch(
        "https://raw.githubusercontent.com/SnowOnion/Adao-kaomoji-for-sogou-pinyin-input-method/7a8f05d24db9cbd69917131548b6de297591172d/yanwenzi-raw-for-sogou.json"
    )
)["hacfun"]
for i, (face, alias, _, desc) in enumerate(adao, 1):
    add(
        face,
        classify(face, desc),
        [alias, "adao", "a岛", "a島", f"adao{i:03}"] + aliases([desc], "zh"),
    )
write_catalog("kaomoji.catalog", faces)
(root / "ime-engine/licenses/Adao-MIT.txt").write_text(
    fetch(
        "https://raw.githubusercontent.com/SnowOnion/Adao-kaomoji-for-sogou-pinyin-input-method/7a8f05d24db9cbd69917131548b6de297591172d/LICENSE"
    )
)
(root / "ime-engine/licenses/Unicode-CLDR.txt").write_text(
    fetch("https://raw.githubusercontent.com/unicode-org/cldr-json/48.0.0/LICENSE")
)
print("emoji annotations", len(entries), "kaomoji", len(faces), "adao", len(adao))
