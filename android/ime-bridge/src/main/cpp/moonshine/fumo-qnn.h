// Copyright 2026 Fumo Keyboard contributors. SPDX-License-Identifier: MIT
#pragma once
#include "ort-utils/ort-utils.h"

extern "C" const char *fumo_qnn_last_error();
// Discovery only. Successful discovery is not proof that a speech graph ran.
extern "C" int fumo_qnn_device_description(char *output, size_t capacity);
void fumo_qnn_note_error(const char *message);

void fumo_configure_execution_providers(
    const OrtApi *api, OrtEnv *environment, OrtSessionOptions *options,
    const std::vector<std::string> &providers, const std::string &coreml_cache);
OrtStatus *fumo_create_session_from_array(
    const OrtApi *api, const OrtEnv *environment, const void *model, size_t size,
    const OrtSessionOptions *options, OrtSession **session);
