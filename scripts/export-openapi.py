"""Export the application OpenAPI schema to docs/openapi.json without a server."""
from __future__ import annotations

import json
import shutil
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "backend"))


def main() -> int:
    from app.core.config import Settings
    from app.main import create_app

    scratch = Path(tempfile.mkdtemp(prefix="aqb-openapi-"))
    try:
        settings = Settings(_env_file=None, data_dir=scratch / "data")
        app = create_app(settings)
        schema = app.openapi()
        output = ROOT / "docs" / "openapi.json"
        output.parent.mkdir(parents=True, exist_ok=True)
        output.write_text(
            json.dumps(schema, ensure_ascii=False, indent=2) + "\n",
            encoding="utf-8",
        )
        print(f"wrote {output}")
    finally:
        shutil.rmtree(scratch, ignore_errors=True)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
