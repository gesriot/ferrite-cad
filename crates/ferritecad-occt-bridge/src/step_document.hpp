// SPDX-License-Identifier: MIT
#pragma once
#include "ferritecad_occt.h"
#include <TDocStd_Application.hxx>

namespace ferritecad {
// A test may retain the application to inspect its real document directory.
FcOcctStatus import_step(Handle(TDocStd_Application)* observed, FcOcctSession* session,
                         const uint8_t* bytes, size_t length, uint8_t* buffer,
                         size_t capacity, size_t* written, FcOcctError* error) noexcept;
}
