"""Recodoo capture process (see recodoo/capture.py): pythonw recodoo_capture.pyw <session folder>. Ends at <folder>/stop."""
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

from recodoo.capture import main  # noqa: E402

sys.exit(main(sys.argv[1:]))
