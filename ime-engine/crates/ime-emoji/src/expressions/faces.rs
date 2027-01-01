//! Offline text-face browser. Build the sections once from the same packed
//! aliases as suggestions. Short ASCII forms and gestures are FUMO additions.
use std::{collections::HashSet, sync::LazyLock};

pub struct FaceGroup {
    pub title: &'static str,
    pub entries: Vec<String>,
}

pub fn groups() -> &'static [FaceGroup] {
    static GROUPS: LazyLock<Vec<FaceGroup>> = LazyLock::new(|| {
        let mut result = Vec::new();
        let mut seen = HashSet::new();
        let mut group = |title, additions: &[&str], moods: &[&str]| {
            let entries = additions
                .iter()
                .map(|s| s.to_string())
                .chain(
                    moods
                        .iter()
                        .flat_map(|m| super::packed::KAOMOJI.exact(m, usize::MAX)),
                )
                .filter(|text| seen.insert(text.clone()))
                .collect();
            result.push(FaceGroup { title, entries });
        };
        group(
            "Classic",
            &[
                ":-)", ":)", "^_^", "(^^)", ";-)", ";)", "8-)", ":3", ":-D", ":D", "xD", "=D",
                ":-*", ":*", ":-P", ":P", ":-/", r":-\", ":-|", ":-X", ":-(", ":(", ":'(", "T_T",
                ">_<", "+_+", "*_*", "O_o", ":-O", ":o", ":0", "<3",
            ],
            &[],
        );
        group(
            "Smiling",
            &["(＾▽＾)", "(⌒‿⌒)", "(*^▽^*)", "(•‿•)"],
            &["happy", "cute"],
        );
        group(
            "Love",
            &[
                "(♡‿♡)",
                "♡(˘⌣˘ )",
                "(♥ω♥)",
                "(づ♡‿♡)づ",
                "ღ˘⌣˘ღ",
                "♥‿♥",
                "(〃♥ω♥〃)",
                "♡＾▽＾♡",
            ],
            &["love"],
        );
        group(
            "Hugging",
            &[
                "(づ｡◕‿‿◕｡)づ",
                "⊂(・▽・⊂)",
                "⊂(◉‿◉)つ",
                "(つ≧▽≦)つ",
                "⊂(•‿•)つ",
                "(づ￣ ³￣)づ",
                "⊂(￣▽￣)⊃",
                "(っ˘̩╭╮˘̩)っ",
                "(っ´▽｀)っ",
                "(っ•ᴗ•)っ",
                "⊂(･ω･*⊂)",
                "(つ✧ω✧)つ",
            ],
            &[],
        );
        group(
            "Flexing",
            &[
                "ᕦ(ò_óˇ)ᕤ",
                "ᕙ( •̀ ᗜ •́ )ᕗ",
                "ᕦ(ಠ‿ಠ)ᕤ",
                "ᕙ(⇀‸↼)ᕗ",
                "ᕦ(ツ)ᕤ",
                "ᕦ(•̀ᴗ•́)ᕤ",
                "ᕙ(◕‿◕)ᕗ",
                "ᕦ(¬‿¬)ᕤ",
                "ᕙ(°~°)ᕗ",
                "ᕦ(⊙_⊙)ᕤ",
            ],
            &["strong"],
        );
        group(
            "Animals",
            &[
                "ʕ•ᴥ•ʔ",
                "=^.^=",
                "(=①ω①=)",
                "U・ᴥ・U",
                "ʕ•̫͡•ʔ",
                "ʕᵔᴥᵔʔ",
                "(=ↀωↀ=)",
                "(•ө•)",
            ],
            &["cat", "bear"],
        );
        group(
            "Surprise",
            &["(⊙_⊙)", "Σ(°ロ°)", "w(°ｏ°)w", "ヽ(°〇°)ﾉ"],
            &["surprised"],
        );
        group(
            "Dancing",
            &[
                "♪┏(・o･)┛",
                "┗(･o･)┓♪",
                "ᕕ( ᐛ )ᕗ",
                "ヾ(⌐■_■)ノ♪",
                "♪(┌・。・)┌",
                "└(＾＾)┐",
                "ヾ(＾-＾)ノ",
                "♪～(´ε｀ )",
                "＼(￣▽￣)／",
                "ヘ(￣ω￣ヘ)",
                "(ノ￣ω￣)ノ",
                "♪ヽ(^^ヽ)♪",
            ],
            &[],
        );
        group(
            "Shrug",
            &[
                r"¯\_(ツ)_/¯",
                r"¯\_(•‿•)_/¯",
                "┐(￣ヘ￣)┌",
                "┐( ˘_˘)┌",
                "┐(´ー｀)┌",
                "╮(￣▽￣)╭",
                "┐(‘～‘)┌",
                "╮(╯_╰)╭",
            ],
            &["shrug"],
        );
        group(
            "Table flip",
            &[
                "(╯°□°）╯︵ ┻━┻",
                "┬─┬ノ( º _ ºノ)",
                "┻━┻︵ヽ(°□°)ﾉ",
                "(ノಠ益ಠ)ノ彡┻━┻",
                "┬──┬◡ﾉ(° -°ﾉ)",
                "(╯ರ ~ ರ)╯︵ ┻━┻",
                "┻━┻ ︵ヽ(｀Д´)ﾉ",
                "(ノ°Д°)ノ︵ ┻━┻",
            ],
            &["tableflip"],
        );
        group(
            "Disapproval",
            &["ಠ_ಠ", "눈_눈", "(-_-;)", "¬_¬"],
            &["disapproval"],
        );
        group("Crying", &["(╥﹏╥)", "(T_T)", "ಥ_ಥ", "｡ﾟ(ﾟ´Д｀ﾟ)ﾟ｡"], &["sad"]);
        group(
            "Nervous",
            &[
                "(・_・;)",
                "(；一_一)",
                "(•́﹏•̀)",
                "(;° ロ°)",
                "(・・;)",
                "(・–・;)ゞ",
                "(;;;・_・)",
                "(^_^;)",
                "(⊙﹏⊙;)",
                "(；´∀｀)",
                "(￣ω￣;)",
                "(;´༎ຶٹ༎ຶ)",
            ],
            &["afraid"],
        );
        group(
            "Pointers",
            &[
                "(☞ﾟヮﾟ)☞",
                "☜(ﾟヮﾟ☜)",
                "☜(⌒▽⌒)☞",
                "☞￣ᴥ￣☞",
                "☜(˘⌣˘)",
                "(☞^o^)☞",
                "←(>▽<)ﾉ",
                "(ﾉ◕ヮ◕)ﾉ→",
                "☜(°▽°)",
                "☞(•‿•)☞",
                "↑(・ω・)↑",
                "↓(￣▽￣)↓",
            ],
            &[],
        );
        group(
            "Waving",
            &["( ´ ▽ ｀ )ﾉ", "ヾ(・ω・*)", "(*＾▽＾)／", "(^-^)/"],
            &["hello"],
        );
        group(
            "Angry",
            &["(╬ಠ益ಠ)", "(＃｀д´)ﾉ", "ヽ(ಠ_ಠ)ノ", "ლ(ಠ益ಠლ)"],
            &["angry"],
        );
        group("More", &[], &["kaomoji"]);
        result
    });
    &GROUPS
}

pub fn contains(text: &str) -> bool {
    groups().iter().any(|g| g.entries.iter().any(|e| e == text))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_existing_face_is_browsable_once() {
        let mut found = HashSet::new();
        for group in groups() {
            assert!(!group.entries.is_empty(), "{}", group.title);
            for face in &group.entries {
                assert!(!face.is_empty() && !face.contains(['\n', '\t']));
                assert!(found.insert(face));
            }
        }
        let existing = super::super::packed::KAOMOJI.exact("kaomoji", usize::MAX);
        assert_eq!(existing.len(), 512);
        assert!(existing.iter().all(|text| found.contains(text)));
        assert!(contains(":-)") && contains(r"¯\_(ツ)_/¯") && !contains("arbitrary"));
        println!("{} text faces in {} groups", found.len(), groups().len());
    }
}
