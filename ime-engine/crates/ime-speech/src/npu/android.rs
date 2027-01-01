#[path = "android/capabilities.rs"]
mod capabilities;
pub(super) fn capabilities() -> Result<Vec<super::DeviceCapabilities>, String> {
    capabilities::query()
}
// Direct Rust bindings to Android's vendor accelerator interface. No QNN/ONNX runtime.
use super::Parameters;
use std::{
    ffi::{CStr, c_char, c_void},
    ptr,
    sync::{Arc, OnceLock},
};
#[repr(C)]
struct Operand {
    kind: i32,
    rank: u32,
    dims: *const u32,
    scale: f32,
    zero: i32,
}
#[repr(C)]
struct ChannelQuant {
    channel: u32,
    count: u32,
    scales: *const f32,
}
type Handle = *mut c_void;
#[link(name = "neuralnetworks")]
unsafe extern "C" {
    fn ANeuralNetworks_getDeviceCount(count: *mut u32) -> i32;
    fn ANeuralNetworks_getDevice(index: u32, device: *mut Handle) -> i32;
    fn ANeuralNetworksDevice_getName(device: Handle, name: *mut *const c_char) -> i32;
    fn ANeuralNetworksDevice_getFeatureLevel(device: Handle, level: *mut i64) -> i32;
    fn ANeuralNetworksDevice_getVersion(device: Handle, version: *mut *const c_char) -> i32;
    fn ANeuralNetworksDevice_getType(device: Handle, kind: *mut i32) -> i32;
    fn ANeuralNetworksModel_create(model: *mut Handle) -> i32;
    fn ANeuralNetworksModel_free(model: Handle);
    fn ANeuralNetworksModel_addOperand(model: Handle, operand: *const Operand) -> i32;
    fn ANeuralNetworksModel_setOperandValue(
        model: Handle,
        index: i32,
        data: *const c_void,
        size: usize,
    ) -> i32;
    fn ANeuralNetworksModel_addOperation(
        model: Handle,
        kind: i32,
        ni: u32,
        inputs: *const u32,
        no: u32,
        outputs: *const u32,
    ) -> i32;
    fn ANeuralNetworksModel_identifyInputsAndOutputs(
        model: Handle,
        ni: u32,
        inputs: *const u32,
        no: u32,
        outputs: *const u32,
    ) -> i32;
    fn ANeuralNetworksModel_setOperandSymmPerChannelQuantParams(
        model: Handle,
        index: i32,
        quant: *const ChannelQuant,
    ) -> i32;
    fn ANeuralNetworksModel_finish(model: Handle) -> i32;
    fn ANeuralNetworksModel_getSupportedOperationsForDevices(
        model: Handle,
        devices: *const Handle,
        count: u32,
        supported: *mut bool,
    ) -> i32;
    fn ANeuralNetworksCompilation_createForDevices(
        model: Handle,
        devices: *const Handle,
        count: u32,
        compilation: *mut Handle,
    ) -> i32;
    fn ANeuralNetworksCompilation_free(compilation: Handle);
    fn ANeuralNetworksCompilation_setTimeout(compilation: Handle, timeout: u64) -> i32;
    fn ANeuralNetworksCompilation_finish(compilation: Handle) -> i32;
    fn ANeuralNetworksExecution_create(compilation: Handle, execution: *mut Handle) -> i32;
    fn ANeuralNetworksExecution_free(execution: Handle);
    fn ANeuralNetworksExecution_setInput(
        execution: Handle,
        index: i32,
        operand: *const Operand,
        data: *const c_void,
        size: usize,
    ) -> i32;
    fn ANeuralNetworksExecution_setOutput(
        execution: Handle,
        index: i32,
        operand: *const Operand,
        data: *mut c_void,
        size: usize,
    ) -> i32;
    fn ANeuralNetworksExecution_setTimeout(execution: Handle, timeout: u64) -> i32;
    fn ANeuralNetworksExecution_compute(execution: Handle) -> i32;
}
struct Owned(Handle, unsafe extern "C" fn(Handle));
impl Drop for Owned {
    fn drop(&mut self) {
        unsafe { (self.1)(self.0) }
    }
}
fn check(code: i32, stage: &str) -> Result<(), String> {
    if code == 0 {
        Ok(())
    } else {
        Err(format!("{stage}: NNAPI error {code}"))
    }
}

