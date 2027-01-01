//! Export dictionary data from the pinned OpenWnn reader on the build host.
//! OpenWnn interfaces and data © 2008–2012 OMRON SOFTWARE, Apache-2.0.
use std::{collections::BTreeSet, env, fs, mem::size_of_val, path::PathBuf, ptr, slice};

#[allow(non_camel_case_types, non_snake_case, dead_code, clippy::all)]
mod ffi {
    include!(concat!(env!("OUT_DIR"), "/reader.rs"));
}
use ffi::*;

const KEY_CAPACITY: usize = NJ_MAX_LEN as usize + 1;
type Word = (String, String, usize, NJ_HINDO, u16, u16);

fn decode(units: &[NJ_CHAR]) -> String {
    let units = units
        .iter()
        .copied()
        .take_while(|&unit| unit != 0)
        .map(u16::from_be);
    char::decode_utf16(units)
        .collect::<Result<_, _>>()
        .expect("invalid OpenWnn UTF-16")
}

// The compressed reader stores a big-endian table offset, last index and
// unit width in the YOMI_INDX fields of its dictionary header (ndbdic.c).
fn alphabet(bytes: &[u8]) -> Vec<NJ_CHAR> {
    let offset = u32::from_be_bytes(bytes[0x42..0x46].try_into().unwrap()) as usize;
    let count = usize::from(bytes[0x46]) + 1;
    let width = usize::from(bytes[0x47]);
    // A dictionary with no reading index has all three fields zero.
    // There is no first character to look up in that case.
    if offset == 0 && width == 0 && bytes[0x46] == 0 {
        return Vec::new();
    }
    assert!(matches!(width, 1 | 2), "unexpected reading index width");
    bytes[offset..offset + count * width]
        .chunks_exact(width)
        .map(|pair| {
            let high = if width == 2 { pair[0] } else { 0 };
            u16::from_ne_bytes([high, pair[width - 1]])
        })
        .filter(|&unit| unit != 0)
        .collect()
}

struct Reader<'a> {
    engine: &'a mut NJ_CLASS,
    dictionaries: NJ_DIC_SET,
    index: usize,
    words: &'a mut BTreeSet<Word>,
}

impl Reader<'_> {
    fn collect(&mut self, key: &mut [NJ_CHAR], exact: bool) {
        let mut charset = NJ_CHARSET::default();
        let mut cursor = NJ_CURSOR::default();
        cursor.cond.operation = if exact {
            NJ_CUR_OP_COMP
        } else {
            NJ_CUR_OP_FORE
        } as u8;
        cursor.cond.mode = if exact || self.index == 3 {
            NJ_CUR_MODE_FREQ
        } else {
            NJ_CUR_MODE_YOMI
        } as u8;
        cursor.cond.ds = &mut self.dictionaries;
        cursor.cond.yomi = key.as_mut_ptr();
        cursor.cond.charset = &mut charset;
        // The reader borrows the terminated key and cursor fields synchronously.
        // Use the header's maximum lengths plus a terminator and pass byte counts.
        let found = unsafe { njx_search_word(self.engine, &mut cursor) };
        assert!(found >= 0, "dictionary {} search error {found}", self.index);
        let mut result = NJ_RESULT::default();
        while found > 0 && unsafe { njx_get_word(self.engine, &mut cursor, &mut result) } > 0 {
            let mut reading = [0; KEY_CAPACITY];
            let mut text = [0; NJ_MAX_RESULT_LEN as usize + 1];
            let ok = unsafe {
                njx_get_stroke(
                    self.engine,
                    &mut result,
                    reading.as_mut_ptr(),
                    size_of_val(&reading) as u16,
                ) >= 0
                    && njx_get_candidate(
                        self.engine,
                        &mut result,
                        text.as_mut_ptr(),
                        size_of_val(&text) as u16,
                    ) >= 0
            };
            assert!(ok, "unreadable word in dictionary {}", self.index);
            let stem = result.word.stem;
            // NJ_GET_FPOS_FROM_STEM and NJ_GET_BPOS_FROM_STEM in nj_lib.h.
            self.words.insert((
                decode(&reading),
                decode(&text),
                self.index,
                stem.hindo,
                stem.info1 >> 7,
                stem.info2 >> 7,
            ));
        }
    }

    fn traverse(&mut self, key: &mut [NJ_CHAR; KEY_CAPACITY], depth: usize, letters: &[NJ_CHAR]) {
        if depth == NJ_MAX_LEN as usize {
            return;
        }
        for &unit in letters {
            key[depth] = unit;
            key[depth + 1] = 0;
            let mut condition = NJ_SEARCH_CONDITION {
                operation: NJ_CUR_OP_FORE as u8,
                yomi: key.as_mut_ptr(),
                ylen: (depth + 1) as u16,
                ..Default::default()
            };
            let mut location = NJ_SEARCH_LOCATION_SET::default();
            location.loct.handle = self.dictionaries.dic[self.index].handle;
            // The same pinned reader checks the prefix before recursion. Both
            // temporaries and the terminated key outlive this lookup.
            if unsafe { search_node(&mut condition, &mut location) } > 0 {
                self.collect(key, true);
                self.traverse(key, depth + 1, letters);
            }
        }
        key[depth] = 0;
    }
}

