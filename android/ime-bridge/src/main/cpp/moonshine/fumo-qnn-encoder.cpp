// Copyright 2026 Fumo Keyboard contributors. SPDX-License-Identifier: MIT
#include "fumo-qnn-encoder.h"
#include "fumo-qnn.h"

#include <algorithm>
#include <chrono>
#include <cmath>
#include <cstring>
#include <filesystem>
#include <map>
#include <memory>
#include <mutex>
#include <optional>
#include <set>
#include <stdexcept>
#include <string>
#include <vector>

namespace {
using Clock = std::chrono::steady_clock;
uint64_t elapsed(Clock::time_point start) {
  return std::chrono::duration_cast<std::chrono::nanoseconds>(Clock::now() - start).count();
}
void checked(const OrtApi *api, OrtStatus *status) {
  if (!status) return;
  const std::string message = api->GetErrorMessage(status);
  api->ReleaseStatus(status);
  throw std::runtime_error(message);
}
bool hex_digest(const std::string &value) {
  return value.size() == 64 && std::all_of(value.begin(), value.end(), [](char c) {
    return (c >= '0' && c <= '9') || (c >= 'a' && c <= 'f');
  });
}
struct Asset { uint64_t frames; std::string path; std::string sha256; };
struct Config {
  std::vector<Asset> assets;
  std::string cache_root, bundle_key, device_key, profile_directory;
  std::string weights_path, weights_sha256;
  FumoQnnHashFile hash_file = nullptr;
  const fumo_qnn::CacheApi *cache_api = nullptr;
};
thread_local std::optional<Config> configuration;
struct Value {
  const OrtApi *api; OrtValue *value = nullptr;
  ~Value() { if (value) api->ReleaseValue(value); }
};
struct Shape {
  const OrtApi *api; OrtTensorTypeAndShapeInfo *value = nullptr;
  ~Shape() { if (value) api->ReleaseTensorTypeAndShapeInfo(value); }
};
struct Options {
  const OrtApi *api; OrtSessionOptions *value = nullptr;
  ~Options() { if (value) api->ReleaseSessionOptions(value); }
};
struct AllocatedText {
  const OrtApi *api; OrtAllocator *allocator; char *value = nullptr;
  ~AllocatedText() {
    if (value) if (auto *status = api->AllocatorFree(allocator, value)) api->ReleaseStatus(status);
  }
};
struct Session {
  const OrtApi *api; OrtSession *value = nullptr;
  std::vector<float> input;
  std::unique_ptr<fumo_qnn::ContextCacheLease> cache;
  ~Session() { if (value) api->ReleaseSession(value); }
};
std::string hash(const Config &config, const std::filesystem::path &path) {
  char result[65]{};
  if (!config.hash_file || config.hash_file(path.c_str(), result, sizeof(result)) != 0 ||
      !hex_digest(result)) throw std::runtime_error("QNN asset/cache SHA-256 verification failed");
  return result;
}
}  // namespace

extern "C" void fumo_qnn_set_encoder_config_v2(const FumoQnnEncoderConfig *input) {
  configuration.reset();
  if (!input) return;
  try {
    Config copy;
    if (!input->assets || input->asset_count == 0 || input->asset_count > 4 ||
        !input->cache_root || !input->bundle_key || !input->device_key || !input->hash_file ||
        !input->weights_path || !input->weights_sha256) return;
    copy.cache_root = input->cache_root;
    copy.bundle_key = input->bundle_key;
    copy.device_key = input->device_key;
    copy.profile_directory = input->profile_directory ? input->profile_directory : "";
    copy.hash_file = input->hash_file;
    copy.cache_api = input->cache_api;
    copy.weights_path = input->weights_path; copy.weights_sha256 = input->weights_sha256;
    if (!hex_digest(copy.bundle_key) || !hex_digest(copy.device_key) || !hex_digest(copy.weights_sha256) ||
        !std::filesystem::path(copy.weights_path).is_absolute()) return;
    for (size_t i = 0; i < input->asset_count; ++i) {
      const auto &asset = input->assets[i];
      if (!asset.path || !asset.sha256 ||
          (asset.frames != 64 && asset.frames != 136 && asset.frames != 256 && asset.frames != 512) ||
          !hex_digest(asset.sha256) || !std::filesystem::path(asset.path).is_absolute()) return;
      copy.assets.push_back({asset.frames, asset.path, asset.sha256});
    }
    std::sort(copy.assets.begin(), copy.assets.end(), [](const Asset &a, const Asset &b) { return a.frames < b.frames; });
    for (size_t i = 1; i < copy.assets.size(); ++i)
      if (copy.assets[i - 1].frames == copy.assets[i].frames) return;
    configuration = std::move(copy);
  } catch (...) { configuration.reset(); }
}

