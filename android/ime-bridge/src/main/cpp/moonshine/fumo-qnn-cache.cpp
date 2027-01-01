// Copyright 2026 Fumo Keyboard contributors. SPDX-License-Identifier: MIT
#include "fumo-qnn-cache.h"

#include <algorithm>
#include <atomic>
#include <cerrno>
#include <cstring>
#include <fcntl.h>
#include <fstream>
#include <map>
#include <set>
#include <sstream>
#include <stdexcept>
#include <sys/file.h>
#include <sys/stat.h>
#include <unistd.h>
#include <utility>
#include <vector>

namespace fumo_qnn {
namespace {
namespace fs = std::filesystem;
constexpr const char *kOwner = "FUMO_QNN_CONTEXT_CACHE_V1\n";
constexpr const char *kManifest = "FUMO_QNN_CONTEXT_MANIFEST_V1";
constexpr size_t kMaxFiles = 64;
constexpr uint64_t kMaxMetadata = 1024 * 1024;
std::atomic<uint64_t> serial{0};

struct Fd {
  int value = -1;
  Fd() = default;
  explicit Fd(int fd) : value(fd) {}
  ~Fd() { if (value >= 0) ::close(value); }
  Fd(const Fd &) = delete;
  Fd &operator=(const Fd &) = delete;
  Fd(Fd &&other) noexcept : value(std::exchange(other.value, -1)) {}
  Fd &operator=(Fd &&other) noexcept {
    if (value >= 0) ::close(value);
    value = std::exchange(other.value, -1);
    return *this;
  }
};

void require(bool condition) {
  if (!condition) throw std::runtime_error("Invalid QNN context cache entry");
}
bool digest(const std::string &text) {
  return text.size() == 64 && std::all_of(text.begin(), text.end(), [](char c) {
    return (c >= '0' && c <= '9') || (c >= 'a' && c <= 'f');
  });
}
bool identity(const std::string &key) {
  return digest(key) || (key.size() == 129 && key[64] == '-' &&
                        digest(key.substr(0, 64)) && digest(key.substr(65)));
}
bool bucket_ok(uint64_t bucket) {
  return bucket == 64 || bucket == 136 || bucket == 256 || bucket == 512;
}
bool entry_name(const std::string &name) {
  const auto separator = name.rfind("-b");
  if (separator == std::string::npos || !identity(name.substr(0, separator))) return false;
  const auto suffix = name.substr(separator + 2);
  return suffix == "64" || suffix == "136" || suffix == "256" || suffix == "512";
}
bool generated_name(const std::string &name) {
  if (name.empty() || name.size() > 200 || !std::all_of(name.begin(), name.end(), [](char c) {
        return (c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z') ||
               (c >= '0' && c <= '9') || c == '-' || c == '_' || c == '.';
      })) return false;
  if (name == "encoder-weights.bin") return true;
  const auto dot = name.rfind('.');
  if (dot == std::string::npos || (name.substr(dot) != ".onnx" && name.substr(dot) != ".bin")) return false;
  if (name.rfind("model_ctx", 0) == 0 || name.rfind("context", 0) == 0) return true;
  for (const auto *bucket : {"64", "136", "256", "512"}) {
    if (name.rfind(std::string("encoder-b") + bucket + "_QNN_", 0) == 0 &&
        name.substr(dot) == ".bin") return true;
  }
  return false;
}
bool managed_name(const std::string &name) {
  return generated_name(name) || name == "owner.v1" || name == "compatibility.txt" ||
         name == "manifest.v1" || name == ".manifest.tmp";
}
bool regular(const fs::path &path) {
  return fs::symlink_status(path).type() == fs::file_type::regular;
}
Fd open_file(const fs::path &path, int flags, mode_t mode = 0600) {
  Fd fd(::open(path.c_str(), flags | O_CLOEXEC | O_NOFOLLOW, mode));
  require(fd.value >= 0);
  struct stat info{};
  require(::fstat(fd.value, &info) == 0 && S_ISREG(info.st_mode));
  return fd;
}
bool flock_retry(int fd, int operation) {
  int result;
  do { result = ::flock(fd, operation); } while (result != 0 && errno == EINTR);
  return result == 0;
}
Fd lock_file(const fs::path &path, int operation) {
  auto fd = open_file(path, O_RDWR | O_CREAT);
  require(flock_retry(fd.value, operation));
  return fd;
}
void sync_directory(const fs::path &directory) {
  Fd fd(::open(directory.c_str(), O_RDONLY | O_DIRECTORY | O_CLOEXEC | O_NOFOLLOW));
  require(fd.value >= 0 && ::fsync(fd.value) == 0);
}
std::string read(const fs::path &path, uint64_t limit = kMaxMetadata) {
  auto fd = open_file(path, O_RDONLY);
  struct stat info{};
  require(::fstat(fd.value, &info) == 0 && info.st_size >= 0 &&
          static_cast<uint64_t>(info.st_size) <= limit);
  std::string text(static_cast<size_t>(info.st_size), '\0');
  size_t done = 0;
  while (done < text.size()) {
    const auto count = ::read(fd.value, text.data() + done, text.size() - done);
    if (count < 0 && errno == EINTR) continue;
    require(count > 0);
    done += static_cast<size_t>(count);
  }
  return text;
}
void write(const fs::path &path, const std::string &text) {
  auto fd = open_file(path, O_WRONLY | O_CREAT | O_EXCL);
  size_t done = 0;
  while (done < text.size()) {
    const auto count = ::write(fd.value, text.data() + done, text.size() - done);
    if (count < 0 && errno == EINTR) continue;
    require(count > 0);
    done += static_cast<size_t>(count);
  }
  require(::fsync(fd.value) == 0);
}
bool owned(const fs::path &directory) {
  try {
    return fs::symlink_status(directory).type() == fs::file_type::directory &&
           read(directory / "owner.v1") == kOwner;
  } catch (...) { return false; }
}
// Validate the complete immediate namespace before deleting anything. Unknown
// files, directories, and symlinks are never followed, unlinked, or recursed.
bool safe_contents(const fs::path &directory, uint64_t *bytes = nullptr) {
  try {
    if (!owned(directory)) return false;
    uint64_t total = 0;
    size_t count = 0;
    std::set<std::string> names;
    for (const auto &entry : fs::directory_iterator(directory)) {
      if (++count > kMaxFiles || !managed_name(entry.path().filename().string()) ||
          !regular(entry.path())) return false;
      names.insert(entry.path().filename().string());
      const auto size = fs::file_size(entry.path());
      require(size <= UINT64_MAX - total);
      total += size;
    }
    if (names.count("manifest.v1")) {
      // A published inventory is also our deletion authority. A new file with
      // even a provider-looking basename is unknown unless the manifest owns it.
      std::istringstream input(read(directory / "manifest.v1"));
      std::string line, key, bucket;
      require(bool(std::getline(input, line)) && line == kManifest &&
              bool(std::getline(input, key)) && identity(key) &&
              bool(std::getline(input, bucket)) &&
              (bucket == "64" || bucket == "136" || bucket == "256" || bucket == "512"));
      std::set<std::string> declared{"manifest.v1"};
      while (std::getline(input, line)) {
        const auto first = line.find('\t'), second = line.find('\t', first == std::string::npos ? 0 : first + 1);
        require(first != std::string::npos && first > 0 && second != std::string::npos);
        const auto size = line.substr(0, first), sha = line.substr(first + 1, second - first - 1);
        const auto name = line.substr(second + 1);
        require(std::all_of(size.begin(), size.end(), [](char c) { return c >= '0' && c <= '9'; }) &&
                digest(sha) && managed_name(name) && name != "manifest.v1" && name != ".manifest.tmp" &&
                declared.insert(name).second);
        require(declared.size() <= kMaxFiles);
      }
      require(names == declared && declared.count("owner.v1") && declared.count("compatibility.txt"));
    } else {
      // An interrupted, marked staging directory is ours. A final directory
      // without its authority manifest is not assumed safe to delete.
      require(directory.filename().string().rfind(".stage-", 0) == 0);
    }
    if (bytes) *bytes = total;
    return true;
  } catch (...) { return false; }
}
bool remove_owned(const fs::path &directory) {
  if (!safe_contents(directory)) return false;
  for (const auto &entry : fs::directory_iterator(directory)) fs::remove(entry.path());
  return fs::remove(directory);
}
void safe_root(const fs::path &root) {
  require(root.is_absolute() && root == root.lexically_normal() && root != root.root_path());
  fs::path current;
  for (const auto &part : root) {
    current /= part;
    std::error_code error;
    const auto status = fs::symlink_status(current, error);
    if (status.type() == fs::file_type::not_found || error == std::errc::no_such_file_or_directory) {
      require(::mkdir(current.c_str(), 0700) == 0 || errno == EEXIST);
    }
    require(fs::symlink_status(current).type() == fs::file_type::directory);
  }
}
struct Record { uint64_t size; std::string sha; };
std::map<std::string, Record> inventory(const fs::path &directory, const HashFile &hash) {
  require(safe_contents(directory));
  std::map<std::string, Record> result;
  for (const auto &entry : fs::directory_iterator(directory)) {
    const auto name = entry.path().filename().string();
    if (name == "manifest.v1" || name == ".manifest.tmp") continue;
    auto fd = open_file(entry.path(), O_RDONLY);
    struct stat before{}, after{};
    require(::fstat(fd.value, &before) == 0 && before.st_size >= 0);
    require(::fsync(fd.value) == 0);
    const auto sha = hash(entry.path());
    require(digest(sha) && ::fstat(fd.value, &after) == 0 && before.st_size == after.st_size &&
            before.st_mtim.tv_sec == after.st_mtim.tv_sec && before.st_mtim.tv_nsec == after.st_mtim.tv_nsec);
    result.emplace(name, Record{static_cast<uint64_t>(before.st_size), sha});
  }
  require(result.count("model_ctx.onnx") && result.at("model_ctx.onnx").size > 0 &&
          result.count("owner.v1") && result.count("compatibility.txt"));
  return result;
}
std::string manifest(const std::string &key, uint64_t bucket,
                     const std::map<std::string, Record> &files) {
  std::ostringstream output;
  output << kManifest << '\n' << key << '\n' << bucket << '\n';
  for (const auto &[name, record] : files)
    output << record.size << '\t' << record.sha << '\t' << name << '\n';
  return output.str();
}
std::optional<std::string> validate(const fs::path &directory, const std::string &key,
                                  uint64_t bucket, const HashFile &hash) {
  try {
    const auto files = inventory(directory, hash);
    require(read(directory / "manifest.v1") == manifest(key, bucket, files));
    auto compatibility = read(directory / "compatibility.txt");
    require(!compatibility.empty());
    return compatibility;
  } catch (...) { return std::nullopt; }
}
}  // namespace

struct ContextCacheLease::Impl {
  fs::path root, final, current, lock_path;
  std::string key, name;
  uint64_t bucket = 0, max_bytes = 0;
  size_t max_entries = 0;
  HashFile hash;
  Fd root_lock, entry_lock;
  bool exclusive = false, staging = false, finished = false;
  std::optional<std::string> compatibility;

