"""Downloads the speech models at build time, from fixed releases. The checksums are verified in the next step."""
import os
import urllib.request

WHISPER = "https://huggingface.co/Systran/faster-whisper-small.en/resolve/d1d751a5f8271d482d14ca55d9e2deeebbae577f"
KOKORO = "https://github.com/thewh1teagle/kokoro-onnx/releases/download/model-files-v1.0"

FILES = {f"whisper/{n}": f"{WHISPER}/{n}" for n in ("config.json", "model.bin", "tokenizer.json", "vocabulary.txt")}
FILES |= {f"kokoro/{n}": f"{KOKORO}/{n}" for n in ("kokoro-v1.0.onnx", "voices-v1.0.bin")}

for path, url in FILES.items():
    target = os.path.join("/models", path)
    os.makedirs(os.path.dirname(target), exist_ok=True)
    print("fetching", path, flush=True)
    urllib.request.urlretrieve(url, target)
