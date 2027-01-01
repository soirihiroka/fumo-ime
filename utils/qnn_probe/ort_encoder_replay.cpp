// Linux-only diagnostic interposer. Never linked into the application.
// It preserves the original SDK and API table except the encoder Run call.
#include "onnxruntime_c_api.h"
#include <dlfcn.h>
#include <atomic>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <filesystem>
#include <fstream>
#include <iomanip>
#include <mutex>
#include <sstream>
#include <stdexcept>
#include <string>
#include <vector>

namespace {
const OrtApi* real_api = nullptr;
const OrtApiBase* real_base = nullptr;
OrtApi wrapped_api{};
std::once_flag initialized;
std::mutex encoder_mutex;
size_t encoder_index = 0;

std::string env(const char* name) {
  const char* value = std::getenv(name);
  if (!value || !*value) throw std::runtime_error(std::string("Missing ") + name);
  return value;
}
void check(OrtStatus* status) {
  if (!status) return;
  std::string message = real_api->GetErrorMessage(status);
  real_api->ReleaseStatus(status);
  throw std::runtime_error(message);
}
std::string stem(size_t index) {
  std::ostringstream text;
  text << "window_" << std::setw(5) << std::setfill('0') << index;
  return text.str();
}
std::vector<char> read(const std::filesystem::path& path) {
  std::ifstream input(path, std::ios::binary | std::ios::ate);
  if (!input) throw std::runtime_error("Cannot read " + path.string());
  const auto count = input.tellg();
  if (count < 0 || count > 128 * 1024 * 1024) throw std::runtime_error("Invalid tensor file size");
  std::vector<char> bytes(static_cast<size_t>(count));
  input.seekg(0);
  input.read(bytes.data(), static_cast<std::streamsize>(bytes.size()));
  if (!input) throw std::runtime_error("Incomplete tensor file " + path.string());
  return bytes;
}
void write(const std::filesystem::path& path, const void* data, size_t count) {
  if (std::filesystem::exists(path)) throw std::runtime_error("Refusing to overwrite " + path.string());
  std::ofstream output(path, std::ios::binary);
  output.write(static_cast<const char*>(data), static_cast<std::streamsize>(count));
  if (!output) throw std::runtime_error("Cannot write " + path.string());
}
std::vector<int64_t> shape(const OrtValue* tensor) {
  OrtTensorTypeAndShapeInfo* info = nullptr;
  check(real_api->GetTensorTypeAndShape(tensor, &info));
  try {
    ONNXTensorElementDataType type;
    check(real_api->GetTensorElementType(info, &type));
    if (type != ONNX_TENSOR_ELEMENT_DATA_TYPE_FLOAT) throw std::runtime_error("Encoder tensor is not float32");
    size_t rank = 0;
    check(real_api->GetDimensionsCount(info, &rank));
    std::vector<int64_t> dimensions(rank);
    check(real_api->GetDimensions(info, dimensions.data(), rank));
    real_api->ReleaseTensorTypeAndShapeInfo(info);
    return dimensions;
  } catch (...) {
    real_api->ReleaseTensorTypeAndShapeInfo(info);
    throw;
  }
}
void log_event(size_t index, int64_t frames, const char* mode) {
  std::ofstream output(env("FUMO_DIAG_LOG"), std::ios::app);
  output << "{\"index\":" << index << ",\"N\":" << frames
         << ",\"dtype\":\"float32le\",\"shape\":[1," << frames
         << ",320],\"mode\":" << std::quoted(mode)
         << ",\"runtime\":" << std::quoted(real_base->GetVersionString()) << "}\n";
  if (!output) throw std::runtime_error("Cannot append diagnostic event");
}

OrtStatus* ORT_API_CALL diagnostic_run(
    OrtSession* session, const OrtRunOptions* options,
    const char* const* names, const OrtValue* const* values, size_t input_count,
    const char* const* output_names, size_t output_count, OrtValue** outputs) noexcept {
  if (input_count != 1 || output_count != 1 || !names || !names[0]
      || std::strcmp(names[0], "features") != 0 || !output_names
      || std::strcmp(output_names[0], "encoded") != 0) {
    return real_api->Run(session, options, names, values, input_count, output_names, output_count, outputs);
  }
  try {
    std::lock_guard<std::mutex> lock(encoder_mutex);
    const auto dimensions = shape(values[0]);
    if (dimensions.size() != 3 || dimensions[0] != 1 || dimensions[2] != 320
        || dimensions[1] <= 0 || dimensions[1] > 20000) {
      throw std::runtime_error("Unexpected encoder shape; refusing a guessed interception");
    }
    const size_t bytes = static_cast<size_t>(dimensions[1]) * 320 * sizeof(float);
    void* input_data = nullptr;
    check(real_api->GetTensorMutableData(const_cast<OrtValue*>(values[0]), &input_data));
    const size_t index = encoder_index++;
    const auto base = stem(index);
    const auto capture = std::filesystem::path(env("FUMO_DIAG_CAPTURE_DIR"));
    const auto mode = env("FUMO_DIAG_MODE");
    if (mode == "capture") {
      write(capture / (base + ".input.f32"), input_data, bytes);
      OrtStatus* status = real_api->Run(session, options, names, values, input_count, output_names, output_count, outputs);
      if (status) return status;
      if (shape(outputs[0]) != dimensions) throw std::runtime_error("Encoder output shape differs from captured input");
      void* data = nullptr;
      check(real_api->GetTensorMutableData(outputs[0], &data));
      write(capture / (base + ".cpu.f32"), data, bytes);
      log_event(index, dimensions[1], "original_cpu_capture");
      return nullptr;
    }
    if (mode != "replay") throw std::runtime_error("Unknown diagnostic mode");
    const auto expected = read(capture / (base + ".input.f32"));
    if (expected.size() != bytes || std::memcmp(expected.data(), input_data, bytes) != 0) {
      throw std::runtime_error("Replay input does not exactly match captured window " + std::to_string(index));
    }
    const auto replacement = std::filesystem::path(env("FUMO_DIAG_REPLAY_DIR")) / (base + ".output.f32");
    if (!std::filesystem::exists(replacement)) {
      OrtStatus* status = real_api->Run(session, options, names, values, input_count, output_names, output_count, outputs);
      if (!status) log_event(index, dimensions[1], "original_cpu_no_replay_file");
      return status;
    }
    const auto data = read(replacement);
    if (data.size() != bytes) throw std::runtime_error("Replay output has incorrect tensor size");
    if (outputs[0]) throw std::runtime_error("Unexpected preallocated SDK encoder output");
    OrtAllocator* allocator = nullptr;
    check(real_api->GetAllocatorWithDefaultOptions(&allocator));
    check(real_api->CreateTensorAsOrtValue(allocator, dimensions.data(), dimensions.size(),
                                         ONNX_TENSOR_ELEMENT_DATA_TYPE_FLOAT, &outputs[0]));
    void* destination = nullptr;
    check(real_api->GetTensorMutableData(outputs[0], &destination));
    std::memcpy(destination, data.data(), bytes);
    log_event(index, dimensions[1], "strict_recorded_tensor_replay");
    return nullptr;
  } catch (const std::exception& error) {
    std::fprintf(stderr, "FUMO_SDK_REPLAY_ERROR %s\n", error.what());
    return real_api->CreateStatus(ORT_FAIL, error.what());
  }
}
void initialize() {
  const auto path = env("FUMO_DIAG_ORT");
  void* library = dlopen(path.c_str(), RTLD_NOW | RTLD_LOCAL);
  if (!library) throw std::runtime_error(dlerror());
  const auto get_base = reinterpret_cast<const OrtApiBase* (*)()>(dlsym(library, "OrtGetApiBase"));
  if (!get_base) throw std::runtime_error("Explicit runtime lacks OrtGetApiBase");
  real_base = get_base();
  real_api = real_base->GetApi(ORT_API_VERSION);
  if (!real_api) throw std::runtime_error("Explicit runtime does not support the official API29 header");
  wrapped_api = *real_api;
  wrapped_api.Run = diagnostic_run;
  std::fprintf(stderr, "FUMO_SDK_REPLAY_BOUND runtime=%s api=%u\n", real_base->GetVersionString(), ORT_API_VERSION);
}
const OrtApi* ORT_API_CALL get_api(uint32_t version) noexcept {
  try {
    std::call_once(initialized, initialize);
    return real_base->GetApi(version) ? &wrapped_api : nullptr;
  } catch (const std::exception& error) {
    std::fprintf(stderr, "FUMO_SDK_REPLAY_INIT_ERROR %s\n", error.what());
    std::abort();
  }
}
const char* ORT_API_CALL get_version() noexcept {
  std::call_once(initialized, initialize);
  return real_base->GetVersionString();
}
const OrtApiBase wrapped_base{get_api, get_version};
}
extern "C" const OrtApiBase* ORT_API_CALL OrtGetApiBase() noexcept { return &wrapped_base; }
