// Copyright 2026 Fumo Keyboard contributors. SPDX-License-Identifier: MIT
#pragma once

#include "onnxruntime_c_api.h"
#include <cstddef>
#include <cstdint>

struct FumoQnnBucketAsset {
  uint64_t frames;
  const char *path;
  const char *sha256;
};

// Caller owns these strings only during the setter. The native adapter copies
// every value. The hash callback is a process-lifetime Rust function using the
// application's existing SHA-256 implementation, never a JNI/JNA callback.
using FumoQnnHashFile = int (*)(const char *path, char *hex, size_t capacity);
struct FumoQnnEncoderConfig {
  const FumoQnnBucketAsset *assets;
  size_t asset_count;
  const char *cache_root;
  const char *bundle_key;
  const char *device_key;
  const char *profile_directory;
  FumoQnnHashFile hash_file;
  const char *weights_path;
  const char *weights_sha256;
};

// Counts successful, consumed encoder results. A failed/discarded HTP run that
// is retried on the original CPU encoder increments cpu_runs, not qnn_runs.
// Assignment counts describe only the encoder bucket graphs, never the CPU
// frontend/adapter/decoder and never a percentage of the complete recognizer.
struct FumoQnnEncoderStats {
  uint64_t sessions;
  uint64_t qnn_nodes;
  uint64_t cpu_nodes;
  uint64_t qnn_partitions;
  uint64_t qnn_runs;
  uint64_t cpu_runs;
  uint64_t failed_qnn_runs;
  uint64_t context_cache_hits;
  uint64_t context_cache_misses;
  uint64_t session_load_ns;
  uint64_t compiled_session_ns;
  uint64_t cached_session_ns;
  uint64_t qnn_run_ns;
  uint64_t cpu_run_ns;
  uint64_t fallback_code;
};

enum FumoQnnFallback : uint64_t {
  FUMO_QNN_NO_FALLBACK = 0,
  FUMO_QNN_UNSUPPORTED_MODEL = 1,
  FUMO_QNN_UNSUPPORTED_SHAPE = 2,
  FUMO_QNN_SESSION_UNAVAILABLE = 3,
  FUMO_QNN_RUN_FAILED = 4,
};

struct FumoQnnEncoder;
extern "C" void fumo_qnn_set_encoder_config(const FumoQnnEncoderConfig *config);
FumoQnnEncoder *fumo_qnn_encoder_create(const OrtApi *api, OrtEnv *environment,
                                        OrtMemoryInfo *memory, bool requested);
void fumo_qnn_encoder_destroy(FumoQnnEncoder *encoder);
FumoQnnEncoderStats fumo_qnn_encoder_stats(FumoQnnEncoder *encoder);
OrtStatus *fumo_qnn_encoder_run(FumoQnnEncoder *encoder, const OrtApi *api,
                                OrtSession *original_cpu,
                                const OrtValue *features, OrtValue **encoded);

// Implemented by the existing provider adapter; only bucket options append the
// QNN EP. Registering an EP on the shared Env does not change the CPU options
// used for the original frontend/adapter/decoder/encoder fallback sessions.
void fumo_qnn_configure_encoder_options(const OrtApi *api, OrtEnv *environment,
                                         OrtSessionOptions *options);
bool fumo_qnn_is_requested(const OrtApi *api, const OrtSessionOptions *options);
