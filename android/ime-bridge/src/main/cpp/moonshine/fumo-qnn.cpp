// Copyright 2026 Fumo Keyboard contributors. SPDX-License-Identifier: MIT
// Uses ONNX Runtime's public plugin EP API, never the NNAPI provider.
#include "fumo-qnn.h"
#include "fumo-qnn-encoder.h"

#include <algorithm>
#include <cstdio>
#include <cstring>
#include <stdexcept>
#include <string>

namespace {
constexpr const char *kProvider = "QNNExecutionProvider";
constexpr const char *kLibrary = "libonnxruntime_providers_qnn.so";
constexpr const char *kRequestedKey = "fumo.qnn.requested";
thread_local std::string last_error;

void checked(const OrtApi *api, OrtStatus *status) {
  if (status == nullptr) return;
  const char *message = api->GetErrorMessage(status);
  last_error = message == nullptr ? "Unknown QNN error" : message;
  api->ReleaseStatus(status);
  throw std::runtime_error(last_error);
}

const OrtEpDevice *find_device(const OrtApi *api, OrtEnv *environment) {
  const OrtEpDevice *const *devices = nullptr;
  size_t count = 0;
  checked(api, api->GetEpDevices(environment, &devices, &count));
  for (size_t i = 0; i < count; ++i) {
    const char *name = api->EpDevice_EpName(devices[i]);
    const auto *hardware = api->EpDevice_Device(devices[i]);
    if (name != nullptr && std::strcmp(name, kProvider) == 0 &&
        hardware != nullptr &&
        api->HardwareDevice_Type(hardware) == OrtHardwareDeviceType_NPU) {
      return devices[i];
    }
  }
  return nullptr;
}

const OrtEpDevice *register_device(const OrtApi *api, OrtEnv *environment) {
  if (const auto *existing = find_device(api, environment)) return existing;
  checked(api, api->RegisterExecutionProviderLibrary(environment, kProvider,
                                                     kLibrary));
  if (const auto *device = find_device(api, environment)) return device;
  last_error = "QNN plugin found no compatible Qualcomm HTP/NPU device";
  throw std::runtime_error(last_error);
}

std::string config_value(const OrtApi *api, const OrtSessionOptions *options,
                         const char *key) {
  int present = 0;
  checked(api, api->HasSessionConfigEntry(options, key, &present));
  if (present == 0) return {};
  size_t size = 0;
  checked(api, api->GetSessionConfigEntry(options, key, nullptr, &size));
  std::string value(size, '\0');
  checked(api, api->GetSessionConfigEntry(options, key, value.data(), &size));
  if (!value.empty() && value.back() == '\0') value.pop_back();
  return value;
}
}  // namespace

extern "C" const char *fumo_qnn_last_error() { return last_error.c_str(); }
void fumo_qnn_note_error(const char *message) { last_error = message ? message : ""; }

extern "C" int fumo_qnn_device_description(char *output, size_t capacity) {
  const OrtApi *api = OrtGetApiBase()->GetApi(ORT_API_VERSION);
  if (api == nullptr) return -1;
  OrtEnv *environment = nullptr;
  try {
    checked(api, api->CreateEnv(ORT_LOGGING_LEVEL_WARNING, "FumoQnnProbe",
                                 &environment));
    checked(api, api->DisableTelemetryEvents(environment));
    const auto *device = register_device(api, environment);
    std::string description = kProvider;
    description += " / ";
    const char *vendor = api->EpDevice_EpVendor(device);
    description += vendor == nullptr ? "Qualcomm" : vendor;
    const auto *metadata = api->EpDevice_EpMetadata(device);
    if (metadata != nullptr) {
      const char *const *keys = nullptr;
      const char *const *values = nullptr;
      size_t count = 0;
      api->GetKeyValuePairs(metadata, &keys, &values, &count);
      for (size_t i = 0; i < count; ++i) {
        description += " / ";
        description += keys[i];
        description += "=";
        description += values[i];
      }
    }
    api->ReleaseEnv(environment);
    environment = nullptr;
    if (output == nullptr || capacity <= description.size()) {
      last_error = "QNN description buffer too small";
      return -1;
    }
    std::memcpy(output, description.c_str(), description.size() + 1);
    return 0;
  } catch (const std::exception &error) {
    last_error = error.what();
    if (environment != nullptr) api->ReleaseEnv(environment);
    return -1;
  }
}

void fumo_configure_execution_providers(
    const OrtApi *api, OrtEnv *environment, OrtSessionOptions *options,
    const std::vector<std::string> &providers, const std::string &coreml_cache) {
  checked(api, api->DisableTelemetryEvents(environment));
  if (std::find(providers.begin(), providers.end(), "qnn") == providers.end()) {
    ort_configure_execution_providers(api, options, providers, coreml_cache);
    return;
  }
  // The original .ort graphs deliberately stay CPU. Only the validated ONNX
  // encoder buckets append QNN; registering it here would also alter the
  // frontend/adapter/decoder and cannot repartition serialized .ort sessions.
  checked(api, api->AddSessionConfigEntry(options, kRequestedKey, "1"));
}

bool fumo_qnn_is_requested(const OrtApi *api, const OrtSessionOptions *options) {
  return !config_value(api, options, kRequestedKey).empty();
}

void fumo_qnn_configure_encoder_options(const OrtApi *api, OrtEnv *environment,
                                         OrtSessionOptions *options) {
  const auto *device = register_device(api, environment);
  const char *keys[] = {"backend_path", "htp_performance_mode"};
  const char *values[] = {"libQnnHtp.so", "burst"};
  checked(api, api->SessionOptionsAppendExecutionProvider_V2(
                   options, environment, &device, 1, keys, values, 2));
}

OrtStatus *fumo_create_session_from_array(
    const OrtApi *api, const OrtEnv *environment, const void *model, size_t size,
    const OrtSessionOptions *options, OrtSession **session) {
  return api->CreateSessionFromArray(environment, model, size, options, session);
}
