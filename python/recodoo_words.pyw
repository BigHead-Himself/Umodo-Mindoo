"""Recodoo word times (see recodoo/words.py): python recodoo_words.pyw <session folder> [--device auto|cpu|cuda:<n>].

Whisper on the session's voice.flac -> words.jsonl / words.md / words.json, for when each word was said. The
processing (recodoo_process.pyw) runs it on the least burdened GPU; run it by hand to time a session again."""
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

from recodoo.words import main  # noqa: E402

sys.exit(main(sys.argv[1:]))
