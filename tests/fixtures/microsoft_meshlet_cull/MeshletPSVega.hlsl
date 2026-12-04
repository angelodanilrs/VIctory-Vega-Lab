// Conventional-pipeline wrapper around the original sample pixel shader.
// It changes only the root-signature IA permission; pixel shader logic remains
// the original MeshletPS.hlsl implementation.
// Copyright (c) Microsoft. All rights reserved.
// Licensed under the MIT License (MIT). See LICENSE in this directory.
#define MESHLET_ENABLE_VEGA_IA
#include "MeshletPS.hlsl"
