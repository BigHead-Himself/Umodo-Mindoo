"""Recodoo processing (see recodoo/process.py): pythonw recodoo_process.pyw <session folder> [--no-ai1] [--again].

Timeline, transcript and frames, the move from the staging folder on C: to O:, AI1 (Opus, hidden), and the
recodoo folder O:/Mindoos/<PROJECT>__<name>. Run it by hand on a raw session folder to process it again."""
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

from recodoo.process import main  # noqa: E402

sys.exit(main(sys.argv[1:]))
