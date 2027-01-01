// Copyright 2026 Fumo Keyboard contributors. SPDX-License-Identifier: MIT
#include "fumo-qnn-cache.h"
#include <openssl/evp.h>
#include <array>
#include <cassert>
#include <chrono>
#include <cstring>
#include <fstream>
#include <iomanip>
#include <iostream>
#include <poll.h>
#include <sstream>
#include <sys/wait.h>
#include <unistd.h>
#include <vector>

namespace fs = std::filesystem;
using fumo_qnn::ContextCacheLease;
extern "C" const fumo_qnn::CacheApi *fumo_test_cache_api();
const auto *api = fumo_test_cache_api();

std::string hash(const fs::path &path) {
  std::ifstream input(path, std::ios::binary);
  assert(input.good());
  auto *ctx = EVP_MD_CTX_new();
  assert(ctx && EVP_DigestInit_ex(ctx, EVP_sha256(), nullptr) == 1);
  std::array<char, 4096> buffer{};
  while (input.read(buffer.data(), buffer.size()) || input.gcount())
    assert(EVP_DigestUpdate(ctx, buffer.data(), static_cast<size_t>(input.gcount())) == 1);
  std::array<unsigned char, 32> digest{};
  unsigned int size = 0;
  assert(EVP_DigestFinal_ex(ctx, digest.data(), &size) == 1 && size == 32);
  EVP_MD_CTX_free(ctx);
  std::ostringstream output;
  for (auto byte : digest) output << std::hex << std::setw(2) << std::setfill('0') << unsigned(byte);
  return output.str();
}
int hash_file(const char *path, char *hex, size_t capacity) {
  try {
    auto result = hash(path);
    if (capacity <= result.size()) return -1;
    std::memcpy(hex, result.c_str(), result.size() + 1);
    return 0;
  } catch (...) { return -1; }
}
void write(const fs::path &path, const std::string &text) {
  std::ofstream output(path, std::ios::binary | std::ios::trunc);
  output << text;
  assert(output.good());
}
std::string key(int number) {
  std::ostringstream output;
  output << std::hex << std::setw(64) << std::setfill('0') << number;
  return output.str() + '-' + std::string(64, 'a');
}
std::string final_name(int number, unsigned bucket = 64) {
  return key(number) + "-b" + std::to_string(bucket);
}
void payload(ContextCacheLease &lease, size_t size = 32) {
  assert(lease.writable());
  write(lease.model_path(), std::string(size, 'm'));
  write(lease.directory() / "encoder-b64_QNN_hash.bin", "opaque-context-binary");
  write(lease.directory() / "encoder-weights.bin", "unchanged-original-weights");
}
std::unique_ptr<ContextCacheLease> published(const fs::path &root, int number,
                                          size_t entries = 8, uint64_t bytes = 256 * 1024 * 1024) {
  auto lease = ContextCacheLease::acquire(api, root, key(number), 64, hash_file, entries, bytes);
  assert(lease && !lease->validated_compatibility());
  payload(*lease);
  assert(lease->publish("opaque:v2:actual-htp-architecture"));
  lease->finish();
  return lease;
}
void close_inherited(int keep) {
  // fork inherits flock descriptors; close them to model an independent app
  // process, not a child accidentally keeping its parent's locks alive.
  for (int fd = 3; fd < 4096; ++fd) if (fd != keep) ::close(fd);
}
void check_child(pid_t pid) {
  int status = 0;
  assert(::waitpid(pid, &status, 0) == pid && WIFEXITED(status) && WEXITSTATUS(status) == 0);
}

void publication_and_readers(const fs::path &root) {
  auto first = ContextCacheLease::acquire(api, root, key(1), 64, hash_file);
  assert(first && first->writable());
  const auto staging = first->directory();
  assert(staging != root / final_name(1));
  assert(!fs::exists(root / final_name(1)));
  payload(*first);
  const std::string opaque("v2:htp\nopaque\0metadata", 22);
  assert(first->publish(opaque));
  assert(first->directory() == root / final_name(1) && !fs::exists(staging));
  first->finish();
  auto second = ContextCacheLease::acquire(api, root, key(1), 64, hash_file);
  assert(second && second->validated_compatibility() == opaque);
  assert(!second->writable());
  assert(!second->invalidate());  // First session's SH lease is still alive.
  second->finish();
  assert(!second->invalidate());  // No coordination may restart after finish.
  first.reset(); second.reset();
  auto exclusive = ContextCacheLease::acquire(api, root, key(1), 64, hash_file);
  assert(exclusive && exclusive->validated_compatibility() == opaque && !exclusive->writable());
  assert(exclusive->invalidate());
  assert(exclusive->writable());
  assert(!exclusive->validated_compatibility());
  payload(*exclusive);
  assert(exclusive->publish("new-compatible-version"));
}

