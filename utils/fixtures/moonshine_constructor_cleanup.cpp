// Copyright 2026 Fumo Keyboard contributors. SPDX-License-Identifier: MIT
// Standalone ownership fixture; the patch uses the exact pinned constructor
// anchors, but no model, ORT, Android, or user data is loaded.
#include <array>
#include <cassert>
#include <memory>
#include <stdexcept>
#include <string>
#include <vector>

static std::array<int, 4> created{}, destroyed{};
static int live = 0, transcriber_destructors = 0, backing_destructors = 0;

struct Backing {
  bool tracked = false;
  ~Backing() {
    if (tracked) {
      // Raw models must die while their borrowed model bytes still exist.
      assert(live == 0);
      ++backing_destructors;
    }
  }
};

struct TranscriberOptions {
  int failure = 0;
  std::shared_ptr<Backing> bytes = std::make_shared<Backing>();
  TranscriberOptions& operator=(const TranscriberOptions& source) {
    failure = source.failure;
    if (failure == 10) throw std::runtime_error("options assignment");
    // Give the member its own backing allocation. The caller's options cannot
    // keep these bytes alive if a handler accidentally runs after member unwind.
    bytes = std::make_shared<Backing>();
    bytes->tracked = true;
    return *this;
  }
};

struct Model {
  int kind;
  std::weak_ptr<Backing> borrowed;
  Model(int kind, const TranscriberOptions& options, bool fail = false)
      : kind(kind), borrowed(options.bytes) {
    if (fail) throw std::runtime_error("model constructor");
    ++created[kind];
    ++live;
  }
  ~Model() {
    assert(!borrowed.expired());
    ++destroyed[kind];
    --live;
  }
};

class Transcriber {
  TranscriberOptions options;
  Model *stt_model, *streaming_model, *speaker_diarizer;
  Model *spelling_model = nullptr;
  int next_stream_id;
 public:
  explicit Transcriber(const TranscriberOptions& options);
  ~Transcriber() {
    ++transcriber_destructors;
    delete stt_model;
    delete streaming_model;
    delete speaker_diarizer;
    delete spelling_model;
  }
  std::vector<std::string> keyterms_from_context(const std::string&, int);
};

Transcriber::Transcriber(const TranscriberOptions &options)
    : stt_model(nullptr),
      streaming_model(nullptr),
      speaker_diarizer(nullptr),
      next_stream_id(1) {
  this->options = options;
  if (options.failure == 1) throw std::runtime_error("before loading");
  if (options.failure == 2) {
    this->stt_model = new Model(0, this->options);
    throw std::runtime_error("non-streaming load failure");
  }
  this->streaming_model = new Model(1, this->options);
  if (options.failure == 3) throw std::runtime_error("streaming load failure");
  this->speaker_diarizer = new Model(2, this->options, options.failure == 4);
  if (options.failure == 5) throw std::runtime_error("after diarization");
  this->spelling_model = new Model(3, this->options, options.failure == 9);
  if (options.failure == 6) {
    // Match upstream's spelling-load error path, which already deletes/nulls
    // this pointer before throwing. The new handler must not delete it twice.
    delete this->spelling_model;
    this->spelling_model = nullptr;
    throw std::runtime_error("spelling load failure");
  }
  if (options.failure == 7) throw std::runtime_error("context failure");
  if (options.failure == 8) throw 42;
}

std::vector<std::string> Transcriber::keyterms_from_context(
    const std::string&, int) {
  return {};
}

int main() {
  for (int failure = 0; failure <= 10; ++failure) {
    created.fill(0);
    destroyed.fill(0);
    transcriber_destructors = backing_destructors = 0;
    TranscriberOptions options;
    options.failure = failure;
    bool caught = false;
    try {
      auto transcriber = std::make_unique<Transcriber>(options);
      assert(failure == 0);
      assert(live == 3);
      assert(destroyed == (std::array<int, 4>{}));
    } catch (const std::runtime_error&) {
      caught = true;
      assert(failure != 0 && failure != 8);
    } catch (int value) {
      caught = true;
      assert(failure == 8 && value == 42);
    }
    assert(caught == (failure != 0));
    assert(live == 0);
    assert(created == destroyed);
    assert(transcriber_destructors == (failure == 0 ? 1 : 0));
    assert(backing_destructors == (failure == 10 ? 0 : 1));
  }
}
