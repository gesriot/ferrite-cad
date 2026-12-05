// SPDX-License-Identifier: MIT
#include "../src/step_document.hpp"

// Only the Rust unit test links this object from the static archive.
extern "C" int fc_test_open_documents_after_step(FcOcctSession* session,
                                                  const uint8_t* bytes, size_t length,
                                                  uint8_t* buffer, size_t capacity,
                                                  size_t* written) noexcept {
  Handle(TDocStd_Application) app;
  FcOcctError error{};
  if (ferritecad::import_step(&app, session, bytes, length, buffer, capacity, written,
                              &error) != FC_OCCT_OK || app.IsNull()) {
    return -1;
  }
  try {
    return app->NbDocuments();
  } catch (...) {
    return -1;
  }
}