void corruption_and_unknowns(const fs::path &root) {
  auto lease = published(root, 2);
  const auto final = lease->directory();
  lease.reset();
  write(final / "model_ctx.onnx", std::string(32, 'x'));  // Same size, different SHA.
  auto repaired = ContextCacheLease::acquire(api, root, key(2), 64, hash_file);
  assert(repaired && !repaired->validated_compatibility() && repaired->directory() != final);
  payload(*repaired); assert(repaired->publish("repaired")); repaired->finish();
  // A corrupt entry with another live reader may not be invalidated/deleted.
  write(final / "model_ctx.onnx", "corrupt-while-active");
  assert(!ContextCacheLease::acquire(api, root, key(2), 64, hash_file));
  assert(fs::exists(final / "model_ctx.onnx"));
  repaired.reset();
  auto next = ContextCacheLease::acquire(api, root, key(2), 64, hash_file);
  assert(next && !next->validated_compatibility());
  payload(*next); assert(next->publish("next")); next->finish(); next.reset();
  write(final / "notes.txt", "user or unknown content");
  assert(!ContextCacheLease::acquire(api, root, key(2), 64, hash_file));
  assert(fs::exists(final / "notes.txt") && fs::exists(final / "model_ctx.onnx"));
  auto normal = published(root, 3); normal.reset();
  fs::remove(root / final_name(3) / "manifest.v1");
  auto incomplete = ContextCacheLease::acquire(api, root, key(3), 64, hash_file);
  assert(!incomplete && fs::exists(root / final_name(3) / "model_ctx.onnx"));
  auto extra = published(root, 4); extra.reset();
  write(root / final_name(4) / "context-personal.onnx", "not in the ownership manifest");
  assert(!ContextCacheLease::acquire(api, root, key(4), 64, hash_file));
  assert(fs::exists(root / final_name(4) / "context-personal.onnx"));
}

void namespace_and_failure_safety(const fs::path &base) {
  const auto user = base / "user-model.bin";
  write(user, "original-user-model");
  const auto original = hash(user);
  const auto root = base / "cache";
  auto lease = ContextCacheLease::acquire(api, root, key(4), 64, hash_file);
  assert(lease);
  const auto staging = lease->directory();
  fs::create_symlink(user, lease->model_path());
  assert(!lease->publish("opaque"));
  lease.reset();
  assert(fs::is_symlink(staging / "model_ctx.onnx"));
  assert(hash(user) == original);
  fs::create_directory_symlink(root, base / "root-symlink");
  assert(!ContextCacheLease::acquire(api, base / "root-symlink", key(5), 64, hash_file));
  fs::create_directory_symlink(root, base / "parent-symlink");
  assert(!ContextCacheLease::acquire(api, base / "parent-symlink/nested", key(5), 64, hash_file));
  assert(!fs::exists(root / "nested"));
  assert(!ContextCacheLease::acquire(api, root, "../escape", 64, hash_file));
  assert(!ContextCacheLease::acquire(api, root, key(5), 65, hash_file));
  const auto unrelated = base / "unrelated";
  fs::create_directory(unrelated); write(unrelated / "model.onnx", "not owned");
  assert(!ContextCacheLease::acquire(api, unrelated, key(5), 64, hash_file));
  assert(fs::exists(unrelated / "model.onnx"));
  auto throwing = ContextCacheLease::acquire(api, root, key(6), 64,
      [](const char *, char *, size_t) { return -1; });
  assert(throwing); const auto temporary = throwing->directory();
  payload(*throwing); assert(!throwing->publish("opaque")); throwing.reset();
  assert(!fs::exists(temporary) && !fs::exists(root / final_name(6)));
  auto bad_hash = ContextCacheLease::acquire(api, root, key(7), 64,
      [](const char *, char *out, size_t) { std::strcpy(out, "not-a-sha256"); return 0; });
  assert(bad_hash); payload(*bad_hash); assert(!bad_hash->publish("opaque"));
}

void bounded_lru(const fs::path &root) {
  auto a = published(root, 10, 2); a.reset();
  auto b = published(root, 11, 2); b.reset();
  const auto old = fs::file_time_type::clock::now() - std::chrono::hours(1);
  fs::last_write_time(root / final_name(10) / "manifest.v1", old);
  fs::last_write_time(root / final_name(11) / "manifest.v1", old + std::chrono::minutes(1));
  auto touch = ContextCacheLease::acquire(api, root, key(10), 64, hash_file, 2);
  assert(touch && touch->validated_compatibility()); touch->finish(); touch.reset();
  fs::create_directory(root / "source-models"); write(root / "source-models/original.bin", "preserved");
  auto c = published(root, 12, 2); c.reset();
  assert(fs::exists(root / final_name(10)) && !fs::exists(root / final_name(11)));
  assert(fs::exists(root / "source-models/original.bin"));
  auto active_a = ContextCacheLease::acquire(api, root, key(10), 64, hash_file, 2); active_a->finish();
  auto active_c = ContextCacheLease::acquire(api, root, key(12), 64, hash_file, 2); active_c->finish();
  assert(!ContextCacheLease::acquire(api, root, key(13), 64, hash_file, 2));
  active_a.reset();
  auto replacement = published(root, 13, 2);
  assert(!fs::exists(root / final_name(10)) && fs::exists(root / final_name(12)));
  const auto budget_root = root.parent_path() / "small-budget";
  auto too_large = ContextCacheLease::acquire(api, budget_root, key(20), 64, hash_file, 8, 1024);
  assert(too_large); const auto staging = too_large->directory();
  payload(*too_large, 2048);
  assert(!too_large->publish("opaque")); too_large.reset();
  assert(!fs::exists(staging) && !fs::exists(budget_root / final_name(20)));
}