struct FumoQnnEncoder {
  const OrtApi *api;
  OrtEnv *environment;            // Borrowed; owner destroys us before Env.
  OrtMemoryInfo *memory;          // Borrowed for synchronous CPU input views.
  std::optional<Config> config;
  std::mutex mutex;
  std::map<uint64_t, std::unique_ptr<Session>> sessions;
  std::set<uint64_t> unavailable;
  FumoQnnEncoderStats stats{};
  std::string last_error;

  FumoQnnEncoder(const OrtApi *a, OrtEnv *env, OrtMemoryInfo *mem)
      : api(a), environment(env), memory(mem), config(configuration) {}

  bool compatible(const std::string &information) {
    if (information.empty() || information.find('\0') != std::string::npos) return false;
    const OrtEpDevice *const *devices = nullptr; size_t count = 0;
    checked(api, api->GetEpDevices(environment, &devices, &count));
    for (size_t i = 0; i < count; ++i) {
      const char *name = api->EpDevice_EpName(devices[i]);
      const auto *hardware = api->EpDevice_Device(devices[i]);
      if (!name || std::strcmp(name, "QNNExecutionProvider") != 0 ||
          !hardware || api->HardwareDevice_Type(hardware) != OrtHardwareDeviceType_NPU) continue;
      OrtCompiledModelCompatibility status = OrtCompiledModelCompatibility_EP_NOT_APPLICABLE;
      checked(api, api->GetModelCompatibilityForEpDevices(&devices[i], 1, information.c_str(), &status));
      // Both are explicitly supported by the public API. Default automatic
      // SoC/VTCM selection may report PREFER_RECOMPILATION even for a context
      // just compiled on this device; this is never described as optimal.
      return status == OrtCompiledModelCompatibility_EP_SUPPORTED_OPTIMAL ||
             status == OrtCompiledModelCompatibility_EP_SUPPORTED_PREFER_RECOMPILATION;
    }
    return false;
  }

  std::optional<std::string> compatibility(const std::filesystem::path &path) {
    OrtAllocator *allocator = nullptr;
    checked(api, api->GetAllocatorWithDefaultOptions(&allocator));
    AllocatedText value{api, allocator};
    checked(api, api->GetCompatibilityInfoFromModel(path.c_str(), "QNNExecutionProvider", allocator, &value.value));
    if (!value.value) return std::nullopt;
    std::string copy(value.value);
    if (copy.empty() || copy.size() > 65536) return std::nullopt;
    return copy;
  }

  void assignments(OrtSession *session) {
    const OrtEpAssignedSubgraph *const *subgraphs = nullptr;
    size_t count = 0;
    checked(api, api->Session_GetEpGraphAssignmentInfo(session, &subgraphs, &count));
    uint64_t qnn = 0, cpu = 0, partitions = 0;
    for (size_t i = 0; i < count; ++i) {
      const char *name = nullptr;
      const OrtEpAssignedNode *const *nodes = nullptr;
      size_t size = 0;
      checked(api, api->EpAssignedSubgraph_GetEpName(subgraphs[i], &name));
      checked(api, api->EpAssignedSubgraph_GetNodes(subgraphs[i], &nodes, &size));
      if (name && std::strcmp(name, "QNNExecutionProvider") == 0) { qnn += size; ++partitions; }
      else cpu += size;
    }
    if (qnn == 0) throw std::runtime_error("Encoder session contains no QNN work");
    stats.qnn_nodes += qnn; stats.cpu_nodes += cpu;
    stats.qnn_partitions += partitions; ++stats.sessions;
  }

