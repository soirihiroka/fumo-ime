use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", content = "key", rename_all = "snake_case")]
#[cfg_attr(feature = "bindings", derive(uniffi::Enum))]
pub enum Key {
    Latin(LatinKey),
    Kana(KanaKey),
    Digit(DigitKey),
    Symbol(SymbolKey),
    Control(ControlKey),
    Unicode(char),
}

macro_rules! character_keys {
    ($name:ident { $($variant:ident => $character:literal),+ $(,)? }) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
        #[cfg_attr(feature = "bindings", derive(uniffi::Enum))]
        pub enum $name { $($variant),+ }

        impl $name {
            pub const fn to_char(self) -> char {
                match self { $(Self::$variant => $character),+ }
            }

            pub fn from_char(character: char) -> Option<Self> {
                match character { $($character => Some(Self::$variant),)+ _ => None }
            }
        }

        impl Serialize for $name {
            fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
                serializer.serialize_char(self.to_char())
            }
        }

        impl<'de> Deserialize<'de> for $name {
            fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
                let character = char::deserialize(deserializer)?;
                Self::from_char(character).ok_or_else(|| serde::de::Error::custom(
                    format_args!("unsupported {} character {character:?}", stringify!($name)),
                ))
            }
        }
    };
}

character_keys!(LatinKey {
    A=>'a', B=>'b', C=>'c', D=>'d', E=>'e', F=>'f', G=>'g', H=>'h', I=>'i', J=>'j', K=>'k',
    L=>'l', M=>'m', N=>'n', O=>'o', P=>'p', Q=>'q', R=>'r', S=>'s', T=>'t', U=>'u', V=>'v',
    W=>'w', X=>'x', Y=>'y', Z=>'z'
});

character_keys!(KanaKey {
    A=>'あ', I=>'い', U=>'う', E=>'え', O=>'お', Ka=>'か', Ki=>'き', Ku=>'く', Ke=>'け', Ko=>'こ',
    Sa=>'さ', Shi=>'し', Su=>'す', Se=>'せ', So=>'そ', Ta=>'た', Chi=>'ち', Tsu=>'つ', Te=>'て', To=>'と',
    Na=>'な', Ni=>'に', Nu=>'ぬ', Ne=>'ね', No=>'の', Ha=>'は', Hi=>'ひ', Fu=>'ふ', He=>'へ', Ho=>'ほ',
    Ma=>'ま', Mi=>'み', Mu=>'む', Me=>'め', Mo=>'も', Ya=>'や', Yu=>'ゆ', Yo=>'よ', Ra=>'ら', Ri=>'り',
    Ru=>'る', Re=>'れ', Ro=>'ろ', Wa=>'わ', Wo=>'を', N=>'ん', Ga=>'が', Gi=>'ぎ', Gu=>'ぐ', Ge=>'げ',
    Go=>'ご', Za=>'ざ', Ji=>'じ', Zu=>'ず', Ze=>'ぜ', Zo=>'ぞ', Da=>'だ', Di=>'ぢ', Du=>'づ', De=>'で',
    Do=>'ど', Ba=>'ば', Bi=>'び', Bu=>'ぶ', Be=>'べ', Bo=>'ぼ', Pa=>'ぱ', Pi=>'ぴ', Pu=>'ぷ', Pe=>'ぺ',
    Po=>'ぽ', Vu=>'ゔ', SmallA=>'ぁ', SmallI=>'ぃ', SmallU=>'ぅ', SmallE=>'ぇ', SmallO=>'ぉ', SmallYa=>'ゃ',
    SmallYu=>'ゅ', SmallYo=>'ょ', SmallTsu=>'っ', SmallWa=>'ゎ', SmallKa=>'ゕ', SmallKe=>'ゖ', Wi=>'ゐ',
    We=>'ゑ', Iteration=>'ゝ', VoicedIteration=>'ゞ'
});

character_keys!(DigitKey {
    Zero=>'0', One=>'1', Two=>'2', Three=>'3', Four=>'4', Five=>'5', Six=>'6', Seven=>'7', Eight=>'8', Nine=>'9'
});

