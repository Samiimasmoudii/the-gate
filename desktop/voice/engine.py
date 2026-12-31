"""The speech engine: one JSON request per line on stdin, one JSON answer per line on stdout.

{"op": "stt", "audio": <base64, 16 kHz mono signed 16-bit>, "hints": "names to expect"} -> {"ok": true, "text": "..."}
{"op": "tts", "text": "...", "voice": "bm_george" or a blend "bm_george:0.6+bm_fable:0.4", "speed": 0.95} -> {"ok": true, "audio": <base64>, "rate": 24000}

It runs without network. Nothing is written to disk.
"""
import base64
import json
import os
import sys

# Keep stdout for the protocol: anything a library prints goes to stderr instead.
protocol = os.fdopen(os.dup(1), "w")
os.dup2(2, 1)

import numpy as np
from faster_whisper import WhisperModel
from kokoro_onnx import Kokoro

THREADS = int(os.environ.get("GATE_THREADS") or max(2, min(8, (os.cpu_count() or 4) // 2)))


def load():
    whisper = WhisperModel("/models/whisper", device="cpu", compute_type="int8", cpu_threads=THREADS)
    kokoro = Kokoro("/models/kokoro/kokoro-v1.0.onnx", "/models/kokoro/voices-v1.0.bin")
    # One run of each, so the first real request is not the slow one.
    list(whisper.transcribe(np.zeros(16000, dtype=np.float32), language="en")[0])
    kokoro.create("Ready.", voice="bm_george", lang="en-gb")
    return whisper, kokoro


def stt(whisper, request):
    audio = np.frombuffer(base64.b64decode(request["audio"]), dtype="<i2").astype(np.float32) / 32768.0
    if audio.size < 1600:
        return {"text": ""}
    segments, _ = whisper.transcribe(
        audio,
        language="en",
        beam_size=1,
        condition_on_previous_text=False,
        without_timestamps=True,
        vad_filter=True,
        hotwords=request.get("hints") or None,
    )
    return {"text": " ".join(s.text.strip() for s in segments).strip()}


def style(kokoro, name):
    """A voice name, or a blend of voices with weights: "bm_george:0.6+bm_fable:0.4"."""
    known = kokoro.get_voices()
    parts = []
    for piece in (name or "").split("+"):
        voice, _, weight = piece.strip().partition(":")
        if voice in known:
            parts.append((voice, float(weight or 1.0)))
    if not parts:
        parts = [("bm_george", 1.0)]
    if len(parts) == 1:
        return parts[0][0], parts[0][0]
    total = sum(w for _, w in parts) or 1.0
    return sum(kokoro.get_voice_style(v) * (w / total) for v, w in parts), parts[0][0]


def tts(kokoro, request):
    voice, first = style(kokoro, request.get("voice"))
    # Kokoro voice names start with the accent: b for British, a for American.
    lang = "en-us" if first.startswith("a") else "en-gb"
    speed = min(1.3, max(0.7, float(request.get("speed") or 1.0)))
    samples, rate = kokoro.create(request["text"], voice=voice, speed=speed, lang=lang)
    pcm = (np.clip(samples, -1.0, 1.0) * 32767).astype("<i2").tobytes()
    return {"audio": base64.b64encode(pcm).decode(), "rate": rate}


def send(answer):
    protocol.write(json.dumps(answer) + "\n")
    protocol.flush()


def main():
    whisper, kokoro = load()
    send({"ok": True, "ready": True})
    for line in sys.stdin:
        try:
            request = json.loads(line)
            if request.get("op") == "stt":
                send({"ok": True, **stt(whisper, request)})
            elif request.get("op") == "tts":
                send({"ok": True, **tts(kokoro, request)})
            else:
                send({"ok": False, "error": "unknown op"})
        except Exception as error:  # one bad request must not end the engine
            send({"ok": False, "error": f"{type(error).__name__}: {error}"})


if __name__ == "__main__":
    main()
