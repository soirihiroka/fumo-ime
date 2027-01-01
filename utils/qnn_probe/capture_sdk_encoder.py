#!/usr/bin/env python3
"""Linux original-SDK encoder capture/replay diagnostic; no product routing.

Launch with the compiled ort_encoder_replay.cpp shim in LD_PRELOAD and
FUMO_DIAG_ORT pointing at the pinned full ORT1.29 library. All outputs belong
in ignored working directories. The direct C API avoids Python's implicit polls.
"""

import argparse
import ctypes
import dataclasses
import hashlib
import json
import os
from pathlib import Path
import sys
import wave

import numpy as np


def sha(path):
    with Path(path).open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--sdk-root", type=Path, required=True)
    parser.add_argument("--models", type=Path, required=True)
    parser.add_argument("--wav", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--seconds", type=int, default=8)
    parser.add_argument(
        "--full-audio",
        action="store_true",
        help="Use the complete fixture; never pad or crop its audio",
    )
    parser.add_argument("--schedule", choices=["final", "streaming"], default="final")
    parser.add_argument(
        "--chunk-samples",
        type=int,
        default=16000,
        help="Streaming append size, no audio padding",
    )
    parser.add_argument("--poll-every-chunks", type=int, default=1)
    parser.add_argument(
        "--capture", type=Path, help="Existing baseline for strict replay"
    )
    parser.add_argument("--replay-dir", type=Path)
    args = parser.parse_args()
    if args.seconds <= 0 or args.chunk_samples <= 0 or args.poll_every_chunks <= 0:
        raise ValueError("Duration and streaming schedule must be positive")
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=False)
    mode = "replay" if args.capture else "capture"
    if not os.environ.get("LD_PRELOAD") or not os.environ.get("FUMO_DIAG_ORT"):
        raise RuntimeError(
            "Launch with the explicit diagnostic shim/runtime, before SDK load"
        )
    if os.environ.get("ORT_DISABLE_TELEMETRY") != "1":
        raise RuntimeError("Disable runtime telemetry before process initialization")
    os.environ["FUMO_DIAG_MODE"] = mode
    os.environ["FUMO_DIAG_CAPTURE_DIR"] = str((args.capture or args.output).resolve())
    os.environ["FUMO_DIAG_LOG"] = str(args.output / "events.jsonl")
    if args.capture:
        if not args.replay_dir:
            raise RuntimeError("Replay requires an explicit recorded-output directory")
        os.environ["FUMO_DIAG_REPLAY_DIR"] = str(args.replay_dir.resolve())
    names = [
        "adapter.ort",
        "cross_kv.ort",
        "decoder_kv.ort",
        "encoder.ort",
        "frontend.model.ort",
        "frontend.weights.ort",
        "streaming_config.json",
        "tokenizer.bin",
    ]
    models = {name: sha(args.models / name) for name in names}
    with wave.open(str(args.wav)) as source:
        if (source.getnchannels(), source.getsampwidth(), source.getframerate()) != (
            1,
            2,
            16000,
        ):
            raise RuntimeError(
                "This controlled fixture requires unchanged mono PCM16/16kHz"
            )
        count = source.getnframes() if args.full_audio else args.seconds * 16000
        if source.getnframes() < count:
            raise RuntimeError("Fixture is too short; no padding is permitted")
        pcm = source.readframes(count)
    audio = np.frombuffer(pcm, dtype="<i2").astype(np.float32) / np.float32(32768.0)
    configuration = {
        "sdk_version": "0.1.6",
        "header": 30000,
        "model_arch": 2,
        "models_sha256": models,
        "audio_source": str(args.wav.resolve()),
        "audio_source_sha256": sha(args.wav),
        "clip_samples": len(audio),
        "clip_pcm16_sha256": hashlib.sha256(pcm).hexdigest(),
        "clip_float32_sha256": hashlib.sha256(audio.tobytes()).hexdigest(),
        "audio_selection": "complete fixture"
        if args.full_audio
        else f"first {args.seconds} seconds",
        "schedule": args.schedule,
        "options": {"return_audio_data": "false"},
        "chunk_samples": args.chunk_samples,
        "poll_every_chunks": args.poll_every_chunks,
        "context": "",
        "context_max_tokens": 200,
        "existing_fumo_eos_zero_samples": 320,
        "final_poll_flags": 1,
        "explicit_runtime": os.environ["FUMO_DIAG_ORT"],
        "runtime_sha256": sha(os.environ["FUMO_DIAG_ORT"]),
        "shim_sha256": sha(os.environ["LD_PRELOAD"]),
        "sdk_library_sha256": sha(args.sdk_root / "moonshine_voice/libmoonshine.so"),
        "scope": "Diagnostic original SDK; no artificial Linux/hybrid timing claim",
    }
    if args.capture:
        baseline = json.loads((args.capture / "manifest.json").read_text())
        for key in [
            "models_sha256",
            "clip_pcm16_sha256",
            "clip_float32_sha256",
            "schedule",
            "options",
            "context",
            "existing_fumo_eos_zero_samples",
            "runtime_sha256",
            "sdk_library_sha256",
        ]:
            if baseline["configuration"][key] != configuration[key]:
                raise RuntimeError(f"Replay configuration differs: {key}")
        # The first diagnostic manifests used the documented 16000/1 schedule.
        for key, default in [("chunk_samples", 16000), ("poll_every_chunks", 1)]:
            if baseline["configuration"].get(key, default) != configuration[key]:
                raise RuntimeError(f"Replay streaming schedule differs: {key}")
    (args.output / "configuration.json").write_text(
        json.dumps(configuration, indent=2) + "\n"
    )
    sys.path.insert(0, str(args.sdk_root.resolve()))
    from moonshine_voice.transcriber import Transcriber
    from moonshine_voice.moonshine_api import ModelArch, TranscriptC
    from moonshine_voice.errors import check_error

    snapshots = []
    transcriber = Transcriber(
        args.models, ModelArch.TINY_STREAMING, options={"return_audio_data": "false"}
    )
    lib, handle = transcriber._lib, transcriber._handle
    stream = lib.moonshine_create_stream(handle, 0)
    check_error(stream)
    if stream < 0:
        raise RuntimeError("Stream creation failed")

    def append(samples):
        check_error(
            lib.moonshine_transcribe_add_audio_to_stream(
                handle,
                stream,
                samples.ctypes.data_as(ctypes.POINTER(ctypes.c_float)),
                len(samples),
                16000,
                0,
            )
        )

    def poll(flags):
        pointer = ctypes.POINTER(TranscriptC)()
        check_error(
            lib.moonshine_transcribe_stream(
                handle, stream, flags, ctypes.byref(pointer)
            )
        )
        parsed = transcriber._parse_transcript(pointer)
        record = dataclasses.asdict(parsed)
        if pointer:
            for i, line in enumerate(record["lines"]):
                raw = ctypes.string_at(pointer.contents.lines[i].text)
                line["raw_utf8_hex"] = raw.hex()
                line["text"] = raw.decode(
                    "utf-8"
                )  # strict, never normalize/hide errors
        snapshots.append({"flags": flags, **record})

    try:
        check_error(lib.moonshine_start_stream(handle, stream))
        check_error(lib.moonshine_transcriber_set_context(handle, b"", 200))
        if args.schedule == "final":
            append(audio)
        else:
            for chunk, offset in enumerate(range(0, len(audio), args.chunk_samples), 1):
                append(audio[offset : offset + args.chunk_samples])
                if chunk % args.poll_every_chunks == 0:
                    poll(0)
        # Existing Fumo flush workaround, identical in both paths; this is not
        # new encoder-frame padding or a model-input rewrite.
        append(np.zeros(320, dtype=np.float32))
        check_error(lib.moonshine_stop_stream(handle, stream))
        poll(1)
    finally:
        lib.moonshine_free_stream(handle, stream)
        transcriber.close()
    events = [
        json.loads(line)
        for line in (args.output / "events.jsonl").read_text().splitlines()
    ]
    if not events:
        raise RuntimeError("Encoder hook did not execute; no capture/replay proof")
    windows = []
    for event in events:
        stem = f"window_{event['index']:05d}"
        capture = (args.capture or args.output).resolve()
        entry = {
            **event,
            "inputFile": str(capture / f"{stem}.input.f32"),
            "inputSha256": sha(capture / f"{stem}.input.f32"),
            "cpuOutputFile": str(capture / f"{stem}.cpu.f32"),
            "cpuOutputSha256": sha(capture / f"{stem}.cpu.f32"),
            "encoderModelSha256": models["encoder.ort"],
        }
        if event["mode"] == "strict_recorded_tensor_replay":
            output = args.replay_dir / f"{stem}.output.f32"
            entry.update(
                replayOutputFile=str(output.resolve()), replayOutputSha256=sha(output)
            )
        windows.append(entry)
    if args.capture and len(windows) != len(baseline["windows"]):
        raise RuntimeError(
            "Replay changed encoder invocation count; refusing a partial comparison"
        )
    result = {
        "configuration": configuration,
        "windows": windows,
        "snapshots": snapshots,
        "final_texts": [line["text"] for line in snapshots[-1]["lines"]],
        "tokens": "Not exposed by this original SDK C API; no reconstructed/forced tokens",
    }
    (args.output / "manifest.json").write_text(
        json.dumps(result, indent=2, ensure_ascii=False) + "\n"
    )
    print(
        json.dumps(
            {
                "output": str(args.output),
                "windows": len(windows),
                "frames": [w["N"] for w in windows],
                "final_texts": result["final_texts"],
            },
            ensure_ascii=False,
        )
    )


if __name__ == "__main__":
    main()