character_keys!(SymbolKey {
    Period=>'.', Comma=>',', Apostrophe=>'\'', Quote=>'"', Question=>'?', Exclamation=>'!', Colon=>':',
    Semicolon=>';', Hyphen=>'-', Underscore=>'_', Slash=>'/', Backslash=>'\\', At=>'@', Hash=>'#',
    Dollar=>'$', Percent=>'%', Ampersand=>'&', Asterisk=>'*', Plus=>'+', Equals=>'=', LeftParen=>'(',
    RightParen=>')', LeftBracket=>'[', RightBracket=>']', LeftBrace=>'{', RightBrace=>'}', Less=>'<',
    Greater=>'>', Grave=>'`', Tilde=>'~', Caret=>'^', Pipe=>'|', JapaneseComma=>'、', JapanesePeriod=>'。',
    MiddleDot=>'・', LongVowel=>'ー'
});

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "bindings", derive(uniffi::Enum))]
pub enum ControlKey {
    Space,
    Enter,
    Delete,
    Backspace,
    Tab,
    Escape,
    ArrowLeft,
    ArrowRight,
    ArrowUp,
    ArrowDown,
    Shift,
    CapsLock,
    Convert,
    Cancel,
}

impl Key {
    pub fn from_char(character: char) -> Self {
        let lower = character.to_ascii_lowercase();
        if let Some(key) = LatinKey::from_char(lower) {
            Self::Latin(key)
        } else if let Some(key) = KanaKey::from_char(character) {
            Self::Kana(key)
        } else if let Some(key) = DigitKey::from_char(character) {
            Self::Digit(key)
        } else if let Some(key) = SymbolKey::from_char(character) {
            Self::Symbol(key)
        } else {
            match character {
                ' ' => Self::Control(ControlKey::Space),
                '\n' | '\r' => Self::Control(ControlKey::Enter),
                '\t' => Self::Control(ControlKey::Tab),
                '\u{8}' => Self::Control(ControlKey::Backspace),
                '\u{1b}' => Self::Control(ControlKey::Escape),
                _ => Self::Unicode(character),
            }
        }
    }

    pub const fn to_char(self) -> Option<char> {
        match self {
            Self::Latin(key) => Some(key.to_char()),
            Self::Kana(key) => Some(key.to_char()),
            Self::Digit(key) => Some(key.to_char()),
            Self::Symbol(key) => Some(key.to_char()),
            Self::Unicode(character) => Some(character),
            Self::Control(ControlKey::Space) => Some(' '),
            Self::Control(ControlKey::Enter) => Some('\n'),
            Self::Control(ControlKey::Tab) => Some('\t'),
            Self::Control(ControlKey::Backspace) => Some('\u{8}'),
            Self::Control(ControlKey::Escape) => Some('\u{1b}'),
            Self::Control(_) => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn latin_identity_is_case_insensitive() {
        assert_eq!(Key::from_char('A'), Key::from_char('a'));
        assert_eq!(Key::from_char('A').to_char(), Some('a'));
    }

    #[test]
    fn kana_and_arbitrary_unicode_round_trip() {
        for character in ['あ', 'づ', 'ょ', 'ゔ', '😀'] {
            assert_eq!(Key::from_char(character).to_char(), Some(character));
        }
    }

    #[test]
    fn controls_have_a_tagged_nested_wire_shape() {
        let key = Key::Control(ControlKey::ArrowLeft);
        let encoded = rmp_serde::to_vec_named(&key).unwrap();
        assert_eq!(rmp_serde::from_slice::<Key>(&encoded).unwrap(), key);
        assert_eq!(Key::from_char('\n'), Key::Control(ControlKey::Enter));
    }
}

#[cfg(feature = "bindings")]
uniffi::setup_scaffolding!();

#[cfg(feature = "bindings")]
type CodePoint = char;
#[cfg(feature = "bindings")]
uniffi::custom_type!(CodePoint, u32, {
    remote,
    lower: |value| value as u32,
    try_lift: |value| char::from_u32(value).ok_or_else(|| uniffi::deps::anyhow::anyhow!("Invalid Unicode scalar")),
});
#[cfg(feature = "bindings")]
#[uniffi::export]
pub fn key_from_character(character: CodePoint) -> Key {
    Key::from_char(character)
}

#[cfg(feature = "bindings")]
#[uniffi::export]
pub fn character_for_key(key: Key) -> Option<CodePoint> {
    key.to_char()
}