static DEVICE: OnceLock<Result<(usize, String), String>> = OnceLock::new();
fn device() -> Result<(usize, String), String> {
    DEVICE
        .get_or_init(|| unsafe {
            let mut count = 0;
            check(ANeuralNetworks_getDeviceCount(&mut count), "device count")?;
            let mut candidates = Vec::new();
            for index in 0..count {
                let mut device = ptr::null_mut();
                check(ANeuralNetworks_getDevice(index, &mut device), "device")?;
                let mut kind = 0;
                let mut name = ptr::null();
                check(
                    ANeuralNetworksDevice_getType(device, &mut kind),
                    "device type",
                )?;
                check(
                    ANeuralNetworksDevice_getName(device, &mut name),
                    "device name",
                )?;
                let name = CStr::from_ptr(name).to_string_lossy().into_owned();
                // Never accept qti-default: the composite driver may use CPU/GPU.
                if kind == 4 && matches!(name.as_str(), "qti-hta" | "qti-dsp") {
                    candidates.push((device as usize, name));
                }
            }
            candidates.sort_by_key(|(_, name)| if name == "qti-hta" { 0 } else { 1 });
            let mut errors = Vec::new();
            for candidate in candidates {
                let p = Arc::new(Parameters {
                    input: 2,
                    output: 2,
                    weights: vec![1, 3, 2, 4],
                    scales: vec![1., 1.],
                    bias: vec![0., 0.],
                });
                let trial = Graph::build(candidate.0 as Handle, p, 1., 1.).and_then(|graph| {
                    let mut input = vec![128u8; 256];
                    input[..4].copy_from_slice(&[129, 130, 131, 132]);
                    let out = graph.execute(&input)?;
                    if out[..4] != [135, 138, 143, 150] {
                        return Err(format!("incorrect accelerator probe: {:?}", &out[..4]));
                    }
                    Ok(())
                });
                match trial {
                    Ok(()) => return Ok(candidate),
                    Err(error) => errors.push(format!("{}: {error}", candidate.1)),
                }
            }
            Err(format!(
                "No working Qualcomm integer accelerator. {}",
                errors.join("; ")
            ))
        })
        .clone()
}
pub(super) fn device_description() -> Result<String, String> {
    device().map(|(_, name)| format!("{name} · int8 encoder feed-forward layers + float32 CPU"))
}