  Session &load(const Asset &asset) {
    if (unavailable.count(asset.frames)) throw std::runtime_error("QNN bucket previously failed in this transcriber");
    if (auto found = sessions.find(asset.frames); found != sessions.end()) return *found->second;
    const auto start = Clock::now();
    // On every exceptional exit the OrtSession must die before its lease.
    std::unique_ptr<fumo_qnn::ContextCacheLease> lease;
    auto session = std::make_unique<Session>(); session->api = api;
    if (hash(*config, asset.path) != asset.sha256) throw std::runtime_error("QNN graph changed after validation");
    if (hash(*config, config->weights_path) != config->weights_sha256)
      throw std::runtime_error("QNN shared weights changed after validation");
    auto create = [&](const std::filesystem::path &model, const std::filesystem::path &context) {
      Options options{api}; checked(api, api->CreateSessionOptions(&options.value));
      checked(api, api->SetSessionGraphOptimizationLevel(options.value, ORT_DISABLE_ALL));
      checked(api, api->SetIntraOpNumThreads(options.value, 1));
      checked(api, api->AddSessionConfigEntry(options.value, "session.load_model_format", "ONNX"));
      checked(api, api->AddSessionConfigEntry(options.value, "session.record_ep_graph_assignment_info", "1"));
      fumo_qnn_configure_encoder_options(api, environment, options.value);
      if (!context.empty()) {
        checked(api, api->AddSessionConfigEntry(options.value, "ep.context_enable", "1"));
        checked(api, api->AddSessionConfigEntry(options.value, "ep.context_embed_mode", "0"));
        checked(api, api->AddSessionConfigEntry(options.value, "ep.context_file_path", context.c_str()));
      }
      if (!config->profile_directory.empty()) {
        std::filesystem::create_directories(config->profile_directory);
        const auto stamp = std::chrono::duration_cast<std::chrono::nanoseconds>(Clock::now().time_since_epoch()).count();
        const std::string prefix = config->profile_directory + "/speech-qnn-" + std::to_string(stamp) +
                                   "-b" + std::to_string(asset.frames);
        checked(api, api->EnableProfiling(options.value, prefix.c_str()));
      }
      checked(api, api->CreateSession(environment, model.c_str(), options.value, &session->value));
      assignments(session->value);
    };
    lease = fumo_qnn::ContextCacheLease::acquire(config->cache_api, config->cache_root,
        config->bundle_key + "-" + config->device_key, asset.frames,
        config->hash_file);
    bool hit = false;
    if (lease) {
      try {
        const auto info = lease->validated_compatibility();
        // Device registration/options must exist before the compatibility API.
        Options registration{api}; checked(api, api->CreateSessionOptions(&registration.value));
        fumo_qnn_configure_encoder_options(api, environment, registration.value);
        if (info && compatible(*info)) { create(lease->model_path(), {}); hit = true; }
      } catch (...) {
        if (session->value) { api->ReleaseSession(session->value); session->value = nullptr; }
      }
    }
    const bool persistable = lease && !hit && (lease->writable() || lease->invalidate()) && lease->writable();
    if (!hit) {
      const auto compile_start = Clock::now();
      const auto context = persistable ? lease->model_path() : std::filesystem::path{};
      create(asset.path, context);
      stats.compiled_session_ns += elapsed(compile_start);
      ++stats.context_cache_misses;
      if (persistable) {
        try {
          const auto info = compatibility(lease->model_path());
          if (info && compatible(*info)) {
            const auto target = lease->directory() / "encoder-weights.bin";
            std::error_code link_error;
            std::filesystem::create_hard_link(config->weights_path, target, link_error);
            if (link_error) std::filesystem::copy_file(config->weights_path, target,
                                                       std::filesystem::copy_options::overwrite_existing);
            if (hash(*config, target) != config->weights_sha256) throw std::runtime_error("Cached external weights changed");
            lease->publish(*info);
          }
        } catch (...) {
          // Persistence is optional: a cache IO/compatibility error must not
          // discard a correctly initialized live source-graph HTP session.
        }
      }
    } else {
      ++stats.context_cache_hits;
      stats.cached_session_ns += elapsed(start);
    }
    if (lease) { lease->finish(); session->cache = std::move(lease); }
    session->input.resize(asset.frames * 320);
    stats.session_load_ns += elapsed(start);
    auto &result = *session;
    sessions.emplace(asset.frames, std::move(session));
    return result;
  }
};

