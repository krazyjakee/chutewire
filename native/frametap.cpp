// FrameTap owns the pixel storage. Write it while the callback still owns the
// frame, and join the worker before Rust closes the encoder's input pipe.
#include "platform/linux/x11/x11_backend.h"
#include <algorithm>
#include <cerrno>
#include <chrono>
#include <condition_variable>
#include <cstdio>
#include <unistd.h>

extern "C" int stream_window(uint32_t id, uint16_t width, uint16_t height,
                             int fd) noexcept {
  using namespace std::chrono;
  try {
    std::mutex mutex;
    std::condition_variable changed;
    bool done = false;
    auto last = steady_clock::now();
    auto next = last;
    frametap::Window window{};
    window.id = id;
    frametap::internal::X11Backend tap(window);
    tap.start([&](const frametap::Frame &frame) {
      auto now = steady_clock::now();
      if (now < next) return;
      // Skip surplus frames. Don't queue old images if the encoder stalls.
      next = std::max(next + microseconds(66667), now);
      const auto &img = frame.image;
      bool valid = img.width == width && img.height == height &&
                   img.data.size() == size_t(width) * height * 4;
      for (size_t offset = 0; valid && offset < img.data.size();) {
        auto n = write(fd, img.data.data() + offset, img.data.size() - offset);
        if (n < 0 && errno == EINTR) continue;
        if (n <= 0) valid = false;
        else offset += size_t(n);
      }
      std::lock_guard lock(mutex);
      done = !valid;
      last = now;
      changed.notify_one();
    });
    std::unique_lock lock(mutex);
    while (!done && changed.wait_until(lock, last + seconds(4)) !=
                        std::cv_status::timeout) {}
    lock.unlock();
    tap.stop();
    return done ? 1 : 2;
  } catch (const std::exception &e) {
    std::fprintf(stderr, "FrameTap: %s\n", e.what());
    return 3;
  }
}

// Keep a single FrameTap connection alive for the lifetime of a window grant.
using Preview = frametap::internal::X11Backend;

extern "C" Preview *open_preview(uint32_t id) noexcept {
  try {
    frametap::Window window{};
    window.id = id;
    return new Preview(window);
  } catch (...) {
    return nullptr;
  }
}

extern "C" void close_preview(Preview *preview) noexcept {
  delete preview;
}

// Copy a single RGB frame into Rust-owned memory at the requested preview size.
extern "C" bool window_preview(Preview *preview, uint16_t width, uint16_t height,
                               uint16_t w, uint16_t h, uint8_t *rgb) noexcept {
  try {
    auto img = preview->screenshot({});
    if (img.width != width || img.height != height ||
        img.data.size() != size_t(width) * height * 4)
      return false;
    for (size_t y = 0; y < h; ++y) {
      for (size_t x = 0; x < w; ++x) {
        auto pixel = ((y * height / h) * width + x * width / w) * 4;
        std::copy_n(img.data.data() + pixel, 3, rgb);
        rgb += 3;
      }
    }
    return true;
  } catch (...) {
    return false;
  }
}