pub(super) struct Graph {
    // Rust drops fields in declaration order. Native objects precede every
    // constant buffer they may retain until Model_free.
    compilation: Owned,
    _model: Owned,
    parameters: Arc<Parameters>,
    _bias: Vec<i32>,
}
// Calls and destruction are serialized by the owning Session mutex. NNAPI
// objects can be used from different host threads, never concurrently here.
unsafe impl Send for Graph {}
impl Graph {
    pub fn new(p: Arc<Parameters>, input_scale: f32, output_scale: f32) -> Result<Self, String> {
        Self::build(device()?.0 as Handle, p, input_scale, output_scale)
    }
    fn build(
        device: Handle,
        parameters: Arc<Parameters>,
        input_scale: f32,
        output_scale: f32,
    ) -> Result<Self, String> {
        // Keep parameters and bias alive even when model construction fails.
        let bias: Vec<i32> = parameters
            .bias
            .iter()
            .zip(&parameters.scales)
            .map(|(b, s)| {
                let value = (*b as f64 / (input_scale as f64 * *s as f64)).round();
                if !value.is_finite() || value < i32::MIN as f64 || value > i32::MAX as f64 {
                    return Err("Quantized bias exceeds int32".to_string());
                }
                Ok(value as i32)
            })
            .collect::<Result<_, _>>()?;
        unsafe {
            let mut model = ptr::null_mut();
            check(ANeuralNetworksModel_create(&mut model), "model create")?;
            let model = Owned(model, ANeuralNetworksModel_free);
            let input = [1, 128, 1, parameters.input as u32];
            let weight = [parameters.output as u32, 1, 1, parameters.input as u32];
            let output = [1, 128, 1, parameters.output as u32];
            let biases = [parameters.output as u32];
            for (kind, dims, scale, zero) in [
                (5, &input[..], input_scale, 128),
                (11, &weight[..], 0., 0),
                (4, &biases[..], 0., 0),
                (1, &[][..], 0., 0),
                (5, &output[..], output_scale, 128),
                (1, &[][..], 0., 0),
                (1, &[][..], 0., 0),
            ] {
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
                    "operand",
                )?;
            }
            check(
                ANeuralNetworksModel_setOperandSymmPerChannelQuantParams(
                    model.0,
                    1,
                    &ChannelQuant {
                        channel: 0,
                        count: parameters.scales.len() as u32,
                        scales: parameters.scales.as_ptr(),
                    },
                ),
                "channel scales",
            )?;
            check(
                ANeuralNetworksModel_setOperandValue(
                    model.0,
                    1,
                    parameters.weights.as_ptr().cast(),
                    parameters.weights.len(),
                ),
                "weights",
            )?;
            check(
                ANeuralNetworksModel_setOperandValue(
                    model.0,
                    2,
                    bias.as_ptr().cast(),
                    bias.len() * 4,
                ),
                "bias",
            )?;
            for (index, value) in [(3, 0i32), (5, 2i32), (6, 1i32)] {
                check(
                    ANeuralNetworksModel_setOperandValue(
                        model.0,
                        index,
                        (&value as *const i32).cast(),
                        4,
                    ),
                    "conv parameter",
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
                "per-channel conv",
            )?;
            check(
                ANeuralNetworksModel_identifyInputsAndOutputs(
                    model.0,
                    1,
                    [0].as_ptr(),
                    1,
                    [4].as_ptr(),
                ),
                "model IO",
            )?;
            check(ANeuralNetworksModel_finish(model.0), "model finish")?;
            let mut supported = false;
            check(
                ANeuralNetworksModel_getSupportedOperationsForDevices(
                    model.0,
                    &device,
                    1,
                    &mut supported,
                ),
                "supported operations",
            )?;
            if !supported {
                return Err("Qualcomm driver rejected quantized encoder operation".into());
            }
            let mut compilation = ptr::null_mut();
            check(
                ANeuralNetworksCompilation_createForDevices(model.0, &device, 1, &mut compilation),
                "compile on accelerator only",
            )?;
            let compilation = Owned(compilation, ANeuralNetworksCompilation_free);
            check(
                ANeuralNetworksCompilation_setTimeout(compilation.0, 10_000_000_000),
                "compilation timeout",
            )?;
            check(
                ANeuralNetworksCompilation_finish(compilation.0),
                "compilation finish",
            )?;
            Ok(Self {
                compilation,
                _model: model,
                parameters,
                _bias: bias,
            })
        }
    }
    pub fn execute(&self, input: &[u8]) -> Result<Vec<u8>, String> {
        if input.len() != 128 * self.parameters.input {
            return Err("Invalid Hexagon input shape".into());
        }
        unsafe {
            let mut execution = ptr::null_mut();
            check(
                ANeuralNetworksExecution_create(self.compilation.0, &mut execution),
                "execution create",
            )?;
            let execution = Owned(execution, ANeuralNetworksExecution_free);
            let mut output = vec![0u8; 128 * self.parameters.output];
            check(
                ANeuralNetworksExecution_setInput(
                    execution.0,
                    0,
                    ptr::null(),
                    input.as_ptr().cast(),
                    input.len(),
                ),
                "input",
            )?;
            check(
                ANeuralNetworksExecution_setOutput(
                    execution.0,
                    0,
                    ptr::null(),
                    output.as_mut_ptr().cast(),
                    output.len(),
                ),
                "output",
            )?;
            check(
                ANeuralNetworksExecution_setTimeout(execution.0, 10_000_000_000),
                "execution timeout",
            )?;
            check(
                ANeuralNetworksExecution_compute(execution.0),
                "accelerator execution",
            )?;
            Ok(output)
        }
    }
}
