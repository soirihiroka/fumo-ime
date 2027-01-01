//! Validate the production ONNX adapter against FUMOTCN1 numeric fixtures.
//! Only input features enter the model. No target words or language data.
use ime_gesture::onnx::Model;
use std::{
    error::Error,
    fs::{self, File},
    io::{BufReader, Read},
    time::Instant,
};

const TOLERANCE: f32 = 0.001;
type Result<T> = std::result::Result<T, Box<dyn Error>>;

fn bytes<const N: usize>(reader: &mut impl Read) -> Result<[u8; N]> {
    let mut buffer = [0; N];
    reader.read_exact(&mut buffer)?;
    Ok(buffer)
}

fn evaluate(
    mut reader: impl Read,
    mut infer: impl FnMut(&[f32; 512]) -> Result<([f32; 2048], [f32; 32])>,
) -> Result<f32> {
    if &bytes::<8>(&mut reader)? != b"FUMOTCN1" {
        return Err("invalid fixture header".into());
    }
    let count = u32::from_le_bytes(bytes(&mut reader)?);
    if !(1..=10_000).contains(&count) {
        return Err("invalid fixture case count".into());
    }
    let mut maximum = 0_f32;
    for row in 0..count {
        let mut features = [0.; 512];
        for x in &mut features {
            *x = f32::from_le_bytes(bytes(&mut reader)?);
        }
        let start = Instant::now();
        let (coefficients, gates) = infer(&features)?;
        let micros = start.elapsed().as_secs_f64() * 1e6;
        for actual in coefficients.iter().chain(&gates) {
            let expected = f32::from_le_bytes(bytes(&mut reader)?);
            let delta = (actual - expected).abs();
            if !delta.is_finite() {
                return Err(format!("nonfinite result in row {row}").into());
            }
            maximum = maximum.max(delta);
        }
        println!("{row}\t{micros}");
    }
    if reader.read(&mut [0])? != 0 {
        return Err("trailing fixture data".into());
    }
    eprintln!("max_abs_error={maximum}");
    if maximum > TOLERANCE {
        return Err("numerical parity failure".into());
    }
    Ok(maximum)
}

fn main() -> Result<()> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let [runtime, graph, fixture] = args.as_slice() else {
        return Err("usage: ort_trunk runtime.so trunk.onnx features.bin".into());
    };
    // SAFETY: This standalone process is still single-threaded. Set the
    // adapter's library path before loading ORT or starting any workers.
    unsafe { std::env::set_var("FUMO_ONNX_LIBRARY", runtime) };
    let start = Instant::now();
    let model = Model::load(fs::read(graph)?.into())?;
    let micros = start.elapsed().as_secs_f64() * 1e6;
    eprintln!(
        "runtime={} api=23 cold_session_us={micros} threads=1",
        model.runtime_version()
    );
    evaluate(
        BufReader::new(File::open(fixture)?),
        |x| Ok(model.infer(x)?),
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> Vec<u8> {
        let mut data = b"FUMOTCN1".to_vec();
        data.extend(1_u32.to_le_bytes());
        for x in [0.25_f32; 512]
            .into_iter()
            .chain([1.; 2048])
            .chain([2.; 32])
        {
            data.extend(x.to_le_bytes());
        }
        data
    }

    fn check(data: &[u8]) -> Result<f32> {
        evaluate(data, |features| {
            assert_eq!(features, &[0.25; 512]);
            Ok(([1.; 2048], [2.; 32]))
        })
    }

    #[test]
    fn compares_both_tensors_and_rejects_nonfinite_values() {
        let data = fixture();
        assert_eq!(check(&data).unwrap(), 0.);
        for i in [512, 512 + 2048, 512 + 2048 + 31] {
            for bad in [3_f32, f32::NAN, f32::INFINITY] {
                let mut changed = data.clone();
                let start = 12 + i * 4;
                changed[start..start + 4].copy_from_slice(&bad.to_le_bytes());
                assert!(check(&changed).is_err());
            }
        }
    }

    #[test]
    fn rejects_malformed_counts_and_incomplete_or_extra_data() {
        let mut data = fixture();
        for count in [0_u32, 10_001] {
            data[8..12].copy_from_slice(&count.to_le_bytes());
            assert!(evaluate(data.as_slice(), |_| unreachable!()).is_err());
        }
        let mut data = fixture();
        assert!(check(&data[..data.len() - 1]).is_err());
        data.push(0);
        assert!(check(&data).is_err());
        data[0] = 0;
        assert!(evaluate(data.as_slice(), |_| unreachable!()).is_err());
    }
}
