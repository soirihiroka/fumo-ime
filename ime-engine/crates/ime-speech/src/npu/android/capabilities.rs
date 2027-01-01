//! Capability queries only: no compilation or inference. Tensor contracts follow
//! Android NDK NeuralNetworksTypes.h (CONV_2D and FULLY_CONNECTED).
use super::*;
use crate::npu::{DeviceCapabilities, OperationSupport};

pub(super) fn query() -> Result<Vec<DeviceCapabilities>, String> {
    unsafe {
        let mut count = 0;
        check(ANeuralNetworks_getDeviceCount(&mut count), "device count")?;
        let mut result = Vec::new();
        for index in 0..count {
            let mut device = ptr::null_mut();
            check(ANeuralNetworks_getDevice(index, &mut device), "device")?;
            let mut kind = 0;
            let mut level = 0;
            let mut name = ptr::null();
            let mut version = ptr::null();
            check(
                ANeuralNetworksDevice_getType(device, &mut kind),
                "device type",
            )?;
            check(
                ANeuralNetworksDevice_getFeatureLevel(device, &mut level),
                "feature level",
            )?;
            check(
                ANeuralNetworksDevice_getName(device, &mut name),
                "device name",
            )?;
            check(
                ANeuralNetworksDevice_getVersion(device, &mut version),
                "driver version",
            )?;
            let mut operations = Vec::new();
            for (conv, per_channel, dtype, precision) in [
                (false, false, 3, "FP32"),
                (false, false, 8, "FP16"),
                (false, false, 5, "A8W8 uint8"),
                (true, false, 3, "FP32"),
                (true, false, 8, "FP16"),
                (true, false, 5, "A8W8 uint8"),
                (true, true, 5, "A8 uint8 / W8 int8 per-channel"),
            ] {
                let supported = dense_supported(device, conv, per_channel, dtype);
                operations.push(OperationSupport {
                    operation: if conv { "Conv2D 1x1" } else { "FullyConnected" }.into(),
                    precision: precision.into(),
                    shape: "128 rows, 320 inputs, 1280 outputs".into(),
                    supported: supported.as_ref().is_ok_and(|v| *v),
                    error: supported.err().unwrap_or_default(),
                });
            }
            result.push(DeviceCapabilities {
                name: CStr::from_ptr(name).to_string_lossy().into_owned(),
                version: CStr::from_ptr(version).to_string_lossy().into_owned(),
                device_type: kind,
                feature_level: level,
                operations,
            });
        }
        Ok(result)
    }
}

fn dense_supported(
    device: Handle,
    conv: bool,
    per_channel: bool,
    dtype: i32,
) -> Result<bool, String> {
    let quant = dtype == 5;
    let width = 320;
    let outputs = 1280;
    let scales = vec![1. / 16.; outputs];
    let weights: Vec<u8> = match dtype {
        3 => (0..width * outputs)
            .flat_map(|_| (1f32 / 16.).to_ne_bytes())
            .collect(),
        8 => (0..width * outputs)
            .flat_map(|_| half::f16::from_f32(1. / 16.).to_bits().to_ne_bytes())
            .collect(),
        _ => vec![if per_channel { 1 } else { 129 }; width * outputs],
    };
    let bias = vec![0u8; outputs * if dtype == 8 { 2 } else { 4 }];
    // Constant buffers above must outlive the native model on every return path.
    unsafe {
        let mut raw = ptr::null_mut();
        check(ANeuralNetworksModel_create(&mut raw), "query model create")?;
        let model = Owned(raw, ANeuralNetworksModel_free);
        let input = if conv {
            vec![1, 128, 1, width as u32]
        } else {
            vec![128, width as u32]
        };
        let weight = if conv {
            vec![outputs as u32, 1, 1, width as u32]
        } else {
            vec![outputs as u32, width as u32]
        };
        let output = if conv {
            vec![1, 128, 1, outputs as u32]
        } else {
            vec![128, outputs as u32]
        };
        let specs = [
            (
                dtype,
                input.as_slice(),
                if quant { 1. / 16. } else { 0. },
                if quant { 128 } else { 0 },
            ),
            (
                if per_channel { 11 } else { dtype },
                weight.as_slice(),
                if quant && !per_channel { 1. / 16. } else { 0. },
                if quant && !per_channel { 128 } else { 0 },
            ),
            (
                if quant { 4 } else { dtype },
                &[outputs as u32][..],
                if quant && !per_channel { 1. / 256. } else { 0. },
                0,
            ),
            (1, &[][..], 0., 0),
            (
                dtype,
                output.as_slice(),
                if quant { 0.5 } else { 0. },
                if quant { 128 } else { 0 },
            ),
        ];
        for (kind, dims, scale, zero) in specs {
            check(
                ANeuralNetworksModel_addOperand(
                    model.0,
                    &Operand {
                        kind,
                        rank: dims.len() as u32,
                        dims: if dims.is_empty() {
                            ptr::null()
                        } else {
                            dims.as_ptr()
                        },
                        scale,
                        zero,
                    },
                ),
                "query operand",
            )?;
        }
        if per_channel {
            check(
                ANeuralNetworksModel_setOperandSymmPerChannelQuantParams(
                    model.0,
                    1,
                    &ChannelQuant {
                        channel: 0,
                        count: outputs as u32,
                        scales: scales.as_ptr(),
                    },
                ),
                "query channel scales",
            )?;
        }
        check(
            ANeuralNetworksModel_setOperandValue(
                model.0,
                1,
                weights.as_ptr().cast(),
                weights.len(),
            ),
            "query weights",
        )?;
        check(
            ANeuralNetworksModel_setOperandValue(model.0, 2, bias.as_ptr().cast(), bias.len()),
            "query bias",
        )?;
        check(
            ANeuralNetworksModel_setOperandValue(model.0, 3, (&0i32 as *const i32).cast(), 4),
            "query activation",
        )?;
        if conv {
            for (index, value) in [(5, 2i32), (6, 1i32)] {
                check(
                    ANeuralNetworksModel_addOperand(
                        model.0,
                        &Operand {
                            kind: 1,
                            rank: 0,
                            dims: ptr::null(),
                            scale: 0.,
                            zero: 0,
                        },
                    ),
                    "query scalar",
                )?;
                check(
                    ANeuralNetworksModel_setOperandValue(
                        model.0,
                        index,
                        (&value as *const i32).cast(),
                        4,
                    ),
                    "query scalar value",
                )?;
            }
            check(
                ANeuralNetworksModel_addOperation(
                    model.0,
                    3,
                    7,
                    [0, 1, 2, 5, 6, 6, 3].as_ptr(),
                    1,
                    [4].as_ptr(),
                ),
                "query conv",
            )?;
        } else {
            check(
                ANeuralNetworksModel_addOperation(
                    model.0,
                    9,
                    4,
                    [0, 1, 2, 3].as_ptr(),
                    1,
                    [4].as_ptr(),
                ),
                "query dense",
            )?;
        }
        check(
            ANeuralNetworksModel_identifyInputsAndOutputs(
                model.0,
                1,
                [0].as_ptr(),
                1,
                [4].as_ptr(),
            ),
            "query IO",
        )?;
        check(ANeuralNetworksModel_finish(model.0), "query finish")?;
        let mut supported = false;
        check(
            ANeuralNetworksModel_getSupportedOperationsForDevices(
                model.0,
                &device,
                1,
                &mut supported,
            ),
            "query support",
        )?;
        Ok(supported)
    }
}
