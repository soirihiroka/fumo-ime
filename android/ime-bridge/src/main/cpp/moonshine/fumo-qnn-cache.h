// Copyright 2026 Fumo Keyboard contributors. SPDX-License-Identifier: MIT
#pragma once

#include <cstddef>
#include <cstdint>
#include <filesystem>
#include <functional>
#include <memory>
#include <optional>
#include <string>

namespace fumo_qnn {
using HashFile = std::function<std::string(const std::filesystem::path &)>;

// Filesystem ownership only. The caller MUST separately require ORT's public
// COMPATIBLE result before loading a validated cached model. A live OrtSession
// retains its lease, and releases the session before destroying that lease.
class ContextCacheLease {
 public:
  static std::unique_ptr<ContextCacheLease> acquire(
      const std::filesystem::path &root, const std::string &key, uint64_t bucket,
      HashFile hash, size_t max_entries = 8,
      uint64_t max_bytes = 256ULL * 1024 * 1024);
  ~ContextCacheLease();
  ContextCacheLease(const ContextCacheLease &) = delete;
  ContextCacheLease &operator=(const ContextCacheLease &) = delete;

  const std::filesystem::path &directory() const;
  std::filesystem::path model_path() const;
  std::optional<std::string> validated_compatibility() const;
  // True only for an exclusive unpublished staging target. A valid published
  // entry requires successful invalidate() before files may be generated.
  bool writable() const;
  // Never replaces/deletes another active lease or an unknown/symlink file.
  bool invalidate();
  // A miss/invalidation exposes a private staging directory. The caller writes
  // complete generated files there, using relative external-data references.
  // Publish hashes/fsyncs every file and writes the manifest last, then atomically
  // renames the whole directory. directory()/model_path() then refer to final.
  bool publish(const std::string &opaque_compatibility);
  // End worker-only coordination/compilation; retain a shared live-entry lock.
  // Also cleans an unpublished staging entry. Idempotent and nonthrowing.
  void finish() noexcept;

 private:
  struct Impl;
  explicit ContextCacheLease(std::unique_ptr<Impl> impl);
  std::unique_ptr<Impl> impl_;
};
}  // namespace fumo_qnn
