from pathlib import Path
from PyInstaller.utils.hooks import collect_all, collect_submodules

ROOT = Path(SPECPATH).resolve().parent.parent
datas = [
    (str(ROOT / "frontend"), "frontend"),
    (str(ROOT / "backend" / "migrations"), "backend/migrations"),
    (str(ROOT / "backend" / "alembic.ini"), "backend"),
]
binaries = []
hiddenimports = ["app.run", "app.worker"] + collect_submodules("app")
for package in ("docfgp_languages", "tesserocr"):
    pkg_datas, pkg_bins, pkg_hidden = collect_all(package)
    datas += pkg_datas
    binaries += pkg_bins
    hiddenimports += pkg_hidden

a = Analysis(
    [str(ROOT / "desktop" / "main.py")], pathex=[str(ROOT / "backend")],
    binaries=binaries, datas=datas, hiddenimports=hiddenimports,
    hookspath=[], hooksconfig={}, runtime_hooks=[],
    excludes=["pytest", "tkinter"], noarchive=False,
)
pyz = PYZ(a.pure)
exe = EXE(pyz, a.scripts, [], exclude_binaries=True, name="AQB",
          debug=False, bootloader_ignore_signals=False, strip=False, upx=False,
          console=False, icon=str(ROOT / "desktop" / "aqb.ico") if (ROOT / "desktop" / "aqb.ico").exists() else None)
coll = COLLECT(exe, a.binaries, a.datas, strip=False, upx=False, name="AQB")
