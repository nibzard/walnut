import os
from pathlib import Path

folder = Path.home() / ".cache/walnut/cpython-wasi"
print("same file:", os.path.samefile(folder / "python.cwasm", "mapped.cwasm"))
print("left over:", [p.name for p in folder.iterdir() if p.name.startswith(".python-")])
