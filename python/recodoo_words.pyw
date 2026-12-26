"""Recodoo word times (see recodoo/words.py): python recodoo_words.pyw <session folder> [--device auto|cpu|cuda:<n>]
[--model small] [--language en|auto] [--align].

Whisper on the session's voice.flac -> words.tcore and words.md, for when each word was said. The processing
(mindoo.exe process) runs it on the least burdened GPU; run it by hand to time a session again. The only Python in
Mindoo (Whisper); the rest is Rust."""
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

from recodoo.words import main  # noqa: E402

code = main(sys.argv[1:])
sys.stdout.flush()
sys.stderr.flush()
# Without the clean-up: freeing CTranslate2's Whisper after a long run on the GPU can abort the process (0xC0000409),
# after the results are written but before the exit code says so.
os._exit(code)