void process_coordination(const fs::path &root) {
  auto writer = ContextCacheLease::acquire(api, root, key(30), 64, hash_file);
  assert(writer); payload(*writer);
  int pipe_fd[2]; assert(::pipe(pipe_fd) == 0);
  const auto pid = ::fork(); assert(pid >= 0);
  if (pid == 0) {
    close_inherited(pipe_fd[1]);
    assert(::write(pipe_fd[1], "R", 1) == 1);
    auto reader = ContextCacheLease::acquire(api, root, key(30), 64, hash_file);
    assert(reader && reader->validated_compatibility() == "cross-process");
    reader->finish();
    assert(::write(pipe_fd[1], "D", 1) == 1);
    ::_exit(0);
  }
  ::close(pipe_fd[1]); char byte = 0;
  assert(::read(pipe_fd[0], &byte, 1) == 1 && byte == 'R');
  struct pollfd poll_fd{pipe_fd[0], POLLIN, 0};
  assert(::poll(&poll_fd, 1, 30) == 0);  // A real flock, no partial-cache exposure.
  assert(writer->publish("cross-process")); writer->finish();
  assert(::read(pipe_fd[0], &byte, 1) == 1 && byte == 'D');
  ::close(pipe_fd[0]); check_child(pid);
  writer.reset();
  // Simulate process death before publication. The next holder reclaims only
  // its own marked stage and still never exposes it as a validated cache hit.
  int crash_pipe[2]; assert(::pipe(crash_pipe) == 0);
  const auto crash = ::fork(); assert(crash >= 0);
  if (crash == 0) {
    close_inherited(crash_pipe[1]);
    auto interrupted = ContextCacheLease::acquire(api, root, key(31), 64, hash_file);
    assert(interrupted); payload(*interrupted);
    const auto path = interrupted->directory().string();
    assert(::write(crash_pipe[1], path.data(), path.size()) == static_cast<ssize_t>(path.size()));
    ::_exit(0);
  }
  ::close(crash_pipe[1]); std::array<char, 1024> path{};
  const auto count = ::read(crash_pipe[0], path.data(), path.size()); assert(count > 0);
  ::close(crash_pipe[0]); check_child(crash);
  const fs::path abandoned(std::string(path.data(), static_cast<size_t>(count)));
  assert(fs::exists(abandoned));
  auto recovered = ContextCacheLease::acquire(api, root, key(31), 64, hash_file);
  assert(recovered && !recovered->validated_compatibility() && !fs::exists(abandoned));
}

void global_default_limits(const fs::path &base) {
  const auto entries_root = base / "eight-entries";
  std::vector<std::unique_ptr<ContextCacheLease>> active;
  for (int number = 100; number < 108; ++number) active.push_back(published(entries_root, number));
  assert(!ContextCacheLease::acquire(api, entries_root, key(108), 64, hash_file));
  active.front().reset();
  auto ninth = published(entries_root, 108);
  assert(!fs::exists(entries_root / final_name(100)));
  for (int number = 101; number <= 108; ++number)
    assert(fs::exists(entries_root / final_name(number)));
  const auto bytes_root = base / "global-bytes";
  auto first = published(bytes_root, 200);
  uint64_t bytes = 0;
  for (const auto &entry : fs::directory_iterator(first->directory())) bytes += fs::file_size(entry.path());
  auto second = ContextCacheLease::acquire(api, bytes_root, key(201), 64, hash_file, 8, bytes + 32);
  assert(second); payload(*second);
  assert(!second->publish("opaque:v2:actual-htp-architecture"));
  second.reset();
  assert(fs::exists(bytes_root / final_name(200)) && !fs::exists(bytes_root / final_name(201)));
  first.reset();
  auto replacement = published(bytes_root, 201, 8, bytes + 32);
  assert(!fs::exists(bytes_root / final_name(200)));
}

int main(int argc, char **argv) {
  assert(argc == 2);
  const fs::path root(argv[1]);
  publication_and_readers(root / "publication");
  corruption_and_unknowns(root / "corruption");
  fs::create_directory(root / "namespace");
  namespace_and_failure_safety(root / "namespace");
  bounded_lru(root / "lru");
  process_coordination(root / "process");
  global_default_limits(root);
  std::cout << "QNN cache PASS: atomic publication, SHA corruption, active/shared leases, "
               "cross-process locks/crash recovery, LRU/byte limits, unknown/symlink preservation\n";
}