  ~Impl() {
    try {
      if (root_lock.value >= 0 && exclusive && !fs::exists(fs::symlink_status(final)))
        fs::remove(lock_path);
    } catch (...) {}
  }

  void coordinate() {
    if (root_lock.value < 0) root_lock = lock_file(root / ".coordination.lock", LOCK_EX);
  }
  bool make_exclusive() {
    if (exclusive) return true;
    if (flock_retry(entry_lock.value, LOCK_EX | LOCK_NB)) { exclusive = true; return true; }
    // Linux lock conversion can drop this fd's prior shared lock on failure.
    // Root coordination excludes a competing new writer while we restore it.
    require(flock_retry(entry_lock.value, LOCK_SH));
    return false;
  }
  void new_staging() {
    current = root / (".stage-" + name + "-" + std::to_string(::getpid()) + "-" +
                      std::to_string(serial.fetch_add(1)));
    require(::mkdir(current.c_str(), 0700) == 0);
    staging = true;
    try {
      write(current / "owner.v1", kOwner);
    } catch (...) {
      // This newly created private namespace has not been given to the caller.
      // A failed first write may leave a partial marker; remove only that file
      // and the empty directory, never recurse into unexpected contents.
      std::error_code error;
      if (regular(current / "owner.v1")) fs::remove(current / "owner.v1", error);
      fs::remove(current, error);
      staging = false;
      current = final;
      throw;
    }
  }
  struct Candidate { fs::path path; std::string name; uint64_t bytes; fs::file_time_type access; };
  bool trim(size_t reserved_entries, uint64_t reserved_bytes) {
    std::vector<Candidate> entries;
    size_t total_entries = reserved_entries;
    uint64_t total_bytes = reserved_bytes;
    for (const auto &entry : fs::directory_iterator(root)) {
      const auto basename = entry.path().filename().string();
      if (entry.path() == current || entry.path() == final) continue;
      if (basename.rfind(".stage-", 0) == 0) {
        const auto separator = basename.find_last_of('-');
        if (separator == std::string::npos) continue;
        const auto previous = basename.find_last_of('-', separator - 1);
        if (previous == std::string::npos) continue;
        const auto target = basename.substr(7, previous - 7);
        if (!entry_name(target) || !safe_contents(entry.path())) continue;
        if (target == name && exclusive) {
          remove_owned(entry.path());
          continue;
        }
        auto lease = open_file(root / (".lease-" + target), O_RDWR | O_CREAT);
        if (flock_retry(lease.value, LOCK_EX | LOCK_NB) && remove_owned(entry.path()) &&
            !fs::exists(fs::symlink_status(root / target)))
          fs::remove(root / (".lease-" + target));
        continue;
      }
      uint64_t bytes = 0;
      if (!entry_name(basename) || !safe_contents(entry.path(), &bytes)) continue;
      require(bytes <= UINT64_MAX - total_bytes);
      total_bytes += bytes;
      ++total_entries;
      std::error_code error;
      auto access = fs::last_write_time(entry.path() / "manifest.v1", error);
      if (error) access = fs::file_time_type::min();
      entries.push_back({entry.path(), basename, bytes, access});
    }
    std::sort(entries.begin(), entries.end(), [](const Candidate &a, const Candidate &b) {
      return a.access == b.access ? a.name < b.name : a.access < b.access;
    });
    for (const auto &entry : entries) {
      if (total_entries <= max_entries && total_bytes <= max_bytes) break;
      auto lease = open_file(root / (".lease-" + entry.name), O_RDWR | O_CREAT);
      if (!flock_retry(lease.value, LOCK_EX | LOCK_NB)) continue;
      if (remove_owned(entry.path)) {
        --total_entries;
        total_bytes -= entry.bytes;
        // No acquirer can be waiting on this inode: every entry lock attempt
        // occurs under the root lock and is nonblocking. No active SH remains.
        fs::remove(root / (".lease-" + entry.name));
      }
    }
    return total_entries <= max_entries && total_bytes <= max_bytes;
  }
};

ContextCacheLease::ContextCacheLease(std::unique_ptr<Impl> impl) : impl_(std::move(impl)) {}
ContextCacheLease::~ContextCacheLease() { finish(); }

std::unique_ptr<ContextCacheLease> ContextCacheLease::acquire(
    const fs::path &root, const std::string &key, uint64_t bucket, HashFile hash,
    size_t max_entries, uint64_t max_bytes) {
  try {
    require(identity(key) && bucket_ok(bucket) && hash && max_entries > 0 && max_bytes > 0);
    safe_root(root);
    auto impl = std::make_unique<Impl>();
    impl->root = root; impl->key = key; impl->bucket = bucket;
    impl->hash = std::move(hash); impl->max_entries = max_entries; impl->max_bytes = max_bytes;
    impl->name = key + "-b" + std::to_string(bucket);
    impl->final = root / impl->name; impl->current = impl->final;
    impl->lock_path = root / (".lease-" + impl->name);
    impl->coordinate();
    const auto marker = root / "owner.v1";
    if (!fs::exists(fs::symlink_status(marker))) {
      for (const auto &entry : fs::directory_iterator(root))
        require(entry.path().filename() == ".coordination.lock");
      write(marker, kOwner);
      sync_directory(root);
    }
    require(read(marker) == kOwner);
    impl->entry_lock = open_file(impl->lock_path, O_RDWR | O_CREAT);
    impl->exclusive = flock_retry(impl->entry_lock.value, LOCK_EX | LOCK_NB);
    if (!impl->exclusive) require(flock_retry(impl->entry_lock.value, LOCK_SH | LOCK_NB));
    if (fs::exists(fs::symlink_status(impl->final))) {
      impl->compatibility = validate(impl->final, key, bucket, impl->hash);
      if (impl->compatibility) {
        std::error_code error;
        fs::last_write_time(impl->final / "manifest.v1", fs::file_time_type::clock::now(), error);
      }
    }
    auto lease = std::unique_ptr<ContextCacheLease>(new ContextCacheLease(std::move(impl)));
    if (!lease->impl_->compatibility && !lease->invalidate()) return nullptr;
    return lease;
  } catch (...) { return nullptr; }
}
const fs::path &ContextCacheLease::directory() const { return impl_->current; }
fs::path ContextCacheLease::model_path() const { return directory() / "model_ctx.onnx"; }
std::optional<std::string> ContextCacheLease::validated_compatibility() const { return impl_->compatibility; }
bool ContextCacheLease::writable() const {
  return impl_->exclusive && impl_->staging && !impl_->finished;
}

bool ContextCacheLease::invalidate() {
  try {
    require(!impl_->finished);
    impl_->coordinate();
    if (!impl_->make_exclusive()) return false;
    if (impl_->staging) return true;
    if (fs::exists(fs::symlink_status(impl_->final)) && !remove_owned(impl_->final)) return false;
    impl_->compatibility.reset();
    require(impl_->trim(1, 0));
    impl_->new_staging();
    return true;
  } catch (...) { return false; }
}

bool ContextCacheLease::publish(const std::string &opaque_compatibility) {
  try {
    require(writable() && impl_->staging && !opaque_compatibility.empty() &&
            opaque_compatibility.size() <= kMaxMetadata);
    write(impl_->current / "compatibility.txt", opaque_compatibility);
    const auto files = inventory(impl_->current, impl_->hash);
    const auto text = manifest(impl_->key, impl_->bucket, files);
    write(impl_->current / ".manifest.tmp", text);
    fs::rename(impl_->current / ".manifest.tmp", impl_->current / "manifest.v1");
    sync_directory(impl_->current);
    uint64_t bytes = 0;
    require(safe_contents(impl_->current, &bytes) && impl_->trim(1, bytes));
    require(!fs::exists(fs::symlink_status(impl_->final)));
    fs::rename(impl_->current, impl_->final);
    impl_->current = impl_->final; impl_->staging = false;
    sync_directory(impl_->root);
    impl_->compatibility = opaque_compatibility;
    return true;
  } catch (...) { return false; }
}

void ContextCacheLease::finish() noexcept {
  if (!impl_ || impl_->finished) return;
  try {
    if (impl_->staging) {
      remove_owned(impl_->current);
    }
    if (impl_->root_lock.value >= 0 && impl_->exclusive &&
        !fs::exists(fs::symlink_status(impl_->final))) fs::remove(impl_->lock_path);
    if (impl_->exclusive && impl_->entry_lock.value >= 0)
      flock_retry(impl_->entry_lock.value, LOCK_SH);
  } catch (...) {}
  impl_->exclusive = false;
  impl_->root_lock = Fd{};
  impl_->finished = true;
}
}  // namespace fumo_qnn
