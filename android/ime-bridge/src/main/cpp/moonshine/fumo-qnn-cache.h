// Copyright 2026 Fumo Keyboard contributors. SPDX-License-Identifier: MIT
#pragma once

#include <cstddef>
#include <cstdint>
#include <filesystem>
#include <memory>
#include <optional>
#include <string>

using FumoQnnHashFile = int (*)(const char *, char *, size_t);

namespace fumo_qnn {
// Matches ime-qnn-cache/src/bridge.rs. The table and hash function live as
// long as the process. A borrowed view lasts until the next lease mutation.
struct View { const uint8_t *data; size_t len; };
struct CacheApi {
  void *(*acquire)(const char *, const char *, uint64_t, size_t, uint64_t, FumoQnnHashFile);
  View (*directory)(const void *);
  View (*compatibility)(const void *);
  bool (*writable)(const void *);
  bool (*invalidate)(void *);
  bool (*publish)(void *, const uint8_t *, size_t);
  void (*finish)(void *);
  void (*release)(void *);
};

// A session retains this lease until after ORT releases the session. Only the
// provider can determine whether the validated compatibility bytes apply.
class ContextCacheLease {
 public:
  static std::unique_ptr<ContextCacheLease> acquire(
      const CacheApi *api, const std::filesystem::path &root, const std::string &key,
      uint64_t bucket, FumoQnnHashFile hash, size_t entries = 8,
      uint64_t bytes = 256ULL * 1024 * 1024) {
    if (!api || root.native().find('\0') != std::string::npos ||
        key.find('\0') != std::string::npos) return nullptr;
    auto result = std::unique_ptr<ContextCacheLease>(new ContextCacheLease(api));
    result->handle = api->acquire(root.c_str(), key.c_str(), bucket, entries, bytes, hash);
    if (!result->handle) return nullptr;
    return result;
  }
  ~ContextCacheLease() { if (handle) api->release(handle); }
  ContextCacheLease(const ContextCacheLease &) = delete;
  ContextCacheLease &operator=(const ContextCacheLease &) = delete;

  std::filesystem::path directory() const { return copy(api->directory(handle)); }
  std::filesystem::path model_path() const { return directory() / "model_ctx.onnx"; }
  std::optional<std::string> validated_compatibility() const {
    const auto bytes = api->compatibility(handle);
    if (!bytes.len) return std::nullopt;
    return copy(bytes);
  }
  bool writable() const { return api->writable(handle); }
  bool invalidate() { return api->invalidate(handle); }
  bool publish(const std::string &opaque) {
    return api->publish(handle, reinterpret_cast<const uint8_t *>(opaque.data()), opaque.size());
  }
  void finish() noexcept { api->finish(handle); }

 private:
  static std::string copy(View view) {
    return std::string(reinterpret_cast<const char *>(view.data), view.len);
  }
  explicit ContextCacheLease(const CacheApi *api) : api(api) {}
  const CacheApi *api;
  void *handle = nullptr;
};
}  // namespace fumo_qnn
