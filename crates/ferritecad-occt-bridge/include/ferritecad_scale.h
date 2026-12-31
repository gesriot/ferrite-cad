/* SPDX-License-Identifier: MIT */
#pragma once
#include "ferritecad_occt.h"

extern "C" FcOcctStatus fc_occt_scale(FcOcctSession *session, uint64_t target,
    const double *matrix, uint64_t *out_shape, FcOcctError *error) noexcept;