fn connections() -> Vec<(u16, u16)> {
    let mut pairs = Vec::new();
    // con_data is the reader's static rule table. Each one-based forward
    // index yields a bitset with one bit for each backward index.
    unsafe {
        let rule = con_data[0];
        assert!(!rule.is_null());
        let (mut left, mut right) = (0, 0);
        assert_eq!(njd_r_get_count(rule, &mut left, &mut right), 0);
        for l in 1..=left {
            let mut row = ptr::null_mut();
            assert_eq!(
                njd_r_get_connect(rule, l, NJ_RULE_TYPE_FTOB as u8, &mut row),
                0
            );
            assert!(!row.is_null());
            let bits = slice::from_raw_parts(row, usize::from(right).div_ceil(8));
            for r in 0..right {
                if bits[usize::from(r / 8)] & (0x80 >> (r % 8)) != 0 {
                    pairs.push((l, r + 1));
                }
            }
        }
    }
    pairs
}

fn main() {
    let output = PathBuf::from(env::args_os().nth(1).expect("output directory"));
    let mut words = BTreeSet::new();
    let mut engine = NJ_CLASS::default();
    let mut caches = vec![NJ_SEARCH_CACHE::default(); NJ_MAX_DIC as usize];
    // Single-threaded export. The dictionary arrays belong to the linked
    // WnnJpnDic.c, and the fixed cache allocation stays live for all calls.
    assert!(unsafe { njx_init(&mut engine) } >= 0);
    for (index, cache) in caches.iter_mut().enumerate() {
        let (handle, size, kind, rules) = unsafe {
            (
                dic_data[index],
                dic_size[index],
                dic_type[index],
                con_data[0],
            )
        };
        if handle.is_null() {
            continue;
        }
        let mut dictionaries = NJ_DIC_SET::default();
        dictionaries.rHandle[0] = rules;
        let entry = &mut dictionaries.dic[index];
        entry.type_ = kind;
        entry.handle = handle;
        entry.srhCache = cache;
        entry.dic_freq[0].high = 1000;
        engine.dic_set = dictionaries;
        let mut reader = Reader {
            engine: &mut engine,
            dictionaries,
            index,
            words: &mut words,
        };
        if matches!(index, 5 | 6) {
            let letters = alphabet(unsafe { slice::from_raw_parts(handle, size as usize) });
            reader.traverse(&mut [0; KEY_CAPACITY], 0, &letters);
        } else {
            for first in 0..=u16::MAX {
                reader.collect(&mut [first.to_be(), 0], false);
            }
        }
    }
    let pairs = connections();
    fs::write(
        output.join("japanese.msgpack"),
        rmp_serde::to_vec(&words).unwrap(),
    )
    .unwrap();
    fs::write(
        output.join("japanese-connections.msgpack"),
        rmp_serde::to_vec(&pairs).unwrap(),
    )
    .unwrap();
    println!(
        "Exported {} dictionary records and {} POS connections",
        words.len(),
        pairs.len()
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn absent_index_has_no_alphabet() {
        assert!(alphabet(&[0; 0x48]).is_empty());
    }

    #[test]
    fn reading_table_supports_both_widths_and_skips_zero() {
        let mut bytes = vec![0; 0x48];
        bytes[0x45] = 0x48;
        bytes[0x46] = 2;
        bytes[0x47] = 1;
        bytes.extend([0, b'a', b'b']);
        assert_eq!(decode(&alphabet(&bytes)), "ab");
        bytes[0x47] = 2;
        bytes.truncate(0x48);
        bytes.extend([0x30, 0x42, 0, 0, 0x30, 0x44]);
        assert_eq!(decode(&alphabet(&bytes)), "あい");
    }

    #[test]
    fn utf16_decoding_stops_at_terminator() {
        let units = [0xd83d_u16, 0xde00, 0, 0x41].map(u16::to_be);
        assert_eq!(decode(&units), "😀");
    }
}
