//! Research parity against pinned Torch fixtures; model outputs are supplied as
//! an oracle, never mixed with targets or used to bias the language vocabulary.
use ime_gesture::{Codebook, Emissions, Entry, Key, LabelPolicy, Lexicon, Search, tcn};
use std::{
    collections::BTreeMap,
    io::{BufRead, Read},
};
fn u32r(f: &mut impl Read) -> u32 {
    let mut b = [0; 4];
    f.read_exact(&mut b).unwrap();
    u32::from_le_bytes(b)
}
fn float(f: &mut impl Read) -> f32 {
    f32::from_bits(u32r(f))
}
fn double(f: &mut impl Read) -> f64 {
    let mut b = [0; 8];
    f.read_exact(&mut b).unwrap();
    f64::from_le_bytes(b)
}
fn floats(f: &mut impl Read, n: usize) -> Vec<f32> {
    (0..n).map(|_| float(f)).collect()
}
fn difference(a: &[f32], b: &[f32]) -> f32 {
    assert_eq!(a.len(), b.len());
    a.iter()
        .zip(b)
        .map(|(x, y)| (x - y).abs())
        .fold(0., f32::max)
}
fn canonical(s: &str) -> String {
    s.to_lowercase()
        .trim_matches(|c| ".,!?:;()[]{}\"“”".contains(c))
        .to_string()
}
fn main() {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    assert!(
        args.len() == 2 || args.len() == 3,
        "fixture.bin words.tsv [--features-only]"
    );
    let features_only = args.get(2).is_some_and(|s| s == "--features-only");
    let mut f = std::io::BufReader::new(std::fs::File::open(&args[0]).unwrap());
    let mut magic = [0; 8];
    f.read_exact(&mut magic).unwrap();
    assert_eq!(&magic, b"FUMOTCP1");
    let count = u32r(&mut f) as usize;
    let keys = u32r(&mut f) as usize;
    let labels = (0..keys)
        .map(|_| char::from_u32(u32r(&mut f)).unwrap())
        .collect::<Vec<_>>();
    let mut words = BTreeMap::<Vec<u16>, Entry>::new();
    for line in std::io::BufReader::new(std::fs::File::open(&args[1]).unwrap()).lines() {
        let line = line.unwrap();
        let Some((word, freq)) = line.rsplit_once('\t') else {
            continue;
        };
        let text = canonical(word);
        let codes = text
            .chars()
            .filter_map(|c| labels.iter().position(|v| *v == c).map(|v| v as u16))
            .collect::<Vec<_>>();
        if codes.is_empty() || codes.len() > 22 {
            continue;
        }
        let prior = freq.parse::<f64>().unwrap();
        if words.get(&codes).is_none_or(|v| prior > v.prior) {
            words.insert(
                codes.clone(),
                Entry {
                    codes,
                    reading: text.clone(),
                    text,
                    prior,
                },
            );
        }
    }
    let lex = Lexicon::new(
        keys,
        LabelPolicy::PreserveRepeats,
        words.into_values().collect(),
    )
    .unwrap();
    let mut maxima = [0_f32; 3];
    let mut mismatches = 0;
    let mut latency = Vec::new();
    for index in 0..count {
        let n = u32r(&mut f);
        let points = (0..n)
            .map(|_| tcn::Point {
                x: float(&mut f),
                y: float(&mut f),
                t_ms: double(&mut f),
            })
            .collect::<Vec<_>>();
        let book = Codebook::new(
            labels
                .iter()
                .enumerate()
                .map(|(i, label)| {
                    let x = float(&mut f);
                    let y = float(&mut f);
                    Key {
                        native_id: i as u32,
                        code: label.to_string(),
                        left: x - 0.01,
                        top: y - 0.01,
                        right: x + 0.01,
                        bottom: y + 0.01,
                    }
                })
                .collect(),
        )
        .unwrap();
        let expected_xy = floats(&mut f, 128);
        let expected_features = floats(&mut f, 512);
        let coefficients = floats(&mut f, 32 * 64);
        let gates = floats(&mut f, 32);
        let expected_lp = floats(&mut f, 32 * (keys + 1));
        let n = u32r(&mut f);
        let expected = (0..n)
            .map(|_| {
                let n = u32r(&mut f) as usize;
                let mut b = vec![0; n];
                f.read_exact(&mut b).unwrap();
                String::from_utf8(b).unwrap()
            })
            .collect::<Vec<_>>();
        let xy = tcn::resample(&points).unwrap();
        let features = tcn::features(&xy);
        let exact_xy: [[f32; 64]; 2] = [
            expected_xy[..64].try_into().unwrap(),
            expected_xy[64..].try_into().unwrap(),
        ];
        let exact_features = tcn::features(&exact_xy);
        if difference(&exact_features, &expected_features) > 0.001 {
            let at = (0..512)
                .max_by(|a, b| {
                    (exact_features[*a] - expected_features[*a])
                        .abs()
                        .total_cmp(&(exact_features[*b] - expected_features[*b]).abs())
                })
                .unwrap();
            println!(
                "FEATURE_DIAG case={index} coordinate={at} native={} torch={} native_vel=({},{}),torch_vel=({},{})",
                exact_features[at],
                expected_features[at],
                exact_features[128 + at % 64],
                exact_features[192 + at % 64],
                expected_features[128 + at % 64],
                expected_features[192 + at % 64]
            );
        }
        let lp = tcn::SpectralHead::new(&book)
            .emissions(&coefficients, &gates)
            .unwrap();
        maxima[0] = maxima[0].max(difference(xy.as_flattened(), &expected_xy));
        maxima[1] = maxima[1].max(difference(&features, &expected_features));
        maxima[2] = maxima[2].max(difference(&lp, &expected_lp));
        if features_only {
            latency.push(0.);
            continue;
        }
        let start = std::time::Instant::now();
        let output = lex
            .search(
                Emissions {
                    steps: 32,
                    keys,
                    values: &expected_lp,
                },
                Search::published_tcn(),
            )
            .unwrap();
        latency.push(start.elapsed().as_secs_f64() * 1000.);
        let actual = output
            .candidates
            .iter()
            .map(|c| lex.entry(c.entry).unwrap().text.clone())
            .collect::<Vec<_>>();
        if actual != expected {
            mismatches += 1;
            println!("BEAM_MISMATCH {index} expected={expected:?} actual={actual:?}");
        }
    }
    latency.sort_by(f64::total_cmp);
    println!(
        "cases={count} entries={} max_error_xy_features_emissions={maxima:?} beam_candidate_order_mismatches={mismatches} beam_ms_p50={} beam_ms_p95={}",
        lex.len(),
        latency[count / 2],
        latency[(count as f64 * 0.95).ceil() as usize - 1]
    );
    assert!(maxima[0] < 0.00001);
    assert!(maxima[1] < 0.001);
    assert!(maxima[2] < 0.001);
    assert_eq!(mismatches, 0);
}
