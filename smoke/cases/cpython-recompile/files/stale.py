import os
from pathlib import Path

folder = Path.home() / ".cache/walnut/cpython-wasi"
os.link(folder / "python.cwasm", "mapped.cwasm")
(folder / "python.cwasm.meta").write_text("another version")
