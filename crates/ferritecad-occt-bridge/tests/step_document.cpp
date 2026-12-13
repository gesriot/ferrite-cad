// SPDX-License-Identifier: MIT
#include "../src/step_document.hpp"

// Only the Rust unit test links this object from the static archive.
extern "C" int fc_test_open_documents_after_step(FcOcctSession* session,
                                                  const uint8_t* bytes, size_t length,
                                                  size_t* written) noexcept {
  Handle(TDocStd_Application) app;
  FcOcctBytes* out = nullptr;
  FcOcctError error{};
  if (ferritecad::import_step(&app, session, bytes, length, &out,
                              &error) != FC_OCCT_OK || app.IsNull() || out == nullptr) {
    fc_occt_bytes_free(out);
    return -1;
  }
  if (written != nullptr) {
    *written = fc_occt_bytes_len(out);
  }
  fc_occt_bytes_free(out);
  try {
    return app->NbDocuments();
  } catch (...) {
    return -1;
  }
}
