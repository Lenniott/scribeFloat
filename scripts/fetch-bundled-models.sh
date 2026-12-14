#!/usr/bin/env bash
# Download the models bundled into release builds (see tauri.conf.json bundle.resources).
# Run before `cargo tauri build`. Idempotent: existing files that pass their checksum are kept.
# Dev builds work without these files — model-dependent features report the missing file.
set -euo pipefail

DEST_DIR="$(cd "$(dirname "$0")/.." && pwd)/src-tauri/bundled-models"
mkdir -p "$DEST_DIR/bge"

# name | url | sha256
MODELS=(
  "ggml-small.en-q5_1.bin|https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-small.en-q5_1.bin|bfdff4894dcb76bbf647d56263ea2a96645423f1669176f4844a1bf8e478ad30"
  "ggml-silero-v6.2.0.bin|https://huggingface.co/ggml-org/whisper-vad/resolve/main/ggml-silero-v6.2.0.bin|2aa269b785eeb53a82983a20501ddf7c1d9c48e33ab63a41391ac6c9f7fb6987"
  "nemotron3_diar_v3.onnx|https://huggingface.co/altunenes/parakeet-rs/resolve/main/nemotron-3-diarization/nemotron3_diar_v3.onnx|c32d6056f1ca52bdd50a74e1e7c66d91e5147bc29f19ffa4c39cbe5452397d15"
  "bge/config.json|https://huggingface.co/Qdrant/bge-small-en-v1.5-onnx-Q/resolve/52398278842ec682c6f32300af41344b1c0b0bb2/config.json|13582bcf2effc85b7bf3d3f5532e686bc1c9ce86bb009d10f0ec33cbe92299dd"
  "bge/model_optimized.onnx|https://huggingface.co/Qdrant/bge-small-en-v1.5-onnx-Q/resolve/52398278842ec682c6f32300af41344b1c0b0bb2/model_optimized.onnx|51f1bd0addd6e859e42c2c8021a5e5461385bb676a649f4b269aa445449f2431"
  "bge/special_tokens_map.json|https://huggingface.co/Qdrant/bge-small-en-v1.5-onnx-Q/resolve/52398278842ec682c6f32300af41344b1c0b0bb2/special_tokens_map.json|5d5b662e421ea9fac075174bb0688ee0d9431699900b90662acd44b2a350503a"
  "bge/tokenizer.json|https://huggingface.co/Qdrant/bge-small-en-v1.5-onnx-Q/resolve/52398278842ec682c6f32300af41344b1c0b0bb2/tokenizer.json|d241a60d5e8f04cc1b2b3e9ef7a4921b27bf526d9f6050ab90f9267a1f9e5c66"
  "bge/tokenizer_config.json|https://huggingface.co/Qdrant/bge-small-en-v1.5-onnx-Q/resolve/52398278842ec682c6f32300af41344b1c0b0bb2/tokenizer_config.json|0b29c7bfc889e53b36d9dd3e686dd4300f6525110eaa98c76a5dafceb2029f53"
)

sha256_of() {
  if command -v sha256sum >/dev/null 2>&1; then
    sha256sum "$1" | awk '{print $1}'
  else
    shasum -a 256 "$1" | awk '{print $1}'
  fi
}

for entry in "${MODELS[@]}"; do
  IFS='|' read -r name url sha <<<"$entry"
  dest="$DEST_DIR/$name"

  if [[ -s "$dest" ]]; then
    if [[ -z "$sha" ]] || [[ "$(sha256_of "$dest")" == "$sha" ]]; then
      echo "ok: $name (already present)"
      continue
    fi
    echo "checksum mismatch for existing $name — re-downloading"
    rm -f "$dest"
  fi

  echo "downloading $name ..."
  curl -fL --retry 3 --progress-bar -o "$dest.tmp" "$url"

  if [[ -n "$sha" ]]; then
    actual="$(sha256_of "$dest.tmp")"
    if [[ "$actual" != "$sha" ]]; then
      rm -f "$dest.tmp"
      echo "error: checksum mismatch for $name (expected $sha, got $actual)" >&2
      exit 1
    fi
  fi

  mv "$dest.tmp" "$dest"
  echo "ok: $name"
done

echo "bundled models ready in $DEST_DIR"
