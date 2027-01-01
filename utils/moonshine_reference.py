"""Development-only numerical reference for the Rust Moonshine streaming port.

Requires torch, transformers and numpy; none are application dependencies.
Usage: python moonshine_reference.py CHECKPOINT AUDIO.wav OUTPUT_DIRECTORY
"""

import argparse
import json
from pathlib import Path
import wave
import numpy as np
import torch
from transformers import MoonshineStreamingForConditionalGeneration


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("checkpoint", type=Path)
    parser.add_argument("audio", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    torch.set_num_threads(4)
    with wave.open(str(args.audio)) as wav:
        assert (wav.getnchannels(), wav.getframerate(), wav.getsampwidth()) == (
            1,
            16000,
            2,
        )
        samples = (
            np.frombuffer(wav.readframes(wav.getnframes()), dtype="<i2").astype(
                np.float32
            )
            / 32768
        )
    samples = np.pad(samples, (0, (-len(samples)) % 80))
    audio = torch.from_numpy(samples).unsqueeze(0)
    mask = torch.ones_like(audio, dtype=torch.long)
    model = MoonshineStreamingForConditionalGeneration.from_pretrained(
        args.checkpoint,
        dtype=torch.float32,
        attn_implementation="eager",
        local_files_only=True,
    ).eval()
    # Original English exports used inclusive radii with an exclusive HF mask.
    # Match the shipped Moonshine Voice graph: -right <= q-k <= left.
    windows = model.config.encoder_config.sliding_windows
    if all(left == 16 for left, right in windows):
        model.config.encoder_config.sliding_windows = [
            [left + 1, right + 1] for left, right in windows
        ]
    with torch.inference_mode():
        encoded = model.model.encoder(audio, attention_mask=mask).last_hidden_state
        logits = model(
            input_values=audio,
            attention_mask=mask,
            decoder_input_ids=torch.tensor([[1]]),
        ).logits
        tokens = model.generate(
            input_values=audio, attention_mask=mask, max_new_tokens=160
        )[0]
    args.output.mkdir(parents=True, exist_ok=True)
    samples.tofile(args.output / "samples.f32")
    encoded.numpy().astype("<f4").tofile(args.output / "encoder.f32")
    logits.numpy().astype("<f4").tofile(args.output / "logits.f32")
    result = {
        "tokens": tokens.tolist(),
        "encoder_shape": list(encoded.shape),
        "transformers": __import__("transformers").__version__,
    }
    (args.output / "reference.json").write_text(json.dumps(result, indent=2))
    print(result, flush=True)


if __name__ == "__main__":
    main()