FumoQnnEncoder *fumo_qnn_encoder_create(const OrtApi *api, OrtEnv *environment,
                                        OrtMemoryInfo *memory, bool requested) {
  if (!requested) return nullptr;
  try { return new FumoQnnEncoder(api, environment, memory); }
  catch (...) { return nullptr; }
}
void fumo_qnn_encoder_destroy(FumoQnnEncoder *encoder) { delete encoder; }
FumoQnnEncoderStats fumo_qnn_encoder_stats(FumoQnnEncoder *encoder) {
  if (!encoder) return {};
  std::lock_guard<std::mutex> lock(encoder->mutex);
  fumo_qnn_note_error(encoder->last_error.c_str());
  return encoder->stats;
}

OrtStatus *fumo_qnn_encoder_run(FumoQnnEncoder *encoder, const OrtApi *api,
                                OrtSession *original_cpu,
                                const OrtValue *features, OrtValue **encoded) {
  const char *input_names[] = {"features"}; const char *output_names[] = {"encoded"};
  auto cpu = [&]() {
    const auto start = Clock::now();
    auto *status = api->Run(original_cpu, nullptr, input_names, &features, 1, output_names, 1, encoded);
    if (encoder && status == nullptr) { ++encoder->stats.cpu_runs; encoder->stats.cpu_run_ns += elapsed(start); }
    return status;
  };
  if (!encoder) return cpu();
  std::lock_guard<std::mutex> lock(encoder->mutex);
  if (!encoder->config) {
    encoder->stats.fallback_code = FUMO_QNN_UNSUPPORTED_MODEL;
    encoder->last_error = "No validated QNN representation for this installed model";
    return cpu();
  }
  uint64_t bucket = 0;
  bool invoked = false;
  try {
    Shape shape{api}; checked(api, api->GetTensorTypeAndShape(features, &shape.value));
    ONNXTensorElementDataType type;
    checked(api, api->GetTensorElementType(shape.value, &type));
    size_t rank = 0; checked(api, api->GetDimensionsCount(shape.value, &rank));
    std::vector<int64_t> dimensions(rank);
    checked(api, api->GetDimensions(shape.value, dimensions.data(), rank));
    if (!encoded || *encoded || type != ONNX_TENSOR_ELEMENT_DATA_TYPE_FLOAT || rank != 3 ||
        dimensions[0] != 1 || dimensions[2] != 320 || dimensions[1] <= 0 ||
        dimensions[1] > 512 || dimensions[1] % 4 != 0) {
      encoder->stats.fallback_code = FUMO_QNN_UNSUPPORTED_SHAPE;
      encoder->last_error = "QNN encoder requires float32 [1,N,320] with N divisible by four and at most 512";
      return cpu();
    }
    int64_t n = dimensions[1];
    const auto asset = std::find_if(encoder->config->assets.begin(), encoder->config->assets.end(),
                                   [n](const Asset &a) { return a.frames >= static_cast<uint64_t>(n); });
    if (asset == encoder->config->assets.end()) {
      encoder->stats.fallback_code = FUMO_QNN_UNSUPPORTED_SHAPE;
      encoder->last_error = "No validated QNN bucket covers this encoder window";
      return cpu();
    }
    bucket = asset->frames;
    auto &session = encoder->load(*asset);
    const auto start = Clock::now();
    void *data = nullptr; checked(api, api->GetTensorMutableData(const_cast<OrtValue *>(features), &data));
    const size_t count = static_cast<size_t>(n) * 320;
    std::copy_n(static_cast<const float *>(data), count, session.input.data());
    std::fill(session.input.begin() + count, session.input.end(), 0.0f);
    const int64_t padded_shape[] = {1, static_cast<int64_t>(bucket), 320};
    Value padded{api}, valid{api}, output{api}, result{api};
    checked(api, api->CreateTensorWithDataAsOrtValue(encoder->memory, session.input.data(),
        session.input.size() * sizeof(float), padded_shape, 3, ONNX_TENSOR_ELEMENT_DATA_TYPE_FLOAT, &padded.value));
    checked(api, api->CreateTensorWithDataAsOrtValue(encoder->memory, &n, sizeof(n),
        nullptr, 0, ONNX_TENSOR_ELEMENT_DATA_TYPE_INT64, &valid.value));
    const char *names[] = {"features", "fumo_valid_frames"};
    const OrtValue *inputs[] = {padded.value, valid.value};
    invoked = true;
    checked(api, api->Run(session.value, nullptr, names, inputs, 2, output_names, 1, &output.value));
    Shape output_shape{api}; checked(api, api->GetTensorTypeAndShape(output.value, &output_shape.value));
    size_t output_rank = 0; checked(api, api->GetDimensionsCount(output_shape.value, &output_rank));
    std::vector<int64_t> actual(output_rank);
    checked(api, api->GetDimensions(output_shape.value, actual.data(), output_rank));
    checked(api, api->GetTensorElementType(output_shape.value, &type));
    if (actual != std::vector<int64_t>({1, static_cast<int64_t>(bucket), 320}) ||
        type != ONNX_TENSOR_ELEMENT_DATA_TYPE_FLOAT) throw std::runtime_error("Unexpected HTP encoder output shape/type");
    checked(api, api->GetTensorMutableData(output.value, &data));
    const auto *values = static_cast<const float *>(data);
    if (!std::all_of(values, values + count, [](float v) { return std::isfinite(v); }))
      throw std::runtime_error("Nonfinite HTP encoder output");
    OrtAllocator *allocator = nullptr; checked(api, api->GetAllocatorWithDefaultOptions(&allocator));
    checked(api, api->CreateTensorAsOrtValue(allocator, dimensions.data(), dimensions.size(),
                                           ONNX_TENSOR_ELEMENT_DATA_TYPE_FLOAT, &result.value));
    void *destination = nullptr; checked(api, api->GetTensorMutableData(result.value, &destination));
    std::memcpy(destination, values, count * sizeof(float));
    *encoded = result.value; result.value = nullptr;
    ++encoder->stats.qnn_runs; encoder->stats.qnn_run_ns += elapsed(start);
    return nullptr;
  } catch (const std::exception &error) {
    if (bucket) encoder->unavailable.insert(bucket);
    if (invoked) ++encoder->stats.failed_qnn_runs;
    encoder->stats.fallback_code = invoked ? FUMO_QNN_RUN_FAILED : FUMO_QNN_SESSION_UNAVAILABLE;
    encoder->last_error = error.what();
    // All temporary values/statuses are released during stack unwinding. The
    // caller's original tensor and output slot remain untouched until success.
    return cpu();
  } catch (...) {
    if (bucket) encoder->unavailable.insert(bucket);
    if (invoked) ++encoder->stats.failed_qnn_runs;
    encoder->stats.fallback_code = invoked ? FUMO_QNN_RUN_FAILED : FUMO_QNN_SESSION_UNAVAILABLE;
    encoder->last_error = "Unknown QNN encoder failure";
    return cpu();
  }
}
