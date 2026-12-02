// テスト用のエディタ（左に原稿、右にプレビュー）。
#pragma once

#include <cstdint>
#include "rust/cxx.h"

namespace waritsuke {

// エディタを開き、閉じるまで待つ。`path` が空でなければ、その原稿を開く。
std::int32_t run_editor(rust::Str path);

} // namespace waritsuke
